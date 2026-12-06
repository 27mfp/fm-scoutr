//! The window's two writes — a staged player edit and a squad preset — and their undo.
//!
//! Both run the same checks through [`FmScoutr::edit_source`] and
//! [`FmScoutr::prepare_edit`], then hand an [`EditPlan`] to a worker.

use super::*;

/// What a worker reports after writing a verified copy, for an edit or for its undo.
pub(super) struct EditOutcome {
    pub(super) output: PathBuf,
    /// The journal the write recorded; an undo records none, so it offers no further undo.
    pub(super) journal: Option<PathBuf>,
    /// The fields the write changed.
    pub(super) edits: usize,
    /// The players the write covered: one for a player edit, the scope for a preset, none for
    /// an undo.
    pub(super) players: usize,
    pub(super) ms: f64,
}

/// Which of the window's two writes is being prepared: it names the copy and words the refusal
/// of a save that moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditKind {
    Player,
    Preset,
}

impl EditKind {
    /// The word in the copy's name, `<save> (<suffix> <stamp>).fm`.
    pub(super) fn output_suffix(self) -> &'static str {
        match self {
            EditKind::Player => "edited",
            EditKind::Preset => "bulk edited",
        }
    }

    pub(super) fn written_since_snapshot(self) -> &'static str {
        match self {
            EditKind::Player => {
                "The save was written after this snapshot. Update the catalog before applying an edit."
            }
            EditKind::Preset => {
                "The save was written after this snapshot. Update the catalog before a bulk edit."
            }
        }
    }
}

pub(super) const NO_SAVE_SELECTED: &str = "Select a save before editing.";
pub(super) const WRITTEN_BEFORE_EDITING: &str = "The save was written after this snapshot. Update \
     the catalog before editing, so the staged values come from the file on disk.";
pub(super) const IDENTITY_UNREAD: &str =
    "This save's identity could not be read, so it cannot be edited.";
pub(super) const BORROWED_UNACKNOWLEDGED: &str =
    "This build has no registered layout. Confirm the borrowed-layout warning first.";

/// The selected save, accepted as the source of a write: its identity was read, and it has not
/// been written since the snapshot the staged values came from.
pub(super) struct EditSource {
    pub(super) save: PathBuf,
    pub(super) known_build: bool,
}

impl EditSource {
    /// The **write gate**: a build with a registered layout passes, and a **borrowed layout**
    /// passes only once the reader has acknowledged it for this write.
    pub(super) fn passes_write_gate(&self, borrowed_acknowledged: bool) -> bool {
        self.known_build || borrowed_acknowledged
    }
}

/// Everything a write needs once the window's checks have passed: the source, the new copy
/// beside it, and a journal path whose folder exists.
pub(super) struct EditPlan {
    pub(super) save: PathBuf,
    pub(super) output: PathBuf,
    pub(super) journal: PathBuf,
    /// The write gate's answer, handed to the writer as its `allow_borrowed_layout`.
    pub(super) allow_borrowed_layout: bool,
}

