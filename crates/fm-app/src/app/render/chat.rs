//! The Chat panel, docked to the right of any view.

use super::super::chat::{ChatUi, at_word, home_signals, slash_word};
use super::super::*;
use super::ui::{Btn::*, *};
use crate::chat::acp::{RequestId, user_may_set};
use crate::chat::commands::Match;
use crate::chat::session::{self, ChatSession, Status};
use crate::chat::thread::{
    Answer, CallState, ChoiceKind, Ending, Entry, ForeignState, Permission, StepState,
};
use gpui::FontWeight as FW;
use gpui::{ClipboardItem, ListSizingBehavior, list};
use gpui_component::input::Input;
use gpui_component::menu::DropdownMenu as _;
use gpui_component::menu::PopupMenuItem;
use gpui_component::resizable::{h_resizable, resizable_panel};
use gpui_component::spinner::Spinner;
use gpui_component::text::TextView;
use gpui_component::tooltip::Tooltip;
use gpui_component::{Selectable, Size};

type L = i18n::Language;

/// One string in the window's language.
fn t(lang: L, key: &'static str) -> &'static str {
    i18n::tr(lang, key)
}

/// What an agent's option is, when the panel can tell from its id or name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OptionKind {
    Effort,
    Speed,
    Other,
}

fn option_kind(id: &str, name: &str) -> OptionKind {
    let is = |words: &[&str]| {
        words
            .iter()
            .any(|w| id.to_lowercase().contains(w) || name.contains(w))
    };
    if is(&["effort", "reasoning", "thought"]) {
        OptionKind::Effort
    } else if is(&["fast", "speed"]) {
        OptionKind::Speed
    } else {
        OptionKind::Other
    }
}

/// Whether a speed option's value reads as on or off; `None` for any other wording.
fn speed_on(value: &str) -> Option<bool> {
    match value.to_lowercase().as_str() {
        "on" | "true" | "fast" | "enabled" => Some(true),
        "off" | "false" | "standard" | "normal" | "default" | "disabled" => Some(false),
        _ => None,
    }
}

/// Tokens as the meter shows them: `38k`, `1.2M`.
pub(crate) fn tokens(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{}k", n / 1_000),
        _ => {
            let m = n as f64 / 1_000_000.0;
            if m.fract() < 0.05 {
                format!("{m:.0}M")
            } else {
                format!("{m:.1}M")
            }
        }
    }
}

impl FmScoutr {
    /// Home's signals, each with a way into the Chat. Scoutr works them out itself, without AI.
    pub(crate) fn render_home_signals(
        &mut self,
        data: &crate::dashboard_view::DashboardData,
        cx: &mut Cx<'_>,
    ) -> Option<AnyElement> {
        let signals = home_signals(data, self.display_preferences.language);
        if signals.is_empty() {
            return None;
        }
        let lang = self.display_preferences.language;
        let theme = cx.theme();
        let (gb, bd, mf) = (theme.group_box, theme.border, theme.muted_foreground);
        let mut card = v_flex()
            .debug_selector(|| String::from("home-signals"))
            .w_full()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(gb)
            .border_1()
            .border_color(bd)
            .child(
                div()
                    .text_xs()
                    .font_weight(FW::SEMIBOLD)
                    .text_color(mf)
                    .child(t(lang, "Signals").to_uppercase()),
            );
        for (i, s) in signals.into_iter().enumerate() {
            let mut row = h_flex()
                .gap_2()
                .items_center()
                .justify_between()
                .child(div().text_sm().min_w(px(0.)).flex_1().child(s.text));
            let mut acts = h_flex().gap_1().flex_shrink_0();
            if let Some(b) = s.briefing {
                let f = on_w!(cx, move |this, w, cx| this.ask_chat(&b, w, cx));
                acts = acts.child(btn(
                    ("home-signal-briefing", i),
                    t(lang, "Briefing"),
                    Outline,
                    f,
                ));
            }
            let q = s.question;
            let f = on_w!(cx, move |this, w, cx| this.draft_chat(&q, w, cx));
            acts = acts.child(btn(
                ("home-signal-ask", i),
                t(lang, "Ask the Chat"),
                Ghost,
                f,
            ));
            row = row.child(acts);
            card = card.child(row);
        }
        Some(card.into_any_element())
    }

