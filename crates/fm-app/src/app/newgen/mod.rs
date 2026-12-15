//! Portrait management works on an imported snapshot and a locally attested
//! manifest. The same store guards used by CLI and MCP own every write.
use super::*;
use fm_store::newgen::{self, Action};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read as _;

const PAGE: usize = 20;
const CLUBS_PAGE: usize = 10;
const MAX_MANIFEST: u64 = 32 * 1024 * 1024;

mod view;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Scope {
    snapshot: i64,
    manifest: PathBuf,
    pack: PathBuf,
}

#[derive(Clone, Debug)]
enum Mutation {
    Import,
    ImportDiscovered,
    Stage,
    Assign {
        id: u32,
        face: String,
        replace: bool,
    },
    Sync,
    Restore,
}

impl Mutation {
    fn action(&self, activate: bool) -> Action<'_> {
        match self {
            Self::Import => Action::Import,
            Self::ImportDiscovered => Action::ImportDiscovered,
            Self::Stage => Action::AssignAll,
            Self::Assign { id, face, replace } => Action::Assign {
                unique_id: *id,
                face,
                replace: *replace,
            },
            Self::Sync => Action::Sync { activate },
            Self::Restore => Action::Restore,
        }
    }

    fn preview(&self) -> Action<'_> {
        match self {
            Self::Sync => Action::Preview,
            _ => self.action(false),
        }
    }
}

#[derive(Debug)]
struct Plan {
    mutation: Mutation,
    manifest: Vec<u8>,
    result: Value,
    candidate: Option<PathBuf>,
}

impl Plan {
    fn switch_career(&self) -> bool {
        self.result["disk"]["switch_career"].as_bool() == Some(true)
    }
}

#[derive(Default, Deserialize)]
struct Summary {
    total_players: usize,
    verified: usize,
    unknown: usize,
    images: usize,
    assigned: usize,
    manual: usize,
    unassigned: usize,
    clubs_assigned_total: BTreeMap<String, [usize; 2]>,
}

#[derive(Deserialize)]
struct Row {
    unique_id: u32,
    sex: String,
    face: Option<String>,
    manual: bool,
    club_uid: Option<i64>,
    #[serde(skip)]
    name: String,
    #[serde(skip)]
    picture: Option<PathBuf>,
}

#[derive(Default)]
struct Club {
    name: String,
    total: usize,
    verified: usize,
    assigned: usize,
}
impl Club {
    fn unknown(&self) -> usize {
        self.total.saturating_sub(self.verified)
    }
}

struct Report {
    summary: Summary,
    rows: Vec<Row>,
    clubs: Vec<(Option<i64>, Club)>,
    offset: usize,
    sync: Option<Res<(bool, bool)>>,
}

enum Job {
    Scan(usize),
    Teams(Option<i64>),
    Plan(Mutation),
    Apply(Plan),
    Reveal,
}

enum Outcome {
    Scan(Report),
    Teams(TeamReport),
    Plan(Plan),
    Applied {
        graphics_changed: bool,
        restored: bool,
        changed: u64,
    },
    Revealed,
}

#[derive(Clone)]
struct AutoPreview {
    source: String,
    career: String,
    manifest: PathBuf,
    pack: PathBuf,
}

impl AutoPreview {
    fn matches(&self, snapshot: &Snapshot, scope: &Scope) -> bool {
        self.source == snapshot.source
            && self.career == snapshot.save_name
            && scope.snapshot == snapshot.id
            && self.manifest == scope.manifest
            && self.pack == scope.pack
    }
}

#[derive(Default)]
pub(super) struct NewGens {
    manifest: Option<PathBuf>,
    pack: Option<PathBuf>,
    discovered: Option<newgen::DiscoveredPack>,
    running: bool,
    picking: bool,
    picker_error: Option<String>,
    report: Option<(Scope, Report)>,
    teams: Option<(Scope, TeamReport)>,
    proposed: Option<(Scope, Plan)>,
    feedback: Option<(Scope, Res<Notice>)>,
    auto_preview: Option<AutoPreview>,
    club_page: usize,
}

