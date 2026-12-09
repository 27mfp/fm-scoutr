//! Live game & career management orchestration inside `FmScoutr`.

use super::*;
use crate::manage_forms::{self as mf, StructuredKind as SK};
use crate::manage_view::{ActionRun, ManageTab};
use Worker as E;
use fm_mcp::engine::{self, ParamKind as PK};
use fm_mcp::fog::{self, FogOfWar};
use serde_json::{Map, Value, json};

type StructOp = Result<(String, String), usize>;
type V<'a> = Option<&'a Value>;
type W = Window;

fn set_engine(prefs: &Preferences, initial: bool) {
    let t = prefs.bridge_addr.trim();
    if !initial || !t.is_empty() {
        fm_mcp::game::bridge::set_addr_override((!t.is_empty()).then(|| t.to_owned()));
    }
    let f = [FogOfWar::Off, FogOfWar::On][prefs.fog_of_war as usize];
    if prefs.fog_of_war || !initial || fog::get() == FogOfWar::Unset {
        fog::set(f);
    }
}
pub(super) fn apply_initial_engine_preferences(p: &Preferences) {
    set_engine(p, true);
}
pub(super) fn sync_engine_preferences(p: &Preferences) {
    set_engine(p, false);
}
fn save_err<E: std::fmt::Display>(r: Result<(), E>, what: &str) -> Option<String> {
    r.err().map(|e| format!("Couldn't save {what}: {e}"))
}
fn edit_vec<T>(mut v: Vec<T>, op: Result<T, usize>) -> Vec<T> {
    match op {
        Ok(x) => v.push(x),
        Err(i) if i < v.len() => drop(v.remove(i)),
        Err(_) => {}
    }
    v
}
fn mutate_structured(cur: &str, n: &str, k: SK, op: StructOp) -> Res<Option<String>> {
    let out = match k {
        SK::StringList => {
            mf::encode_string_list(&edit_vec(mf::parse_string_list(cur), op.map(|(k, _)| k)))
        }
        SK::IntList => {
            let item = match op {
                Ok((k, _)) => Ok(k
                    .parse()
                    .map_err(|_| format!("{n}: '{k}' must be an integer."))?),
                Err(i) => Err(i),
            };
            mf::encode_int_list(&edit_vec(mf::parse_int_list(cur), item))
        }
        SK::KeyValueList { .. } => {
            let it = op.map(|(k, v)| mf::TermEntry::new(k, v));
            mf::encode_entries(&edit_vec(mf::parse_entries(cur, n), it), n)
        }
        SK::RawJson => return Ok(None),
    };
    Ok(Some(out))
}
fn struct_pair(act: &str, name: &str, schema: &Value, lang: Language) -> Option<(String, String)> {
    let ps = mf::param_schema(schema, name);
    match mf::structured_kind(act, name, ps) {
        SK::StringList => {
            let lbl = name.replace('_', " ");
            let ph = match lang {
                Language::English => format!("Add {lbl} item…"),
                Language::Portuguese => format!("Adicionar item ({lbl})…"),
            };
            Some((ph, String::new()))
        }
        SK::IntList => {
            let ph = match lang {
                Language::English => "Add integer (e.g. 1)…",
                Language::Portuguese => "Adicionar inteiro (ex.: 1)…",
            };
            Some((ph.into(), String::new()))
        }
        SK::KeyValueList {
            key_label: k,
            val_label: v,
            ..
        } => Some((i18n::tr(lang, k).into(), i18n::tr(lang, v).into())),
        SK::RawJson => None,
    }
}