impl EditPlan {
    /// Run `write` on a worker, timed, and send its verified copy back through `done`.
    pub(super) fn spawn(
        self,
        sender: Sender<Worker>,
        players: usize,
        write: impl FnOnce(&EditPlan) -> fm_core::Result<fm_core::patch::ApplyReport> + Send + 'static,
        done: impl FnOnce(Result<EditOutcome, String>) -> Worker + Send + 'static,
    ) {
        thread::spawn(move || {
            let started = Instant::now();
            let result = write(&self)
                .map(|report| EditOutcome {
                    output: report.output,
                    journal: Some(self.journal),
                    edits: report.edits.iter().filter(|edit| edit.changed).count(),
                    players,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(done(result));
        });
    }
}

/// Write a restored copy of `output` beside it from `journal`, on a worker, timed, and send it
/// back through `done`.
pub(super) fn spawn_undo(
    sender: Sender<Worker>,
    journal: PathBuf,
    output: &Path,
    done: impl FnOnce(Result<EditOutcome, String>) -> Worker + Send + 'static,
) {
    let undo_out = player_edit::edited_output_path(output, "undone");
    thread::spawn(move || {
        let started = Instant::now();
        let result = fm_core::patch::undo(&journal, &undo_out, false)
            .map(|report| EditOutcome {
                output: report.path,
                journal: None,
                edits: report.edits,
                players: 0,
                ms: started.elapsed().as_secs_f64() * 1000.0,
            })
            .map_err(|error| error.to_string());
        let _ = sender.send(done(result));
    });
}

impl FmScoutr {
    /// Open the staged editor for the player whose profile drawer is showing.
    pub(super) fn start_player_edit(&mut self, cx: &mut Context<Self>) {
        self.edit_error = None;
        let Some(profile) = self.player_profile.as_ref() else {
            return;
        };
        let PlayerProfileLoad::Ready(json) = &profile.detail else {
            self.edit_error = Some(String::from(
                "The full profile is still loading; edit after it arrives.",
            ));
            cx.notify();
            return;
        };
        let Some(entry) = self.selected_entry() else {
            self.edit_error = Some(String::from(NO_SAVE_SELECTED));
            cx.notify();
            return;
        };
        if self.written_since_snapshot(entry) {
            self.edit_error = Some(String::from(WRITTEN_BEFORE_EDITING));
            cx.notify();
            return;
        }
        match PlayerEdit::from_profile(
            profile.row.uid as u32,
            entry.path.clone(),
            profile.row.name.clone(),
            json,
        ) {
            Ok(edit) => {
                self.player_edit = Some(edit);
                self.player_profile_section = ProfileSection::default();
            }
            Err(error) => self.edit_error = Some(error),
        }
        cx.notify();
    }

    /// Why the drawer's **Edit** cannot open, known before the click: no save is selected, or
    /// the save was written after its snapshot. The button is disabled and says so.
    pub(super) fn player_edit_refusal(&self) -> Option<&'static str> {
        match self.selected_entry() {
            None => Some(NO_SAVE_SELECTED),
            Some(entry) if self.written_since_snapshot(entry) => Some(WRITTEN_BEFORE_EDITING),
            Some(_) => None,
        }
    }

    /// Whether the selected save was written after the snapshot its rows came from, which is
    /// what makes staged values stale.
    pub(super) fn written_since_snapshot(&self, entry: &SaveEntry) -> bool {
        self.selected_snapshot()
            .is_some_and(|snapshot| saves_list::written_since_import(entry, snapshot).is_some())
    }

    /// The selected save as the source of a write, or the reason it cannot be one: no save is
    /// selected, its identity was not read, or it was written since its snapshot.
    pub(super) fn edit_source(&self, kind: EditKind) -> Result<EditSource, String> {
        let entry = self
            .selected_entry()
            .ok_or_else(|| String::from(NO_SAVE_SELECTED))?;
        let info = entry
            .info
            .as_ref()
            .ok_or_else(|| String::from(IDENTITY_UNREAD))?;
        if self.written_since_snapshot(entry) {
            return Err(String::from(kind.written_since_snapshot()));
        }
        Ok(EditSource {
            save: entry.path.clone(),
            known_build: info.known_build,
        })
    }

    /// Pass `source` through the write gate and name the copy and journal the write produces,
    /// creating the journal's folder beside the catalog.
    pub(super) fn prepare_edit(
        &self,
        source: EditSource,
        kind: EditKind,
        borrowed_acknowledged: bool,
    ) -> Result<EditPlan, String> {
        let allow_borrowed_layout = source.passes_write_gate(borrowed_acknowledged);
        if !allow_borrowed_layout {
            return Err(String::from(BORROWED_UNACKNOWLEDGED));
        }
        let output = player_edit::edited_output_path(&source.save, kind.output_suffix());
        let journal = player_edit::journal_path(&self.catalog_path, &source.save);
        if let Some(parent) = journal.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            return Err(format!("Couldn't create the journal folder: {error}"));
        }
        Ok(EditPlan {
            save: source.save,
            output,
            journal,
            allow_borrowed_layout,
        })
    }