    /// The main view, with the Chat beside it when it is open.
    pub(crate) fn with_chat(
        &mut self,
        main: AnyElement,
        w: &mut Window,
        cx: &mut Cx<'_>,
    ) -> AnyElement {
        if !self.display_preferences.chat.open {
            return main;
        }
        // Language, fog of war and the bridge are set elsewhere; the session restarts only when
        // one it was started with has changed.
        self.sync_chat_settings(cx);
        let state = self
            .chat_ui
            .resize
            .get_or_insert_with(|| cx.new(|_| Default::default()))
            .clone();
        let side = sidebar_width(w, self.sidebar_collapsed);
        let room = (f32::from(w.viewport_size().width) - side).max(0.);
        let (lo, hi) = preferences::CHAT_WIDTH;
        // Leave enough room for the main view beside the Chat on narrow or half-screen windows,
        // without permanently overwriting the user's preferred width when room returns.
        const MIN_MAIN: f32 = 340.0;
        let max_chat = (room - MIN_MAIN).clamp(lo, hi);
        let width = self.display_preferences.chat.width.clamp(lo, max_chat);
        let panel = self.render_chat_panel(w, cx);
        let view = cx.entity().downgrade();
        h_flex()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .child(
                h_resizable("chat-split")
                    .with_state(&state)
                    .child(resizable_panel().child(main))
                    .child(
                        resizable_panel()
                            .size(px(width))
                            .size_range(px(lo)..px(max_chat))
                            .child(panel),
                    )
                    .on_resize(move |state, _, cx| {
                        let Some(size) = state.read(cx).sizes().get(1).copied() else {
                            return;
                        };
                        let px_width = f32::from(size).clamp(lo, hi);
                        if max_chat < hi && px_width >= max_chat - 0.5 {
                            return;
                        }
                        let _ = view.update(cx, |t, _| {
                            t.display_preferences.chat.width = px_width;
                            t.save_display_preferences();
                        });
                    }),
            )
            .into_any_element()
    }

    fn render_chat_panel(&mut self, w: &mut Window, cx: &mut Cx<'_>) -> AnyElement {
        let lang = self.display_preferences.language;
        let chat = self.chat.clone();
        let theme = cx.theme().clone();
        let header = self.chat_header(lang, cx);
        let (status, has_conversation, notice, unfenced) = {
            let c = chat.read(cx);
            (
                c.status().clone(),
                c.has_conversation(),
                c.notice.clone(),
                c.unfenced(),
            )
        };
        let mut panel = v_flex()
            .debug_selector(|| String::from("chat-panel"))
            .size_full()
            .min_w(px(0.))
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(header)
            .child(self.chat_selectors(lang, cx));
        if unfenced {
            panel = panel.child(
                div()
                    .mx_3()
                    .mb_2()
                    .p_2()
                    .rounded_md()
                    .bg(theme.warning.opacity(0.12))
                    .text_xs()
                    .text_color(theme.warning)
                    .child(t(lang, "This custom agent has no fence of its own: only Scoutr's refusal keeps it to Scoutr's tools.")),
            );
        }
        if !self.chat_ui.history_open
            && let Some(n) = notice
        {
            let n = i18n::tr(lang, &n).to_owned();
            panel = panel.child(
                div()
                    .debug_selector(|| String::from("chat-notice"))
                    .mx_3()
                    .mb_2()
                    .child(muted_xs(n, cx)),
            );
        }
        let body: AnyElement = if self.chat_ui.history_open {
            self.chat_history(lang, cx)
        } else {
            match &status {
                Status::NoLogin { hint, methods } if !has_conversation => {
                    self.chat_no_login(hint, methods, lang, cx)
                }
                Status::Failed(e) if !has_conversation => self.chat_failed(e, lang, cx),
                _ if !has_conversation => self.chat_welcome(lang, cx),
                _ => self.chat_thread(w, cx),
            }
        };
        panel = panel.child(
            div()
                .debug_selector(|| String::from("chat-body"))
                .flex_1()
                .min_h(px(0.))
                .child(body),
        );
        // A conversation stays in view while the agent asks for a sign-in.
        if let Status::NoLogin { hint, methods } = &status
            && has_conversation
        {
            panel = panel.child(self.chat_no_login(hint, methods, lang, cx));
        }
        if let Status::Failed(e) = &status
            && has_conversation
        {
            let retry = btn("chat-retry-inline", t(lang, "Try again"), Outline, {
                let chat = chat.clone();
                move |_, _, cx| chat.update(cx, |c, cx| c.retry(cx))
            });
            panel = panel.child(
                h_flex()
                    .mx_3()
                    .gap_2()
                    .items_center()
                    .child(danger_xs(e.clone(), cx).flex_1())
                    .child(retry),
            );
        }
        panel = panel.children(self.chat_menu(lang, cx));
        panel
            .child(self.chat_composer(&status, lang, cx))
            .into_any_element()
    }

