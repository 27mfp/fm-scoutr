//! Tab switching and background reads for Compare, Saves, Tables, Squad, Dashboard, and Fixtures.

use super::*;
use Worker as W;
use fm_core::SaveFile;

const NO_MANAGED_CLUB: &str = "No human-managed club found in this save.";
type ClubSquad = (Vec<String>, Vec<squad_view::SquadRow>, String);

fn read_managed_club(o: &SaveFile) -> Res<Option<(u32, String)>> {
    let t = o
        .table_limited("managed-clubs", 1)
        .map_err(|e| e.to_string())?;
    Ok(t.and_then(|r| squad_view::club(r.rows.first()?)))
}
fn read_table_rows(o: &SaveFile, table: &str, limit: usize) -> Vec<String> {
    let t = o.table_limited(table, limit).ok().flatten();
    t.map_or_default(|t| t.rows)
}
fn read_all_table_rows(o: &SaveFile, table: &str) -> Vec<String> {
    let t = o.table(table).ok().flatten();
    t.map_or_default(|t| t.rows)
}
fn count_loaned_out(o: &SaveFile, club_uid: u32) -> usize {
    let tgt = Some(u64::from(club_uid));
    let hit = |l: &&String| {
        let v: serde_json::Value = serde_json::from_str(l).ok()?;
        let ok = v.get("on_loan")?.as_bool() == Some(true)
            && v.get("loan_parent_club_uid")?.as_u64() == tgt
            && v.get("club_uid").and_then(serde_json::Value::as_u64) != tgt;
        Some(ok)
    };
    let rows = read_table_rows(o, "players", 150_000);
    rows.iter().filter(|l| hit(l) == Some(true)).count()
}
fn read_club_squad(o: &SaveFile, uid: u32, name: &str) -> Res<ClubSquad> {
    let t0 = Instant::now();
    let res = fm_core::players::read_club(o.container(), o.info(), uid);
    let json = res.map_err(|e| e.to_string())?;
    let rows = squad_view::rows(&json);
    let sum = squad_view::summary(rows.len(), name, uid, ms(t0));
    Ok((json, rows, sum))
}
fn squad_extra(
    o: &SaveFile,
    u: u32,
    rs: &[squad_view::SquadRow],
    inj: &[String],
    in_game_date: Option<&str>,
) -> (usize, usize) {
    let uids: HashSet<u64> = rs.iter().map(|r| r.uid).collect();
    let names: HashMap<u64, String> = rs.iter().map(|r| (r.uid, r.name.clone())).collect();
    let n_inj = dashboard_view::parse_club_injuries(inj, &uids, &names, in_game_date).len();
    (n_inj, count_loaned_out(o, u))
}
fn save_date_text(e: &SaveEntry) -> Option<String> {
    Some(e.info.as_ref()?.game_date?.to_string())
}
fn load_comps(o: &SaveFile, cat: &Path, snap: Option<i64>) -> HashMap<u64, String> {
    if let Ok(Some(ext)) = crate::names::load() {
        let t = fm_core::tables::read_with(o.container(), o.info(), "competitions", Some(&ext));
        if let Ok(Some(t)) = t {
            let r = fixtures_view::parse_competition_names(&t.rows);
            ret!(!r.is_empty() => r);
        }
    }
    if let Some(id) = snap
        && let Ok(rows) = ro_cat(cat, |c| c.table_rows(id, "competitions", 0, 20_000))
    {
        let r = fixtures_view::parse_competition_names(&rows);
        ret!(!r.is_empty() => r);
    }
    HashMap::new()
}

struct TabJob {
    save: PathBuf,
    modified: Option<SystemTime>,
    date: Option<String>,
    cat: PathBuf,
    snap: Option<i64>,
    picked: Option<(u32, String)>,
    flags: [bool; 4], // [emit_club, squad, dash, fix]
}