impl FmScoutr {
    fn set_form_err(&mut self, err: Option<String>) {
        let _ = self.manage.form.as_mut().map(|f| f.validation_error = err);
    }
    fn update_prefs(&mut self, cx: &mut Cx<'_>, f: impl FnOnce(&mut Self)) {
        f(self);
        self.save_display_preferences();
        cx.notify();
    }
    pub(super) fn save_display_preferences(&mut self) {
        let r = preferences::save_to(&self.display_preferences_path, &self.display_preferences);
        self.display_preferences_error = save_err(r, "these preferences");
    }
    fn save_custom_presets(&mut self) {
        let r = cp::save_to(&self.custom_presets_path, &self.custom_presets);
        self.custom_presets_error = save_err(r, "custom presets");
    }
    pub(super) fn probe_live_game(&mut self, cx: &mut Cx<'_>) {
        ret!(self.manage.probing_live);
        self.manage.probing_live = true;
        self.spawn_cx(cx, || E::LiveProbed(engine::probe_live()));
    }
    pub(super) fn start_bridge_doctor(&mut self, cx: &mut Cx<'_>) {
        ret!(self.manage.doctor_running);
        self.manage.doctor_running = true;
        let newest = self.saves.first().map(|s| s.file_name.clone());
        let n = self.saves.len();
        self.spawn_cx(cx, move || E::DoctorDone(engine::run_doctor(n, newest)));
    }
    pub(super) fn start_bridge_setup(&mut self, dry_run: bool, cx: &mut Cx<'_>) {
        ret!(self.manage.setup_running);
        (self.manage.setup_running, self.manage.setup_outcome) = (true, None);
        self.spawn_cx(cx, move || {
            use fm_mcp::setup::{self, GameState, Machine, SetupOptions};
            let m = Machine::from_env(None);
            let fg = m.find_game();
            let gs = fg.map_or(GameState::Unknown, |d| setup::game_state(&d));
            let exe = std::env::current_exe().ok();
            let mut opts = SetupOptions::default();
            (opts.dry_run, opts.skip_skill) = (dry_run, true);
            E::SetupDone(dry_run, setup::setup(&m, &opts, exe.as_deref(), gs))
        });
    }
    pub(super) fn open_manage_view(&mut self, cx: &mut Cx<'_>) {
        self.show_settings = false;
        self.set_view(View::Manage, cx);
    }
    pub(super) fn select_manage_tab(&mut self, tab: ManageTab, w: &mut W, cx: &mut Cx<'_>) {
        self.manage.tab = tab;
        let d = some!(tab.domain() => cx.notify());
        let same = self
            .manage
            .form
            .as_ref()
            .is_some_and(|f| f.spec.domain == d);
        if !same && let Some(s) = self.manage.catalog.iter().find(|s| s.domain == d) {
            self.manage.select_action(s.name, None);
            self.rebuild_manage_param_inputs(w, cx);
        }
        cx.notify();
    }
    pub(super) fn select_manage_action(
        &mut self,
        n: &str,
        p: V<'_>,
        s: bool,
        w: &mut W,
        c: &mut Cx<'_>,
    ) {
        let m = &mut self.manage;
        let ok = if s {
            m.open_action_in_domain(n, p)
        } else {
            m.select_action(n, p)
        };
        let _ = ok.then(|| self.rebuild_manage_param_inputs(w, c));
        c.notify();
    }
    pub(super) fn rebuild_manage_param_inputs(&mut self, w: &mut W, cx: &mut Cx<'_>) {
        self.manage_param_inputs.clear();
        self.manage_param_subscriptions.clear();
        self.manage_struct_inputs.clear();
        self.manage_raw_json_params.clear();
        let f = some!(self.manage.form.as_ref());
        let (act, schema) = (f.spec.name, f.spec.input_schema.clone());
        let (params, existing) = (f.spec.params.clone(), f.text_values.clone());
        let lang = self.display_preferences.language;
        for p in params {
            let ph = match &p.kind {
                PK::Boolean | PK::Enum(_) => continue,
                PK::Integer {
                    minimum: Some(l),
                    maximum: m,
                } => m.map_or_else(|| format!(">= {l}"), |h| format!("{l}..={h}")),
                PK::Integer { .. } => "integer".into(),
                PK::Number => "number".into(),
                PK::Json => {
                    if let Some((kp, vp)) = struct_pair(act, &p.name, &schema, lang) {
                        let kv = (new_input(kp, None, w, cx), new_input(vp, None, w, cx));
                        self.manage_struct_inputs.insert(p.name.clone(), kv);
                    }
                    "JSON value (e.g. [...] or {...})".into()
                }
                PK::String => {
                    let def = p.default.as_ref().and_then(Value::as_str);
                    let fb = || format!("Enter {}", p.name.replace('_', " "));
                    def.map_or_else(fb, str::to_owned)
                }
            };
            let input = new_input(ph, existing.get(&p.name).cloned(), w, cx);
            let pname = p.name.clone();
            let sub = on_input_change(&input, cx, move |t, e, cx| {
                let txt = e.read(cx).value().to_string();
                (
                    t.manage.form.as_mut().map(|f| f.set_text(&pname, txt)),
                    cx.notify(),
                );
            });
            self.manage_param_inputs.insert(p.name, input);
            self.manage_param_subscriptions.push(sub);
        }
    }
    fn apply_struct(&mut self, n: &str, k: SK, op: StructOp, w: &mut W, cx: &mut Cx<'_>) -> bool {
        let clr = op.is_ok();
        let cur = self.manage.form.as_ref().and_then(|f| f.text_values.get(n));
        let enc = match mutate_structured(cur.map_or("", String::as_str), n, k, op) {
            Ok(Some(enc)) => enc,
            Ok(None) => return false,
            Err(err) => return (self.set_form_err(Some(err)), cx.notify(), false).2,
        };
        if let Some(f) = self.manage.form.as_mut() {
            f.set_text(n, enc.clone());
            let _ = clr.then(|| f.validation_error = None);
        }
        let r = self.manage_param_inputs.get(n);
        let _ = r.map(|r| set_inp(r, enc, w, cx));
        true
    }
    pub(super) fn add_structured_param_item(&mut self, n: &str, k: SK, w: &mut W, cx: &mut Cx<'_>) {
        let (ki, vi) = some!(self.manage_struct_inputs.get(n).cloned());
        let (kt, vt) = (inp_trim(&ki, cx), inp_trim(&vi, cx));
        ret!(kt.is_empty());
        if self.apply_struct(n, k, Ok((kt, vt)), w, cx) {
            set_inp(&ki, String::new(), w, cx);
            set_inp(&vi, String::new(), w, cx);
            cx.notify();
        }
    }
    pub(super) fn remove_structured_param_item(
        &mut self,
        n: &str,
        k: SK,
        ix: usize,
        w: &mut W,
        cx: &mut Cx<'_>,
    ) {
        let _ = self.apply_struct(n, k, Err(ix), w, cx).then(|| cx.notify());
    }
    pub(super) fn run_manage_action(&mut self, n: &str, args: Value, ok: bool, cx: &mut Cx<'_>) {
        ret!(self.manage.running_action.is_some());
        let spec = self.manage.catalog.iter().find(|s| s.name == n);
        let title = spec.map_or(n, |s| s.title).to_owned();
        let id = self.manage.take_run_id();
        (self.manage_active_run_id, self.manage.running_action) = (Some(id), Some(title.clone()));
        let act = n.to_owned();
        self.spawn_cx(cx, move || {
            let t = Instant::now();
            let res = engine::execute(&act, &args);
            let run = ActionRun::from_result(id, act, title, args, ok, ms(t), res);
            E::ManageActionDone(run)
        });
    }
    pub(super) fn submit_manage_form(&mut self, apply: bool, cx: &mut Cx<'_>) {
        let f = some!(self.manage.form.as_ref());
        let (name, ro) = (f.spec.name, f.spec.read_only);
        let preview = self.manage.current_preview();
        if apply && preview.is_none() {
            self.set_form_err(Some(
                "Preview the current arguments before applying.".into(),
            ));
            cx.notify();
            return;
        }
        let planned = preview.and_then(|run| run.planned_count);
        match f.build_arguments(apply, planned) {
            Ok(args) => {
                self.set_form_err(None);
                self.run_manage_action(name, args, !ro && apply, cx);
            }
            Err(err) => (self.set_form_err(Some(err)), cx.notify()).1,
        }
    }
    pub(super) fn review_incoming_offer(&mut self, w: &mut W, cx: &mut Cx<'_>) {
        ret!(self.manage.running_action.is_some());
        let offer = some!(self.manage.incoming_offer.as_ref());
        let args = json!({"message_id": offer.message_id, "action": "read"});
        self.open_manage_view(cx);
        self.select_manage_action("game_trade_offer", Some(&args), true, w, cx);
        self.run_manage_action("game_trade_offer", args, false, cx);
    }