    /// Write the staged values into a new save copy and a journal, on a worker.
    pub(super) fn start_player_edit_apply(&mut self, cx: &mut Context<Self>) {
        self.edit_error = None;
        let Some(edit) = self.player_edit.as_ref() else {
            return;
        };
        if matches!(edit.status, EditStatus::Applying | EditStatus::Undoing) {
            return;
        }
        let edits = match edit.edits() {
            Ok(edits) if !edits.is_empty() => edits,
            Ok(_) => {
                self.edit_error = Some(String::from("No field has been changed yet."));
                cx.notify();
                return;
            }
            Err(error) => {
                self.edit_error = Some(error);
                cx.notify();
                return;
            }
        };
        let (uid, acknowledged) = (edit.uid, edit.confirm_borrowed);
        let plan = match self
            .edit_source(EditKind::Player)
            .and_then(|source| self.prepare_edit(source, EditKind::Player, acknowledged))
        {
            Ok(plan) => plan,
            Err(error) => {
                self.edit_error = Some(error);
                cx.notify();
                return;
            }
        };
        if let Some(edit) = self.player_edit.as_mut() {
            edit.status = EditStatus::Applying;
        }
        self.player_edit_phase = None;
        let phases = self.sender.clone();
        plan.spawn(
            self.sender.clone(),
            1,
            move |plan| {
                fm_core::patch::apply_with_progress(
                    &plan.save,
                    &plan.output,
                    &edits,
                    false,
                    Some(&plan.journal),
                    plan.allow_borrowed_layout,
                    &mut |phase| {
                        let target = EditTarget::Player(uid);
                        let _ = phases.send(Worker::EditPhase { target, phase });
                    },
                )
            },
            move |result| Worker::PlayerEditApplied { uid, result },
        );
        cx.notify();
    }

    /// The step a running player edit has reached, as a line for the edit panel, or `None` when
    /// no edit of the open player is being applied.
    pub(crate) fn player_edit_phase_line(&self) -> Option<String> {
        let edit = self.player_edit.as_ref()?;
        if !matches!(edit.status, EditStatus::Applying) {
            return None;
        }
        let phase = self
            .player_edit_phase
            .filter(|(uid, _)| *uid == edit.uid)
            .map(|(_, phase)| phase);
        Some(squad_view::phase_line(phase))
    }

    /// Reverse the last applied player edit through its journal.
    pub(super) fn start_player_edit_undo(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.player_edit.as_ref() else {
            return;
        };
        let EditStatus::Applied {
            output, journal, ..
        } = &edit.status
        else {
            return;
        };
        let Some(journal) = journal.clone() else {
            self.edit_error = Some(String::from("This edit has no journal to undo."));
            cx.notify();
            return;
        };
        let (uid, output) = (edit.uid, output.clone());
        if let Some(edit) = self.player_edit.as_mut() {
            edit.status = EditStatus::Undoing;
        }
        spawn_undo(self.sender.clone(), journal, &output, move |result| {
            Worker::PlayerEditUndone { uid, result }
        });
        cx.notify();
    }

    /// Open the staged editor for a squad player directly from the Squad tab's decoded JSON.
    pub(super) fn start_squad_player_edit(
        &mut self,
        uid: u32,
        name: String,
        json: &str,
        cx: &mut Context<Self>,
    ) {
        self.edit_error = None;
        let Some(entry) = self.selected_entry() else {
            self.edit_error = Some(String::from(NO_SAVE_SELECTED));
            cx.notify();
            return;
        };
        if self.written_since_snapshot(entry) {
            self.edit_error = Some(String::from(WRITTEN_BEFORE_EDITING));
            cx.notify();
            return;
        }
        match PlayerEdit::from_profile(uid, entry.path.clone(), name, json) {
            Ok(edit) => {
                self.player_edit = Some(edit);
            }
            Err(error) => self.edit_error = Some(error),
        }
        cx.notify();
    }

    /// Stage a user-defined custom bulk preset for confirmation in the Squad tab.
    pub(super) fn stage_custom_bulk_preset(&mut self, cx: &mut Context<Self>) {
        self.bulk_outcome = None;
        let raw = self.custom_bulk_value.read(cx).value().trim().to_owned();
        let Some(field) = fm_core::patch::Field::named(self.custom_bulk_field) else {
            self.bulk_outcome = Some(Err(format!("Unknown field {:?}.", self.custom_bulk_field)));
            cx.notify();
            return;
        };
        let op = match self.custom_bulk_op {
            fm_core::patch::PresetOp::Set(_) => match raw.parse::<u32>() {
                Ok(v) => fm_core::patch::PresetOp::Set(v),
                Err(_) => {
                    self.bulk_outcome =
                        Some(Err(String::from("Enter a non-negative whole number.")));
                    cx.notify();
                    return;
                }
            },
            fm_core::patch::PresetOp::AtLeast(_) => match raw.parse::<u32>() {
                Ok(v) => fm_core::patch::PresetOp::AtLeast(v),
                Err(_) => {
                    self.bulk_outcome =
                        Some(Err(String::from("Enter a non-negative whole number.")));
                    cx.notify();
                    return;
                }
            },
            fm_core::patch::PresetOp::Add(_) => match raw.parse::<i32>() {
                Ok(v) => fm_core::patch::PresetOp::Add(v),
                Err(_) => {
                    self.bulk_outcome = Some(Err(String::from(
                        "Enter a whole number delta (e.g. 1 or -1).",
                    )));
                    cx.notify();
                    return;
                }
            },
        };
        let op_label = match op {
            fm_core::patch::PresetOp::Set(v) => format!("= {v}"),
            fm_core::patch::PresetOp::AtLeast(v) => format!(">= {v}"),
            fm_core::patch::PresetOp::Add(v) => {
                if v >= 0 {
                    format!("+{v}")
                } else {
                    format!("{v}")
                }
            }
        };
        let name = format!(
            "Custom: {} {op_label}",
            labels::label(self.custom_bulk_field)
        );
        self.custom_bulk_preset = Some(fm_core::patch::Preset {
            name: name.clone(),
            fields: vec![fm_core::patch::PresetField { field, op }],
        });
        self.bulk_pending = Some(name);
        cx.notify();
    }

