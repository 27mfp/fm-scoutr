//! Save list discovery, folder watching, selection, managed club highlight, and Trash removal.

use super::*;
use Worker as W;

pub(super) const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);

pub(super) struct SaveWatch {
    pub(super) folders: Sender<PathBuf>,
    pub(super) thread: thread::Thread,
}

impl FmScoutr {
    pub(super) fn pick_folder(
        &self,
        prompt: &'static str,
        cx: &mut Cx<'_>,
        on_done: impl FnOnce(&mut Self, Res<Option<PathBuf>>, &mut Cx<'_>) + 'static,
    ) {
        let opts = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        };
        let sel = cx.prompt_for_paths(opts);
        cx.spawn(async move |this, cx| {
            let raw = sel.await.map_err(|e| e.to_string());
            let res = raw.and_then(|r| r.map_err(|e| e.to_string()));
            let p = res.map(|v| v.and_then(|ps| ps.into_iter().next()));
            let _ = this.update(cx, |t, cx| (on_done(t, p, cx), cx.notify()));
        })
        .detach();
    }
    fn spawn_save_walk(&self, roots: fn() -> Vec<PathBuf>, prev: Option<Vec<SaveEntry>>) {
        let t0 = self.started;
        self.spawn_tx(move |tx| {
            let r = roots();
            saves::log_roots(&r);
            let n = match prev {
                Some(p) => {
                    let mut es = Vec::new();
                    let n = saves::discover_cached(&r, &p, |e| es.push(e)).len();
                    let _ = tx.send(W::SaveList(es, false));
                    n
                }
                None => saves::discover(&r, |e| drop(tx.send(W::Save(e)))).len(),
            };
            let _ = tx.send(W::SavesDone(n, ms(t0)));
        });
    }
    pub(crate) fn refresh_saves(&mut self, cx: &mut Cx<'_>) {
        ret!(self.scanning => self.rescan_pending = true);
        self.scanning = true;
        self.spawn_save_walk(saves::roots, Some(self.saves.clone()));
        cx.notify();
    }
    pub(super) fn start_save_scan(&mut self, roots: fn() -> Vec<PathBuf>) {
        self.spawn_save_walk(roots, None);
    }
    pub(super) fn start_save_watch(tx: Sender<Worker>, roots: fn() -> Vec<PathBuf>) -> SaveWatch {
        let (folders, reqs) = mpsc::channel::<PathBuf>();
        let watch = thread::spawn(move || {
            let (mut known, mut extra) = (saves::stamps(&roots()), None);
            loop {
                thread::park_timeout(WATCH_INTERVAL);
                let mut chosen = false;
                match reqs.try_recv() {
                    Ok(f) => (extra, chosen) = (Some(f), true),
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(_) => break,
                }
                let mut r = roots();
                r.extend(extra.iter().cloned());
                let _ = chosen.then(|| saves::log_roots(&r));
                let found = saves::stamps(&r);
                if !chosen && !saves::stamps_differ(&known, &found) {
                    continue;
                }
                known = found;
                let ev = if chosen {
                    let mut es = Vec::new();
                    saves::discover(&r, |e| es.push(e));
                    W::SaveList(es, true)
                } else {
                    W::SaveFoldersChanged
                };
                if tx.send(ev).is_err() {
                    break;
                }
            }
        });
        let thread = watch.thread().clone();
        SaveWatch { folders, thread }
    }
    pub(super) fn choose_save_folder(&mut self, cx: &mut Cx<'_>) {
        ret!(self.save_folder_pending);
        (self.save_folder_pending, self.save_folder_error) = (true, None);
        self.pick_folder("Choose folder", cx, |t, res, _| {
            t.save_folder_pending = false;
            match res {
                Ok(f) => {
                    let _ = f.map(|f| t.scan_save_folder(f));
                }
                Err(e) => {
                    t.save_folder_error = Some(format!("Could not open the folder picker: {e}"))
                }
            }
        });
        cx.notify();
    }
    pub(super) fn scan_save_folder(&mut self, folder: PathBuf) {
        if self.save_watch.folders.send(folder).is_ok() {
            self.save_folder_pending = true;
            self.save_watch.thread.unpark();
        } else {
            self.save_folder_error = Some("Could not scan the selected folder.".into());
        }
    }
    pub(super) fn selected_entry(&self) -> Option<&SaveEntry> {
        self.saves.get(self.selected?)
    }
    pub(super) fn selected_snapshot(&self) -> Option<&Snapshot> {
        let id = self.selected_snapshot_id()?;
        self.snapshots.iter().find(|s| s.id == id)
    }
    pub(super) fn selected_snapshot_id(&self) -> Option<i64> {
        let e = self.selected_entry()?;
        let can = e.path.canonicalize().unwrap_or_else(|_| e.path.clone());
        let hit = |s: &&Snapshot| Path::new(&s.source) == e.path || Path::new(&s.source) == can;
        self.snapshots.iter().find(hit).map(|s| s.id)
    }
    pub(super) fn refresh_save_time(&mut self) {
        let e = self.selected.and_then(|i| self.saves.get_mut(i));
        let _ = e.map(|e| e.modified = saves::file_time(&e.path));
    }
    pub(super) fn select(&mut self, index: usize, cx: &mut Cx<'_>) {
        let e = some!(self.saves.get(index));
        let (desc, rms) = (saves::describe(e), e.read_ms);
        (self.show_settings, self.remove_pending) = (false, None);
        (self.selected, self.auto_import_attempt) = (Some(index), None);
        (self.bulk_pending, self.bulk_outcome, self.bulk_save) = (None, None, None);
        (self.bulk_confirm_borrowed, self.bulk_first_team_only) = (false, true);
        self.refresh_save_time();
        self.preload_save_tabs(cx);
        println!("fm-scoutr: showing {desc} · identity read in {rms:.1} ms");
        self.clear_players();
        self.clear_catalog();
        self.reload_snapshot_views(cx);
        self.start_aux_tabs(cx);
        self.refilter(cx);
        self.maybe_auto_import(cx);
        self.sync_chat_save(cx);
        cx.notify();
    }
    pub(super) fn managed_club_gender(&self) -> Option<i64> {
        let cid = Some(i64::from(self.managed_club.as_ref()?.0));
        let r = &self.players.iter().find(|p| p.row.club_uid == cid)?.row;
        r.club_gender.filter(|c| matches!(c, 0 | 1))
    }
    pub(super) fn update_my_club_highlight(&mut self, cx: &mut Cx<'_>) {
        let club = self.managed_club.as_ref().map(|(u, _)| *u);
        let uid = self.highlight_my_club.then_some(club).flatten();
        if let Some(t) = self.table.clone() {
            t.update(cx, |s, cx| {
                (s.delegate_mut().set_highlight_club(uid), cx.notify())
            });
        }
        let _ = self.my_club_filter.then(|| self.refilter_players(cx));
        cx.notify();
    }
    pub(super) fn ask_remove_save(&mut self, cx: &mut Cx<'_>) {
        ret!(self.remove_running.is_some() || self.import_running());
        (self.remove_pending, self.remove_message) = (self.selected_entry().cloned(), None);
        cx.notify();
    }
    pub(super) fn start_remove_save(&mut self, cx: &mut Cx<'_>) {
        let e = some!(self.remove_pending.take());
        let sp = &self.saves_pane;
        let act = sp.backup_action().running() || sp.restore_action().running();
        let same = self.selected_entry().is_some_and(|s| s.path == e.path);
        ret!(self.remove_running.is_some() || self.import_running() || act || !same => cx.notify());
        let path = e.path.clone();
        (self.remove_running, self.remove_message) = (Some(path.clone()), None);
        // The Chat's conversations go with the save; its canonical path is read before it moves.
        let (cat, source) = (self.catalog_path.clone(), e.path.canonicalize());
        self.spawn_cx(cx, move || match saves::move_to_trash(&e) {
            Ok(()) => {
                let source = source
                    .unwrap_or_else(|_| path.clone())
                    .display()
                    .to_string();
                let gone =
                    Catalog::open(&cat).and_then(|c| c.delete_conversations_for_source(&source));
                let _ = gone.inspect_err(|e| eprintln!("[chat] conversations of {source}: {e}"));
                W::SaveRemoved { path }
            }
            Err(error) => W::SaveRemoveFailed { path, error },
        });
    }
}