    pub(super) fn select_inbox_message(&mut self, ix: i64, w: &mut W, cx: &mut Cx<'_>) {
        self.manage.selected_inbox = Some(ix);
        self.manage.inbox_options.clear();
        let args = json!({"index": ix});
        self.select_manage_action("game_inbox_view", Some(&args), false, w, cx);
        self.run_manage_action("game_inbox_view", args, false, cx);
    }
    pub(super) fn load_inbox_options(&mut self, ix: i64, cx: &mut Cx<'_>) {
        let args = json!({"index": ix, "chain": true});
        self.run_manage_action("game_inbox_options", args, false, cx);
    }
    pub(super) fn open_player_live_action(&mut self, a: &str, p: &str, w: &mut W, cx: &mut Cx<'_>) {
        const KEYS: [&str; 5] = ["name", "player", "staff", "person", "query"];
        let spec = self.manage.catalog.iter().find(|s| s.name == a);
        let hit = |s: &engine::ActionSpec| {
            KEYS.into_iter()
                .find(|c| s.params.iter().any(|p| p.name == *c))
        };
        let key = spec.and_then(hit).unwrap_or("name");
        let map = Map::from_iter([(key.to_owned(), Value::String(p.to_owned()))]);
        self.open_manage_view(cx);
        self.select_manage_action(a, Some(&Value::Object(map)), true, w, cx);
    }
    fn open_load_stem(&mut self, path: &Path, fb: &str, w: &mut W, cx: &mut Cx<'_>) {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(fb);
        self.open_manage_view(cx);
        self.select_manage_action("game_load_save", Some(&json!({"name": stem})), true, w, cx);
    }
    pub(super) fn open_load_selected_save_in_game(&mut self, w: &mut W, cx: &mut Cx<'_>) {
        let e = some!(self.selected_entry());
        let (p, fb) = (e.path.clone(), e.file_name.clone());
        self.open_load_stem(&p, &fb, w, cx);
    }
    pub(super) fn open_load_path_in_game(&mut self, path: &Path, w: &mut W, cx: &mut Cx<'_>) {
        self.open_load_stem(path, "edited", w, cx);
    }
    pub(super) fn save_bridge_addr_setting(&mut self, cx: &mut Cx<'_>) {
        ret!(self.manage.running_action.is_some());
        let addr = inp_trim(&self.bridge_addr_input, cx);
        self.update_prefs(cx, |t| {
            t.display_preferences.bridge_addr = addr;
            sync_engine_preferences(&t.display_preferences);
            t.manage.live = None;
            t.manage.preview_id = None;
            t.manage.incoming_offer = None;
        });
        self.probe_live_game(cx);
    }
    pub(super) fn set_fog_of_war(&mut self, on: bool, cx: &mut Cx<'_>) {
        self.update_prefs(cx, |t| {
            t.display_preferences.fog_of_war = on;
            fog::set([FogOfWar::Off, FogOfWar::On][on as usize]);
        });
    }
    pub(super) fn start_journals_scan(&mut self) {
        let cat = self.catalog_path.clone();
        self.spawn(move || E::EditJournals(manage_view::list_journals(&cat)));
    }
    pub(super) fn start_journal_undo(
        &mut self,
        journal: PathBuf,
        output: PathBuf,
        cx: &mut Cx<'_>,
    ) {
        ret!(self.journal_undo_running.is_some());
        (self.journal_undo_running, self.journal_undo_outcome) = (Some(journal.clone()), None);
        let tracked = journal.clone();
        let done = move |r| E::JournalUndone(tracked, r);
        spawn_undo(self.sender.clone(), journal, &output, done);
        cx.notify();
    }
    pub(crate) fn tr(&self, key: &'static str) -> &'static str {
        i18n::tr(self.display_preferences.language, key)
    }
    pub(super) fn sync_language_to_tables(&mut self, cx: &mut Cx<'_>) {
        let lang = self.display_preferences.language;
        if let Some(table) = self.table.clone() {
            table.update(cx, |s, cx| {
                s.delegate_mut().set_language(lang);
                s.refresh(cx);
            });
        }
        for slot_table in [
            self.clubs_catalog.table.clone(),
            self.staff_catalog.table.clone(),
        ]
        .into_iter()
        .flatten()
        {
            slot_table.update(cx, |s, cx| {
                s.delegate_mut().set_language(lang);
                s.refresh(cx);
            });
        }
        if let Some(p) = self.club_profile.as_mut() {
            p.format_with(&self.display_preferences);
        }
        if let Some(p) = self.staff_profile.as_mut() {
            p.format_with(&self.display_preferences);
        }
    }
    pub(super) fn set_language(&mut self, lang: Language, cx: &mut Cx<'_>) {
        self.update_prefs(cx, |t| t.display_preferences.language = lang);
        self.sync_language_to_tables(cx);
    }
    pub(super) fn set_auto_poll_live(&mut self, on: bool, cx: &mut Cx<'_>) {
        self.update_prefs(cx, |t| {
            (t.display_preferences.auto_poll_live, t.live_poll_ticks) = (on, 0);
        });
        let _ = on.then(|| self.probe_live_game(cx));
    }
    pub(super) fn start_shortlist_import_from_game(&mut self, cx: &mut Cx<'_>) {
        ret!(self.shortlist_sync_running);
        (self.shortlist_sync_running, self.shortlist_sync_status) = (true, None);
        self.spawn_cx(cx, || {
            let pick = |v: Value| {
                let xs = some!(v.get("players").and_then(Value::as_array) => Vec::new());
                let nm = |p: &Value| Some(p.get("name")?.as_str()?.to_owned());
                xs.iter().filter_map(nm).collect()
            };
            let res = engine::execute("game_shortlist_read", &json!({}));
            E::ShortlistImported(res.map(pick).map_err(|e| e.message))
        });
    }
    pub(super) fn finish_shortlist_import(&mut self, names: Res<Vec<String>>, cx: &mut Cx<'_>) {
        let career = self.selected_entry().map(|e| e.name.clone());
        let pair = names.and_then(|n| Ok((n, career.ok_or("Select a career save first.")?)));
        let (names, career) = match pair {
            Ok(p) => p,
            Err(e) => return (self.shortlist_sync_status = Some(Err(e)), cx.notify()).1,
        };
        let low: HashSet<_> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        let mut added = 0usize;
        for p in self.players.iter() {
            let ok = low.contains(&p.row.name.to_ascii_lowercase());
            if ok && !self.shortlist.contains(&career, p.row.uid) {
                self.shortlist.toggle(&career, p.row.uid);
                added += 1;
            }
        }
        let _ = (added > 0).then(|| sl::save_to(&self.shortlist_path, &self.shortlist));
        let n = names.len();
        let msg =
            format!("Synced {n} live shortlisted player(s) ({added} newly starred in Scoutr).");
        self.shortlist_sync_status = Some(Ok(msg));
        self.refilter(cx);
        cx.notify();
    }
    pub(super) fn sync_note_input_for(&mut self, k: NoteKind, u: i64, w: &mut W, cx: &mut Cx<'_>) {
        ret!(self.note_target == Some((k, u)));
        self.note_target = Some((k, u));
        let e = self.selected_entry();
        let note = e.and_then(|e| self.notes.get(&e.name, k, u)).unwrap_or("");
        set_inp(&self.note_input, note.to_owned(), w, cx);
    }
    pub(super) fn save_entity_note(&mut self, kind: NoteKind, uid: i64, cx: &mut Cx<'_>) {
        let career = some!(self.selected_entry().map(|e| e.name.clone()));
        let val = self.note_input.read(cx).value().to_string();
        self.notes.set(&career, kind, uid, val);
        self.notes_error = save_err(notes::save_to(&self.notes_path, &self.notes), "notes");
        cx.notify();
    }
    pub(super) fn add_custom_preset_draft_field(&mut self, cx: &mut Cx<'_>) {
        use {cp::CustomOp as CO, cp::SavedPresetField as F, fm_core::patch::PresetOp as PO};
        self.bulk_outcome = None;
        let raw = inp_trim(&self.custom_bulk_value, cx);
        let op = match parse_bulk_op(self.custom_bulk_op, &raw) {
            Ok(PO::Set(v)) => CO::Set(v),
            Ok(PO::AtLeast(v)) => CO::AtLeast(v),
            Ok(PO::Add(v)) => CO::Add(v),
            Err(e) => return (self.bulk_outcome = Some(Err(e)), cx.notify()).1,
        };
        let fld = self.custom_bulk_field;
        self.custom_preset_draft.retain(|f| f.field != fld);
        let field = fld.into();
        self.custom_preset_draft.push(F { field, op });
        cx.notify();
    }
    pub(super) fn save_custom_preset(&mut self, cx: &mut Cx<'_>) {
        self.custom_presets_error = None;
        let name = inp_trim(&self.custom_preset_name, cx);
        ret!(name.is_empty() => (self.custom_presets_error = Some("Enter a name for the preset.".into()), cx.notify()).1);
        if self.custom_preset_draft.is_empty() {
            self.add_custom_preset_draft_field(cx);
        }
        ret!(self.custom_preset_draft.is_empty());
        let fields = self.custom_preset_draft.clone();
        let preset = cp::SavedPreset { name, fields };
        match preset.to_core_preset() {
            Err(err) => self.custom_presets_error = Some(err),
            Ok(_) => {
                (
                    self.custom_presets.upsert(preset),
                    self.save_custom_presets(),
                )
                    .1
            }
        }
        cx.notify();
    }
    pub(super) fn delete_custom_preset(&mut self, name: &str, cx: &mut Cx<'_>) {
        if self.custom_presets.remove(name) {
            self.save_custom_presets();
        }
        cx.notify();
    }
    pub(super) fn stage_saved_custom_preset(&mut self, name: &str, cx: &mut Cx<'_>) {
        self.bulk_outcome = None;
        let saved = some!(self.custom_presets.find(name));
        match saved.to_core_preset() {
            Ok(p) => (self.bulk_pending, self.custom_bulk_preset) = (Some(p.name.clone()), Some(p)),
            Err(err) => self.bulk_outcome = Some(Err(err)),
        }
        cx.notify();
    }
    pub(super) fn recompute_best_xi(&mut self, cx: &mut Cx<'_>) {
        let jsons: Vec<_> = self.squad.rows().iter().map(|r| r.json.clone()).collect();
        let (f, ft) = (self.best_xi_formation, self.best_xi_first_team_only);
        self.best_xi = Some(tactical_ai::solve_best_xi(f, &jsons, ft));
        cx.notify();
    }
}
