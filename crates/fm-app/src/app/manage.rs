//! Live game & career management orchestration inside `FmScoutr`.
//!
//! All calls run on worker threads via `fm_mcp::engine` directly in-process (no MCP server or
//! stdio transport) so the window never blocks while talking to the game bridge or reading saves.

use super::*;
use crate::manage_view::{ActionRun, ManageTab};
use fm_mcp::engine::{self, ParamKind};
use fm_mcp::fog::{self, FogOfWar};
use serde_json::{Map, Value, json};

/// Apply bridge address and fog-of-war settings at window startup without clearing an existing
/// runtime override when the saved preference is blank.
pub(super) fn apply_initial_engine_preferences(prefs: &Preferences) {
    let trimmed = prefs.bridge_addr.trim();
    if !trimmed.is_empty() {
        fm_mcp::game::bridge::set_addr_override(Some(trimmed.to_owned()));
    }
    if prefs.fog_of_war {
        fog::set(FogOfWar::On);
    } else if fog::get() == FogOfWar::Unset {
        fog::set(FogOfWar::Off);
    }
}

/// Apply bridge address and fog-of-war settings after an explicit Settings change.
pub(super) fn sync_engine_preferences(prefs: &Preferences) {
    let addr = if prefs.bridge_addr.trim().is_empty() {
        None
    } else {
        Some(prefs.bridge_addr.trim().to_owned())
    };
    fm_mcp::game::bridge::set_addr_override(addr);
    fog::set(if prefs.fog_of_war {
        FogOfWar::On
    } else {
        FogOfWar::Off
    });
}

