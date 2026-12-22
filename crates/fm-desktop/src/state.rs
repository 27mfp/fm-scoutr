//! Shared Tauri application state with low-RAM single-snapshot eviction and WAL SQLite setup.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use fm_mcp::fog::{self, FogOfWar};
use fm_store::filters::PlayerView;
use fm_store::{Catalog, CatalogTable};

use crate::artwork::{ArtworkIds, GraphicsIndex, configured_folder};
use crate::chat_bridge::ChatBridge;
use crate::domain::nations;
use crate::domain::preferences::{self, Preferences};
use crate::domain::saves::{self, SaveEntry};

/// At most ONE snapshot's lightweight player index is held in memory at a time.
/// Switching snapshots drops the previous `Arc<Vec<PlayerView>>` immediately.
pub struct ActivePlayersSnapshot {
    pub save_id: i64,
    pub career: String,
    pub game_date: Option<String>,
    pub save_year: Option<i32>,
    pub managed_club: Option<(i64, String)>,
    pub managed_club_gender: Option<i64>,
    pub players: Arc<Vec<PlayerView>>,
    pub nations: Arc<HashMap<i64, String>>,
    /// Lazy cache of `(role_code) -> (uid -> score)` built on demand when filtering by role.
    pub role_scores: Mutex<HashMap<String, HashMap<i64, f64>>>,
}

pub struct ActiveCatalogSnapshot {
    pub save_id: i64,
    pub table: Arc<CatalogTable>,
}

/// Small bounded cache (~200 KB) of the most recently viewed club's squad JSONs + injuries +
/// formation so `squad_read`, `squad_best_xi`, and formation changes never re-open `.fm` twice.
pub struct CachedClubSquad {
    pub save_path: String,
    pub modified_ms: Option<u128>,
    pub club_uid: u32,
    pub club_name: String,
    pub in_game_date: Option<String>,
    pub formation: Option<String>,
    pub player_jsons: Vec<String>,
    pub injured_uids: std::collections::HashSet<u64>,
}

pub struct StagedNewGenPlan {
    pub plan_id: String,
    pub snapshot_id: i64,
    pub pack_path: PathBuf,
    pub manifest_path: PathBuf,
    pub mutation: String,
    pub unique_id: Option<u32>,
    pub face: Option<String>,
    pub replace: bool,
    pub manifest_bytes: Vec<u8>,
    pub preview_result: serde_json::Value,
    pub switch_career: bool,
}

pub struct AppState {
    pub catalog_path: PathBuf,
    pub prefs_path: PathBuf,
    pub prefs: RwLock<Preferences>,
    pub custom_save_roots: RwLock<Vec<PathBuf>>,
    pub saves_cache: RwLock<Vec<SaveEntry>>,
    pub graphics: RwLock<GraphicsIndex>,
    pub active_players: Mutex<Option<Arc<ActivePlayersSnapshot>>>,
    pub active_clubs: Mutex<Option<ActiveCatalogSnapshot>>,
    pub active_staff: Mutex<Option<ActiveCatalogSnapshot>>,
    pub active_squad: Mutex<Option<Arc<CachedClubSquad>>>,
    pub import_running: AtomicBool,
    pub staged_newgen: Mutex<Option<StagedNewGenPlan>>,
    pub chat: Arc<ChatBridge>,
}

impl AppState {
    pub fn initialize() -> Self {
        let catalog_path = fm_core::paths::catalog_path();
        let prefs_path = preferences::config_path();
        let prefs = preferences::load_from(&prefs_path);
        apply_engine_preferences(&prefs, true);

        let saved_roots = load_custom_save_roots(&prefs_path);
        let graphics = RwLock::new(GraphicsIndex::default());
        let state = Self {
            catalog_path: catalog_path.clone(),
            prefs_path,
            prefs: RwLock::new(prefs),
            custom_save_roots: RwLock::new(saved_roots),
            saves_cache: RwLock::new(Vec::new()),
            graphics,
            active_players: Mutex::new(None),
            active_clubs: Mutex::new(None),
            active_staff: Mutex::new(None),
            active_squad: Mutex::new(None),
            import_running: AtomicBool::new(false),
            staged_newgen: Mutex::new(None),
            chat: Arc::new(ChatBridge::new(catalog_path)),
        };
        // Initial graphics scan runs synchronously or can be triggered from setup; keeping
        // state construction non-blocking and fast (< 5ms).
        state
    }

