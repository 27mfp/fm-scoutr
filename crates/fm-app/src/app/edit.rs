//! Staged player edits, squad bulk presets, write gates, and journal undo.

use fm_core::patch::{self, ApplyReport, Field, Phase, Preset, PresetField, PresetOp};

use super::*;
use Worker as W;

pub(super) struct EditOutcome {
    pub(super) output: PathBuf,
    pub(super) journal: Option<PathBuf>,
    pub(super) edits: usize,
    pub(super) players: usize,
    pub(super) ms: f64,
}

pub(super) const WRITTEN_BEFORE_EDITING: &str = "The save was written after this snapshot. Update \
     the catalog before editing, so the staged values come from the file on disk.";

type EditRes = Res<EditOutcome>;

macro_rules! outcome {
    ($o:expr, $j:expr, $e:expr, $p:expr, $m:expr) => {
        EditOutcome {
            output: $o,
            journal: $j,
            edits: $e,
            players: $p,
            ms: $m,
        }
    };
}

pub(super) fn spawn_undo(
    tx: Sender<Worker>,
    j: PathBuf,
    out: &Path,
    done: impl FnOnce(EditRes) -> Worker + Send + 'static,
) {
    let dst = player_edit::edited_output_path(out, "undone");
    thread::spawn(move || {
        let t = Instant::now();
        let ok = |r: patch::UndoReport| outcome!(r.path, None, r.edits, 0, ms(t));
        let res = patch::undo(&j, &dst, false).map(ok);
        let _ = tx.send(done(res.map_err(|e| e.to_string())));
    });
}
pub(super) fn parse_bulk_op(tpl: PresetOp, raw: &str) -> Res<PresetOp> {
    let nn = || String::from("Enter a non-negative whole number.");
    match tpl {
        PresetOp::Set(_) => raw.parse().map(PresetOp::Set).map_err(|_| nn()),
        PresetOp::AtLeast(_) => raw.parse().map(PresetOp::AtLeast).map_err(|_| nn()),
        PresetOp::Add(_) => {
            let e = || String::from("Enter a whole number delta (e.g. 1 or -1).");
            raw.parse().map(PresetOp::Add).map_err(|_| e())
        }
    }
}

