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
use gpui_component::text::TextView;

type L = i18n::Language;

/// One string in the window's language.
fn t(lang: L, key: &'static str) -> &'static str {
    i18n::tr(lang, key)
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
        let width = self.display_preferences.chat.width;
        let (lo, hi) = preferences::CHAT_WIDTH;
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
                            .size_range(px(lo)..px(hi))
                            .child(panel),
                    )
                    .on_resize(move |state, _, cx| {
                        let Some(size) = state.read(cx).sizes().get(1).copied() else {
                            return;
                        };
                        let _ = view.update(cx, |t, _| {
                            t.display_preferences.chat.width = f32::from(size).clamp(lo, hi);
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
        if let Some(n) = notice {
            panel = panel.child(div().mx_3().mb_2().child(muted_xs(n, cx)));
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
        let busy = matches!(c.status(), Status::Starting | Status::Answering);
        let live = matches!(c.status(), Status::Ready | Status::Answering);
        let label = c.agent_label();
        let theme = cx.theme();
        let dot_color = if live {
            theme.success
        } else if busy {
            theme.warning
        } else {
            theme.muted_foreground
        };
        let history = btn(
            "chat-history",
            "≡",
            Btn::tab(self.chat_ui.history_open),
            on!(cx, |t, cx| {
                t.chat_ui.history_open = !t.chat_ui.history_open;
                if t.chat_ui.history_open {
                    t.chat.update(cx, |c, cx| c.load_history(cx));
                }
                cx.notify()
            }),
        )
        .tooltip(t(lang, "Conversations"));
        let new = btn(
            "chat-new",
            "＋",
            CGhost,
            on!(cx, |t, cx| {
                t.chat_ui = ChatUi {
                    resize: t.chat_ui.resize.take(),
                    ..ChatUi::default()
                };
                t.chat.update(cx, |c, cx| c.new_conversation(cx))
            }),
        )
        .tooltip(t(lang, "New conversation"));
        let close = btn(
            "chat-close",
            "✕",
            CGhost,
            on_w!(cx, |t, w, cx| t.set_chat_open(false, w, cx)),
        )
        .tooltip(t(lang, "Close the Chat (Ctrl+J)"));
        let title = c
            .thread
            .title
            .clone()
            .or_else(|| c.thread.first_question().map(str::to_owned))
            .unwrap_or_else(|| t(lang, "Chat").to_owned());
        h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .child(history)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_sm()
                    .font_weight(FW::SEMIBOLD)
                    .child(title),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(dot_color))
                    .child(div().text_xs().child(label)),
            )
            .child(new)
            .child(close)
            .into_any_element()
    }

    /// The model, effort and speed the agent offers, and the session's limits.
    fn chat_selectors(&self, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let chat = self.chat.clone();
        let c = chat.read(cx);
        let mut row = h_flex().px_3().pb_2().gap_1().flex_wrap().items_center();
        for (i, option) in c.choices().into_iter().enumerate() {
            debug_assert!(user_may_set(option));
            let values = session::values(option);
            let current = session::current_value(option).unwrap_or_default();
            let shown = values
                .iter()
                .find(|(v, _)| *v == current)
                .map_or(current.clone(), |(_, n)| n.clone());
            let id = option.id.0.to_string();
            let chat = chat.clone();
            let button = Button::new(("chat-option", i))
                .compact()
                .ghost()
                .small()
                .label(format!("{} ▾", shown))
                .tooltip(option.name.clone())
                .dropdown_menu(move |mut menu, _, _| {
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
        let fog = if self.display_preferences.fog_of_war {
            t(lang, "fog of war on")
        } else {
            t(lang, "fog of war off")
        };
        row.child(muted_xs(format!("· {} · {fog}", t(lang, "read-only")), cx))
            .into_any_element()
    }

    fn chat_welcome(&self, lang: L, cx: &mut Cx<'_>) -> AnyElement {
        let starting = matches!(self.chat.read(cx).status(), Status::Starting);
        let mut col = v_flex().p_4().gap_3();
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
            col = col.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(btn(
                        ("chat-suggest", i),
                        format!("/{}", c.name),
                        COutline,
                        f,
                    ))
                    .child(muted_xs(label, cx)),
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
            .child(div().text_sm().child(hint.to_owned()))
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
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().text_sm().truncate().child(c.title.clone()))
                            .child(muted_xs(format!("{when} · {}", c.agent), cx)),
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
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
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
            btn("chat-stop", t(lang, "Stop"), Outline, move |_, _, cx| {
                chat.update(cx, |c, cx| c.cancel(cx))
            })
        } else {
            btn(
                "chat-send",
                t(lang, "Send"),
                Primary,
                on_w!(cx, |t, w, cx| {
                    let text = t.chat_input.read(cx).value().to_string();
                    set_inp(&t.chat_input, String::new(), w, cx);
                    t.send_chat(text, cx)
                }),
            )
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
                .text_xs()
                .text_color(color)
                .child(format!("{} / {}", tokens(used), tokens(size)))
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
        v_flex()
            .p_3()
            .gap_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(Input::new(&self.chat_input)),
                    )
                    .child(action),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        muted_xs(t(lang, "Enter sends · Shift+Enter new line · @ · /"), cx)
                            .flex_1(),
                    )
                    .children(busy)
                    .children(meter),
            )
            .into_any_element()
    }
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
                .child(muted_xs(if open { "▾" } else { "▸" }, cx))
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
            let marks: String = calls
                .iter()
                .map(|c| match c.state {
                    CallState::Done => '✓',
                    CallState::Failed => '✗',
                    CallState::Running => '…',
                })
                .collect();
            let head = h_flex()
                .id(("chat-tools", ix))
                .debug_selector(move || format!("chat-tools-{ix}"))
                .gap_2()
                .items_center()
                .cursor_pointer()
                .on_click(toggle(view, chat))
                .child(muted_xs(if open { "▾" } else { "▸" }, cx))
                .child(div().text_xs().font_weight(FW::MEDIUM).child(format!(
                    "{} · {}",
                    t(lang, "Consulted Scoutr"),
                    calls.len()
                )))
                .child(
                    div()
                        .text_xs()
                        .text_color(if failed {
                            theme.danger
                        } else if running {
                            theme.muted_foreground
                        } else {
                            theme.success
                        })
                        .child(marks),
                );
            let mut col = v_flex().gap_1().child(head);
            if open {
                for c in calls {
                    let (mark, color) = match c.state {
                        CallState::Done => ("✓", theme.success),
                        CallState::Failed => ("✗", theme.danger),
                        CallState::Running => ("…", theme.muted_foreground),
                    };
                    col = col.child(
                        h_flex()
                            .pl_4()
                            .gap_2()
                            .text_xs()
                            .child(div().text_color(color).child(mark))
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .child(c.tool),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_color(theme.muted_foreground)
                                    .child(c.detail),
                            ),
                    );
                }
            }
            col.into_any_element()
        }
        Entry::Foreign { title, state, .. } => {
            let text = match state {
                ForeignState::Blocked | ForeignState::Attempted => {
                    format!("⛔ {} {title}", t(lang, "Blocked: the agent tried to use"))
                }
                ForeignState::Ran => format!(
                    "⚠ {}: {title}",
                    t(lang, "The agent ran a tool outside Scoutr")
                ),
            };
            div()
                .px_2()
                .py_1()
                .rounded_md()
                .bg(theme.danger.opacity(0.10))
                .text_xs()
                .text_color(theme.danger)
                .child(text)
                .into_any_element()
        }
        Entry::Answer { text } => {
            let copy = {
                let text = text.clone();
                Button::new(("chat-copy", ix))
                    .compact()
                    .ghost()
                    .xsmall()
                    .label(t(lang, "Copy"))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                    })
            };
            v_flex()
                .gap_1()
                .child(
                    TextView::markdown(("chat-answer", ix), text, w, cx)
                        .selectable(true)
                        .text_sm(),
                )
                .child(h_flex().justify_end().child(copy))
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
                    StepState::Done => "✓",
                    StepState::Active => "▸",
                    StepState::Pending => "○",
                };
                col = col.child(div().text_xs().child(format!("{mark} {}", s.text)));
            }
            col.into_any_element()
        }
        Entry::Proposal { proposal, .. } => {
            let title = crate::chat::thread::tool_title(&proposal.tool);
            let (tool, args) = (proposal.tool.clone(), proposal.arguments.clone());
            let view2 = view.clone();
            let open_btn = btn(
                ("chat-proposal-open", ix),
                t(lang, "Open in Manage"),
                Primary,
                move |_, w, cx| {
                    let _ = view2.update(cx, |t, cx| t.open_proposal(&tool, &args, w, cx));
                },
            )
            .disabled(!proposals);
            v_flex()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(theme.primary)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(pill(t(lang, "Proposal"), cx))
                        .child(muted_xs(title, cx)),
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
        .child(div().text_sm().child(format!(
            "{} {}{}",
            t(lang, "The agent wants to use"),
            p.title,
            if p.detail.is_empty() {
                String::new()
            } else {
                format!(" · {}", p.detail)
            }
        )))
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