    /// Stage the confirmation of one built-in squad preset.
    pub(super) fn ask_bulk_preset(&mut self, name: String, cx: &mut Context<Self>) {
        self.custom_bulk_preset = None;
        self.bulk_pending = Some(name);
        self.bulk_outcome = None;
        cx.notify();
    }

    /// Apply the pending preset to every player in the squad on a worker.
    pub(super) fn start_bulk_apply(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.bulk_pending.clone() else {
            return;
        };
        let source = match self.edit_source(EditKind::Preset) {
            Ok(source) => source,
            Err(error) => {
                self.bulk_outcome = Some(Err(error));
                cx.notify();
                return;
            }
        };
        let mut uids: Vec<u32> = self
            .squad
            .rows()
            .iter()
            .filter(|row| {
                !self.bulk_first_team_only || row.cells.get(6).is_some_and(|slot| slot == "0")
            })
            .map(|row| row.uid as u32)
            .collect();
        uids.sort_unstable();
        uids.dedup();
        if uids.is_empty() {
            self.bulk_outcome = Some(Err(String::from(
                "No players are in the chosen squad scope.",
            )));
            cx.notify();
            return;
        }
        let preset = self
            .custom_bulk_preset
            .as_ref()
            .filter(|preset| preset.name == name)
            .cloned()
            .or_else(|| {
                fm_core::patch::builtin_presets()
                    .into_iter()
                    .find(|preset| preset.name == name)
            });
        let Some(preset) = preset else {
            self.bulk_outcome = Some(Err(format!("Unknown preset {name:?}.")));
            cx.notify();
            return;
        };
        // The acknowledgement covers this action, not the session: the next preset asks again,
        // even on the same selection.
        let acknowledged = std::mem::take(&mut self.bulk_confirm_borrowed);
        let plan = match self.prepare_edit(source, EditKind::Preset, acknowledged) {
            Ok(plan) => plan,
            Err(error) => {
                self.bulk_outcome = Some(Err(error));
                cx.notify();
                return;
            }
        };
        self.bulk_pending = None;
        self.bulk_running = true;
        self.bulk_phase = None;
        self.bulk_outcome = None;
        self.bulk_save = Some(plan.save.clone());
        let save = plan.save.clone();
        let phases = (self.sender.clone(), save.clone());
        plan.spawn(
            self.sender.clone(),
            uids.len(),
            move |plan| {
                fm_core::patch::apply_preset_with_progress(
                    &plan.save,
                    &plan.output,
                    &uids,
                    &preset,
                    false,
                    Some(&plan.journal),
                    plan.allow_borrowed_layout,
                    &mut |phase| {
                        let target = EditTarget::Bulk(phases.1.clone());
                        let _ = phases.0.send(Worker::EditPhase { target, phase });
                    },
                )
            },
            move |result| Worker::BulkApplied { save, result },
        );
        cx.notify();
    }

    /// Reverse the last bulk edit through its journal.
    pub(super) fn start_bulk_undo(&mut self, cx: &mut Context<Self>) {
        let Some(Ok(report)) = &self.bulk_outcome else {
            return;
        };
        let Some(journal) = report.journal.clone() else {
            return;
        };
        let output = report.output.clone();
        let save = self.bulk_save.clone().unwrap_or_else(|| output.clone());
        self.bulk_running = true;
        spawn_undo(self.sender.clone(), journal, &output, move |result| {
            Worker::BulkUndone { save, result }
        });
        cx.notify();
    }
}
