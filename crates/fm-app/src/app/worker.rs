//! Worker event messages, polling loop, and centralized state application.

use super::*;

pub(super) const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(40);
const SAVE_MUTATING: &str = "game_save,game_save_as,game_advance,game_continue,game_match_play,game_holiday_go,save_patch,save_bulk,save_undo";

pub(super) type PlayersOk = (
    Vec<PlayerView>,
    HashMap<i64, i64>,
    HashMap<i64, String>,
    f64,
);
pub(super) type SquadOk = (Option<String>, Vec<squad_view::SquadRow>, String, f64);
type FixRows = Vec<fixtures_view::FixtureRow>;
pub(super) type FixturesOk = (Option<String>, FixRows, FixRows);
type SeasonLines = Vec<super::player_profile_data::SeasonLine>;
type ProgPts = Vec<fm_store::PlayerProgressionPoint>;

macro_rules! log {
    ($($a:tt)*) => { println!("fm-scoutr: {}", format_args!($($a)*)) };
}

impl FmScoutr {
    pub(super) fn spawn(&self, f: impl FnOnce() -> Worker + Send + 'static) {
        let tx = self.sender.clone();
        thread::spawn(move || drop(tx.send(f())));
    }
    pub(super) fn spawn_cx(&self, cx: &mut Cx<'_>, f: impl FnOnce() -> Worker + Send + 'static) {
        self.spawn(f);
        cx.notify();
    }
    pub(super) fn spawn_tx(&self, f: impl FnOnce(Sender<Worker>) + Send + 'static) {
        let tx = self.sender.clone();
        thread::spawn(move || f(tx));
    }
}

