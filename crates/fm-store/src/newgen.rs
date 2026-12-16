//! Locally attested NewGen portraits. Save files and general graphics packs are
//! never write targets. No tool-supplied path or identity evidence is accepted.
mod discovery;
mod files;
pub use discovery::{DiscoveredPack, discover};
#[cfg(test)]
mod tests;

use crate::Catalog;
use fm_core::newgen::{Evidence, Portrait};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action<'a> {
    Scan,
    List {
        offset: usize,
        limit: usize,
    },
    Import,
    ImportDiscovered,
    Status,
    Assign {
        unique_id: u32,
        face: &'a str,
        replace: bool,
    },
    AssignAll,
    Preview,
    Sync {
        activate: bool,
    },
    Restore,
}

impl Action<'_> {
    pub fn writes(self) -> bool {
        !matches!(
            self,
            Self::Scan | Self::List { .. } | Self::Status | Self::Preview
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Roster {
    profile: String,
    career: String,
    build: String,
    snapshot: i64,
    pack_sex: Option<String>,
    #[serde(default)]
    seed_manual_config: bool,
    players: Vec<Observation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    unique_id: u32,
    name: String,
    birth_date: String,
    is_newgen: Option<bool>,
    is_person_female: Option<bool>,
    portrait_address: Option<String>,
}

#[derive(Debug)]
struct Player {
    identity: String,
    sex: String,
    club: Option<i64>,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    // Pre-existing inventories and explicitly chosen packs may have nested pools.
    #[serde(default)]
    discovered: bool,
    images: BTreeMap<String, Image>,
    bindings: BTreeMap<String, Assignment>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Assignment {
    face: String,
    digest: String,
    manual: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Image {
    sex: String,
    digest: String,
}

type Players = BTreeMap<u32, Player>;

fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

/// One scan of the projected identifiers and only the positive cohort's archived
/// rows. Never put ability, full profile payloads or unverified names in tool output.
fn verify(db: &rusqlite::Connection, roster: &Roster) -> Result<(usize, Players)> {
    let (career, build): (String, String) = db.query_row(
        "SELECT save_name,build FROM snapshots WHERE id=?",
        [roster.snapshot],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if roster.profile.trim().is_empty()
        || roster.profile.len() > 128
        || career != roster.career
        || build != roster.build
    {
        return Err("career, build or profile mismatch".into());
    }
    let mut requested = BTreeMap::new();
    for player in &roster.players {
        if requested.insert(player.unique_id, player).is_some() {
            return Err("duplicate roster person UID".into());
        }
    }
    let dict: Vec<u8> = db.query_row(
        "SELECT dictionary FROM imported_tables WHERE name='players' AND save_id=?",
        [roster.snapshot],
        |r| r.get(0),
    )?;
    let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dict)?;
    let mut statement = db.prepare(
        "SELECT unique_id,name,club_uid,payload_bytes,payload FROM players WHERE save_id=?",
    )?;
    let mut rows = statement.query([roster.snapshot])?;
    let mut players = Players::new();
    let mut count = 0;
    while let Some(row) = rows.next()? {
        count += 1;
        let Some(id) = row.get::<_, Option<u32>>(0)? else {
            continue;
        };
        let Some(entry) = requested.get(&id) else {
            continue;
        };
        let size = usize::try_from(row.get::<_, i64>(3)?)?;
        if !(1..=crate::MAX_ROW_BYTES).contains(&size) {
            return Err("invalid player payload length".into());
        }
        let data = decoder.decompress(row.get_ref(4)?.as_blob()?, size)?;
        if data.len() != size {
            return Err("truncated player".into());
        }
        #[derive(Deserialize)]
        struct Bio {
            unique_id: u32,
            name: String,
            birth_date: String,
        }
        let bio: Bio = serde_json::from_slice(&data)?;
        let name: String = row.get(1)?;
        if bio.unique_id != id || bio.name != name {
            return Err("catalog projection does not match archived person".into());
        }
        let evidence = Evidence {
            unique_id: id,
            name: &entry.name,
            birth_date: &entry.birth_date,
            is_newgen: entry.is_newgen,
            is_person_female: entry.is_person_female,
            portrait_address: entry.portrait_address.as_deref(),
        };
        let portrait = Portrait::resolve(Some(id), &name, Some(&bio.birth_date), &evidence)
            .ok_or("person not verified as a NewGen in this snapshot")?;
        let sex = portrait.sex.as_str().to_string();
        let identity = hash(&serde_json::to_vec(&(id, name, bio.birth_date, &sex))?);
        if players
            .insert(
                id,
                Player {
                    identity,
                    sex,
                    club: row.get(2)?,
                },
            )
            .is_some()
        {
            return Err("ambiguous person UID in snapshot".into());
        }
    }
    if requested.len() != players.len() {
        return Err("roster includes people absent from this snapshot".into());
    }
    Ok((count, players))
}

fn checked<'a>(state: &'a State, p: &Player) -> Result<Option<&'a Assignment>> {
    let Some(a) = state.bindings.get(&p.identity) else {
        return Ok(None);
    };
    let image = state
        .images
        .get(&a.face)
        .ok_or("assigned PNG missing; repair the pack before syncing")?;
    if image.digest != a.digest || image.sex != p.sex {
        return Err("assigned PNG changed; repair the pack before syncing".into());
    }
    Ok(Some(a))
}

fn assign(state: &mut State, players: &Players, action: Action<'_>) -> Result<usize> {
    let mut used = BTreeSet::new();
    for a in state.bindings.values() {
        if !used.insert(a.digest.clone()) {
            return Err("duplicate assigned face".into());
        }
    }
    if let Action::Assign {
        unique_id,
        face,
        replace,
    } = action
    {
        let p = players
            .get(&unique_id)
            .ok_or("person not in the verified roster")?;
        let image = state
            .images
            .get(face)
            .ok_or("face not in the indexed pack")?;
        if image.sex != p.sex {
            return Err("wrong portrait pool".into());
        }
        if let Some(old) = state.bindings.get(&p.identity) {
            if old.face == face && old.digest == image.digest && old.manual {
                return Ok(0);
            }
            if !replace && old.face != face {
                return Err("already assigned; preview with replace=true to replace".into());
            }
            used.remove(&old.digest);
        }
        if used.contains(&image.digest) {
            return Err("face already assigned".into());
        }
        state.bindings.insert(
            p.identity.clone(),
            Assignment {
                face: face.to_owned(),
                digest: image.digest.clone(),
                manual: true,
            },
        );
        return Ok(1);
    }
    let mut available = BTreeMap::<&str, Vec<_>>::new();
    for (path, image) in state.images.iter().rev() {
        if !used.contains(&image.digest) {
            available.entry(&image.sex).or_default().push((path, image))
        }
    }
    let mut changed = 0;
    for p in players.values() {
        if state.bindings.contains_key(&p.identity) {
            continue;
        }
        if let Some((path, image)) = available.get_mut(p.sex.as_str()).and_then(Vec::pop) {
            state.bindings.insert(
                p.identity.clone(),
                Assignment {
                    face: path.clone(),
                    digest: image.digest.clone(),
                    manual: false,
                },
            );
            changed += 1;
        }
    }
    Ok(changed)
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS scoutr_portraits(
    root TEXT NOT NULL, owner TEXT NOT NULL, state TEXT NOT NULL,
    PRIMARY KEY(root,owner)
) STRICT;
CREATE TABLE IF NOT EXISTS scoutr_active_config(
    root TEXT PRIMARY KEY, owner TEXT NOT NULL, digest TEXT NOT NULL, backup TEXT
) STRICT;";

/// The host chooses the three paths. Preview uses read-only SQLite and no
/// scratch files. The catalog is opened only if it already exists and is ours.
pub fn run(
    catalog: &Path,
    pack: &Path,
    roster_file: &Path,
    snapshot: i64,
    action: Action<'_>,
    apply: bool,
) -> Result<Value> {
    if apply && !action.writes() {
        return Err("read-only operation".into());
    }
    let roster: Roster =
        serde_json::from_slice(&files::small_file(roster_file, 32 * 1024 * 1024)?)?;
    if snapshot != roster.snapshot {
        return Err("stale roster snapshot".into());
    }
    let root = files::root(pack)?;
    let root_name = root.to_str().ok_or("non-UTF8 pack root")?;
    let owner = hash(&serde_json::to_vec(&(&roster.profile, &roster.career))?);
    let mut db = Catalog::open_read_only(catalog)?;
    if apply {
        db = Catalog::open(catalog)?;
    }
    let tx = db.connection.transaction_with_behavior(if apply {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    })?;
    let (total, players) = verify(&tx, &roster)?;
    let initialized: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='scoutr_portraits')",
        [],
        |row| row.get(0),
    )?;
    if apply && !initialized {
        tx.execute_batch(SCHEMA)?
    }
    let stored: Option<String> = if initialized {
        tx.query_row(
            "SELECT state FROM scoutr_portraits WHERE root=? AND owner=?",
            params![root_name, owner],
            |r| r.get(0),
        )
        .optional()?
    } else {
        None
    };
    let mut state: State = match stored.as_deref() {
        Some(raw) => serde_json::from_str(raw)?,
        None => State::default(),
    };
    let mut changed = 0;
    let mut disk = json!(null);
    let mut pack_fingerprint = None;
    if matches!(action, Action::Import | Action::ImportDiscovered) {
        if action == Action::ImportDiscovered && !discovery::adoptable(&root)? {
            return Err("discovered pack is no longer an eligible unmapped flat NewGen pack; rediscover it or explicitly choose a trusted pack".into());
        }
        state.images = files::inventory(&root, roster.pack_sex.as_deref())?;
        state.discovered = action == Action::ImportDiscovered;
        if state.discovered {
            // The desktop compares the fresh plan with the reviewed plan. Counts alone
            // would miss a valid-but-changed set of images.
            pack_fingerprint = Some(hash(&serde_json::to_vec(&state.images)?));
        }
        if roster.seed_manual_config {
            if stored.is_some() {
                return Err("manual seed is first-import only; remove seed_manual_config".into());
            }
            changed = files::seed_overrides(&root, &mut state, &players)?;
        }
    } else if matches!(
        action,
        Action::Assign { .. } | Action::AssignAll | Action::Sync { .. } | Action::Preview
    ) {
        if players.is_empty() {
            return Err("empty attested roster; nothing to assign".into());
        }
        if state.images.is_empty() {
            return Err("import the facepack first".into());
        }
        changed = assign(&mut state, &players, action)?;
    }
    let mut assigned = 0;
    let mut manual = 0;
    let mut coverage = BTreeMap::<String, [usize; 2]>::new();
    let mut rows = Vec::new();
    let mut records = BTreeMap::new();
    for (&id, p) in &players {
        let link = checked(&state, p)?;
        let bucket = coverage
            .entry(p.club.map_or_else(|| "free".to_string(), |c| c.to_string()))
            .or_default();
        bucket[1] += 1;
        if let Some(a) = link {
            assigned += 1;
            manual += usize::from(a.manual);
            bucket[0] += 1;
            records.insert(id, a);
        }
        if matches!(action, Action::List { .. }) {
            rows.push(json!({"unique_id":id,"sex":p.sex,"face":link.map(|a|&a.face),"manual":link.is_some_and(|a|a.manual),"club_uid":p.club}))
        }
    }
    if apply {
        tx.execute("INSERT INTO scoutr_portraits(root,owner,state) VALUES (?,?,?) ON CONFLICT(root,owner) DO UPDATE SET state=excluded.state",
            params![root_name,owner,serde_json::to_string(&state)?])?;
    }
    if matches!(
        action,
        Action::Sync { .. } | Action::Preview | Action::Restore
    ) {
        if records.is_empty() {
            return Err("no verified mappings to publish".into());
        }
        // A missing config skips the empty-template adoption check in
        // publish(). Do not let that bypass discovery's flat-pack rules.
        if state.discovered
            && root
                .join("config.xml")
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && !discovery::adoptable(&root)?
        {
            return Err("discovered NewGen pack changed; review before publishing".into());
        }
        disk = files::publish(&tx, &root, &owner, &records, &players, action, apply)?;
    }
    let exhausted = players.len() - assigned;
    let mut answer = json!({"snapshot":snapshot,"total_players":total,"verified":players.len(),"unknown":total-players.len(),
        "images":state.images.len(),"assigned":assigned,"manual":manual,"changed":changed,
        "unassigned":exhausted,"exhausted":exhausted>0&&matches!(action,Action::Preview|Action::AssignAll|Action::Sync{..}),
        "applied":apply,"disk":disk});
    if let Some(fingerprint) = pack_fingerprint {
        answer["pack_fingerprint"] = json!(fingerprint);
    }
    if let Action::List { offset, limit } = action {
        answer["rows"] = json!(
            rows.into_iter()
                .skip(offset)
                .take(limit.min(500))
                .collect::<Vec<_>>()
        );
    }
    if action == Action::Status {
        answer["clubs_assigned_total"] = json!(coverage)
    }
    tx.commit()?;
    Ok(answer)
}