    fn chat_header(&self, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let c = self.chat.read(cx);
        let title = c
            .thread
            .title
            .clone()
            .or_else(|| c.thread.first_question().map(str::to_owned))
            .unwrap_or_else(|| t(lang, "Chat").to_owned());
        let icon = |id: &'static str, glyph: Glyph, tip: &'static str| {
            Button::new(id)
                .compact()
                .ghost()
                .small()
                .icon(glyph)
                .tooltip(t(lang, tip))
        };
        let history = icon("chat-history", Glyph::Messages, "Conversations")
            .selected(self.chat_ui.history_open)
            .on_click(on!(cx, |t, cx| {
                t.chat_ui.history_open = !t.chat_ui.history_open;
                if t.chat_ui.history_open {
                    t.chat.update(cx, |c, cx| c.load_history(cx));
                }
                cx.notify()
            }));
        let new =
            icon("chat-new", Glyph::SquarePen, "New conversation").on_click(on!(cx, |t, cx| {
                t.chat_ui = ChatUi {
                    resize: t.chat_ui.resize.take(),
                    previous_focus: t.chat_ui.previous_focus.take(),
                    ..ChatUi::default()
                };
                t.chat.update(cx, |c, cx| {
                    c.new_conversation(cx);
                    c.warm_up(cx);
                })
            }));
        let close = icon("chat-close", Glyph::X, "Close the Chat (Ctrl+J)")
            .on_click(on_w!(cx, |t, w, cx| t.set_chat_open(false, w, cx)));
        h_flex()
            .px_2()
            .py_2()
            .gap_1()
            .items_center()
            .child(history)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .line_clamp(1)
                    .text_ellipsis()
                    .px_1()
                    .text_sm()
                    .font_weight(FW::SEMIBOLD)
                    .child(title),
            )
            .child(new)
            .child(
                div()
                    .debug_selector(|| "chat-toggle-shortcut".to_owned())
                    .px_1()
                    .text_xs()
                    .whitespace_nowrap()
                    .text_color(cx.theme().muted_foreground)
                    .child("Ctrl+J"),
            )
            .child(close)
            .into_any_element()
    }

    /// The agent, its model, effort and speed, and the session's limits, as one compact row.
    fn chat_selectors(&self, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let chat = self.chat.clone();
        let c = chat.read(cx);
        let theme = cx.theme().clone();
        let (status_dot, status_text) = match c.status() {
            Status::Off => (theme.muted_foreground, t(lang, "Not started")),
            Status::Ready => (theme.success, t(lang, "Ready")),
            Status::Answering => (theme.success, t(lang, "Answering…")),
            Status::Starting => (theme.warning, t(lang, "Starting the agent…")),
            Status::NoLogin { .. } => (theme.muted_foreground, t(lang, "Sign-in needed")),
            Status::Failed(_) => (theme.muted_foreground, t(lang, "The agent couldn't start")),
        };
        let agent_id = c.agent_id().to_owned();
        let name = c.agent_label().split(" (").next().unwrap_or_default();
        let (glyph, color) = agent_mark(&agent_id, cx);
        let tip: SharedString = format!("{}: {name} · {status_text}", t(lang, "Agent")).into();
        let chip = h_flex()
            .id("chat-agent")
            .gap_1p5()
            .items_center()
            .px_2()
            .h(px(26.))
            .flex_shrink_0()
            .child(
                div()
                    .relative()
                    .child(Icon::new(glyph).with_size(Size::Small).text_color(color))
                    .child(
                        div()
                            .absolute()
                            .right(px(-3.))
                            .bottom(px(-3.))
                            .size(px(8.))
                            .rounded_full()
                            .bg(status_dot)
                            .border_2()
                            .border_color(theme.background),
                    ),
            )
            .child(div().text_xs().font_weight(FW::MEDIUM).child(name))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx));
        let mut row = h_flex()
            .px_2()
            .pb_2()
            .gap_0p5()
            .flex_wrap()
            .items_center()
            .child(chip);
        if let Some(local) = c.pi_selected() {
            row = row.child(muted_xs(
                format!("{} · {}", local.model.id, local.effort),
                cx,
            ));
        }
        for (i, option) in c.choices().into_iter().enumerate() {
            debug_assert!(user_may_set(option));
            let values = session::values(option);
            let current = session::current_value(option).unwrap_or_default();
            let shown = values
                .iter()
                .find(|(v, _)| *v == current)
                .map_or(current.clone(), |(_, n)| n.clone());
            let id = option.id.0.to_string();
            let kind = option_kind(&id, &option.name.to_lowercase());
            let mut button = Button::new(("chat-option", i))
                .compact()
                .ghost()
                .small()
                .dropdown_caret(true);
            button = match kind {
                OptionKind::Effort => button.icon(Glyph::Brain).label(shown.clone()),
                OptionKind::Speed => match speed_on(&current) {
                    Some(on) => button.icon(if on { Glyph::Zap } else { Glyph::ZapOff }),
                    None => button.icon(Glyph::Zap).label(shown.clone()),
                },
                OptionKind::Other => button.label(shown.clone()),
            };
            let tip = if matches!(kind, OptionKind::Speed) {
                format!("{}: {shown}", option.name)
            } else {
                option.name.clone()
            };
            let chat = chat.clone();
            let button = button.tooltip(tip).dropdown_menu(move |mut menu, _, _| {
                for (value, name) in &values {
                    let (chat, id, value) = (chat.clone(), id.clone(), value.clone());
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(value == current)
                            .on_click(move |_, _, cx| {
                                chat.update(cx, |c, cx| c.choose(&id, &value, cx))
                            }),
                    );
                }
                menu
            });
            row = row.child(button);
        }
        let mf = theme.muted_foreground;
        let (fog, fog_tip) = if self.display_preferences.fog_of_war {
            (Glyph::EyeOff, "Fog of war: on")
        } else {
            (Glyph::Eye, "Fog of war: off")
        };
        let mark = |id: &'static str, glyph: Glyph, tip: &'static str| {
            let tip = t(lang, tip);
            div()
                .id(id)
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(glyph).with_size(Size::Small).text_color(mf))
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        };
        row.child(div().flex_1())
            .child(mark(
                "chat-read-only",
                Glyph::Lock,
                "Read-only: the agent proposes, you apply",
            ))
            .child(mark("chat-fog", fog, fog_tip))
            .into_any_element()
    }

    fn chat_welcome(&self, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let starting = matches!(self.chat.read(cx).status(), Status::Starting);
        let (hover, mf) = (cx.theme().list_hover, cx.theme().muted_foreground);
        let mut col = v_flex().p_4().gap_1();
        col = col.child(muted_sm(
            t(lang, "Ask about your squad, a player or the next match. Each question carries what the window shows: the save, the club, the date, the view and the selection."),
            cx,
        ));
        if starting {
            col = col.child(muted_xs(t(lang, "Starting the agent…"), cx));
        }
        for (i, c) in crate::chat::commands::SCOUTR_COMMANDS.iter().enumerate() {
            let (label, prompt) = match lang {
                L::English => (c.label_en, c.prompt_en),
                L::Portuguese => (c.label_pt, c.prompt_pt),
            };
            let f = on_w!(cx, move |t, w, cx| t.ask_chat(prompt, w, cx));
            let glyph = match c.name {
                "squad" => Glyph::Squad,
                "opponent" => Glyph::Crosshair,
                "renew" => Glyph::FileText,
                _ => Glyph::Money,
            };
            col = col.child(
                h_flex()
                    .id(("chat-suggest", i))
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(f)
                    .child(Icon::new(glyph).with_size(Size::Small).text_color(mf))
                    .child(div().text_sm().child(label))
                    .child(muted_xs(format!("/{}", c.name), cx)),
            );
        }
        col.into_any_element()
    }

    fn chat_no_login(
        &self,
        hint: &str,
        methods: &[crate::chat::acp::AuthMethodAgent],
        lang: L,
        cx: &mut Cx<'_>,
    ) -> AnyElement {
        // The agent's own sign-in (a browser page it opens, say). Terminal methods were
        // already left out: Scoutr opens no terminal.
        let sign_ins = methods.iter().enumerate().map(|(i, m)| {
            let (chat, id) = (self.chat.clone(), m.id.clone());
            let b = btn(
                ("chat-login-method", i),
                m.name.clone(),
                Outline,
                move |_, _, cx| chat.update(cx, |c, cx| c.sign_in(id.clone(), cx)),
            );
            v_flex()
                .gap_0p5()
                .child(b)
                .children(m.description.clone().map(|d| muted_xs(d, cx)))
        });
        let chat = self.chat.clone();
        let retry = btn(
            "chat-login-retry",
            t(lang, "I've signed in, try again"),
            Primary,
            move |_, _, cx| chat.update(cx, |c, cx| c.retry(cx)),
        );
        let other = btn(
            "chat-login-other",
            t(lang, "Choose another agent"),
            Outline,
            on!(cx, |t, cx| {
                t.show_settings = true;
                cx.notify()
            }),
        );
        v_flex()
            .m_3()
            .p_3()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(title_sm(t(lang, "Sign-in needed")))
            .child(div().text_sm().child(i18n::tr(lang, hint).to_owned()))
            .children(sign_ins)
            .child(h_flex().gap_2().flex_wrap().child(retry).child(other))
            .into_any_element()
    }

    fn chat_failed(&self, e: &str, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let chat = self.chat.clone();
        let retry = btn(
            "chat-failed-retry",
            t(lang, "Try again"),
            Primary,
            move |_, _, cx| chat.update(cx, |c, cx| c.retry(cx)),
        );
        let settings = btn(
            "chat-failed-settings",
            t(lang, "Settings"),
            Outline,
            on!(cx, |t, cx| {
                t.show_settings = true;
                cx.notify()
            }),
        );
        v_flex()
            .m_3()
            .p_3()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().danger)
            .child(title_sm(t(lang, "The agent couldn't start")))
            .child(div().text_sm().child(e.to_owned()))
            .child(h_flex().gap_2().child(retry).child(settings))
            .into_any_element()
    }

    fn chat_history(&self, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let chat = self.chat.clone();
        let Some(list) = chat.read(cx).history.clone() else {
            return div()
                .p_3()
                .child(muted_xs(t(lang, "Loading…"), cx))
                .into_any_element();
        };
        if list.is_empty() {
            return div()
                .p_3()
                .child(muted_sm(
                    t(lang, "No conversations in this career yet."),
                    cx,
                ))
                .into_any_element();
        }
        let hover = cx.theme().list_hover;
        let mut col = v_flex().p_2().gap_1();
        for (i, c) in list.into_iter().enumerate() {
            let id = c.id;
            let open = on!(cx, move |t, cx| {
                t.chat_ui.history_open = false;
                t.chat_ui.expanded.clear();
                t.chat.update(cx, |c, cx| c.open_conversation(id, cx))
            });
            let del = {
                let chat = chat.clone();
                Button::new(("chat-history-delete", i))
                    .compact()
                    .ghost()
                    .small()
                    .icon(Glyph::Trash)
                    .tooltip(t(lang, "Delete"))
                    .on_click(move |_, _, cx| {
                        chat.update(cx, |c, cx| c.delete_conversation(id, cx))
                    })
            };
            let when = c
                .updated_at
                .get(..16)
                .unwrap_or(&c.updated_at)
                .replace('T', " ");
            col = col.child(
                h_flex()
                    .id(("chat-history-row", i))
                    .px_2()
                    .py_1p5()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(open)
                    .items_center()
                    .child(agent_logo(&c.agent, Size::Small, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_sm()
                                    .overflow_hidden()
                                    .line_clamp(1)
                                    .text_ellipsis()
                                    .child(c.title.clone()),
                            )
                            .child(muted_xs(when, cx)),
                    )
                    .child(del),
            );
        }
        div()
            .id("chat-history-scroll")
            .size_full()
            .overflow_y_scroll()
            .child(col)
            .into_any_element()
    }

    fn chat_thread(&self, _w: &mut Window, cx: &mut Cx<'_>) -> AnyElement {
        let chat = self.chat.clone();
        let state = chat.read(cx).list.clone();
        let view = cx.entity().downgrade();
        let expanded = Rc::new(self.chat_ui.expanded.clone());
        let lang = self.display_preferences.language;
        let proposals = self.display_preferences.chat.proposals;
        let thread = list(state, move |ix, w, cx| {
            let Some(entry) = chat.read(cx).thread.entries.get(ix).cloned() else {
                return div().into_any_element();
            };
            let open = expanded.contains(&ix);
            let row = entry_view(ix, entry, open, lang, proposals, &chat, &view, w, cx);
            div()
                .debug_selector(move || format!("chat-entry-{ix}"))
                .px_3()
                .py_1()
                .child(row)
                .into_any_element()
        })
        // The panel gives the list its height; the list scrolls inside it.
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .size_full();
        div()
            .debug_selector(|| String::from("chat-thread"))
            .size_full()
            .child(thread)
            .into_any_element()
    }

    /// The `/` or `@` menu over the box.
    fn chat_menu(&self, lang: L, cx: &mut Cx<'_>) -> Option<AnyElement> {
        let typed = self.chat_input.read(cx).value().to_string();
        let sel = self.chat_ui.menu_selected;
        let theme = cx.theme().clone();
        let row =
            |i: usize, name: String, label: String, tag: Option<&'static str>, cx: &mut Cx<'_>| {
                let pick = name.clone();
                let f = on_w!(cx, move |t, w, cx| {
                    set_inp(&t.chat_input, pick.clone(), w, cx);
                    t.chat_input.update(cx, |s, cx| s.focus(w, cx))
                });
                h_flex()
                    .id(("chat-menu", i))
                    .px_2()
                    .py_1()
                    .gap_2()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(i == sel, |d| d.bg(theme.list_hover))
                    .hover(|s| s.bg(theme.list_hover))
                    .on_click(f)
                    .child(div().text_sm().font_weight(FW::MEDIUM).child(name))
                    .child(
                        ellipsis(div().flex_1().min_w(px(0.)))
                            .text_xs()
                            .child(label),
                    )
                    .children(tag.map(|tag| muted_xs(tag, cx)))
                    .into_any_element()
            };
        let mut items = Vec::new();
        if let Some(word) = slash_word(&typed) {
            let matches: Vec<(String, String, Option<&'static str>)> = self
                .chat
                .read(cx)
                .command_matches(word)
                .into_iter()
                .map(|m| match m {
                    Match::Scoutr(c) => (
                        format!("/{}", c.name),
                        match lang {
                            L::English => c.label_en,
                            L::Portuguese => c.label_pt,
                        }
                        .to_owned(),
                        None,
                    ),
                    Match::Agent(c) => (
                        format!("/{}", c.name),
                        c.description.clone(),
                        Some(t(lang, "From the agent")),
                    ),
                })
                .collect();
            for (i, (name, label, tag)) in matches.into_iter().enumerate() {
                items.push(row(i, name, label, tag, cx));
            }
        } else if let Some((start, word)) = at_word(&typed) {
            let before = typed[..start].to_owned();
            for (i, m) in self.chat_mentions(word).into_iter().enumerate() {
                let text = format!("{before}@{} ", m.label);
                let (label, meaning) = (m.label.clone(), m.meaning.clone());
                let f = on_w!(cx, move |t, w, cx| {
                    t.chat_ui.mentions.push((label.clone(), meaning.clone()));
                    set_inp(&t.chat_input, text.clone(), w, cx);
                    t.chat_input.update(cx, |s, cx| s.focus(w, cx))
                });
                items.push(
                    h_flex()
                        .id(("chat-mention", i))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .rounded_sm()
                        .cursor_pointer()
                        .when(i == sel, |d| d.bg(theme.list_hover))
                        .hover(|s| s.bg(theme.list_hover))
                        .on_click(f)
                        .child(div().text_sm().child(m.label))
                        .child(muted_xs(m.detail, cx))
                        .into_any_element(),
                );
            }
        }
        (!items.is_empty()).then(|| {
            v_flex()
                .mx_3()
                .p_1()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .children(items)
                .into_any_element()
        })
    }

    fn chat_composer(&self, status: &Status, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let answering = matches!(status, Status::Answering);
        let starting = matches!(status, Status::Starting);
        let chat = self.chat.clone();
        let action = if answering {
            Button::new("chat-stop")
                .primary()
                .small()
                .compact()
                .rounded(px(999.))
                .icon(Glyph::Square)
                .tooltip(t(lang, "Stop"))
                .on_click(move |_, _, cx| chat.update(cx, |c, cx| c.cancel(cx)))
        } else {
            Button::new("chat-send")
                .primary()
                .small()
                .compact()
                .rounded(px(999.))
                .icon(Glyph::ArrowUp)
                .tooltip(t(lang, "Send (Enter) · Shift+Enter for a new line"))
                .on_click(on_w!(cx, |t, w, cx| {
                    let text = t.chat_input.read(cx).value().to_string();
                    if t.send_chat(text, cx) {
                        set_inp(&t.chat_input, String::new(), w, cx);
                    }
                }))
        };
        // `@` and `/` start a mention or a command, as typing them does.
        let insert = |id: &'static str, glyph: Glyph, tip: &'static str, ch: char| {
            Button::new(id)
                .ghost()
                .small()
                .compact()
                .icon(glyph)
                .tooltip(t(lang, tip))
                .on_click(on_w!(cx, move |t, w, cx| {
                    let mut text = t.chat_input.read(cx).value().to_string();
                    if !text.is_empty() && !text.ends_with(char::is_whitespace) {
                        text.push(' ');
                    }
                    text.push(ch);
                    set_inp(&t.chat_input, text, w, cx);
                    t.chat_input.update(cx, |s, cx| s.focus(w, cx))
                }))
        };
        let usage = self.chat.read(cx).thread.usage;
        let meter = usage.map(|(used, size)| {
            let share = if size > 0 {
                used as f32 / size as f32
            } else {
                0.
            };
            let theme = cx.theme();
            let color = if share > 0.85 {
                theme.warning
            } else {
                theme.muted_foreground
            };
            div()
                .id("chat-context")
                .text_xs()
                .text_color(color)
                .child(format!("{} / {}", tokens(used), tokens(size)))
                .tooltip({
                    let tip = t(lang, "Context used");
                    move |w, cx| Tooltip::new(tip).build(w, cx)
                })
        });
        let busy = (answering || starting).then(|| {
            muted_xs(
                if starting {
                    t(lang, "Starting the agent…")
                } else {
                    t(lang, "Answering…")
                },
                cx,
            )
        });
        let theme = cx.theme();
        div()
            .p_3()
            .border_t_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .gap_1()
                    .px_2()
                    .pt_1()
                    .pb_1p5()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.3))
                    .child(Input::new(&self.chat_input).appearance(false))
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(insert(
                                "chat-at",
                                Glyph::AtSign,
                                "Mention a player, club or staff (@)",
                                '@',
                            ))
                            .child(insert("chat-slash", Glyph::Slash, "Commands (/)", '/'))
                            .child(div().flex_1())
                            .children(busy)
                            .children(meter)
                            .child(action),
                    ),
            )
            .into_any_element()
    }
}