enum Notice {
    None,
    Applied {
        graphics_changed: bool,
        restored: bool,
        changed: u64,
    },
    AutoPreviewReady,
    Revealed,
}

fn store(cat: &Path, scope: &Scope, action: Action<'_>, apply: bool) -> Res<Value> {
    newgen::run(
        cat,
        &scope.pack,
        &scope.manifest,
        scope.snapshot,
        action,
        apply,
    )
    .map_err(|error| error.to_string())
}

fn roster_bytes(path: &Path) -> Res<Vec<u8>> {
    let fail = |error: std::io::Error| error.to_string();
    let meta = path.symlink_metadata().map_err(fail)?;
    if !meta.is_file() || meta.len() > MAX_MANIFEST {
        return Err("Choose a regular manifest file (up to 32 MiB).".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(fail)?
        .take(MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err("The manifest changed while being read.".into());
    }
    Ok(bytes)
}

fn relative_png(pack: &Path, path: &Path) -> Option<String> {
    use std::path::Component;
    let relative = path.strip_prefix(pack).ok()?;
    let mut checked = pack.to_path_buf();
    if checked.symlink_metadata().ok()?.file_type().is_symlink() {
        return None;
    }
    let mut pieces = Vec::new();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return None;
        };
        checked.push(name);
        if checked.symlink_metadata().ok()?.file_type().is_symlink() {
            return None;
        }
        let piece = name.to_str()?;
        if piece.starts_with('.')
            || piece.ends_with(['.', ' '])
            || piece
                .chars()
                .any(|c| c.is_control() || "<>:&\"'\\|?*".contains(c))
        {
            return None;
        }
        pieces.push(piece);
    }
    let meta = checked.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 || checked.extension()?.to_str()? != "png" {
        return None;
    }
    let (width, height) = image::ImageReader::with_format(
        std::io::BufReader::new(std::fs::File::open(checked).ok()?),
        image::ImageFormat::Png,
    )
    .into_dimensions()
    .ok()?;
    (width <= 2048 && height <= 2048).then(|| pieces.join("/"))
}

fn report(cat: &Path, scope: &Scope, offset: usize) -> Res<Report> {
    let summary: Summary = serde_json::from_value(store(cat, scope, Action::Status, false)?)
        .map_err(|error| error.to_string())?;
    let mut result = store(
        cat,
        scope,
        Action::List {
            offset,
            limit: PAGE,
        },
        false,
    )?;
    let mut rows: Vec<Row> =
        serde_json::from_value(result["rows"].take()).map_err(|error| error.to_string())?;
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut clubs: BTreeMap<Option<i64>, Club> = BTreeMap::new();
    for player in ro_cat(cat, |catalog| catalog.players(scope.snapshot))? {
        let club = clubs.entry(player.club_uid).or_default();
        club.total += 1;
        if club.name.is_empty()
            && let Some(name) = player.club
        {
            club.name = name;
        }
        if let Some(id) = player.unique_id.and_then(|id| u32::try_from(id).ok()) {
            names.insert(id, player.name);
        }
    }
    for (key, &[assigned, verified]) in &summary.clubs_assigned_total {
        let club = clubs.entry(key.parse().ok()).or_default();
        club.assigned = assigned;
        club.verified = verified;
    }
    for row in &mut rows {
        row.name = names.remove(&row.unique_id).unwrap_or_default();
        row.picture = row.face.as_ref().and_then(|face| {
            let path = scope.pack.join(face);
            relative_png(&scope.pack, &path).map(|_| crate::graphics::thumb_for(&path, 160))
        });
    }
    let mut clubs: Vec<_> = clubs.into_iter().collect();
    clubs.sort_by(|(aid, a), (bid, b)| {
        b.verified
            .cmp(&a.verified)
            .then(a.name.cmp(&b.name))
            .then(aid.cmp(bid))
    });
    let sync = (offset == 0 && summary.images > 0 && summary.verified > 0).then(|| {
        store(cat, scope, Action::Preview, false).map(|preview| {
            (
                preview["disk"]["would_change"].as_bool() == Some(true),
                preview["disk"]["switch_career"].as_bool() == Some(true),
            )
        })
    });
    Ok(Report {
        summary,
        rows,
        clubs,
        offset,
        sync,
    })
}