fn run_tab_job(tx: Sender<Worker>, j: TabJob) {
    let (t0, [emit_club, squad, dash, fix]) = (Instant::now(), j.flags);
    let chosen = j.picked.as_ref().map(|(u, _)| *u);
    let send = |w| drop(tx.send(w));
    let fail = |msg: &str, fail_sq: bool| {
        let _ = (squad && fail_sq).then(|| send(W::Squad(j.save.clone(), chosen, Err(msg.into()))));
        let _ = fix.then(|| send(W::FixturesLoaded(j.save.clone(), Err(msg.into()))));
        let _ = dash.then(|| send(W::DashboardLoaded(j.save.clone(), Err(msg.into()))));
    };
    let send_club = |result: Res<Option<(u32, String)>>| {
        let (save, modified) = (j.save.clone(), j.modified);
        if emit_club {
            send(W::ManagedClub {
                save,
                modified,
                result,
            });
        }
    };
    let opened = match SaveFile::open(&j.save) {
        Ok(o) => o,
        Err(e) => {
            let msg = e.to_string();
            send_club(Err(msg.clone()));
            return fail(&msg, true);
        }
    };
    if emit_club {
        let ids = crate::graphics::ArtworkIds::for_save(
            &read_all_table_rows(&opened, "clubs"),
            &read_all_table_rows(&opened, "competitions"),
        );
        send(W::SaveArtwork(j.save.clone(), j.modified, ids));
    }
    let club_res = match j.picked {
        Some(p) => Ok(Some(p)),
        None => {
            let m = read_managed_club(&opened);
            send_club(m.clone());
            m
        }
    };
    let (uid, club) = match club_res {
        Ok(Some(c)) => c,
        Ok(None) => {
            let empty = Ok((None, Vec::new(), String::new(), ms(t0)));
            let _ = squad.then(|| send(W::Squad(j.save.clone(), chosen, empty)));
            return fail(NO_MANAGED_CLUB, false);
        }
        Err(msg) => return fail(&msg, true),
    };
    let mut sq_data = None;
    if squad || dash {
        match read_club_squad(&opened, uid, &club) {
            Ok((json, rows, sum)) => {
                let extra = rows.clone();
                if squad {
                    let ok = Ok((Some(club.clone()), rows, sum, ms(t0)));
                    send(W::Squad(j.save.clone(), chosen, ok));
                }
                sq_data = Some((json, extra));
            }
            Err(msg) => {
                let _ = squad.then(|| send(W::Squad(j.save.clone(), chosen, Err(msg.clone()))));
                let _ = dash.then(|| send(W::DashboardLoaded(j.save.clone(), Err(msg))));
            }
        }
    }
    let comps = (fix || dash)
        .then(|| load_comps(&opened, &j.cat, j.snap))
        .unwrap_or_default();
    let mut fix_rows = Vec::new();
    if fix || dash {
        match opened.table_limited("fixtures", 100_000) {
            Ok(t) => {
                let rows = t.map_or_default(|t| t.rows);
                if fix {
                    let d = j.date.as_deref();
                    let parse = fixtures_view::parse_club_fixtures_with_competitions;
                    let (up, pl) = parse(&rows, uid, &club, d, &comps);
                    let ok = Ok((Some(club.clone()), up, pl));
                    send(W::FixturesLoaded(j.save.clone(), ok));
                }
                fix_rows = rows;
            }
            Err(e) if fix => send(W::FixturesLoaded(j.save.clone(), Err(e.to_string()))),
            Err(_) => {}
        }
    }
    if let Some((jsons, rows)) = sq_data {
        let want_extra = chosen.is_none() && (emit_club || squad);
        let need = want_extra || dash;
        let inj = need
            .then(|| read_all_table_rows(&opened, "injuries"))
            .unwrap_or_default();
        let (injured, loaned) = need
            .then(|| squad_extra(&opened, uid, &rows, &inj, j.date.as_deref()))
            .unwrap_or((0, 0));
        let _ = want_extra.then(|| send(W::SquadExtraCounts(j.save.clone(), injured, loaned)));
        if dash {
            let fin = read_table_rows(&opened, "finances", 50_000);
            let build = dashboard_view::build_dashboard_data_with_competitions;
            let data = build(
                Some(uid),
                Some(club),
                j.date,
                &jsons,
                &fix_rows,
                &fin,
                &inj,
                loaned,
                &comps,
            );
            send(W::DashboardLoaded(j.save, Ok(data)));
        }
    }
}