/// A small icon in the thread, in one colour.
fn mark_icon(glyph: Glyph, color: gpui::Hsla) -> AnyElement {
    Icon::new(glyph)
        .with_size(Size::Small)
        .text_color(color)
        .into_any_element()
}

/// The disclosure arrow of a collapsible entry.
fn chevron(open: bool, color: gpui::Hsla) -> AnyElement {
    mark_icon(
        if open {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        },
        color,
    )
}

#[allow(clippy::too_many_arguments)]
fn entry_view(
    ix: usize,
    entry: Entry,
    open: bool,
    lang: L,
    proposals: bool,
    chat: &Entity<ChatSession>,
    view: &WeakEntity<FmScoutr>,
    w: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme().clone();
    let toggle = |view: &WeakEntity<FmScoutr>, chat: &Entity<ChatSession>| {
        let (view, list) = (view.clone(), chat.read(cx).list.clone());
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |t, cx| {
                let e = &mut t.chat_ui.expanded;
                if !e.remove(&ix) {
                    e.insert(ix);
                }
                list.splice(ix..ix + 1, 1);
                cx.notify();
            });
        }
    };
    match entry {
        Entry::Question { text } => h_flex()
            .justify_end()
            .child(
                div()
                    .max_w(relative(0.85))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(theme.secondary)
                    .text_sm()
                    .child(text),
            )
            .into_any_element(),
        Entry::Thought { text } => {
            let head = h_flex()
                .id(("chat-thought", ix))
                .gap_1()
                .cursor_pointer()
                .on_click(toggle(view, chat))
                .items_center()
                .child(chevron(open, theme.muted_foreground))
                .child(muted_xs(t(lang, "Thought"), cx));
            v_flex()
                .gap_1()
                .child(head)
                .when(open, |d| {
                    d.child(
                        div()
                            .pl_3()
                            .border_l_2()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(text),
                    )
                })
                .into_any_element()
        }
        Entry::Tools { calls } => {
            let running = calls.iter().any(|c| c.state == CallState::Running);
            let failed = calls.iter().any(|c| c.state == CallState::Failed);
            let summary = if failed {
                mark_icon(Glyph::CircleX, theme.danger)
            } else if running {
                Spinner::new()
                    .icon(Glyph::LoaderCircle)
                    .with_size(Size::XSmall)
                    .color(theme.muted_foreground)
                    .into_any_element()
            } else {
                mark_icon(Glyph::Check, theme.success)
            };
            let head = h_flex()
                .id(("chat-tools", ix))
                .debug_selector(move || format!("chat-tools-{ix}"))
                .gap_1p5()
                .items_center()
                .cursor_pointer()
                .on_click(toggle(view, chat))
                .child(chevron(open, theme.muted_foreground))
                .child(
                    Icon::new(Glyph::Database)
                        .with_size(Size::Small)
                        .text_color(theme.muted_foreground),
                )
                .child(div().text_xs().font_weight(FW::MEDIUM).child(format!(
                    "{} · {}",
                    t(lang, "Consulted Scoutr"),
                    calls.len()
                )))
                .child(summary);
            let mut col = v_flex().gap_1().child(head);
            if open {
                for c in calls {
                    let mark = match c.state {
                        CallState::Done => mark_icon(Glyph::Check, theme.success),
                        CallState::Failed => mark_icon(Glyph::CircleX, theme.danger),
                        CallState::Running => Spinner::new()
                            .icon(Glyph::LoaderCircle)
                            .with_size(Size::XSmall)
                            .color(theme.muted_foreground)
                            .into_any_element(),
                    };
                    col = col.child(
                        h_flex()
                            .pl_4()
                            .gap_2()
                            .items_center()
                            .text_xs()
                            .child(mark)
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .child(c.tool),
                            )
                            .child(
                                ellipsis(div().flex_1().min_w(px(0.)))
                                    .text_color(theme.muted_foreground)
                                    .child(c.detail),
                            ),
                    );
                }
            }
            col.into_any_element()
        }
        Entry::Foreign { title, state, .. } => {
            let (glyph, text) = match state {
                ForeignState::Blocked | ForeignState::Attempted => (
                    Glyph::Ban,
                    format!("{} {title}", t(lang, "Blocked: the agent tried to use")),
                ),
                ForeignState::Ran => (
                    Glyph::TriangleAlert,
                    format!(
                        "{}: {title}",
                        t(lang, "The agent ran a tool outside Scoutr")
                    ),
                ),
            };
            h_flex()
                .gap_1p5()
                .items_center()
                .px_2()
                .py_1()
                .rounded_md()
                .bg(theme.danger.opacity(0.10))
                .text_xs()
                .text_color(theme.danger)
                .child(mark_icon(glyph, theme.danger))
                .child(div().flex_1().min_w(px(0.)).child(text))
                .into_any_element()
        }
        Entry::Answer { text } => {
            let group = SharedString::from(format!("chat-answer-group-{ix}"));
            let copy = {
                let text = text.clone();
                Button::new(("chat-copy", ix))
                    .compact()
                    .ghost()
                    .xsmall()
                    .icon(Glyph::Copy)
                    .tooltip(t(lang, "Copy"))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                    })
            };
            v_flex()
                .group(group.clone())
                .gap_1()
                .child(
                    TextView::markdown(("chat-answer", ix), text, w, cx)
                        .selectable(true)
                        .text_sm(),
                )
                .child(
                    h_flex()
                        .invisible()
                        .group_hover(group, |s| s.visible())
                        .child(copy),
                )
                .into_any_element()
        }
        Entry::Plan { steps } => {
            let mut col = v_flex()
                .gap_0p5()
                .p_2()
                .rounded_md()
                .bg(theme.group_box)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FW::MEDIUM)
                        .child(t(lang, "Plan")),
                );
            for s in steps {
                let mark = match s.state {
                    StepState::Done => mark_icon(Glyph::CircleCheck, theme.success),
                    StepState::Active => mark_icon(Glyph::ChevronRight, theme.primary),
                    StepState::Pending => mark_icon(Glyph::Circle, theme.muted_foreground),
                };
                col = col.child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .text_xs()
                        .child(mark)
                        .child(div().flex_1().min_w(px(0.)).child(s.text)),
                );
            }
            col.into_any_element()
        }
        Entry::Proposal { proposal, .. } => {
            let title = crate::chat::thread::tool_title(&proposal.tool);
            let (tool, args) = (proposal.tool.clone(), proposal.arguments.clone());
            let view2 = view.clone();
            let accent = super::player_profile_sections::readable(theme.info, cx);
            let open_btn = Button::new(("chat-proposal-open", ix))
                .primary()
                .small()
                .icon(Glyph::OpenExternal)
                .label(t(lang, "Open in Manage"))
                .on_click(move |_, w, cx| {
                    let _ = view2.update(cx, |t, cx| t.open_proposal(&tool, &args, w, cx));
                })
                .disabled(!proposals);
            v_flex()
                .gap_2()
                .py_2p5()
                .px_3()
                .rounded_md()
                .border_1()
                .border_l_4()
                .border_color(accent)
                .bg(accent.opacity(0.05))
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .text_xs()
                        .text_color(accent)
                        .child(mark_icon(Glyph::Lightbulb, accent))
                        .child(div().font_weight(FW::MEDIUM).child(t(lang, "Proposal")))
                        .child(
                            ellipsis(div().flex_1().min_w(px(0.)))
                                .text_right()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.muted_foreground)
                                .child(title),
                        ),
                )
                .child(div().text_sm().child(proposal.summary))
                .child(
                    h_flex()
                        .debug_selector(move || format!("chat-proposal-actions-{ix}"))
                        .gap_2()
                        .child(open_btn),
                )
                .into_any_element()
        }
        Entry::Permission(p) => permission_card(ix, p, lang, chat, &theme, cx),
        Entry::Error { text } => danger_xs(text, cx).into_any_element(),
        Entry::Ended { reason } => muted_xs(
            t(
                lang,
                match reason {
                    Ending::Cancelled => "You stopped the answer.",
                    Ending::Refused => "The agent refused to answer.",
                    Ending::OutOfTokens => "The answer reached the agent's token limit.",
                    Ending::TooManySteps => "The agent stopped after too many steps.",
                },
            ),
            cx,
        )
        .into_any_element(),
    }
}