struct TeamReport {
    club: Option<i64>,
    entries: Vec<(Option<u32>, Club)>,
}

fn team_report(catalog: &Path, scope: &Scope, club: Option<i64>) -> Res<TeamReport> {
    let summary: Summary = serde_json::from_value(store(catalog, scope, Action::Status, false)?)
        .map_err(|error| error.to_string())?;
    // The store's published coverage is by club. Ask for the attested roster through its
    // normal pagination and join identities to their registered team, never infer from name.
    let mut verified = HashMap::new();
    for offset in (0..summary.verified).step_by(500) {
        let mut page = store(catalog, scope, Action::List { offset, limit: 500 }, false)?;
        let rows: Vec<Row> =
            serde_json::from_value(page["rows"].take()).map_err(|error| error.to_string())?;
        for row in rows.into_iter().filter(|row| row.club_uid == club) {
            verified.insert(row.unique_id, row.face.is_some());
        }
    }

    #[derive(Deserialize)]
    struct Membership {
        unique_id: Option<u32>,
        club_uid: Option<i64>,
        team_id: Option<u32>,
        team_slot: Option<u32>,
    }
    let db = Catalog::open_read_only(catalog).map_err(|error| error.to_string())?;
    let mut coverage = BTreeMap::<Option<u32>, Club>::new();
    let mut offset = 0u32;
    loop {
        let chunk = db
            .table_rows(scope.snapshot, "players", offset, 512)
            .map_err(|error| error.to_string())?;
        if chunk.is_empty() {
            break;
        }
        offset = offset
            .checked_add(chunk.len() as u32)
            .ok_or("too many player rows")?;
        for raw in chunk {
            let membership: Membership =
                serde_json::from_str(&raw).map_err(|error| error.to_string())?;
            if membership.club_uid != club {
                continue;
            }
            let team = coverage.entry(membership.team_id).or_default();
            if let Some(slot) = membership.team_slot {
                team.name = slot.to_string();
            }
            team.total += 1;
            if let Some(assigned) = membership.unique_id.and_then(|id| verified.remove(&id)) {
                team.verified += 1;
                team.assigned += usize::from(assigned);
            }
        }
    }
    if !verified.is_empty() {
        return Err("The roster and archived team memberships do not match.".into());
    }
    Ok(TeamReport {
        club,
        entries: coverage.into_iter().collect(),
    })
}

fn execute(catalog: &Path, scope: &Scope, job: Job) -> Res<Outcome> {
    match job {
        Job::Scan(offset) => report(catalog, scope, offset).map(Outcome::Scan),
        Job::Teams(club) => team_report(catalog, scope, club).map(Outcome::Teams),
        Job::Plan(mutation) => {
            let manifest = roster_bytes(&scope.manifest)?;
            let result = store(catalog, scope, mutation.preview(), false)?;
            if roster_bytes(&scope.manifest)? != manifest {
                return Err("The manifest changed; preview again.".into());
            }
            let candidate = match &mutation {
                Mutation::Assign { face, .. } => {
                    let path = scope.pack.join(face);
                    relative_png(&scope.pack, &path).map(|_| crate::graphics::thumb_for(&path, 160))
                }
                _ => None,
            };
            Ok(Outcome::Plan(Plan {
                mutation,
                manifest,
                result,
                candidate,
            }))
        }
        Job::Apply(plan) => {
            // No write is triggered by rendering, selecting a row, importing a save, or
            // previewing. A new review is required if the approved manifest/plan changed.
            if roster_bytes(&scope.manifest)? != plan.manifest
                || store(catalog, scope, plan.mutation.preview(), false)? != plan.result
                || roster_bytes(&scope.manifest)? != plan.manifest
            {
                return Err("The NewGen plan changed; preview again.".into());
            }
            let result = store(
                catalog,
                scope,
                plan.mutation.action(plan.switch_career()),
                true,
            )?;
            Ok(Outcome::Applied {
                graphics_changed: result["disk"]["would_change"].as_bool() == Some(true),
                restored: matches!(plan.mutation, Mutation::Restore),
                changed: result["changed"].as_u64().unwrap_or_default(),
            })
        }
        Job::Reveal => {
            store(catalog, scope, Action::Status, false)?;
            let path = scope
                .pack
                .canonicalize()
                .map_err(|error| error.to_string())?;
            let opener = if cfg!(target_os = "macos") {
                "open"
            } else if cfg!(target_os = "windows") {
                "explorer.exe"
            } else {
                "xdg-open"
            };
            // Argument vector, never a shell or a user-supplied executable.
            let status = std::process::Command::new(opener)
                .arg(path)
                .status()
                .map_err(|error| error.to_string())?;
            if !status.success() && !cfg!(target_os = "windows") {
                return Err("The system file manager could not open this folder.".into());
            }
            Ok(Outcome::Revealed)
        }
    }
}