impl FmScoutr {
    fn sel_save(&self) -> Option<PathBuf> {
        self.selected_entry().map(|e| e.path.clone())
    }
    fn spawn_tab(&self, mut j: TabJob, cx: &mut Cx<'_>) {
        j.cat = self.catalog_path.clone();
        self.spawn_tx(move |tx| run_tab_job(tx, j));
        cx.notify();
    }
    fn tab_job(&self, save: PathBuf, flags: [bool; 4]) -> TabJob {
        TabJob {
            save,
            modified: None,
            date: None,
            cat: PathBuf::new(),
            snap: None,
            picked: None,
            flags,
        }
    }
    pub(super) fn start_aux_tabs(&mut self, cx: &mut Cx<'_>) {
        self.start_saves(cx);
        self.start_tables(cx);
        self.start_dashboard(cx);
        self.start_fixtures(cx);
    }
    pub(super) fn set_view(&mut self, view: View, cx: &mut Cx<'_>) {
        self.show_settings = false;
        ret!(self.view == view => cx.notify());
        (self.view, self.name_search) = (view, None);
        (self.search_error, self.export) = (None, None);
        self.load_catalog_rows();
        self.start_compare(cx);
        self.start_squad(cx);
        self.start_aux_tabs(cx);
        let live = matches!(self.view, View::Manage | View::Home) && self.manage.live.is_none();
        let _ = live.then(|| self.probe_live_game(cx));
        self.refilter(cx);
        cx.notify();
    }
    pub(super) fn start_compare(&mut self, cx: &mut Cx<'_>) {
        let (old, new) = some!(self.compare.pending(&self.snapshots) => cx.notify());
        self.compare.reading(old, new);
        let path = self.catalog_path.clone();
        self.spawn_cx(cx, move || {
            let t = Instant::now();
            let r = ro_cat(&path, |c| {
                Ok((CompareRead::Tables(Box::new(c.compare(old, new)?)), ms(t)))
            });
            W::Compared(old, new, None, r)
        });
    }
    pub(super) fn start_compare_keys(&mut self, table: &'static str, cx: &mut Cx<'_>) {
        let (old, new, cols) = some!(self.compare.select_table(table) => cx.notify());
        let path = self.catalog_path.clone();
        self.spawn_cx(cx, move || {
            let t = Instant::now();
            let r = ro_cat(&path, |c| {
                let rows = c.compare_rows(old, new, table, compare_view::KEY_LIMIT)?;
                let mut lines = compare_view::key_lines(&rows, cols);
                if cols == ["uid"] && matches!(table, "clubs" | "players" | "staff") {
                    let ids = |snapshot| {
                        if table == "clubs" {
                            c.club_table(snapshot)
                                .map(|t| t.rows.into_iter().map(|r| (r.uid, r.unique_id)).collect())
                        } else {
                            c.person_artwork_keys(snapshot, table == "staff")
                        }
                        .map(crate::graphics::IdIndex::new)
                        .unwrap_or_default()
                    };
                    let (old_ids, new_ids) = (ids(old), ids(new));
                    for (line, row) in lines.iter_mut().zip(rows.iter()) {
                        let Some(id) = row.key.first().and_then(|uid| uid.parse().ok()) else {
                            continue;
                        };
                        line.art =
                            compare_view::diff_art_id(row.change, old_ids.get(id), new_ids.get(id))
                                .map(|art| {
                                    if table == "clubs" {
                                        compare_view::DiffArtwork::Club(art)
                                    } else {
                                        compare_view::DiffArtwork::Person(art)
                                    }
                                });
                    }
                }
                Ok((CompareRead::Keys { table, lines }, ms(t)))
            });
            W::Compared(old, new, Some(table), r)
        });
    }
    pub(super) fn step_compare(&mut self, picker: Picker, delta: i32, cx: &mut Cx<'_>) {
        if self.compare.step(&self.snapshots, picker, delta) {
            self.start_compare(cx);
        } else {
            cx.notify();
        }
    }
    pub(super) fn start_saves(&mut self, cx: &mut Cx<'_>) {
        let e = some!(self.selected_entry());
        let (save, date) = (e.path.clone(), e.info.as_ref().and_then(|i| i.game_date));
        ret!(!self.saves_pane.begin(&save, date, &backup::root()));
        self.read_backup_folder(cx);
        self.start_prunable_scan();
        self.start_journals_scan();
        cx.notify();
    }
    pub(super) fn read_backup_folder(&mut self, cx: &mut Cx<'_>) {
        let save = some!(self.sel_save());
        self.spawn_cx(cx, move || {
            let root = backup::root();
            let list = backup::list_save(&save, &root).map_err(|e| e.to_string());
            W::BackupFolder(save, root, list)
        });
    }
    pub(super) fn start_prunable_scan(&self) {
        let path = self.catalog_path.clone();
        self.spawn(move || {
            W::Prunable(ro_cat(&path, |c| c.prunable(saves_view::PRUNE_KEEP, None)))
        });
    }
    pub(super) fn prunable(&self) -> Res<Vec<Snapshot>> {
        ro_cat(&self.catalog_path, |c| {
            c.prunable(saves_view::PRUNE_KEEP, None)
        })
    }
    pub(super) fn start_backup(&mut self, cx: &mut Cx<'_>) {
        let save = some!(self.sel_save());
        ret!(self.saves_pane.backup_action().running());
        self.saves_pane.backing_up();
        println!("fm-scoutr: backing up {}", save.display());
        self.spawn_cx(cx, move || {
            let t = Instant::now();
            let r = backup::backup(&save, &backup::root(), backup::DEFAULT_KEEP);
            let r = r.map(|(m, ev)| (m, ev, ms(t))).map_err(|e| e.to_string());
            W::Backed(save, r)
        });
    }
    pub(super) fn restore_backup(&mut self, backup: PathBuf, cx: &mut Cx<'_>) {
        ret!(self.saves_pane.restore_action().running());
        let copy = some!(self.saves_pane.backup_at(&backup).cloned());
        match saves_view::restore_step(self.saves_pane.save_date(), &copy) {
            saves_view::Step::Apply => self.start_restore(backup, false, cx),
            saves_view::Step::Confirm(c) => (self.saves_pane.ask(c), cx.notify()).1,
        }
    }
    pub(super) fn start_restore(&mut self, backup: PathBuf, force: bool, cx: &mut Cx<'_>) {
        let save = some!(self.sel_save());
        ret!(self.saves_pane.restore_action().running());
        let root = backup::root();
        self.saves_pane.restoring();
        let tag = ["", " (forced)"][force as usize];
        println!(
            "fm-scoutr: restoring {} over {}{tag}",
            backup.display(),
            save.display()
        );
        self.spawn_cx(cx, move || {
            let t = Instant::now();
            let r = backup::restore(&backup, &save, &root, force).map(|_| ms(t));
            W::Restored(save, backup, r.map_err(|e| e.to_string()))
        });
    }
    pub(super) fn start_prune(&mut self, cx: &mut Cx<'_>) {
        ret!(self.saves_pane.prune_action().running());
        let path = self.catalog_path.clone();
        self.saves_pane.pruning();
        println!("fm-scoutr: pruning the catalog at {}", path.display());
        self.spawn_cx(cx, move || {
            let t = Instant::now();
            let sz = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
            let before = sz(&path);
            let r = Catalog::open(&path).and_then(|mut c| c.prune(saves_view::PRUNE_KEEP));
            let r = r
                .map(|s| (s, before, sz(&path), ms(t)))
                .map_err(|e| e.to_string());
            W::Pruned(r)
        });
    }
    pub(super) fn start_prune_dry_run(&mut self, cx: &mut Cx<'_>) {
        let listing = self.prunable();
        println!("fm-scoutr: {}", self.saves_pane.dry_run(listing));
        cx.notify();
    }
    pub(super) fn start_tables(&mut self, cx: &mut Cx<'_>) {
        ret!(self.view != View::Tables);
        let e = some!(self.selected_entry());
        let year = e.info.as_ref().and_then(|i| i.game_date).map(|d| d.year);
        let save = e.path.clone();
        self.tables.begin(&save, year);
        let _ = self
            .tables
            .pending()
            .map(|tbl| self.read_table(tbl, &save, cx));
    }
    pub(super) fn read_table(&mut self, table: &'static str, save: &Path, cx: &mut Cx<'_>) {
        self.tables.reading(table);
        let (season, walk) = (self.tables.season(), self.tables.needs_seasons());
        let save = save.to_path_buf();
        self.spawn_tx(move |tx| {
            let t = Instant::now();
            let open = SaveFile::open(&save).and_then(|o| {
                if walk {
                    let wt = Instant::now();
                    let years = o.seasons(table).unwrap_or_else(|e| {
                        println!(
                            "fm-scoutr: walking the seasons of {} failed: {e}",
                            save.display()
                        );
                        Vec::new()
                    });
                    let _ = tx.send(W::Seasons(save.clone(), years, ms(wt)));
                }
                o.table_filtered(table, season, tables_view::ROW_CAP)
            });
            let res = open
                .map_err(|e| e.to_string())
                .and_then(|o| {
                    o.ok_or_else(|| format!("{table} is not a table this reader decodes"))
                })
                .map(|r| (r.rows, r.summary, ms(t)));
            let _ = tx.send(W::Table(save, table, season, res));
        });
        cx.notify();
    }
    pub(super) fn pick_table(&mut self, table: &'static str, cx: &mut Cx<'_>) {
        let picked = some!(self.tables.pick(table) => cx.notify());
        let _ = self.sel_save().map(|s| self.read_table(picked, &s, cx));
    }
    pub(super) fn pick_season(&mut self, season: Option<u16>, cx: &mut Cx<'_>) {
        ret!(!self.tables.pick_season(season) => cx.notify());
        let _ = self
            .sel_save()
            .map(|s| self.read_table(self.tables.table(), &s, cx));
    }
    pub(super) fn select_table_row(&mut self, ix: usize, cx: &mut Cx<'_>) {
        self.tables.select_row(ix);
        cx.notify();
    }
    pub(super) fn sort_table_rows(&mut self, col: usize, cx: &mut Cx<'_>) {
        self.tables.sort_by(col);
        cx.notify();
    }
    pub(super) fn start_squad(&mut self, cx: &mut Cx<'_>) {
        ret!(self.view != View::Squad);
        let save = some!(self.sel_save());
        if self.squad.chosen_uid().is_some() && self.squad.chosen_for(&save).is_none() {
            self.squad.choose(None);
        }
        ret!(!self.squad.begin(&save));
        let ch = self.squad.chosen_for(&save);
        let mut job = self.tab_job(save, [false, true, false, false]);
        job.picked = ch.map(|c| (c.club_uid, c.name.clone()));
        self.spawn_tab(job, cx);
    }
    pub(super) fn show_club_squad(&mut self, club_uid: u32, name: String, cx: &mut Cx<'_>) {
        let save = some!(self.sel_save());
        self.squad.choose(Some(squad_view::Chosen {
            save,
            club_uid,
            name,
        }));
        self.set_view(View::Squad, cx);
    }
    pub(super) fn catalog_row_clicked(&mut self, row: CatalogRow, cx: &mut Cx<'_>) {
        match self.view {
            View::Catalog(CatalogView::Clubs) => self.open_club_profile(row, cx),
            View::Catalog(CatalogView::Staff) => self.open_staff_profile(row, cx),
            _ => {}
        }
    }
    fn open_catalog_profile(&mut self, club: bool, row: CatalogRow, cx: &mut Cx<'_>) {
        let sid = some!(self.selected_snapshot_id());
        let uid = row.uid;
        let fb = || format!("{} {uid}", ["Unnamed staff member", "Club"][club as usize]);
        let name = row.cells.first().cloned().flatten().unwrap_or_else(fb);
        if club {
            self.club_profile_tab = 0;
            self.club_profile = Some(ClubProfile::opening(sid, uid, name));
        } else {
            self.staff_profile = Some(StaffProfile::opening(sid, uid, name));
        }
        cx.notify();
        let path = self.catalog_path.clone();
        self.spawn(move || {
            let res = ro_cat(&path, |c| {
                let j = if club {
                    c.club_profile(sid, uid)?
                } else {
                    c.staff_profile(sid, uid)?
                };
                let ns = crate::nations::for_snapshot(c, sid)?;
                Ok(j.map(|s| crate::nations::profile_json(s, &ns)))
            });
            W::CatalogProfile(club, sid, uid, res)
        });
    }
    pub(super) fn open_club_profile(&mut self, r: CatalogRow, cx: &mut Cx<'_>) {
        self.open_catalog_profile(true, r, cx);
    }
    pub(super) fn close_club_profile(&mut self, cx: &mut Cx<'_>) {
        self.club_profile = None;
        cx.notify();
    }
    pub(super) fn open_staff_profile(&mut self, r: CatalogRow, cx: &mut Cx<'_>) {
        self.open_catalog_profile(false, r, cx);
    }
    pub(super) fn close_staff_profile(&mut self, cx: &mut Cx<'_>) {
        self.staff_profile = None;
        cx.notify();
    }
    pub(super) fn show_own_squad(&mut self, cx: &mut Cx<'_>) {
        self.squad.choose(None);
        self.start_squad(cx);
    }
    pub(super) fn preload_save_tabs(&mut self, cx: &mut Cx<'_>) {
        let src = self.selected_entry().map(|e| (e.path.clone(), e.modified));
        ret!(self.save_preload_source == src);
        let pair = self.save_preload_source.as_ref().zip(src.as_ref());
        let upd = pair.is_some_and(|((a, _), (b, _))| a == b);
        (self.save_preload_source, self.managed_club_source) = (src.clone(), src);
        self.managed_club = None;
        self.save_artwork = Default::default();
        (self.squad_injured_count, self.squad_loaned_out_count) = (0, 0);
        self.update_my_club_highlight(cx);
        let Some(e) = self.selected_entry() else {
            self.dashboard.reset();
            self.fixtures = fixtures_view::FixturesView::new();
            self.squad = squad_view::SquadView::new();
            return;
        };
        let (save, modified, date) = (e.path.clone(), e.modified, save_date_text(e));
        let ok = save.is_file() && e.info.is_some();
        if !ok || upd {
            self.dashboard.reset();
            self.fixtures = fixtures_view::FixturesView::new();
            if upd && self.squad.chosen_for(&save).is_none() {
                self.squad = squad_view::SquadView::new();
            }
        }
        if self.squad.chosen_uid().is_some() && self.squad.chosen_for(&save).is_none() {
            self.squad.choose(None);
        }
        ret!(!ok);
        let sq = self.squad.chosen_for(&save).is_none() && self.squad.begin(&save);
        let flags = [
            true,
            sq,
            self.dashboard.begin(&save),
            self.fixtures.begin(&save),
        ];
        let mut job = self.tab_job(save, flags);
        (job.modified, job.date, job.snap) = (modified, date, self.selected_snapshot_id());
        self.spawn_tab(job, cx);
    }
    fn spawn_single_tab(&mut self, dash: bool, cx: &mut Cx<'_>) {
        let e = some!(self.selected_entry());
        let (save, date) = (e.path.clone(), save_date_text(e));
        let ok = if dash {
            self.dashboard.begin(&save)
        } else {
            self.fixtures.begin(&save)
        };
        ret!(!ok);
        let mut job = self.tab_job(save, [false, false, dash, !dash]);
        (job.date, job.snap) = (date, self.selected_snapshot_id());
        self.spawn_tab(job, cx);
    }
    pub(super) fn start_dashboard(&mut self, cx: &mut Cx<'_>) {
        let _ = (self.view == View::Home).then(|| self.spawn_single_tab(true, cx));
    }
    pub(super) fn start_fixtures(&mut self, cx: &mut Cx<'_>) {
        let _ = (self.view == View::Fixtures).then(|| self.spawn_single_tab(false, cx));
    }
    pub(super) fn select_fixture_row(&mut self, ix: usize, cx: &mut Cx<'_>) {
        self.fixtures.select(Some(ix));
        let row = self.fixtures.selected_row().cloned();
        let row = some!(row.filter(|r| r.played) => cx.notify());
        let save = some!(self.fixtures.save.clone() => cx.notify());
        let (date, opp) = (row.date, row.opponent);
        self.spawn_cx(cx, move || {
            let stats = SaveFile::open(&save).ok().map_or_default(|o| {
                let rows = read_table_rows(&o, "player-match-stats", 200_000);
                fixtures_view::parse_match_player_stats(&rows, &date, Some(&opp), None)
            });
            W::FixtureMatchDepth(save, date, stats)
        });
    }
    pub(super) fn start_player_progression(&mut self, uid: i64, cx: &mut Cx<'_>) {
        let career = some!(self.selected_entry().map(|e| e.name.clone()));
        let same = |p: &PlayerProgression| p.career == career && p.uid == uid;
        ret!(self.player_progression.as_ref().is_some_and(same));
        let load = ProgressionLoad::Loading;
        self.player_progression = Some(PlayerProgression {
            career: career.clone(),
            uid,
            load,
        });
        let path = self.catalog_path.clone();
        self.spawn_cx(cx, move || {
            let res = ro_cat(&path, |c| c.player_progression(&career, uid));
            W::PlayerProgressionLoaded(career, uid, res)
        });
    }
}