fn permission_card(
    ix: usize,
    p: Permission,
    lang: L,
    chat: &Entity<ChatSession>,
    theme: &gpui_component::Theme,
    cx: &App,
) -> AnyElement {
    let mut buttons = h_flex()
        .debug_selector(move || format!("chat-permission-options-{ix}"))
        .gap_2()
        .flex_wrap();
    match &p.answer {
        Some(Answer::Picked { name, allowed }) => {
            let key = if *allowed { "Allowed" } else { "Refused" };
            buttons = buttons.child(muted_xs(format!("{} · {name}", t(lang, key)), cx));
        }
        Some(Answer::Cancelled) => buttons = buttons.child(muted_xs(t(lang, "Cancelled"), cx)),
        None => {
            for (i, choice) in p.options.iter().enumerate() {
                let style = match choice.kind {
                    ChoiceKind::AllowOnce => Primary,
                    ChoiceKind::AllowAlways => Outline,
                    ChoiceKind::RejectOnce | ChoiceKind::RejectAlways => Ghost,
                };
                let (chat, request, id): (_, RequestId, _) =
                    (chat.clone(), p.request.clone(), choice.id.clone());
                buttons = buttons.child(btn(
                    (SharedString::from(format!("chat-permission-{ix}")), i),
                    choice.name.clone(),
                    style,
                    move |_, _, cx| chat.update(cx, |c, cx| c.answer(&request, Some(&id), cx)),
                ));
            }
        }
    }
    v_flex()
        .gap_2()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(theme.warning)
        .child(
            h_flex()
                .gap_2()
                .items_start()
                .child(mark_icon(Glyph::Shield, theme.warning))
                .child(div().flex_1().min_w(px(0.)).text_sm().child(format!(
                    "{} {}{}",
                    t(lang, "The agent wants to use"),
                    p.title,
                    if p.detail.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", p.detail)
                    }
                ))),
        )
        .child(buttons)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::tokens;

    #[test]
    fn the_meter_shortens_token_counts() {
        assert_eq!(tokens(512), "512");
        assert_eq!(tokens(38_400), "38k");
        assert_eq!(tokens(1_000_000), "1M");
        assert_eq!(tokens(1_200_000), "1.2M");
    }
}