impl FmScoutr {
    fn edit_fail(&mut self, msg: impl Into<String>, cx: &mut Cx<'_>) {
        self.edit_error = Some(msg.into());
        cx.notify();
    }
    fn bulk_fail(&mut self, msg: impl Into<String>, cx: &mut Cx<'_>) {
        self.bulk_outcome = Some(Err(msg.into()));
        cx.notify();
    }
    fn written_since_snapshot(&self, e: &SaveEntry) -> bool {
        let snap = self.selected_snapshot();
        snap.is_some_and(|s| saves_list::written_since_import(e, s).is_some())
    }
    fn prepare_plan(&mut self, bulk: bool, ack: bool) -> Res<(PathBuf, PathBuf, PathBuf, bool)> {
        let e = self
            .selected_entry()
            .ok_or("Select a save before editing.")?;
        let no_id = "This save's identity could not be read, so it cannot be edited.";
        let info = e.info.as_ref().ok_or(no_id)?;
        if self.written_since_snapshot(e) {
            let tail = ["applying an edit", "a bulk edit"][bulk as usize];
            return Err(format!(
                "The save was written after this snapshot. Update the catalog before {tail}."
            ));
        }
        let allow = info.known_build || ack;
        if !allow {
            return Err(
                "This build has no registered layout. Confirm the borrowed-layout warning first."
                    .into(),
            );
        }
        let save = e.path.clone();
        if bulk {
            self.bulk_confirm_borrowed = false;
        }
        let suf = ["edited", "bulk edited"][bulk as usize];
        let out = player_edit::edited_output_path(&save, suf);
        let j = player_edit::journal_path(&self.catalog_path, &save);
        if let Some(p) = j.parent() {
            let mk = |e| format!("Couldn't create the journal folder: {e}");
            std::fs::create_dir_all(p).map_err(mk)?;
        }
        Ok((save, out, j, allow))
    }
    fn spawn_plan(
        &self,
        j: PathBuf,
        players: usize,
        target: EditTarget,
        write: impl FnOnce(&Path, &mut dyn FnMut(Phase)) -> fm_core::Result<ApplyReport>
        + Send
        + 'static,
        done: impl FnOnce(EditRes) -> Worker + Send + 'static,
    ) {
        self.spawn_tx(move |tx| {
            let t = Instant::now();
            let mut cb = |phase| {
                let target = target.clone();
                drop(tx.send(W::EditPhase { target, phase }));
            };
            let ok = |r: ApplyReport| {
                let n = r.edits.iter().filter(|e| e.changed).count();
                outcome!(r.output, Some(j.clone()), n, players, ms(t))
            };
            let res = write(&j, &mut cb).map(ok).map_err(|e| e.to_string());
            let _ = tx.send(done(res));
        });
    }
    fn open_player_edit(
        &mut self,
        uid: u32,
        name: String,
        json: &str,
        reset: bool,
        cx: &mut Cx<'_>,
    ) {
        self.edit_error = None;
        if let Some(reason) = self.player_edit_refusal() {
            return self.edit_fail(reason, cx);
        }
        let save = self.selected_entry().unwrap().path.clone();
        match PlayerEdit::from_profile(uid, save, name, json) {
            Ok(edit) => {
                self.player_edit = Some(edit);
                let _ = reset.then(|| self.player_profile_section = ProfileSection::default());
            }
            Err(e) => self.edit_error = Some(e),
        }
        cx.notify();
    }
    pub(super) fn start_player_edit(&mut self, cx: &mut Cx<'_>) {
        self.edit_error = None;
        let p = some!(&self.player_profile);
        let PlayerProfileLoad::Ready(json) = &p.detail else {
            let m = "The full profile is still loading; edit after it arrives.";
            return self.edit_fail(m, cx);
        };
        let (uid, name, json) = (p.row.uid as u32, p.row.name.clone(), json.clone());
        self.open_player_edit(uid, name, &json, true, cx);
    }
    pub(super) fn player_edit_refusal(&self) -> Option<&'static str> {
        match self.selected_entry() {
            None => Some("Select a save before editing."),
            Some(e) if self.written_since_snapshot(e) => Some(WRITTEN_BEFORE_EDITING),
            Some(_) => None,
        }
    }
    pub(super) fn start_player_edit_apply(&mut self, cx: &mut Cx<'_>) {
        self.edit_error = None;
        let ed = some!(&self.player_edit);
        let busy = matches!(ed.status, EditStatus::Applying | EditStatus::Undoing);
        ret!(busy);
        let edits = match ed.edits() {
            Ok(es) if !es.is_empty() => es,
            Ok(_) => return self.edit_fail("No field has been changed yet.", cx),
            Err(e) => return self.edit_fail(e, cx),
        };
        let (uid, ack) = (ed.uid, ed.confirm_borrowed);
        let (save, out, j, allow) = match self.prepare_plan(false, ack) {
            Ok(p) => p,
            Err(e) => return self.edit_fail(e, cx),
        };
        if let Some(e) = &mut self.player_edit {
            e.status = EditStatus::Applying;
        }
        self.player_edit_phase = None;
        let wr = move |j: &Path, cb: &mut dyn FnMut(Phase)| {
            patch::apply_with_progress(&save, &out, &edits, false, Some(j), allow, cb)
        };
        let done = move |r| W::PlayerEdit(uid, false, r);
        self.spawn_plan(j, 1, EditTarget::Player(uid), wr, done);
        cx.notify();
    }
    pub(crate) fn player_edit_phase_line(&self) -> Option<String> {
        let e = self.player_edit.as_ref()?;
        let p = self.player_edit_phase.filter(|(u, _)| *u == e.uid);
        matches!(e.status, EditStatus::Applying).then(|| squad_view::phase_line(p.map(|(_, p)| p)))
    }
    pub(super) fn start_player_edit_undo(&mut self, cx: &mut Cx<'_>) {
        let ed = some!(&self.player_edit);
        let EditStatus::Applied {
            output, journal, ..
        } = &ed.status
        else {
            return;
        };
        let Some(j) = journal.clone() else {
            return self.edit_fail("This edit has no journal to undo.", cx);
        };
        let (uid, out) = (ed.uid, output.clone());
        if let Some(e) = &mut self.player_edit {
            e.status = EditStatus::Undoing;
        }
        let done = move |r| W::PlayerEdit(uid, true, r);
        spawn_undo(self.sender.clone(), j, &out, done);
        cx.notify();
    }
    pub(super) fn start_squad_player_edit(&mut self, u: u32, n: String, j: &str, cx: &mut Cx<'_>) {
        self.open_player_edit(u, n, j, false, cx);
    }
    pub(super) fn stage_custom_bulk_preset(&mut self, cx: &mut Cx<'_>) {
        self.bulk_outcome = None;
        let raw = inp_trim(&self.custom_bulk_value, cx);
        let Some(field) = Field::named(self.custom_bulk_field) else {
            return self.bulk_fail(format!("Unknown field {:?}.", self.custom_bulk_field), cx);
        };
        let op = match parse_bulk_op(self.custom_bulk_op, &raw) {
            Ok(op) => op,
            Err(e) => return self.bulk_fail(e, cx),
        };
        let lbl = match op {
            PresetOp::Set(v) => format!("= {v}"),
            PresetOp::AtLeast(v) => format!(">= {v}"),
            PresetOp::Add(v) => format!("{}{v}", ["", "+"][(v >= 0) as usize]),
        };
        let name = format!("Custom: {} {lbl}", labels::label(self.custom_bulk_field));
        let fields = vec![PresetField { field, op }];
        let preset = Preset {
            name: name.clone(),
            fields,
        };
        (self.custom_bulk_preset, self.bulk_pending) = (Some(preset), Some(name));
        cx.notify();
    }
    pub(super) fn ask_bulk_preset(&mut self, name: String, cx: &mut Cx<'_>) {
        (self.custom_bulk_preset, self.bulk_pending) = (None, Some(name));
        self.bulk_outcome = None;
        cx.notify();
    }
    pub(super) fn start_bulk_apply(&mut self, cx: &mut Cx<'_>) {
        let name = some!(self.bulk_pending.clone());
        let ft = self.bulk_first_team_only;
        let ok = |r: &&squad_view::SquadRow| !ft || r.cells.get(6).is_some_and(|s| s == "0");
        let rows = self.squad.rows().iter().filter(ok);
        let mut uids: Vec<_> = rows.map(|r| r.uid as u32).collect();
        uids.sort_unstable();
        uids.dedup();
        ret!(uids.is_empty() => self.bulk_fail("No players are in the chosen squad scope.", cx));
        let cp = self.custom_bulk_preset.as_ref().filter(|p| p.name == name);
        let bi = || {
            patch::builtin_presets()
                .into_iter()
                .find(|p| p.name == name)
        };
        let Some(preset) = cp.cloned().or_else(bi) else {
            return self.bulk_fail(format!("Unknown preset {name:?}."), cx);
        };
        let ack = self.bulk_confirm_borrowed;
        let (save, out, j, allow) = match self.prepare_plan(true, ack) {
            Ok(p) => p,
            Err(e) => return self.bulk_fail(e, cx),
        };
        (self.bulk_pending, self.bulk_running, self.bulk_phase) = (None, true, None);
        (self.bulk_outcome, self.bulk_save) = (None, Some(save.clone()));
        let (n, tgt, s2) = (uids.len(), EditTarget::Bulk(save.clone()), save.clone());
        let wr = move |j: &Path, cb: &mut dyn FnMut(Phase)| {
            let f = patch::apply_preset_with_progress;
            f(&save, &out, &uids, &preset, false, Some(j), allow, cb)
        };
        self.spawn_plan(j, n, tgt, wr, move |r| W::BulkEdit(s2, false, r));
        cx.notify();
    }
    pub(super) fn start_bulk_undo(&mut self, cx: &mut Cx<'_>) {
        let Some(Ok(r)) = &self.bulk_outcome else {
            return;
        };
        let j = some!(r.journal.clone());
        let out = r.output.clone();
        let save = self.bulk_save.clone().unwrap_or_else(|| out.clone());
        self.bulk_running = true;
        let done = move |r| W::BulkEdit(save, true, r);
        spawn_undo(self.sender.clone(), j, &out, done);
        cx.notify();
    }
}