impl FmScoutr {
    fn newgen_scope(&self) -> Option<Scope> {
        Some(Scope {
            snapshot: self.selected_snapshot_id()?,
            manifest: self.newgens.manifest.clone()?,
            pack: self.newgens.pack.clone()?,
        })
    }

    fn start_newgen(&mut self, job: Job, auto: bool, cx: &mut Cx<'_>) {
        if self.newgens.running || self.import_running() {
            return;
        }
        let Some(scope) = self.newgen_scope() else {
            return;
        };
        self.newgens.running = true;
        self.newgens.proposed = None;
        self.newgens.feedback = None;
        let catalog = self.catalog_path.clone();
        cx.spawn(async move |entity, cx| {
            let job_scope = scope.clone();
            let result = cx
                .background_executor()
                .spawn(async move { execute(&catalog, &job_scope, job) })
                .await;
            let _ = entity.update(cx, move |this, cx| {
                this.newgens.running = false;
                if this.newgen_scope().as_ref() == Some(&scope) {
                    let mut notice = Notice::None;
                    match result {
                        Err(error) => {
                            this.newgens.feedback = Some((scope, Err(error)));
                            cx.notify();
                            return;
                        }
                        Ok(Outcome::Scan(mut report)) => {
                            if report.offset != 0
                                && let Some((loaded, previous)) = &mut this.newgens.report
                                && loaded == &scope
                            {
                                report.sync = previous.sync.take();
                            }
                            this.newgens.report = Some((scope.clone(), report));
                        }
                        Ok(Outcome::Teams(teams)) => {
                            this.newgens.teams = Some((scope.clone(), teams))
                        }
                        Ok(Outcome::Plan(plan)) => {
                            this.newgens.proposed = Some((scope.clone(), plan));
                            if auto {
                                notice = Notice::AutoPreviewReady;
                            }
                        }
                        Ok(Outcome::Applied {
                            graphics_changed,
                            restored,
                            changed,
                        }) => {
                            if graphics_changed {
                                this.start_graphics_scan();
                            }
                            this.newgens.report = None;
                            this.newgens.teams = None;
                            this.start_newgen(Job::Scan(0), false, cx);
                            notice = Notice::Applied {
                                graphics_changed,
                                restored,
                                changed,
                            };
                        }
                        Ok(Outcome::Revealed) => notice = Notice::Revealed,
                    }
                    // Refresh should retain the success banner from the preceding action.
                    if !matches!(notice, Notice::None) {
                        this.newgens.feedback = Some((scope, Ok(notice)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn newgens_after_import(&mut self, id: i64, cx: &mut Cx<'_>) {
        self.newgens.proposed = None;
        let Some(snapshot) = self.selected_snapshot() else {
            return;
        };
        let Some(scope) = self.newgen_scope() else {
            return;
        };
        if id == snapshot.id
            && !self.newgens.running
            && self
                .newgens
                .auto_preview
                .as_ref()
                .is_some_and(|opt| opt.matches(snapshot, &scope))
        {
            // Deliberately read-only: the imported snapshot may have recycled graphic
            // IDs. Store rejects a manifest from any earlier snapshot; no side effects.
            self.start_newgen(Job::Plan(Mutation::Sync), true, cx);
        }
    }

    fn review_newgen_import(&mut self, cx: &mut Cx<'_>) {
        let discovery_selected = self
            .newgens
            .discovered
            .as_ref()
            .is_some_and(|p| self.newgens.pack.as_ref() == Some(&p.path));
        let plan = if discovery_selected {
            Mutation::ImportDiscovered
        } else {
            Mutation::Import
        };
        self.start_newgen(Job::Plan(plan), false, cx);
    }

    fn discover_newgen(&mut self, cx: &mut Cx<'_>) {
        if self.newgens.running || self.newgens.picking || self.import_running() {
            return;
        }
        let configured = self.graphics_folder.clone();
        let original = self.selected_snapshot_id();
        self.newgens.running = true;
        self.newgens.picker_error = None;
        cx.spawn(async move |entity, cx| {
            let result = cx.background_executor().spawn(async move {
                newgen::discover(&crate::graphics::roots(configured.as_deref()))
                    .map_err(|e| e.to_string())
            }).await;
            let _ = entity.update(cx, |this, cx| {
                this.newgens.running = false;
                match result {
                    Ok(Some(pack)) => {
                        this.newgens.pack = Some(pack.path.clone());
                        this.newgens.discovered = Some(pack);
                        this.newgens.proposed = None;
                        this.newgens.report = None;
                        this.newgens.teams = None;
                        this.newgens.auto_preview = None;
                        this.newgens.club_page = 0;
                        if this.selected_snapshot_id() == original {
                            this.review_newgen_import(cx);
                        }
                    }
                    Ok(None) => this.newgens.picker_error = Some(this.ng(
                        "No eligible local pack. Choose a trusted pack folder manually.",
                        "Não foi encontrado um pack local elegível. Escolhe uma pasta de confiança manualmente.",
                    ).into()),
                    Err(error) => this.newgens.picker_error = Some(error),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn confirm_newgen(&mut self, cx: &mut Cx<'_>) {
        if self.newgens.running || self.import_running() {
            return;
        }
        if let Some((scope, plan)) = self.newgens.proposed.take()
            && self.newgen_scope().as_ref() == Some(&scope)
        {
            self.start_newgen(Job::Apply(plan), false, cx);
        }
    }

    fn choose_newgen(&mut self, pick: view::Pick, cx: &mut Cx<'_>) {
        if self.newgens.running || self.newgens.picking {
            return;
        }
        self.newgens.picking = true;
        self.newgens.picker_error = None;
        let directories = matches!(pick, view::Pick::Pack);
        let done = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: Some("Select".into()),
        });
        let origin = self.newgen_scope();
        cx.spawn(async move |entity, cx| {
            let result = done
                .await
                .map_err(|e| e.to_string())
                .and_then(|result| result.map_err(|e| e.to_string()));
            let _ = entity.update(cx, |this, cx| {
                this.newgens.picking = false;
                let path = match result {
                    Ok(paths) => paths.and_then(|paths| paths.into_iter().next()),
                    Err(error) => {
                        this.newgens.picker_error = Some(error);
                        None
                    }
                };
                if let Some(path) = path {
                    match pick {
                        view::Pick::Manifest | view::Pick::Pack => {
                            if directories {
                                this.newgens.pack = Some(path);
                                this.newgens.discovered = None;
                            } else {
                                this.newgens.manifest = Some(path);
                            }
                            this.newgens.auto_preview = None;
                            this.newgens.proposed = None;
                            this.newgens.report = None;
                            this.newgens.teams = None;
                            this.newgens.club_page = 0;
                            this.start_newgen(Job::Scan(0), false, cx);
                        }
                        view::Pick::Face(id, replace) => {
                            if let Some(scope) =
                                origin.filter(|s| Some(s) == this.newgen_scope().as_ref())
                            {
                                // The picker may return a path outside the pack. Check path,
                                // type and dimensions on the worker, not inside the window.
                                this.plan_newgen_face(scope, path, id, replace, cx);
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn plan_newgen_face(
        &mut self,
        scope: Scope,
        path: PathBuf,
        id: u32,
        replace: bool,
        cx: &mut Cx<'_>,
    ) {
        self.newgens.running = true;
        self.newgens.proposed = None;
        self.newgens.feedback = None;
        cx.spawn(async move |entity, cx| {
            let root = scope.pack.clone();
            let rel = cx
                .background_executor()
                .spawn(async move { relative_png(&root, &path) })
                .await;
            let _ = entity.update(cx, |this, cx| {
                this.newgens.running = false;
                if this.newgen_scope().as_ref() == Some(&scope) {
                    if let Some(face) = rel {
                        this.start_newgen(
                            Job::Plan(Mutation::Assign { id, face, replace }),
                            false,
                            cx,
                        );
                    } else {
                        this.newgens.feedback = Some((
                            scope,
                            Err("Choose an indexed PNG inside this NewGen pack.".into()),
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_newgen_auto(&mut self, cx: &mut Cx<'_>) {
        let Some(scope) = self.newgen_scope() else {
            return;
        };
        let Some(snapshot) = self.selected_snapshot() else {
            return;
        };
        if self
            .newgens
            .auto_preview
            .as_ref()
            .is_some_and(|opt| opt.matches(snapshot, &scope))
        {
            self.newgens.auto_preview = None;
        } else if self
            .newgens
            .report
            .as_ref()
            .is_some_and(|(loaded, _)| loaded == &scope)
        {
            self.newgens.auto_preview = Some(AutoPreview {
                source: snapshot.source.clone(),
                career: snapshot.save_name.clone(),
                manifest: scope.manifest,
                pack: scope.pack,
            });
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_preview_is_opt_in_and_bound_to_selected_source_career_and_paths() {
        assert!(NewGens::default().auto_preview.is_none());
        let snapshot = Snapshot {
            id: 2,
            source: "/tmp/example.fm".into(),
            save_name: "Synthetic".into(),
            game: "FM27".into(),
            build: "27.2.1".into(),
            game_date: None,
            size_bytes: 0,
            imported_at: String::new(),
        };
        let mut scope = Scope {
            snapshot: 2,
            manifest: "roster.json".into(),
            pack: "isolated".into(),
        };
        let opt = AutoPreview {
            source: snapshot.source.clone(),
            career: snapshot.save_name.clone(),
            manifest: scope.manifest.clone(),
            pack: scope.pack.clone(),
        };
        assert!(opt.matches(&snapshot, &scope));
        assert!(!opt.matches(
            &Snapshot {
                source: "other.fm".into(),
                ..snapshot.clone()
            },
            &scope
        ));
        assert!(!opt.matches(
            &Snapshot {
                save_name: "Other".into(),
                ..snapshot.clone()
            },
            &scope
        ));
        scope.snapshot = 1;
        assert!(!opt.matches(&snapshot, &scope));
        scope.snapshot = 2;
        scope.manifest = "other.json".into();
        assert!(!opt.matches(&snapshot, &scope));
    }

    #[gpui::test]
    fn newgens_view_opens_without_a_save_and_cannot_confirm_without_preview(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::super::ui_tests::{open, scratch_catalog};
        let path = scratch_catalog("newgens-empty");
        let (app, cx) = open(cx, path.clone());
        cx.simulate_keystrokes("alt-n");
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| app.read(cx).view), View::NewGens);
        cx.update(|_, cx| app.update(cx, |this, cx| this.confirm_newgen(cx)));
        assert!(!path.exists());
        assert!(!cx.update(|_, cx| app.read(cx).newgens.running));
    }

    #[test]
    fn writes_have_preview_and_switch_requires_new_confirmation() {
        assert_eq!(Mutation::Sync.preview(), Action::Preview);
        let plan = Plan {
            mutation: Mutation::Sync,
            manifest: vec![],
            result: serde_json::json!({"disk": {"switch_career": true}}),
            candidate: None,
        };
        assert!(plan.switch_career());
        assert_eq!(
            plan.mutation.action(plan.switch_career()),
            Action::Sync { activate: true }
        );
        assert!(!Action::Preview.writes());
        assert_eq!(
            Club {
                total: 25,
                verified: 4,
                ..Club::default()
            }
            .unknown(),
            21
        );
    }
}