    pub fn scan_graphics_now(&self, custom: Option<PathBuf>) -> GraphicsIndex {
        let folder = match custom {
            Some(path) => {
                let _ = crate::artwork::save_folder(&path);
                Some(path)
            }
            None => configured_folder(),
        };
        crate::artwork::clear_thumb_mem_cache();
        let fresh = GraphicsIndex::scan(folder.as_deref());
        let mut guard = self.graphics.write().unwrap_or_else(|e| e.into_inner());
        guard.replace_pack(fresh);
        drop(guard);
        trim_heap();
        self.graphics
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn open_catalog_ro(&self) -> Result<Catalog, String> {
        let cat = Catalog::open_read_only(&self.catalog_path).map_err(|e| e.to_string())?;
        Ok(cat)
    }

    pub fn open_catalog_rw(&self) -> Result<Catalog, String> {
        if let Some(parent) = self.catalog_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let cat = Catalog::open(&self.catalog_path).map_err(|e| e.to_string())?;
        Ok(cat)
    }

    pub fn scan_saves(&self) -> Vec<SaveEntry> {
        let extra = self
            .custom_save_roots
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let prev = self
            .saves_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let roots = saves::roots(&extra);
        let found = saves::discover_cached(&roots, &prev);
        *self.saves_cache.write().unwrap_or_else(|e| e.into_inner()) = found.clone();
        found
    }

    /// Ensure the requested snapshot's players are loaded into the single active slot,
    /// immediately evicting any previously loaded snapshot.
    pub fn ensure_players_snapshot(
        &self,
        save_id: i64,
    ) -> Result<Arc<ActivePlayersSnapshot>, String> {
        {
            let guard = self
                .active_players
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.as_ref()
                && existing.save_id == save_id
            {
                return Ok(Arc::clone(existing));
            }
        }
        // Evict old snapshot before allocating the new one to keep peak RAM minimal.
        {
            let mut guard = self
                .active_players
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *guard = None;
        }
        let cat = self.open_catalog_ro()?;
        let snap = cat.snapshot(save_id).map_err(|e| e.to_string())?;
        let rows = cat.players(save_id).map_err(|e| e.to_string())?;
        let nations_map = nations::for_snapshot(&cat, save_id).unwrap_or_default();
        let managed = cat.managed_club(save_id).ok().flatten();
        let managed_uid = managed.as_ref().map(|(u, _)| *u);
        let managed_club_gender = managed_uid.and_then(|muid| {
            rows.iter()
                .find(|r| r.club_uid == Some(muid))
                .and_then(|r| r.club_gender)
        });
        let save_year = snap
            .game_date
            .as_deref()
            .and_then(|d| d.get(..4))
            .and_then(|y| y.parse::<i32>().ok());
        let players: Vec<PlayerView> = rows.into_iter().map(PlayerView::new).collect();

        // Also update catalog artwork club ID join opportunistically if club table is cheap.
        if let Ok(clubs_tbl) = cat.club_table(save_id) {
            let ids = Arc::new(ArtworkIds::for_catalog(&clubs_tbl.rows));
            self.graphics
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .set_catalog_ids(ids);
        }

        let loaded = Arc::new(ActivePlayersSnapshot {
            save_id,
            career: snap.save_name,
            game_date: snap.game_date,
            save_year,
            managed_club: managed,
            managed_club_gender,
            players: Arc::new(players),
            nations: Arc::new(nations_map),
            role_scores: Mutex::new(HashMap::new()),
        });
        let mut guard = self
            .active_players
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(Arc::clone(&loaded));
        Ok(loaded)
    }

    pub fn ensure_clubs_snapshot(&self, save_id: i64) -> Result<Arc<CatalogTable>, String> {
        {
            let guard = self.active_clubs.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.as_ref()
                && existing.save_id == save_id
            {
                return Ok(Arc::clone(&existing.table));
            }
        }
        {
            *self.active_clubs.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let cat = self.open_catalog_ro()?;
        let mut tbl = cat.club_table(save_id).map_err(|e| e.to_string())?;
        if let Ok(names) = nations::for_snapshot(&cat, save_id) {
            for row in &mut tbl.rows {
                if let Some(cell) = row.cells.get_mut(2)
                    && let Some(id) = cell.as_deref().and_then(|s| s.parse::<i64>().ok())
                    && let Some(n) = names.get(&id)
                {
                    *cell = Some(n.clone());
                }
            }
        }
        let ids = Arc::new(ArtworkIds::for_catalog(&tbl.rows));
        self.graphics
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .set_catalog_ids(ids);
        let arc = Arc::new(tbl);
        *self.active_clubs.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(ActiveCatalogSnapshot {
                save_id,
                table: Arc::clone(&arc),
            });
        Ok(arc)
    }

    pub fn ensure_staff_snapshot(&self, save_id: i64) -> Result<Arc<CatalogTable>, String> {
        {
            let guard = self.active_staff.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.as_ref()
                && existing.save_id == save_id
            {
                return Ok(Arc::clone(&existing.table));
            }
        }
        {
            *self.active_staff.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let cat = self.open_catalog_ro()?;
        let tbl = cat.staff_table(save_id).map_err(|e| e.to_string())?;
        let arc = Arc::new(tbl);
        *self.active_staff.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(ActiveCatalogSnapshot {
                save_id,
                table: Arc::clone(&arc),
            });
        Ok(arc)
    }

    pub fn invalidate_snapshot_caches(&self) {
        *self
            .active_players
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        *self.active_clubs.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.active_staff.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.active_squad.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub fn custom_save_roots_path(prefs_path: &std::path::Path) -> PathBuf {
    prefs_path
        .parent()
        .map(|p| p.join("save-roots.json"))
        .unwrap_or_else(|| PathBuf::from("save-roots.json"))
}

pub fn load_custom_save_roots(prefs_path: &std::path::Path) -> Vec<PathBuf> {
    let path = custom_save_roots_path(prefs_path);
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .map(|list| list.into_iter().map(PathBuf::from).collect())
        .unwrap_or_default()
}

pub fn save_custom_save_roots(prefs_path: &std::path::Path, roots: &[PathBuf]) {
    let path = custom_save_roots_path(prefs_path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let list: Vec<String> = roots
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn apply_engine_preferences(prefs: &Preferences, initial: bool) {
    let trimmed = prefs.bridge_addr.trim();
    if !initial || !trimmed.is_empty() {
        fm_mcp::game::bridge::set_addr_override((!trimmed.is_empty()).then(|| trimmed.to_owned()));
    }
    let fog_val = if prefs.fog_of_war {
        FogOfWar::On
    } else {
        FogOfWar::Off
    };
    if prefs.fog_of_war || !initial || fog::get() == FogOfWar::Unset {
        fog::set(fog_val);
    }
}

/// Ask glibc on Linux to return freed heap pages above the arena top back to the OS.
pub fn trim_heap() {
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        // SAFETY: `malloc_trim(0)` is a standard glibc thread-safe allocator hint with no pointers.
        unsafe {
            let _ = malloc_trim(0);
        }
    }
}
