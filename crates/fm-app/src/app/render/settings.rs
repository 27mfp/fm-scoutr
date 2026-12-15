//! Low-frequency configuration and diagnostic information belongs here, not in the save list.

use super::super::*;
use super::ui::{Btn::*, *};
use crate::preferences::*;
use Glyph as G;
use gpui::FontWeight as FW;
use gpui_component::Size as Sz;

type P = Preferences;
fn hw() -> Div {
    h_flex().gap_2().items_center().flex_wrap()
}
fn ds(s: &'static str, d: Div) -> Div {
    d.debug_selector(move || s.into())
}
fn err_sm(e: &Option<String>, cx: &App) -> Option<Div> {
    e.as_ref().map(|s| danger_xs(s.clone(), cx).text_sm())
}
fn scard_r(ic: G, t: impl Into<SharedString>, sub: &'static str, r: Option<Div>, cx: &App) -> Div {
    let i = Icon::new(ic).with_size(Sz::Large);
    let hl = h_flex().gap_2().items_center().child(i).child(title_lg(t));
    let hdr = h_flex()
        .gap_2()
        .items_center()
        .justify_between()
        .flex_wrap();
    let c = v_flex().w_full().gap_3().p_4().rounded_lg().border_1();
    let c = c.border_color(cx.theme().border);
    c.children([hdr.child(hl).children(r), muted_sm(sub, cx)])
}
fn preview(sel: &'static str, lbl: &'static str, lines: Vec<String>, cx: &App) -> Div {
    let b = v_flex().gap_1().p_3().rounded_md().bg(cx.theme().group_box);
    ds(sel, b).child(muted_xs(lbl, cx)).children(lines)
}
macro_rules! blk {
    ($t:expr; $c:expr) => {
        v_flex().gap_1().child(medium_xs($t)).child($c)
    };
}
macro_rules! act {
    ($cx:expr; $id:expr; $l:expr; $st:expr; |$t:ident, $c:ident| $e:expr) => {
        btn($id, $l, $st, on!($cx, move |$t, $c| $e))
    };
    ($cx:expr; $id:expr; $l:expr; $st:expr; |$t:ident, $w:ident, $c:ident| $e:expr) => {
        btn($id, $l, $st, on_w!($cx, move |$t, $w, $c| $e))
    };
    ($cx:expr; $id:expr; $ic:expr; $l:expr; $st:expr; |$t:ident, $c:ident| $e:expr) => {
        ibtn($id, $ic, $l, $st, on!($cx, move |$t, $c| $e))
    };
    ($cx:expr; $sel:expr => $id:expr; $l:expr; $st:expr; $dis:expr; |$t:ident, $c:ident| $e:expr) => {{
        let b = act!($cx; $id; $l; $st; |$t, $c| $e);
        tagged($sel, b.disabled($dis))
    }};
    ($cx:expr; $sel:expr => $id:expr; $ic:expr; $l:expr; $st:expr; $dis:expr; |$t:ident, $c:ident| $e:expr) => {{
        let b = act!($cx; $id; $ic; $l; $st; |$t, $c| $e);
        tagged($sel, b.disabled($dis))
    }};
}
macro_rules! orow {
    ($cx:expr; $l:expr; $id:expr; $a:expr; $xs:expr; $set:expr) => {{
        let (id, set) = ($id, $set);
        let mut btns = hw();
        for (i, (nm, sel, v)) in $xs.into_iter().enumerate() {
            let f = on_w!($cx, move |t, w, cx| t.sp($a, w, cx, |p| set(p, v)));
            let w = div().debug_selector(move || format!("{id}-{i}"));
            btns = btns.child(w.child(btn((id, i), nm, Btn::toggle(sel), f)));
        }
        let h = div().text_sm().font_weight(FW::MEDIUM).child($l);
        v_flex().gap_2().children([h, btns])
    }};
    ($p:expr; $cx:expr; $T:ty => $l:expr; $id:expr; $a:expr; $f:ident) => {
        orow!($cx; i18n::tr($p.language, $l); $id; $a; <$T>::ALL.map(|v| (i18n::tr($p.language, v.label()), $p.$f == v, v)); |p: &mut P, v| p.$f = v)
    };
    ($p:expr; $cx:expr; b => $l:expr; $id:expr; $a0:expr; $a1:expr; $f:ident) => {
        orow!($cx; i18n::tr($p.language, $l); $id; false; [(i18n::tr($p.language, $a0), !$p.$f, false), (i18n::tr($p.language, $a1), $p.$f, true)]; |p: &mut P, v| p.$f = v)
    };
}
impl FmScoutr {
    fn scard(&self, ic: G, k: &'static str, sub: &'static str, cx: &App) -> Div {
        scard_r(ic, self.tr(k), self.tr(sub), None, cx)
    }
    fn sp(&mut self, a: bool, w: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut P)) {
        let was = self.display_preferences.auto_import;
        f(&mut self.display_preferences);
        let p = &self.display_preferences;
        let err = preferences::save_to(&self.display_preferences_path, p).err();
        let msg = err.map(|e| format!("Couldn't save these preferences: {e}"));
        self.display_preferences_error = msg;
        a.then(|| apply_appearance(&self.display_preferences, w, cx));
        (!was && self.display_preferences.auto_import).then(|| self.maybe_auto_import(cx));
        cx.notify();
    }
    pub(crate) fn render_date_time_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.display_preferences.clone();
        let ps = p.preview();
        let ex = format!("{} {ps}", self.tr("Data imported"));
        let exact = p.import_time == ImportTime::Exact;
        let imp = [self.tr("Data imported 2 days ago"), &ex][usize::from(exact)].to_owned();
        let (l1, l2) = (
            format!("{}: {}", self.tr("In-game"), p.game_date_text("2028-07-25")),
            format!("{}: {ps}", self.tr("Last saved")),
        );
        let prev = preview(
            "date-time-preview",
            self.tr("Preview"),
            vec![l1, l2, imp],
            cx,
        )
        .gap_2();
        let rst = act!(cx; "reset-date-time"; self.tr("Restore defaults"); Ghost; |t, w, cx| t.sp(true, w, cx, |p| *p = P::default()));
        let n = muted_xs(self.tr("Changes are saved automatically."), cx);
        let foot = h_flex()
            .gap_2()
            .items_center()
            .justify_between()
            .flex_wrap();
        let foot = foot.child(n).child(rst);
        let r1 = orow!(p; cx; DateStyle => "Date format"; "date-format"; false; date_style);
        let r2 = orow!(p; cx; TimeStyle => "Time format"; "time-format"; false; time_style);
        let r3 = orow!(p; cx; b => "Seconds"; "seconds-format"; "Hidden"; "Show seconds"; seconds);
        let r4 = orow!(p; cx; Zone => "Time zone for saved files"; "zone-format"; false; zone);
        let r5 = orow!(p; cx; ImportTime => "Imported data timestamp"; "import-format"; false; import_time);
        let sub = "Choose how dates and times appear in Scoutr. The game and your save files are not changed.";
        let c = self.scard(G::CalendarClock, "Dates & time", sub, cx);
        let c = c.gap_4().children([r1, r2, r3, r4, r5, prev, foot]);
        let err = err_sm(&self.display_preferences_error, cx);
        c.children(err).into_any_element()
    }
    pub(crate) fn render_appearance_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.display_preferences.clone();
        let sv = [0.75_f64, 0.90, 1.0, 1.10, 1.25, 1.50].map(|s| {
            let l = format!("{:.0}%", s * 100.);
            (l, (p.ui_scale - s).abs() < 0.001, s)
        });
        let r1 = orow!(p; cx; ThemeChoice => "Theme"; "theme-choice"; true; theme);
        let r2 = orow!(cx; self.tr("Interface scale"); "ui-scale"; true; sv; |p: &mut P, v: f64| p.ui_scale = v.clamp(MIN_UI_SCALE, MAX_UI_SCALE));
        let r3 = orow!(p; cx; b => "Automatic import"; "auto-import"; "Off"; "On"; auto_import);
        let s =
            "Choose how Scoutr looks and whether a save the game writes is imported automatically.";
        let note = self.tr("Automatic import reads the save in the background and adds a snapshot. It can take up to a minute and about 400 MB per snapshot.");
        let c = self.scard(G::Settings, "Appearance & updates", s, cx);
        let c = c.gap_4().children([r1, r2, r3, muted_xs(note, cx)]);
        c.into_any_element()
    }
    pub(crate) fn render_money_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.display_preferences.clone();
        let raw_lbl = self.tr("Raw save units");
        let curs = ["", "€", "£", "$", "EUR"].map(|c| {
            let l = [c, raw_lbl][usize::from(c.is_empty())];
            (l, p.currency_code == c, c)
        });
        let (ms, a) = (p.money_scale, [1.0, 0.1, 0.01, 0.001]);
        let dv = a
            .into_iter()
            .zip([self.tr("1 · as stored"), "10", "100", "1,000"]);
        let dv = dv.map(|(s, l)| (l, (ms - s).abs() < f64::EPSILON, s));
        let r1 = orow!(cx; self.tr("Currency"); "currency-choice"; false; curs; |p: &mut P, v: &str| p.currency_code = v.to_owned());
        let r2 = orow!(cx; self.tr("Divide raw values by (with a currency chosen)"); "money-scale"; false; dv; |p: &mut P, v: f64| p.money_scale = v);
        let r3 = orow!(p; cx; WagePeriod => "Wage period"; "wage-period"; false; wage_period);
        let l1 = format!("{}: {}", self.tr("Transfer value"), p.money(12_000_000));
        let l2 = format!("{}: {}", self.tr("Wage"), p.wage(95_000));
        let prev = preview("money-preview", self.tr("Preview"), vec![l1, l2], cx);
        let sub = "Display only. Scoutr never converts or rewrites the raw values in your save.";
        let c = self.scard(G::Money, "Money & wages", sub, cx);
        c.gap_4().children([r1, r2, r3, prev]).into_any_element()
    }
    pub(crate) fn render_language_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let cur = self.display_preferences.language;
        let alt = ["Idioma", "Language"][usize::from(cur == Language::Portuguese)];
        let title = format!("{} / {alt}", self.tr("Language"));
        let bs = Language::ALL.into_iter().enumerate().map(|(i, l)| {
            let (c, st) = (l.code(), Btn::toggle(cur == l));
            let b = act!(cx; ("settings-lang", i); l.label(); st; |t, cx| t.set_language(l, cx));
            let w = div().debug_selector(move || format!("settings-lang-{c}"));
            w.child(b)
        });
        let sub = "Choose the interface language / Escolha o idioma da interface.";
        let c = scard_r(G::Settings, title, sub, None, cx);
        let c = ds("settings-language-card", c).child(hw().children(bs));
        c.into_any_element()
    }
    pub(crate) fn render_settings_access(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let cb = on!(cx, |t, cx| (
            t.show_settings = !t.show_settings,
            cx.notify()
        ));
        let lbl = self.tr("Settings");
        let row = nav_row(
            "settings-toggle",
            G::Settings,
            lbl,
            self.show_settings,
            None,
            cx,
            cb,
        );
        let b = tagged("settings-navigation", row);
        let d = div().pt_3().border_t_1();
        let d = d.border_color(cx.theme().sidebar_border);
        d.child(b).into_any_element()
    }
    pub(crate) fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rdy = self.graphics_ready;
        let checking = self.tr("Checking installed graphics…");
        let art = rdy
            .then(|| self.graphics.summary())
            .unwrap_or_else(|| checking.into());
        let b1 = act!(cx; "choose-graphics-folder"; G::FolderOpen; self.tr("Choose folder"); Outline; |t, cx| t.choose_graphics_folder(cx));
        let b2 = act!(cx; "rescan-graphics"; G::Refresh; self.tr("Rescan"); Ghost; |t, cx| (t.graphics_ready = false, t.start_graphics_scan(), cx.notify()));
        let t = cx.theme();
        let ac = [t.foreground, t.muted_foreground][usize::from(rdy && art.starts_with("No "))];
        let g_sub = "Scoutr uses graphics already installed on your computer. Missing images are shown as initials.";
        let gfx = self.scard(G::Images, "Player photos & club logos", g_sub, cx);
        let art_el = div().text_sm().text_color(ac).child(art);
        let gfx = gfx.children([art_el, hw().children([b1, b2.disabled(!rdy)])]);
        let gfx = gfx.children(err_sm(&self.graphics_error, cx));
        let adv = self.show_advanced_settings;
        let adv_lbl =
            self.tr(["Show technical details", "Hide technical details"][usize::from(adv)]);
        let ab = act!(cx; "settings-details-toggle" => "settings-advanced"; G::Info; adv_lbl; Ghost; false; |t, cx| (t.show_advanced_settings = !t.show_advanced_settings, cx.notify()));
        let s_sub = "Your saves stay on your computer. Imported player data is stored locally for faster browsing.";
        let stg = self.scard(G::Database, "Local data", s_sub, cx);
        let mut stg = stg.gap_2().child(ab);
        if adv {
            let def_s = self.tr("Searching standard Football Manager folders automatically");
            let fp = |p: &PathBuf| format!("Using folder: {}", p.display());
            let detail = self
                .graphics_folder
                .as_ref()
                .map_or_else(|| def_s.into(), fp);
            let l1 = muted_xs(format!("{} imported snapshots", self.snapshots.len()), cx);
            let l2 = muted_xs(format!("Catalog: {}", self.catalog_path.display()), cx);
            let ce = err_sm(&self.catalog_error, cx);
            stg = stg.children([l1, l2, muted_xs(detail, cx)]).children(ce);
        }
        let back = act!(cx; "settings-back"; G::ArrowLeft; self.tr("Back"); Ghost; |t, cx| (t.show_settings = false, cx.notify()));
        let ttl = div().text_2xl().font_weight(FW::BOLD);
        let hdr = h_flex().items_center().gap_3().child(back);
        let hdr = hdr.child(ttl.child(self.tr("Settings")));
        let v = env!("CARGO_PKG_VERSION");
        let m = muted_xs(
            format!("Scoutr v{v} · {}", self.tr("All processing is local")),
            cx,
        );
        let ic = small_icon(G::Shield, cx.theme().muted_foreground);
        let foot = h_flex().gap_2().items_center().child(ic).child(m);
        let body = v_flex().max_w(px(760.)).gap_3();
        let body = body.child(self.render_date_time_settings(cx));
        let body = body.child(self.render_appearance_settings(cx));
        let body = body.child(self.render_money_settings(cx));
        let body = body.child(self.render_language_settings(cx));
        let body = body.child(self.render_live_bridge_settings(cx));
        let body = body.child(self.render_chat_settings(cx));
        let body = body.children([gfx, stg, foot]);
        let root = ds("settings-panel", v_flex()).id("settings-scroll");
        let root = root.w_full().h_full().overflow_y_scroll().gap_4();
        root.children([hdr, body]).into_any_element()
    }
    /// The Chat: which agent, how Claude logs in, and whether it may propose writes. Never a key.
    pub(crate) fn render_chat_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use crate::chat::{self as agent_chat, session::CLAUDE_API_KEY_ENV};
        let c = self.display_preferences.chat.clone();
        let custom = c.agent == agent_chat::CUSTOM.id;
        let agents = agent_chat::PRESETS.iter().chain([&agent_chat::CUSTOM]);
        let (bd, fg_border, hover) = (
            cx.theme().border,
            cx.theme().foreground,
            cx.theme().list_hover,
        );
        let mut row = hw();
        for (i, p) in agents.enumerate() {
            let (id, on) = (p.id, c.agent == p.id);
            let name = p.label.split(" (").next().unwrap_or(p.label);
            let note = match id {
                "claude" => self.tr("Subscription or API key"),
                "codex" => "codex login",
                "gemini" => "agy acp --sandbox",
                "pi" => "Pi RPC · v1.10.0",
                _ => self.tr("ACP command"),
            };
            let card = h_flex()
                .id(("chat-agent", i))
                .w(px(210.))
                .gap_2()
                .items_center()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(if on { fg_border } else { bd })
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(on!(cx, move |t, cx| t
                    .set_chat_preferences(cx, |c| c.agent = id.to_owned())))
                .child(agent_logo(id, Sz::Medium, cx))
                .child(
                    v_flex()
                        .min_w(px(0.))
                        .child(div().text_sm().child(self.tr(name)))
                        .child(muted_xs(note, cx)),
                );
            row = row.child(
                div()
                    .debug_selector(move || format!("settings-chat-agent-{id}"))
                    .child(card),
            );
        }
        let agent = blk!(self.tr("Agent"); row);
        let command = if custom {
            let save = act!(cx; "chat-command-save"; self.tr("Use this command"); Outline; |t, cx| {
                let v = t.chat_command_input.read(cx).value().trim().to_owned();
                t.set_chat_preferences(cx, |c| c.custom_command = v);
            });
            let inp = div()
                .flex_1()
                .min_w(px(200.))
                .max_w(px(420.))
                .child(gpui_component::input::Input::new(&self.chat_command_input));
            let warn = danger_xs(self.tr("This custom agent has no fence of its own: only Scoutr's refusal keeps it to Scoutr's tools."), cx);
            blk!(self.tr("Command"); v_flex().gap_2().child(hw().child(inp).child(save)).child(warn))
        } else {
            let p = agent_chat::preset(&c.agent).unwrap_or(&agent_chat::PRESETS[0]);
            let line = std::iter::once(p.program)
                .chain(p.args.iter().copied())
                .collect::<Vec<_>>()
                .join(" ");
            let code = div()
                .px_2()
                .py_1()
                .rounded_sm()
                .bg(cx.theme().group_box)
                .text_xs();
            blk!(self.tr("Command"); hw().child(code.font_family(cx.theme().mono_font_family.clone()).child(line)))
        };
        let login = (c.agent == "claude").then(|| {
            let mut row = hw();
            for (i, l) in ClaudeLogin::ALL.into_iter().enumerate() {
                let b = act!(cx; ("chat-claude-login", i); self.tr(l.label()); Btn::toggle(c.claude_login == l); |t, cx| t.set_chat_preferences(cx, move |c| c.claude_login = l));
                row = row.child(b);
            }
            let note = match c.claude_login {
                ClaudeLogin::Subscription => format!(
                    "{} {} {CLAUDE_API_KEY_ENV}.",
                    self.tr("Claude uses the login of your own Claude Code."),
                    self.tr("Scoutr hides this variable from it, so an exported key is not billed:")
                ),
                ClaudeLogin::ApiKey => {
                    let set = std::env::var_os(CLAUDE_API_KEY_ENV).is_some_and(|v| !v.is_empty());
                    let state = self.tr(["It isn't set where Scoutr started.", "It is set."][usize::from(set)]);
                    format!("{} {CLAUDE_API_KEY_ENV}. {state}", self.tr("Scoutr never stores the key: Claude reads it from"))
                }
            };
            blk!(self.tr("Claude: subscription or API key"); v_flex().gap_1().child(row).child(muted_xs(note, cx)))
        });
        let pr = c.proposals;
        let p0 = act!(cx; "chat-proposals-off"; self.tr("Off"); Btn::toggle(!pr); |t, cx| t.set_chat_preferences(cx, |c| c.proposals = false));
        let p1 = act!(cx; "chat-proposals-on"; self.tr("On"); Btn::toggle(pr); |t, cx| t.set_chat_preferences(cx, |c| c.proposals = true));
        let pnote = muted_xs(
            self.tr("The agent may propose a write; you open it in Manage and save it yourself."),
            cx,
        );
        let proposals = blk!(self.tr("Write proposals"); hw().children([p0, p1]).child(pnote));
        let sub = self.tr(
            "Ask your own agent about this save. It reaches Scoutr's tools only, and reads them as Manage does.",
        );
        let card = scard_r(G::Info, self.tr("Chat"), sub, None, cx);
        let card = ds("settings-chat", card)
            .gap_4()
            .child(agent)
            .child(command);
        let pi = (c.agent == "pi").then(|| self.pi_local_settings(&c, cx));
        card.children(login)
            .children(pi)
            .child(proposals)
            .into_any_element()
    }
    fn pi_local_settings(&self, c: &ChatPreferences, cx: &mut Context<Self>) -> Div {
        use crate::chat::pi::local;
        use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
        let off = act!(cx;"pi-isolated";self.tr("Isolated");Btn::toggle(!c.pi_local);|t,cx|t.set_chat_preferences(cx,|c|c.pi_local=false));
        let on = act!(cx;"pi-local";self.tr("Use local Pi models");Btn::toggle(c.pi_local);|t,cx|t.set_chat_preferences(cx,|c|c.pi_local=true));
        let mut row = hw().child(off).child(on);
        if !c.pi_local {
            return blk!("Pi";row);
        }
        row=row.child(act!(cx;"pi-refresh";self.tr("Reload Pi models");Outline;|t,cx|t.chat.update(cx,|c,cx|c.reload_pi(cx))));
        let mut section = v_flex().gap_2().child(row);
        let chat = self.chat.read(cx);
        let Some(profile) = &chat.pi_profile else {
            return section.child(danger_xs(self.tr("Unsupported Pi profile. Use cliproxyapi on 127.0.0.1 and an absolute helper path. No fallback."),cx));
        };
        let approved = chat.pi_approved();
        let failed = chat.pi_failed;
        let selection = chat.pi_selected();
        let current_model = profile.current_model(c);
        let mut selectors = hw();
        let choices = [
            (
                "model",
                current_model.map(|m| m.id.clone()),
                profile
                    .models
                    .iter()
                    .map(|m| m.id.clone())
                    .collect::<Vec<_>>(),
            ),
            (
                "effort",
                selection.as_ref().map(|s| s.effort.clone()),
                current_model
                    .map(|m| m.levels().into_iter().map(str::to_owned).collect())
                    .unwrap_or_default(),
            ),
        ];
        for (key, current, values) in choices {
            if values.is_empty() {
                continue;
            }
            let this = cx.entity().downgrade();
            let text = current
                .clone()
                .unwrap_or_else(|| self.tr("Choose…").to_owned());
            let selector = Button::new(if key == "model" {
                "pi-local-model"
            } else {
                "pi-local-effort"
            })
            .small()
            .outline()
            .label(text)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.scrollable(values.len() > 8);
                for value in &values {
                    let this = this.clone();
                    let selected = value.clone();
                    menu = menu.item(
                        PopupMenuItem::new(value.clone())
                            .checked(current.as_ref() == Some(value))
                            .on_click(move |_, _, cx| {
                                let _ = this.update(cx, |t, cx| {
                                    t.set_chat_preferences(cx, |c| {
                                        let choices =
                                            c.choices.entry(local::CHOICES.into()).or_default();
                                        if key == "model" {
                                            choices.remove("effort");
                                        }
                                        choices.insert(key.into(), selected.clone());
                                    })
                                });
                            }),
                    );
                }
                menu
            });
            selectors = selectors
                .child(muted_xs(
                    self.tr(if key == "model" { "Model" } else { "Reasoning" }),
                    cx,
                ))
                .child(selector);
        }
        section = section.child(selectors);
        if current_model.is_none() {
            section = section.child(danger_xs(
                self.tr(if profile.models.is_empty() {
                    "This profile has no compatible local model."
                } else {
                    "Choose a compatible local model. No fallback."
                }),
                cx,
            ));
        }
        if !profile.excluded.is_empty() {
            section = section
                .child(muted_xs(
                    format!(
                        "{} ({})",
                        self.tr("Excluded models"),
                        profile.excluded.len()
                    ),
                    cx,
                ))
                .child(
                    v_flex()
                        .id("pi-excluded-models")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(profile.excluded.iter().map(|model| {
                            let name = match &model.id {
                                Some(id) => format!("#{} · {id}", model.position),
                                None => format!("#{}", model.position),
                            };
                            muted_xs(format!("{name}: {}", self.tr(model.reason.label())), cx)
                        })),
                );
        }
        let mut info = v_flex()
            .gap_1()
            .text_xs()
            .font_family(cx.theme().mono_font_family.clone())
            .child(local::PROVIDER);
        // Keep the entire approved target visible, even in narrow windows.
        for value in [
            format!("{}/responses", profile.base_url),
            profile.command.clone(),
        ] {
            let mut field = v_flex();
            for chunk in value.as_bytes().chunks(34) {
                field = field.child(String::from_utf8_lossy(chunk).into_owned());
            }
            info = info.child(field);
        }
        section=section.child(info)
            .child(muted_xs(self.tr("On send, Pi can run this program for each request and send its output as a key, along with your question and save context, to this endpoint. It may forward data and bill you. Trust both first."),cx));
        if failed {
            section = section.child(danger_xs(
                self.tr("Profile changed or helper unavailable. Review and reload."),
                cx,
            ));
        }
        if approved {
            section=section.child(hw().child(act!(cx;"pi-revoke";self.tr("Revoke authorization");Outline;|t,cx|t.chat.update(cx,|c,cx|c.reload_pi(cx)))));
        } else if let Some(reviewed) = selection {
            section=section.child(hw().child(act!(cx;"pi-approve";self.tr("Authorize this helper and destination for this session");Outline;|t,cx|t.chat.update(cx,|c,cx|c.approve_pi(&reviewed,cx)))));
        }
        section
    }
    pub(crate) fn render_live_bridge_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (dp, m, t) = (&self.display_preferences, &self.manage, cx.theme());
        let (fog, poll, prob) = (dp.fog_of_war, dp.auto_poll_live, m.probing_live);
        let (doc, setup, copied) = (m.doctor_running, m.setup_running, m.launch_option_copied);
        let (ok_c, mf, gb) = (t.success, t.muted_foreground, t.group_box);
        let (st_txt, conn) = m.connection_summary_in(dp.language);
        let outcome = m.setup_outcome.clone();
        let status = medium_xs(st_txt).text_color([mf, ok_c][usize::from(conn)]);
        let b_sv = act!(cx; "save-bridge-addr"; self.tr("Save & Test"); Outline; |t, cx| t.save_bridge_addr_setting(cx));
        let b_df = act!(cx; "reset-bridge-addr"; self.tr("Use default"); Ghost; |t, w, cx| (t.bridge_addr_input.update(cx, |i, cx| i.set_value("", w, cx)), t.save_bridge_addr_setting(cx)));
        let addr = blk!(self.tr("Bridge address (blank uses FM_BRIDGE_ADDR or 127.0.0.1:27127)"); hw().child(div().w(px(260.)).max_w_full().child(gpui_component::input::Input::new(&self.bridge_addr_input))).children([b_sv.disabled(prob), b_df]));
        let fb0 = act!(cx; "settings-fog-off"; self.tr("Off · Full save data"); Btn::toggle(!fog); |t, cx| t.set_fog_of_war(false, cx));
        let fb1 = act!(cx; "settings-fog-on"; self.tr("On · Hide CA/PA & rivals"); Btn::toggle(fog); |t, cx| t.set_fog_of_war(true, cx));
        let fog = blk!(self.tr("Fog of War for save actions in Manage"); hw().children([fb0, fb1]));
        let pb = act!(cx; "settings-autopoll-toggle" => "settings-autopoll-toggle"; self.tr(["Auto-poll · Off", "Auto-poll · On"][usize::from(poll)]); Btn::toggle(poll); false; |t, cx| t.set_auto_poll_live(!poll, cx));
        let poll_b = blk!(self.tr("Auto-poll Live Bridge (5s)"); hw().children([pb, muted_xs(self.tr("Refreshes live game connection state every 5 seconds on Manage and Home."), cx)]));
        let opt = fm_mcp::setup::LAUNCH_OPTION;
        let code = div().px_2().py_1().rounded_sm().bg(gb).text_xs().child(opt);
        let cb = act!(cx; "settings-copy-launch-opt"; self.tr(["Copy launch option", "Copied"][usize::from(copied)]); Ghost; |t, cx| (cx.write_to_clipboard(gpui::ClipboardItem::new_string(opt.to_owned())), t.manage.launch_option_copied = true, cx.notify()));
        let launch_b =
            blk!(self.tr("Steam launch option (Linux / Proton)"); hw().child(code).child(cb));
        let busy = doc || setup;
        let a1 = act!(cx; "settings-bridge-doctor" => "settings-run-doctor"; G::Refresh; self.tr(["Check Bridge Setup (Doctor)", "Checking setup…"][usize::from(doc)]); Outline; busy; |t, cx| t.start_bridge_doctor(cx));
        let a2 = act!(cx; "settings-setup-preview" => "settings-setup-preview"; self.tr("Preview Plugin Setup"); Outline; busy; |t, cx| t.start_bridge_setup(true, cx));
        let a3 = act!(cx; "settings-setup-install" => "settings-setup-install"; self.tr(["Install / Update Plugin", "Installing…"][usize::from(setup)]); Primary; busy; |t, cx| t.start_bridge_setup(false, cx));
        let a4 = act!(cx; "settings-open-manage"; self.tr("Open Manage Workspace"); Ghost; |t, cx| t.open_manage_view(cx));
        let acts = hw().children([a1, a2, a3]).child(a4);
        let out_el = outcome.map(|(dry, res)| match res {
            Ok(steps) => {
                let h0 = self.tr("Plugin Setup Completed");
                let h1 = self.tr("Plugin Setup Preview (no files written)");
                let ls = steps.into_iter().map(|s| {
                    let (ch, c) = [("•", mf), ("✓", ok_c)][usize::from(s.done)];
                    text_xs(format!("{ch} {}", s.what)).text_color(c)
                });
                let b = v_flex().gap_1().p_2().rounded_md().bg(gb);
                let b = ds("settings-setup-steps", b);
                b.child(bold_xs([h0, h1][usize::from(dry)])).children(ls)
            }
            Err(err) => danger_xs(format!("Setup failed: {err}"), cx),
        });
        let has_d = !self.manage.doctor_checks.is_empty();
        let doc_el = has_d.then(|| self.render_doctor_checks_list(cx));
        let sub = self.tr("Connect directly to Football Manager through the FmAgent BepInEx plugin — no MCP client needed.");
        let ttl = self.tr("Live game bridge");
        let c = scard_r(G::Shield, ttl, sub, Some(status), cx);
        let c = ds("settings-live-bridge", c).children([addr, fog, poll_b, launch_b, acts]);
        c.children(out_el).children(doc_el).into_any_element()
    }
}