impl FmScoutr {
    /// Probe the live game bridge (`game_state`) on a worker thread.
    pub(super) fn probe_live_game(&mut self, cx: &mut Context<Self>) {
        if self.manage.probing_live {
            return;
        }
        self.manage.probing_live = true;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let snapshot = engine::probe_live();
            let _ = sender.send(Worker::LiveProbed(snapshot));
        });
        cx.notify();
    }

    /// Run bridge/plugin installation doctor checks on a worker thread.
    pub(super) fn start_bridge_doctor(&mut self, cx: &mut Context<Self>) {
        if self.manage.doctor_running {
            return;
        }
        self.manage.doctor_running = true;
        let saves_count = self.saves.len();
        let newest = self.saves.first().map(|s| s.file_name.clone());
        let sender = self.sender.clone();
        thread::spawn(move || {
            let checks = engine::run_doctor(saves_count, newest);
            let _ = sender.send(Worker::DoctorDone(checks));
        });
        cx.notify();
    }

    /// Preview or install BepInEx + FmAgent plugin directly from Settings (no CLI required).
    pub(super) fn start_bridge_setup(&mut self, dry_run: bool, cx: &mut Context<Self>) {
        if self.manage.setup_running {
            return;
        }
        self.manage.setup_running = true;
        self.manage.setup_outcome = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let machine = fm_mcp::setup::Machine::from_env(None);
            let game_state = machine
                .find_game()
                .map(|dir| fm_mcp::setup::game_state(&dir))
                .unwrap_or(fm_mcp::setup::GameState::Unknown);
            let exe = std::env::current_exe().ok();
            let options = fm_mcp::setup::SetupOptions {
                dry_run,
                plugin: None,
                bepinex_zip: None,
                reinstall_bepinex: false,
                skip_skill: true,
                force_skill: false,
                game_closed: false,
            };
            let result = fm_mcp::setup::setup(&machine, &options, exe.as_deref(), game_state);
            let _ = sender.send(Worker::SetupDone { dry_run, result });
        });
        cx.notify();
    }

    /// Open the Manage workspace directly (works even before selecting a save).
    pub(super) fn open_manage_view(&mut self, cx: &mut Context<Self>) {
        self.show_settings = false;
        self.set_view(View::Manage, cx);
    }

    /// Switch domain tab inside Manage and keep the action form synced to an action in that tab.
    pub(super) fn select_manage_tab(
        &mut self,
        tab: ManageTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manage.tab = tab;
        if let Some(domain) = tab.domain() {
            let current_matches = self
                .manage
                .form
                .as_ref()
                .is_some_and(|form| form.spec.domain == domain);
            if !current_matches
                && let Some(first) = self
                    .manage
                    .catalog
                    .iter()
                    .find(|spec| spec.domain == domain)
                    .map(|spec| spec.name)
            {
                self.manage.select_action(first, None);
                self.rebuild_manage_param_inputs(window, cx);
            }
        }
        cx.notify();
    }

    /// Select an action in the Manage workbench and rebuild its GPUI form inputs.
    pub(super) fn select_manage_action(
        &mut self,
        name: &str,
        prefill: Option<&Value>,
        switch_domain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ok = if switch_domain {
            self.manage.open_action_in_domain(name, prefill)
        } else {
            self.manage.select_action(name, prefill)
        };
        if ok {
            self.rebuild_manage_param_inputs(window, cx);
        }
        cx.notify();
    }

    /// Rebuild the GPUI `InputState` entities for the currently selected action's parameters.
    pub(super) fn rebuild_manage_param_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manage_param_inputs.clear();
        self.manage_param_subscriptions.clear();
        self.manage_struct_inputs.clear();
        self.manage_raw_json_params.clear();
        let Some(form) = self.manage.form.as_ref() else {
            return;
        };
        let action_name = form.spec.name;
        let input_schema = form.spec.input_schema.clone();
        let params = form.spec.params.clone();
        let existing = form.text_values.clone();
        for param in params {
            if matches!(param.kind, ParamKind::Boolean | ParamKind::Enum(_)) {
                continue;
            }
            if matches!(param.kind, ParamKind::Json) {
                let pschema = manage_forms::param_schema(&input_schema, &param.name);
                let skind = manage_forms::structured_kind(action_name, &param.name, pschema);
                match skind {
                    manage_forms::StructuredKind::StringList => {
                        let key_in = cx.new(|cx| {
                            InputState::new(window, cx)
                                .placeholder(format!("Add {} item…", param.name.replace('_', " ")))
                        });
                        let val_in = cx.new(|cx| InputState::new(window, cx).placeholder(""));
                        self.manage_struct_inputs
                            .insert(param.name.clone(), (key_in, val_in));
                    }
                    manage_forms::StructuredKind::IntList => {
                        let key_in = cx.new(|cx| {
                            InputState::new(window, cx).placeholder("Add integer (e.g. 1)…")
                        });
                        let val_in = cx.new(|cx| InputState::new(window, cx).placeholder(""));
                        self.manage_struct_inputs
                            .insert(param.name.clone(), (key_in, val_in));
                    }
                    manage_forms::StructuredKind::KeyValueList {
                        key_label,
                        val_label,
                        ..
                    } => {
                        let key_in =
                            cx.new(|cx| InputState::new(window, cx).placeholder(key_label));
                        let val_in =
                            cx.new(|cx| InputState::new(window, cx).placeholder(val_label));
                        self.manage_struct_inputs
                            .insert(param.name.clone(), (key_in, val_in));
                    }
                    manage_forms::StructuredKind::RawJson => {}
                }
            }
            let placeholder = match &param.kind {
                ParamKind::Integer { minimum, maximum } => match (minimum, maximum) {
                    (Some(min), Some(max)) => format!("{min}..={max}"),
                    (Some(min), None) => format!(">= {min}"),
                    _ => String::from("integer"),
                },
                ParamKind::Number => String::from("number"),
                ParamKind::Json => String::from("JSON value (e.g. [...] or {...})"),
                ParamKind::String => param
                    .default
                    .as_ref()
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Enter {}", param.name.replace('_', " "))),
                ParamKind::Boolean | ParamKind::Enum(_) => String::new(),
            };
            let initial = existing.get(&param.name).cloned().unwrap_or_default();
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                if !initial.is_empty() {
                    state.set_value(initial, window, cx);
                }
                state
            });
            let param_name = param.name.clone();
            let sub = cx.subscribe(
                &input,
                move |this, entity, event: &gpui_component::input::InputEvent, cx| {
                    if matches!(event, gpui_component::input::InputEvent::Change) {
                        let text = entity.read(cx).value().to_string();
                        if let Some(form) = this.manage.form.as_mut() {
                            form.set_text(&param_name, text);
                        }
                        cx.notify();
                    }
                },
            );
            self.manage_param_inputs.insert(param.name, input);
            self.manage_param_subscriptions.push(sub);
        }
    }

    /// Append one structured item (string, integer, or key/value entry) to a `ParamKind::Json`
    /// form parameter and keep its underlying raw JSON input in sync.
    pub(super) fn add_structured_param_item(
        &mut self,
        param_name: &str,
        kind: manage_forms::StructuredKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((key_in, val_in)) = self.manage_struct_inputs.get(param_name).cloned() else {
            return;
        };
        let key_text = key_in.read(cx).value().trim().to_owned();
        let val_text = val_in.read(cx).value().trim().to_owned();
        if key_text.is_empty() {
            return;
        }
        let current = self
            .manage
            .form
            .as_ref()
            .and_then(|f| f.text_values.get(param_name))
            .cloned()
            .unwrap_or_default();
        let encoded = match kind {
            manage_forms::StructuredKind::StringList => {
                let mut items = manage_forms::parse_string_list(&current);
                items.push(key_text);
                manage_forms::encode_string_list(&items)
            }
            manage_forms::StructuredKind::IntList => {
                let Ok(n) = key_text.parse::<i64>() else {
                    if let Some(form) = self.manage.form.as_mut() {
                        form.validation_error =
                            Some(format!("{param_name}: '{key_text}' must be an integer."));
                    }
                    cx.notify();
                    return;
                };
                let mut items = manage_forms::parse_int_list(&current);
                items.push(n);
                manage_forms::encode_int_list(&items)
            }
            manage_forms::StructuredKind::KeyValueList { .. } => {
                let mut entries = manage_forms::parse_entries(&current, param_name);
                entries.push(manage_forms::TermEntry::new(key_text, val_text));
                manage_forms::encode_entries(&entries, param_name)
            }
            manage_forms::StructuredKind::RawJson => return,
        };
        if let Some(form) = self.manage.form.as_mut() {
            form.set_text(param_name, encoded.clone());
            form.validation_error = None;
        }
        if let Some(raw_in) = self.manage_param_inputs.get(param_name) {
            raw_in.update(cx, |s, cx| s.set_value(encoded, window, cx));
        }
        key_in.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        val_in.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        cx.notify();
    }

    /// Remove item `index` from a structured `ParamKind::Json` form parameter.
    pub(super) fn remove_structured_param_item(
        &mut self,
        param_name: &str,
        kind: manage_forms::StructuredKind,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .manage
            .form
            .as_ref()
            .and_then(|f| f.text_values.get(param_name))
            .cloned()
            .unwrap_or_default();
        let encoded = match kind {
            manage_forms::StructuredKind::StringList => {
                let mut items = manage_forms::parse_string_list(&current);
                if index < items.len() {
                    items.remove(index);
                }
                manage_forms::encode_string_list(&items)
            }
            manage_forms::StructuredKind::IntList => {
                let mut items = manage_forms::parse_int_list(&current);
                if index < items.len() {
                    items.remove(index);
                }
                manage_forms::encode_int_list(&items)
            }
            manage_forms::StructuredKind::KeyValueList { .. } => {
                let mut entries = manage_forms::parse_entries(&current, param_name);
                if index < entries.len() {
                    entries.remove(index);
                }
                manage_forms::encode_entries(&entries, param_name)
            }
            manage_forms::StructuredKind::RawJson => return,
        };
        if let Some(form) = self.manage.form.as_mut() {
            form.set_text(param_name, encoded.clone());
        }
        if let Some(raw_in) = self.manage_param_inputs.get(param_name) {
            raw_in.update(cx, |s, cx| s.set_value(encoded, window, cx));
        }
        cx.notify();
    }

    /// Cancel waiting on the currently running Manage action so the UI unblocks immediately.
    pub(super) fn cancel_running_manage_action(&mut self, cx: &mut Context<Self>) {
        if self.manage.running_action.take().is_some() {
            self.manage_active_run_id = None;
            if let Some(form) = self.manage.form.as_mut() {
                form.validation_error =
                    Some(String::from("Cancelled waiting for live action response."));
            }
            cx.notify();
        }
    }

    /// Execute any engine action on a worker thread and report its structured [`ActionRun`].
    pub(super) fn run_manage_action(
        &mut self,
        name: &str,
        arguments: Value,
        applied: bool,
        cx: &mut Context<Self>,
    ) {
        if self.manage.running_action.is_some() {
            return;
        }
        let title = self
            .manage
            .catalog
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.title.to_owned())
            .unwrap_or_else(|| name.to_owned());
        let id = self.manage.take_run_id();
        self.manage_active_run_id = Some(id);
        self.manage.running_action = Some(title.clone());
        let action_name = name.to_owned();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let result = engine::execute(&action_name, &arguments);
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            let run =
                ActionRun::from_result(id, action_name, title, arguments, applied, ms, result);
            let _ = sender.send(Worker::ManageActionDone(run));
        });
        cx.notify();
    }

    /// Validate and run the currently open action form (`apply = false` previews; `apply = true` executes).
    pub(super) fn submit_manage_form(&mut self, apply: bool, cx: &mut Context<Self>) {
        let planned = self.manage.current_planned_count();
        let built = match self.manage.form.as_ref() {
            Some(form) => {
                let name = form.spec.name;
                let read_only = form.spec.read_only;
                form.build_arguments(apply, planned)
                    .map(|args| (name, args, !read_only && apply))
            }
            None => return,
        };
        match built {
            Ok((name, args, applied)) => {
                if let Some(form) = self.manage.form.as_mut() {
                    form.validation_error = None;
                }
                self.run_manage_action(name, args, applied, cx);
            }
            Err(error) => {
                if let Some(form) = self.manage.form.as_mut() {
                    form.validation_error = Some(error);
                }
                cx.notify();
            }
        }
    }

    /// Click an inbox row: select it and fetch its details & response options.
    pub(super) fn select_inbox_message(
        &mut self,
        index: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manage.selected_inbox = Some(index);
        self.manage.inbox_options.clear();
        let args = json!({"index": index});
        self.select_manage_action("game_inbox_view", Some(&args), false, window, cx);
        self.run_manage_action("game_inbox_view", args, false, cx);
    }

    /// Fetch response options for the currently selected inbox message.
    pub(super) fn load_inbox_options(&mut self, index: i64, cx: &mut Context<Self>) {
        self.run_manage_action(
            "game_inbox_options",
            json!({"index": index, "chain": true}),
            false,
            cx,
        );
    }

    /// Jump from Players or Squad directly into Manage with a player action pre-filled.
    pub(super) fn open_player_live_action(
        &mut self,
        action_name: &str,
        player_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let param_key = self
            .manage
            .catalog
            .iter()
            .find(|spec| spec.name == action_name)
            .and_then(|spec| {
                ["name", "player", "staff", "person", "query"]
                    .into_iter()
                    .find(|candidate| spec.params.iter().any(|p| p.name == *candidate))
            })
            .unwrap_or("name");
        let mut map = Map::new();
        map.insert(param_key.to_owned(), Value::String(player_name.to_owned()));
        let prefill = Value::Object(map);
        self.show_settings = false;
        self.set_view(View::Manage, cx);
        self.select_manage_action(action_name, Some(&prefill), true, window, cx);
    }

    /// Load the currently selected sidebar save into the live game (opens `game_load_save` prefilled).
    pub(super) fn open_load_selected_save_in_game(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let stem = entry
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&entry.file_name)
            .to_owned();
        let prefill = json!({"name": stem});
        self.show_settings = false;
        self.set_view(View::Manage, cx);
        self.select_manage_action("game_load_save", Some(&prefill), true, window, cx);
    }

    /// Save the bridge address typed in Settings and sync the runtime override immediately.
    pub(super) fn save_bridge_addr_setting(&mut self, cx: &mut Context<Self>) {
        let addr = self.bridge_addr_input.read(cx).value().trim().to_owned();
        self.display_preferences.bridge_addr = addr;
        sync_engine_preferences(&self.display_preferences);
        self.display_preferences_error =
            preferences::save_to(&self.display_preferences_path, &self.display_preferences)
                .err()
                .map(|error| format!("Couldn't save these preferences: {error}"));
        self.manage.live = None;
        self.probe_live_game(cx);
        cx.notify();
    }

    /// Toggle Fog of War mode from Settings or the Manage status bar.
    pub(super) fn set_fog_of_war(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.display_preferences.fog_of_war = enabled;
        fog::set(if enabled { FogOfWar::On } else { FogOfWar::Off });
        self.display_preferences_error =
            preferences::save_to(&self.display_preferences_path, &self.display_preferences)
                .err()
                .map(|error| format!("Couldn't save these preferences: {error}"));
        cx.notify();
    }

    /// Scan `<catalog_dir>/edits/*.jsonl` on a worker thread for the Saves tab's Undo History.
    pub(super) fn start_journals_scan(&mut self) {
        let catalog = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let items = manage_view::list_journals(&catalog);
            let _ = sender.send(Worker::EditJournals(items));
        });
    }

    /// Undo a persisted edit journal from the Saves tab.
    pub(super) fn start_journal_undo(
        &mut self,
        journal: PathBuf,
        output: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if self.journal_undo_running.is_some() {
            return;
        }
        self.journal_undo_running = Some(journal.clone());
        self.journal_undo_outcome = None;
        let tracked = journal.clone();
        spawn_undo(self.sender.clone(), journal, &output, move |result| {
            Worker::JournalUndone {
                journal: tracked,
                result,
            }
        });
        cx.notify();
    }

    /// Translate a UI label according to the user's selected language (EN / PT).
    pub(crate) fn tr(&self, key: &'static str) -> &'static str {
        i18n::tr(self.display_preferences.language, key)
    }

    /// Change UI display language and persist it.
    pub(super) fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.display_preferences.language = lang;
        self.display_preferences_error =
            preferences::save_to(&self.display_preferences_path, &self.display_preferences)
                .err()
                .map(|error| format!("Couldn't save these preferences: {error}"));
        cx.notify();
    }

    /// Toggle 5-second automatic live bridge polling on Manage and Home.
    pub(super) fn set_auto_poll_live(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.display_preferences.auto_poll_live = enabled;
        self.live_poll_ticks = 0;
        self.display_preferences_error =
            preferences::save_to(&self.display_preferences_path, &self.display_preferences)
                .err()
                .map(|error| format!("Couldn't save these preferences: {error}"));
        if enabled {
            self.probe_live_game(cx);
        }
        cx.notify();
    }

    /// Load a specific `.fm` path (e.g. a newly written edited save copy) in the live game.
    pub(super) fn open_load_path_in_game(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("edited")
            .to_owned();
        let prefill = json!({"name": stem});
        self.show_settings = false;
        self.set_view(View::Manage, cx);
        self.select_manage_action("game_load_save", Some(&prefill), true, window, cx);
    }

    /// Pull the live game's shortlist via `game_shortlist_read` and star matching players locally.
    pub(super) fn start_shortlist_import_from_game(&mut self, cx: &mut Context<Self>) {
        if self.shortlist_sync_running {
            return;
        }
        self.shortlist_sync_running = true;
        self.shortlist_sync_status = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let names = engine::execute("game_shortlist_read", &json!({}))
                .map(|val| {
                    val.get("players")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|p| {
                                    p.get("name").and_then(Value::as_str).map(str::to_owned)
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .map_err(|e| e.message);
            let _ = sender.send(Worker::ShortlistImported { names });
        });
        cx.notify();
    }

    pub(super) fn finish_shortlist_import(
        &mut self,
        names: Result<Vec<String>, String>,
        cx: &mut Context<Self>,
    ) {
        let names = match names {
            Ok(names) => names,
            Err(err) => {
                self.shortlist_sync_status = Some(Err(err));
                cx.notify();
                return;
            }
        };
        let Some(career) = self.selected_entry().map(|e| e.name.clone()) else {
            self.shortlist_sync_status = Some(Err(String::from("Select a career save first.")));
            cx.notify();
            return;
        };
        let lowered: HashSet<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        let mut added = 0usize;
        for player in self.players.iter() {
            if lowered.contains(&player.row.name.to_ascii_lowercase())
                && !self.shortlist.contains(&career, player.row.uid)
            {
                self.shortlist.toggle(&career, player.row.uid);
                added += 1;
            }
        }
        if added > 0 {
            let _ = crate::shortlist::save_to(&self.shortlist_path, &self.shortlist);
        }
        self.shortlist_sync_status = Some(Ok(format!(
            "Synced {} live shortlisted player(s) ({added} newly starred in Scoutr).",
            names.len()
        )));
        self.refilter(cx);
        cx.notify();
    }

    /// Sync the note editor box when opening a Player or Club drawer.
    pub(super) fn sync_note_input_for(
        &mut self,
        kind: NoteKind,
        uid: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.note_target == Some((kind, uid)) {
            return;
        }
        self.note_target = Some((kind, uid));
        let existing = self
            .selected_entry()
            .and_then(|e| self.notes.get(&e.name, kind, uid))
            .unwrap_or("")
            .to_owned();
        self.note_input.update(cx, |input, cx| {
            input.set_value(existing, window, cx);
        });
    }

    /// Save the current note for a Player or Club in the active career.
    pub(super) fn save_entity_note(&mut self, kind: NoteKind, uid: i64, cx: &mut Context<Self>) {
        let Some(career) = self.selected_entry().map(|e| e.name.clone()) else {
            return;
        };
        let text = self.note_input.read(cx).value().to_string();
        self.notes.set(&career, kind, uid, text);
        self.notes_error = notes::save_to(&self.notes_path, &self.notes)
            .err()
            .map(|e| format!("Couldn't save notes: {e}"));
        cx.notify();
    }

    /// Add the selected field+op+value into the multi-field custom preset draft.
    pub(super) fn add_custom_preset_draft_field(&mut self, cx: &mut Context<Self>) {
        self.bulk_outcome = None;
        let raw = self.custom_bulk_value.read(cx).value().trim().to_owned();
        let op = match self.custom_bulk_op {
            fm_core::patch::PresetOp::Set(_) => match raw.parse::<u32>() {
                Ok(v) => crate::custom_presets::CustomOp::Set(v),
                Err(_) => {
                    self.bulk_outcome =
                        Some(Err(String::from("Enter a non-negative whole number.")));
                    cx.notify();
                    return;
                }
            },
            fm_core::patch::PresetOp::AtLeast(_) => match raw.parse::<u32>() {
                Ok(v) => crate::custom_presets::CustomOp::AtLeast(v),
                Err(_) => {
                    self.bulk_outcome =
                        Some(Err(String::from("Enter a non-negative whole number.")));
                    cx.notify();
                    return;
                }
            },
            fm_core::patch::PresetOp::Add(_) => match raw.parse::<i32>() {
                Ok(v) => crate::custom_presets::CustomOp::Add(v),
                Err(_) => {
                    self.bulk_outcome = Some(Err(String::from(
                        "Enter a whole number delta (e.g. 1 or -1).",
                    )));
                    cx.notify();
                    return;
                }
            },
        };
        self.custom_preset_draft
            .retain(|f| f.field != self.custom_bulk_field);
        self.custom_preset_draft
            .push(crate::custom_presets::SavedPresetField {
                field: self.custom_bulk_field.to_owned(),
                op,
            });
        cx.notify();
    }

    /// Persist the current multi-field draft as a reusable custom preset on disk.
    pub(super) fn save_custom_preset(&mut self, cx: &mut Context<Self>) {
        self.custom_presets_error = None;
        let name = self.custom_preset_name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.custom_presets_error = Some(String::from("Enter a name for the preset."));
            cx.notify();
            return;
        }
        if self.custom_preset_draft.is_empty() {
            self.add_custom_preset_draft_field(cx);
        }
        if self.custom_preset_draft.is_empty() {
            return;
        }
        let preset = crate::custom_presets::SavedPreset {
            name,
            fields: self.custom_preset_draft.clone(),
        };
        if let Err(err) = preset.to_core_preset() {
            self.custom_presets_error = Some(err);
            cx.notify();
            return;
        }
        self.custom_presets.upsert(preset);
        self.custom_presets_error =
            crate::custom_presets::save_to(&self.custom_presets_path, &self.custom_presets)
                .err()
                .map(|e| format!("Couldn't save custom presets: {e}"));
        cx.notify();
    }

    /// Delete one saved custom preset by name.
    pub(super) fn delete_custom_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.custom_presets.remove(name) {
            self.custom_presets_error =
                crate::custom_presets::save_to(&self.custom_presets_path, &self.custom_presets)
                    .err()
                    .map(|e| format!("Couldn't save custom presets: {e}"));
        }
        cx.notify();
    }

    /// Stage one saved multi-field custom preset for bulk confirmation in Squad.
    pub(super) fn stage_saved_custom_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        self.bulk_outcome = None;
        let Some(saved) = self.custom_presets.find(name) else {
            return;
        };
        match saved.to_core_preset() {
            Ok(preset) => {
                self.bulk_pending = Some(preset.name.clone());
                self.custom_bulk_preset = Some(preset);
            }
            Err(err) => {
                self.bulk_outcome = Some(Err(err));
            }
        }
        cx.notify();
    }

    /// Compute the optimal Best XI for the loaded squad and selected formation.
    pub(super) fn recompute_best_xi(&mut self, cx: &mut Context<Self>) {
        let jsons: Vec<String> = self.squad.rows().iter().map(|r| r.json.clone()).collect();
        self.best_xi = Some(tactical_ai::solve_best_xi(
            self.best_xi_formation,
            &jsons,
            self.best_xi_first_team_only,
        ));
        cx.notify();
    }
}