pub(super) enum Worker {
    Graphics(u64, Graphics),
    SaveArtwork(PathBuf, Option<SystemTime>, crate::graphics::ArtworkIds),
    Save(SaveEntry),
    SavesDone(usize, f64),
    Snapshots(Vec<Snapshot>),
    SnapshotsFailed(String),
    Import(Progress),
    Imported(Snapshot),
    ImportFailed(String),
    NameMatches {
        request: u64,
        result: Res<HashSet<i64>>,
    },
    Players(i64, Res<PlayersOk>),
    PlayerProfile {
        save_id: i64,
        ordinal: i64,
        uid: i64,
        result: Res<Option<String>>,
    },
    PlayerHistory {
        save_id: i64,
        uid: i64,
        result: Res<Option<SeasonLines>>,
    },
    ManagedClub {
        save: PathBuf,
        modified: Option<SystemTime>,
        result: Res<Option<(u32, String)>>,
    },
    CatalogRows(CatalogView, i64, CatalogTable, f64),
    CatalogRowsFailed {
        view: CatalogView,
        save_id: i64,
        error: String,
    },
    CatalogProfile(bool, i64, i64, Res<Option<String>>),
    Compared(i64, i64, Option<&'static str>, Res<(CompareRead, f64)>),
    SaveList(Vec<SaveEntry>, bool),
    SaveFoldersChanged,
    SaveRemoved {
        path: PathBuf,
        /// Why the save's Chat conversations stayed, when they did.
        chat_error: Option<String>,
    },
    SaveRemoveFailed {
        path: PathBuf,
        error: String,
    },
    Squad(PathBuf, Option<u32>, Res<SquadOk>),
    Table(
        PathBuf,
        &'static str,
        Option<u16>,
        Res<(Vec<String>, String, f64)>,
    ),
    Seasons(PathBuf, Vec<u16>, f64),
    Backed(PathBuf, Res<(Backup, Vec<PathBuf>, f64)>),
    Restored(PathBuf, PathBuf, Res<f64>),
    Pruned(Res<(Vec<Snapshot>, u64, u64, f64)>),
    PlayerEdit(u32, bool, Res<EditOutcome>),
    BulkEdit(PathBuf, bool, Res<EditOutcome>),
    EditPhase {
        target: EditTarget,
        phase: fm_core::patch::Phase,
    },
    LiveProbed(fm_mcp::engine::LiveSnapshot),
    ManageActionDone(manage_view::ActionRun),
    DoctorDone(Vec<fm_mcp::setup::Check>),
    SetupDone(bool, Res<Vec<fm_mcp::setup::Step>>),
    EditJournals(Vec<manage_view::JournalItem>),
    JournalUndone(PathBuf, Res<EditOutcome>),
    DashboardLoaded(PathBuf, Res<dashboard_view::DashboardData>),
    FixturesLoaded(PathBuf, Res<FixturesOk>),
    FixtureMatchDepth(PathBuf, String, Vec<fixtures_view::MatchPlayerStat>),
    PlayerProgressionLoaded(String, i64, Res<ProgPts>),
    SquadExtraCounts(PathBuf, usize, usize),
    BackupFolder(PathBuf, PathBuf, Res<Vec<backup::Backup>>),
    Prunable(Res<Vec<Snapshot>>),
    ShortlistImported(Res<Vec<String>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EditTarget {
    Bulk(PathBuf),
    Player(u32),
}

impl FmScoutr {
    fn select_latest_save(&mut self, cx: &mut Cx<'_>) {
        self.select(saves_list::latest_save_index(&self.saves).unwrap_or(0), cx);
    }
    pub(super) fn reload_snapshot_views(&mut self, cx: &mut Cx<'_>) {
        self.load_selected_snapshot();
        self.load_catalog_rows();
        self.start_compare(cx);
        self.start_squad(cx);
    }
    fn finish_edit_io(&mut self, scan: bool, cx: &mut Cx<'_>) {
        self.refresh_saves(cx);
        let _ = scan.then(|| self.start_journals_scan());
    }
    pub(super) fn start_polling(&self, cx: &mut Cx<'_>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                gpui::Timer::after(POLL_INTERVAL).await;
                let alive = this.update(cx, |t, cx| {
                    let evs: Vec<_> = t.events.try_iter().collect();
                    let _ = (!evs.is_empty()).then(|| t.apply(evs, cx));
                    let on = t.display_preferences.auto_poll_live
                        && matches!(t.view, View::Manage | View::Home)
                        && !t.show_settings;
                    ret!(!on => t.live_poll_ticks = 0);
                    t.live_poll_ticks = t.live_poll_ticks.wrapping_add(1);
                    if t.live_poll_ticks >= 125 {
                        t.live_poll_ticks = 0;
                        let idle = !t.manage.probing_live && t.manage.running_action.is_none();
                        let _ = idle.then(|| t.probe_live_game(cx));
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        task.detach();
    }
    pub(super) fn apply(&mut self, events: Vec<Worker>, cx: &mut Cx<'_>) {
        events.into_iter().for_each(|ev| self.apply_event(ev, cx));
        cx.notify();
    }
    fn apply_event(&mut self, event: Worker, cx: &mut Cx<'_>) {
        use Worker as W;
        macro_rules! set_g {
            ($t:expr, $g:expr) => {
                if let Some(t) = $t.clone() {
                    let g = $g.clone();
                    t.update(cx, |s, cx| (s.delegate_mut().set_graphics(g), cx.notify()));
                }
            };
        }
        match event {
            W::Graphics(scan, gfx) => {
                // Initial scan, folder picker and post-sync rescans can overlap.
                ret!(scan != self.graphics_scan);
                crate::graphics::release_drawn(cx);
                log!("graphics ready: {}", gfx.summary());
                (self.graphics, self.graphics_ready) =
                    (Rc::new(gfx.with_catalog(self.graphics.catalog())), true);
                set_g!(self.table, self.graphics);
                if matches!(self.clubs_catalog.state, LoadState::Ready) {
                    self.graphics.audit_clubs();
                }
                set_g!(self.clubs_catalog.table, self.graphics);
                set_g!(self.staff_catalog.table, self.graphics);
            }
            W::SaveArtwork(save, modified, ids) => {
                if self.save_preload_source.as_ref() == Some(&(save.clone(), modified))
                    && self
                        .selected_entry()
                        .is_some_and(|entry| entry.path == save)
                {
                    self.save_artwork = ids;
                }
            }
            W::Save(e) if e.path.is_file() => {
                if self.saves.is_empty() {
                    let (t, d) = (ms(self.started), saves::describe(&e));
                    log!("first save listed {t:.1} ms after launch: {d}");
                }
                self.saves.push(e);
            }
            W::Save(_) => {}
            W::SaveFoldersChanged => self.refresh_saves(cx),
            W::SaveList(entries, chosen) => {
                self.save_folder_pending &= !chosen;
                let sel = self.selected_entry().map(|e| e.path.clone());
                let held = sel.as_ref().map_or(String::new(), |p| {
                    format!(", holding the selection {}", p.display())
                });
                log!("save folders changed: {} saves{held}", entries.len());
                self.saves = entries.into_iter().filter(|e| e.path.is_file()).collect();
                self.selected = sel.and_then(|p| self.saves.iter().position(|e| e.path == p));
                ret!(self.selected.is_none() && !self.saves.is_empty() => self.select_latest_save(cx));
                self.refresh_save_time();
                self.preload_save_tabs(cx);
                self.maybe_auto_import(cx);
                self.reload_snapshot_views(cx);
                self.refilter(cx);
                self.start_saves(cx);
                self.start_tables(cx);
            }
            W::SaveRemoved { path, chat_error } if self.remove_running.as_ref() == Some(&path) => {
                (self.remove_running, self.remove_pending) = (None, None);
                let sel = self.selected_entry().map(|e| e.path.clone());
                let n = path.file_name().unwrap_or_default().to_string_lossy();
                let chat = match chat_error {
                    None => String::from("its Chat conversations were deleted"),
                    Some(e) => format!("its Chat conversations could not be deleted: {e}"),
                };
                let m = format!(
                    "{n} moved to Trash. Imported snapshots and backups were kept; {chat}."
                );
                self.remove_message = Some(Ok(m));
                let was_selected = sel.as_ref() == Some(&path);
                self.chat
                    .update(cx, |c, _| c.save_removed(&path, was_selected));
                self.saves.retain(|e| e.path != path);
                if was_selected || sel.is_none() {
                    self.selected = None;
                    ret!(!self.saves.is_empty() => self.select_latest_save(cx));
                    (self.saves_pane, self.tables) = (SavesView::new(), TablesView::new());
                    self.clear_players();
                    self.clear_catalog();
                    self.preload_save_tabs(cx);
                    self.sync_chat_save(cx);
                } else {
                    self.selected = sel.and_then(|p| self.saves.iter().position(|e| e.path == p));
                }
            }
            W::SaveRemoveFailed { path, error } if self.remove_running.as_ref() == Some(&path) => {
                (self.remove_running, self.remove_pending) = (None, None);
                self.remove_message = Some(Err(error));
            }
            W::SaveRemoved { .. } | W::SaveRemoveFailed { .. } => {}
            W::SavesDone(n, dms) => {
                self.scanning = false;
                let _ = std::mem::take(&mut self.rescan_pending).then(|| self.refresh_saves(cx));
                let t = ms(self.started);
                log!(
                    "save list ready {t:.1} ms after launch ({n} saves; discovery took {dms:.1} ms)"
                );
                if self.selected.is_none() && !self.saves.is_empty() {
                    let keep = self.show_settings;
                    self.select_latest_save(cx);
                    self.show_settings = keep;
                }
            }
            W::Snapshots(snaps) => {
                self.snapshots = snaps;
                self.start_prunable_scan();
                if self.selected.is_some() {
                    self.load_selected_snapshot();
                    self.load_catalog_rows();
                }
                self.start_compare(cx);
                self.start_squad(cx);
                self.maybe_auto_import(cx);
            }
            W::SnapshotsFailed(e) => self.catalog_error = Some(e),
            W::Import(p) => {
                let imp = some!(self.import.as_mut());
                (imp.completed, imp.total) = (p.completed, p.total);
                (imp.table, imp.rows) = (p.table.to_owned(), p.rows);
                let (c, tot, tb, r, s) = (p.completed, p.total, p.table, p.rows, p.seconds);
                imp.lines
                    .push(format!("{c}/{tot}  {tb}  {r} rows  {s:.2} s"));
                let _ = (imp.lines.len() > 8).then(|| imp.lines.remove(0));
            }
            W::Imported(snap) => {
                let (nm, id, t) = (&snap.save_name, snap.id, ms(self.started));
                log!("imported {nm} as snapshot {id} {t:.1} ms after launch");
                (self.import, self.catalog_error) = (None, None);
                self.snapshots.retain(|k| k.id != id);
                self.snapshots.push(snap);
                self.snapshots.sort_by(|a, b| b.id.cmp(&a.id));
                self.refresh_save_time();
                let ent = self.selected_entry();
                self.auto_import_attempt = ent.map(|e| (e.path.clone(), e.modified));
                self.reload_snapshot_views(cx);
                self.newgens_after_import(id, cx);
            }
            W::ImportFailed(e) => {
                log!("import failed: {e}");
                let _ = self.import.as_mut().map(|imp| imp.error = Some(e));
            }
            W::NameMatches { request, result } => {
                let s = some!(self.name_search.as_mut().filter(|s| s.request == request));
                s.matches = Some(result.unwrap_or_else(|e| {
                    self.search_error = Some(format!("the name search failed: {e}"));
                    HashSet::new()
                }));
                self.refilter(cx);
            }
            W::Players(id, Ok((ps, uids, ns, rms))) if Some(id) == self.selected_snapshot_id() => {
                let n = ps.len();
                log!("{n} player rows read from snapshot {id} in {rms:.0} ms");
                (self.players, self.nations_map) = (Rc::new(ps), Rc::new(ns));
                (self.person_uids, self.players_state) = (uids, LoadState::Ready);
                (self.table, self.player_table_subscription) = (None, None);
                self.refilter(cx);
            }
            W::Players(_, Ok(_)) => {}
            W::Players(id, Err(e)) => {
                log!("reading snapshot {id} failed: {e}");
                if Some(id) == self.selected_snapshot_id() {
                    self.players_state = LoadState::Failed(e);
                }
            }
            W::PlayerProfile {
                save_id,
                ordinal,
                uid,
                result,
            } => {
                ret!(self.selected_snapshot_id() != Some(save_id));
                let p = some!(self.player_profile.as_mut());
                let ok = (p.save_id, p.ordinal, p.row.uid) == (save_id, ordinal, uid);
                ret!(!ok || !matches!(p.detail, PlayerProfileLoad::Loading));
                let gone = "This player no longer exists in the imported snapshot.";
                p.detail = match result {
                    Ok(Some(j)) => PlayerProfileLoad::Ready(j.into()),
                    Ok(None) => PlayerProfileLoad::Failed(gone.into()),
                    Err(e) => PlayerProfileLoad::Failed(e),
                };
            }
            W::PlayerHistory {
                save_id: s,
                uid: u,
                result,
            } => {
                ret!(self.selected_snapshot_id() != Some(s));
                let h = some!(self.player_history.as_mut());
                ret!((h.save_id, h.uid) != (s, u) || !matches!(h.load, HistoryLoad::Loading));
                h.load = match result {
                    Ok(Some(l)) => HistoryLoad::Ready(l),
                    Ok(None) => HistoryLoad::NotImported,
                    Err(e) => HistoryLoad::Failed(e),
                };
            }
            W::ManagedClub {
                save: s,
                modified: m,
                result,
            } => {
                let stale = self.managed_club_source.as_ref() != Some(&(s.clone(), m))
                    || self.selected_entry().is_none_or(|e| e.path != s);
                ret!(stale);
                self.managed_club = result.unwrap_or_else(|e| {
                    log!("managed club unavailable for {}: {e}", s.display());
                    None
                });
                self.update_my_club_highlight(cx);
                let _ = matches!(self.players_state, LoadState::Ready).then(|| self.refilter(cx));
            }
            W::CatalogRows(view, id, tbl, rms) if Some(id) == self.selected_snapshot_id() => {
                let n = tbl.rows.len();
                log!("{n} rows of {view} read from snapshot {id} in {rms:.0} ms");
                if view == CatalogView::Clubs {
                    let ids = crate::graphics::ArtworkIds::for_catalog(&tbl.rows);
                    self.graphics = Rc::new(self.graphics.with_catalog(std::sync::Arc::new(ids)));
                    if self.graphics_ready {
                        self.graphics.audit_clubs();
                    }
                    set_g!(self.table, self.graphics);
                    set_g!(self.staff_catalog.table, self.graphics);
                }
                let s = self.catalog_mut(view);
                (s.loaded_for, s.headers) = (Some(id), tbl.headers);
                (s.rows, s.visible) = (Rc::new(tbl.rows), Rc::new((0..n as u32).collect()));
                (s.table, s.table_subscription, s.state) = (None, None, LoadState::Ready);
                if self.view == View::Catalog(view) {
                    self.refilter_catalog(view, cx);
                }
            }
            W::CatalogRows(..) => {}
            W::CatalogRowsFailed {
                view: v,
                save_id: id,
                error,
            } => {
                log!("reading {v} of snapshot {id} failed: {error}");
                ret!(Some(id) != self.selected_snapshot_id());
                let s = self.catalog_mut(v);
                let _ = (s.loaded_for == Some(id)).then(|| s.state = LoadState::Failed(error));
            }
            W::CatalogProfile(true, sid, uid, res) => {
                let p = some!(self.club_profile.as_mut());
                p.finish_formatted(sid, uid, res, &self.display_preferences);
            }
            W::CatalogProfile(false, sid, uid, res) => {
                let p = some!(self.staff_profile.as_mut());
                p.finish_formatted(sid, uid, res, &self.display_preferences);
            }
            W::Compared(old, new, _, Ok((read, rms))) => {
                match &read {
                    CompareRead::Tables(d) => {
                        let n = compare_view::changed_tables(d);
                        log!(
                            "compared snapshots {old} and {new} in {rms:.0} ms: {n} tables differ"
                        );
                    }
                    CompareRead::Keys { table: t, lines } => {
                        let n = lines.len();
                        log!(
                            "{n} differing {t} keys of snapshots {old} and {new} read in {rms:.0} ms"
                        );
                    }
                }
                self.compare.finish(old, new, read);
            }
            W::Compared(old, new, tbl, Err(e)) => {
                let h = tbl.map_or_else(
                    || "comparing".into(),
                    |t| format!("reading the differing {t} keys of"),
                );
                log!("{h} snapshots {old} and {new} failed: {e}");
                self.compare.failed(old, new, tbl, e);
            }
            W::Squad(save, chosen, Ok((club, rows, sum, rms))) if self.squad.wants(chosen) => {
                let c = club.as_deref().unwrap_or("no named club");
                let (n, d) = (rows.len(), save.display());
                log!("read {n} players of {c} from {d} in {rms:.0} ms: {sum}");
                self.squad.finish(&save, club, rows, sum);
            }
            W::Squad(save, chosen, Err(e)) if self.squad.wants(chosen) => {
                log!("reading the squad from {} failed: {e}", save.display());
                self.squad.failed(&save, e);
            }
            W::Squad(..) => {}
            W::Table(save, tbl, season, Ok((rows, sum, rms))) => {
                log!("read {tbl} from {} in {rms:.0} ms: {sum}", save.display());
                self.tables.finish(&save, tbl, season, rows, sum);
            }
            W::Table(save, tbl, _, Err(e)) => {
                log!("reading {tbl} from {} failed: {e}", save.display());
                self.tables.failed(&save, tbl, e);
            }
            W::Seasons(save, years, rms) => {
                let (st, n, d) = (tables_view::SEASON_TABLE, years.len(), save.display());
                log!("{n} seasons of {st} from {d} in {rms:.0} ms: {years:?}");
                self.tables.take_seasons(&save, years);
            }
            W::Backed(save, Ok((m, ev, rms))) => {
                log!("{}", self.saves_pane.backed_up(&save, m, ev, rms));
                self.read_backup_folder(cx);
            }
            W::Backed(save, Err(e)) => log!("{}", self.saves_pane.backup_failed(&save, e)),
            W::Restored(save, bk, Ok(rms)) => {
                let p = &self.display_preferences;
                log!("{}", self.saves_pane.restored(&save, &bk, rms, p));
                ret!(!self.selected_entry().is_some_and(|e| e.path == save));
                self.refresh_save_time();
                self.save_preload_source = None;
                self.dashboard.reset();
                self.fixtures = fixtures_view::FixturesView::new();
                if self.squad.chosen_for(&save).is_none() {
                    self.squad = squad_view::SquadView::new();
                }
                self.preload_save_tabs(cx);
            }
            W::Restored(save, bk, Err(e)) => {
                log!("{}", self.saves_pane.restore_failed(&save, &bk, e))
            }
            W::Pruned(Ok((snaps, before, after, rms))) => {
                log!("{}", self.saves_pane.pruned(snaps, before, after, rms));
                self.start_snapshots_scan();
            }
            W::Pruned(Err(e)) => log!("{}", self.saves_pane.prune_failed(e)),
            W::PlayerEdit(uid, undone, res) => {
                let _ = (!undone).then(|| self.player_edit_phase = None);
                if let Some(e) = self.player_edit.as_mut().filter(|e| e.uid == uid) {
                    e.status = match res {
                        Ok(r) if undone => {
                            let (ed, d, t) = (r.edits, r.output.display(), r.ms);
                            log!("undid {ed} edit(s) into {d} in {t:.0} ms");
                            EditStatus::Undone { output: r.output }
                        }
                        Ok(r) => {
                            let (output, journal, edits) = (r.output, r.journal, r.edits);
                            log!(
                                "wrote {edits} edit(s) to {} in {:.0} ms",
                                output.display(),
                                r.ms
                            );
                            EditStatus::Applied {
                                output,
                                journal,
                                edits,
                            }
                        }
                        Err(err) => {
                            let _ = (!undone).then(|| log!("player edit failed: {err}"));
                            EditStatus::Failed(err)
                        }
                    };
                }
                self.finish_edit_io(!undone, cx);
            }
            W::EditPhase {
                target: EditTarget::Bulk(save),
                phase,
            } => {
                let ok = self.bulk_running && self.bulk_save.as_ref() == Some(&save);
                let _ = ok.then(|| self.bulk_phase = Some(phase));
            }
            W::EditPhase {
                target: EditTarget::Player(uid),
                phase,
            } => {
                let app = |e: &PlayerEdit| e.uid == uid && matches!(e.status, EditStatus::Applying);
                let ok = self.player_edit.as_ref().is_some_and(app);
                let _ = ok.then(|| self.player_edit_phase = Some((uid, phase)));
            }
            W::BulkEdit(save, undone, res) => {
                self.bulk_running = false;
                let _ = (!undone).then(|| self.bulk_phase = None);
                ret!(self.bulk_save.as_ref() != Some(&save));
                if !undone {
                    match &res {
                        Ok(r) => {
                            let (ed, pl, d, t) = (r.edits, r.players, r.output.display(), r.ms);
                            log!(
                                "bulk edit wrote {ed} field(s) for {pl} player(s) to {d} in {t:.0} ms"
                            );
                        }
                        Err(e) => log!("bulk edit failed: {e}"),
                    }
                }
                self.bulk_outcome = Some(res);
                self.finish_edit_io(!undone, cx);
            }
            W::LiveProbed(s) => (self.manage.probing_live, self.manage.live) = (false, Some(s)),
            W::ManageActionDone(run) if self.manage_active_run_id == Some(run.id) => {
                self.manage_active_run_id = None;
                let a = run.action_name.as_str();
                let ref_save = run.applied && SAVE_MUTATING.split(',').any(|k| k == a);
                let ref_live = run.applied && a.starts_with("game_") && a != "game_state";
                self.manage.record_run(run);
                let _ = ref_save.then(|| self.refresh_saves(cx));
                let _ = ref_live.then(|| self.probe_live_game(cx));
            }
            W::ManageActionDone(_) => {}
            W::DoctorDone(c) => {
                (self.manage.doctor_running, self.manage.doctor_checks) = (false, c)
            }
            W::SetupDone(dry, res) => {
                (self.manage.setup_running, self.manage.setup_outcome) = (false, Some((dry, res)));
                let _ = (!dry).then(|| self.start_bridge_doctor(cx));
            }
            W::EditJournals(items) => self.edit_journals = items,
            W::JournalUndone(j, res) => {
                (self.journal_undo_running, self.journal_undo_outcome) = (None, Some((j, res)));
                self.finish_edit_io(true, cx);
            }
            W::DashboardLoaded(save, Ok(d)) => self.dashboard.finish(&save, d),
            W::DashboardLoaded(save, Err(e)) => self.dashboard.failed(&save, e),
            W::FixturesLoaded(save, Ok((c, up, pl))) => self.fixtures.finish(&save, c, up, pl),
            W::FixturesLoaded(save, Err(e)) => self.fixtures.failed(&save, e),
            W::FixtureMatchDepth(save, date, stats) => {
                let ok = self.fixtures.save.as_deref() == Some(save.as_path())
                    && self.fixtures.selected_row().is_some_and(|r| r.date == date);
                let _ = ok.then(|| self.fixtures.set_match_stats(stats));
            }
            W::PlayerProgressionLoaded(career, uid, res) => {
                let p = some!(self.player_progression.as_mut());
                ret!(p.career != career || p.uid != uid);
                p.load = res.map_or_else(ProgressionLoad::Failed, ProgressionLoad::Ready);
            }
            W::SquadExtraCounts(save, inj, out) => {
                if self.selected_entry().is_some_and(|e| e.path == save) {
                    (self.squad_injured_count, self.squad_loaned_out_count) = (inj, out);
                }
            }
            W::BackupFolder(save, root, list) => self.saves_pane.folder_for(&save, list, &root),
            W::Prunable(list) => self.saves_pane.take_prunable(list),
            W::ShortlistImported(names) => {
                self.shortlist_sync_running = false;
                self.finish_shortlist_import(names, cx);
            }
        }
    }
}
