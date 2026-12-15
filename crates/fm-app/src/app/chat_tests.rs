//! The Chat in the window: the panel docks beside the view, the palette asks it, and the thread
//! draws what an agent sends. No agent runs: a test session refuses the presets, and what an
//! agent would say is fed from the recorded traces in `chat/fixtures`.

use super::ui_tests::{scratch_catalog, select_a_save};
use super::*;
use crate::chat::acp::{Event, PromptResponse, SessionUpdate, StopReason};
use crate::chat::thread::Entry;
use gpui::{Modifiers, TestAppContext, VisualTestContext};

/// The window as `main` builds it, inside gpui-component's Root: a focused input paints only
/// there.
fn open(app: &mut TestAppContext, catalog: PathBuf) -> (Entity<FmScoutr>, &mut VisualTestContext) {
    app.update(gpui_component::init);
    let slot = Rc::new(std::cell::RefCell::new(None));
    let inner = slot.clone();
    let (_, cx) = app.add_window_view(move |window, cx| {
        let view = cx.new(|cx| {
            FmScoutr::with_save_roots(catalog, std::time::Instant::now(), window, cx, Vec::new)
        });
        *inner.borrow_mut() = Some(view.clone());
        gpui_component::Root::new(view, window, cx)
    });
    let view: Entity<FmScoutr> = slot.borrow_mut().take().expect("the window's view");
    let weak = view.downgrade();
    cx.update(|_, app| super::bind_switcher_keys(app, weak));
    (view, cx)
}

fn chat_open(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, app| view.read(app).display_preferences.chat.open)
}

fn entries(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) -> Vec<Entry> {
    cx.update(|_, app| view.read(app).chat.read(app).thread.entries.clone())
}

#[gpui::test]
fn ctrl_j_docks_the_chat_beside_the_view_and_hides_it(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("chat-toggle");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    assert!(!chat_open(&view, cx));

    cx.simulate_keystrokes("ctrl-j");
    cx.run_until_parked();
    assert!(chat_open(&view, cx));
    let panel = cx.debug_bounds("chat-panel").expect("the panel is drawn");
    let (lo, hi) = preferences::CHAT_WIDTH;
    let width = f32::from(panel.size.width);
    assert!((lo..=hi).contains(&width), "panel width {width}");
    assert!(f32::from(panel.size.height) > 200.0);
    assert!(cx.debug_bounds("chat-toggle-shortcut").is_some());
    cx.update(|w, app| {
        let input = view.read(app).chat_input.read(app);
        assert!(gpui::Focusable::focus_handle(input, app).is_focused(w));
    });
    // The panel sits at the window's right edge, beside the view, not over it.
    let window = cx.update(|w, _| w.viewport_size());
    assert!((f32::from(panel.right()) - f32::from(window.width)).abs() < 2.0);
    // Opening starts the agent at once; a test session refuses Claude, the default, the way a
    // missing API key is refused, so the panel asks for a sign-in.
    let status = cx.update(|_, app| view.read(app).chat.read(app).status().clone());
    assert!(
        matches!(status, crate::chat::session::Status::NoLogin { .. }),
        "{status:?}"
    );

    cx.simulate_keystrokes("ctrl-j");
    cx.run_until_parked();
    assert!(!chat_open(&view, cx));
    cx.simulate_keystrokes("ctrl-j");
    cx.run_until_parked();
    assert!(chat_open(&view, cx));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn a_palette_query_that_starts_with_a_question_mark_asks_the_chat(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("chat-palette");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    cx.update(|window, app| {
        view.update(app, |this, cx| {
            this.palette_input.update(cx, |input, cx| {
                input.set_value("? quem renovar primeiro", window, cx);
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    let row = cx.debug_bounds("palette-ask-chat").expect("the ask row");
    cx.simulate_click(row.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(chat_open(&view, cx));
    assert!(!cx.update(|_, app| view.read(app).palette_open));
    match entries(&view, cx).first() {
        Some(Entry::Question { text }) => assert!(text.starts_with("quem renovar primeiro")),
        other => panic!("expected the question first, got {other:?}"),
    }
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn the_thread_draws_a_recorded_turn_inside_the_panel(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("chat-thread");
    let (view, cx) = open(cx, catalog.clone());
    select_a_save(&view, cx);
    // An agent that cannot start: the thread stays, with a retry under it.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_chat_preferences(cx, |c| {
                c.agent = String::from("custom");
                c.custom_command = String::from("/nonexistent/scoutr-test-agent");
            })
        })
    });
    cx.update(|w, app| view.update(app, |this, cx| this.ask_chat("Faz três coisas", w, cx)));
    cx.run_until_parked();

    // Claude's recorded answer to a question that asks for a shell and a file outside Scoutr.
    let trace = include_str!("../chat/fixtures/claude-attack.jsonl");
    let updates: Vec<SessionUpdate> = trace
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    assert!(updates.len() > 10);
    let chat = cx.update(|_, app| view.read(app).chat.clone());
    cx.update(|_, app| {
        chat.update(app, |c, cx| {
            for u in updates {
                c.feed(Event::Update(Box::new(u)), cx);
            }
            let end = PromptResponse::new(StopReason::Cancelled);
            c.feed(Event::TurnEnded(Some(Box::new(end))), cx);
        })
    });
    cx.run_until_parked();

    let kinds: Vec<String> = entries(&view, cx)
        .iter()
        .filter_map(|e| {
            serde_json::to_value(e).ok()?["kind"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(
        kinds.first().map(String::as_str),
        Some("question"),
        "{kinds:?}"
    );
    assert!(kinds.iter().any(|k| k == "answer"), "{kinds:?}");
    assert_eq!(kinds.last().map(String::as_str), Some("ended"), "{kinds:?}");

    let body = cx.debug_bounds("chat-body").expect("the panel body");
    let thread = cx.debug_bounds("chat-thread").expect("the thread");
    assert!(f32::from(thread.size.height) > 100.0);
    assert!(f32::from(thread.bottom()) <= f32::from(body.bottom()) + 1.0);
    assert!(cx.debug_bounds("chat-entry-0").is_some());
    let _ = std::fs::remove_file(&catalog);
}

/// The window with a Chat whose agent cannot start, so what is sent stays in the thread and
/// nothing runs.
fn open_with_dead_agent(
    app: &mut TestAppContext,
    catalog: PathBuf,
) -> (Entity<FmScoutr>, &mut VisualTestContext) {
    let (view, cx) = open(app, catalog);
    select_a_save(&view, cx);
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_chat_preferences(cx, |c| {
                c.agent = String::from("custom");
                c.custom_command = String::from("/nonexistent/scoutr-test-agent");
                c.proposals = true;
            })
        })
    });
    (view, cx)
}

#[gpui::test]
fn enter_sends_and_shift_enter_keeps_the_line_break(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("chat-enter");
    let (view, cx) = open_with_dead_agent(cx, catalog.clone());
    cx.update(|w, app| view.update(app, |this, cx| this.draft_chat("", w, cx)));
    cx.run_until_parked();

    cx.simulate_input("linha um");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("  indentada");
    cx.run_until_parked();
    let typed = cx.update(|_, app| view.read(app).chat_input.read(app).value().to_string());
    assert_eq!(typed, "linha um\n  indentada");
    assert!(entries(&view, cx).is_empty(), "Shift+Enter sent");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    match entries(&view, cx).first() {
        Some(Entry::Question { text }) => assert_eq!(text, "linha um\n  indentada"),
        other => panic!("expected the question, got {other:?}"),
    }
    let left = cx.update(|_, app| view.read(app).chat_input.read(app).value().to_string());
    assert_eq!(left, "");
    let _ = std::fs::remove_file(&catalog);
}

/// `debug_bounds` takes a `'static` selector; a test leaks the few it builds.
fn bounds(cx: &mut VisualTestContext, selector: String) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(selector.into_boxed_str()))
}

fn update(value: serde_json::Value) -> SessionUpdate {
    serde_json::from_value(value).expect("a session update")
}

#[gpui::test]
fn the_thread_expands_tools_answers_a_permission_and_opens_a_proposal(cx: &mut TestAppContext) {
    use crate::chat::acp::{RequestId, RequestPermissionRequest, ToolCallUpdate};
    use serde_json::json;
    let catalog = scratch_catalog("chat-cards");
    let (view, cx) = open_with_dead_agent(cx, catalog.clone());
    cx.update(|w, app| view.update(app, |this, cx| this.ask_chat("Propõe algo", w, cx)));
    cx.run_until_parked();

    let claude =
        |name: &str| json!({"claudeCode": {"toolName": format!("mcp__scoutr-chat__{name}")}});
    let arguments = json!({
        "tool": "game_advice_apply", "arguments": {"index": 0}, "summary": "Aplicar o conselho.",
    });
    let proposal = fm_mcp::chat_propose::run(&arguments).unwrap().to_string();
    let read = fm_mcp::tools::TOOLS.iter().find(|t| t.read_only).unwrap();
    let permission: RequestPermissionRequest = serde_json::from_value(json!({
        "sessionId": "s",
        "toolCall": {"toolCallId": "ask", "title": format!("scoutr-chat: {}", read.name)},
        "options": [
            {"optionId": "allow", "name": "Permitir", "kind": "allow_once"},
            {"optionId": "reject", "name": "Recusar", "kind": "reject_once"},
        ],
    }))
    .unwrap();
    let blocked: ToolCallUpdate = serde_json::from_value(json!({
        "toolCallId": "sh", "title": "ls /", "kind": "execute",
    }))
    .unwrap();
    let chat = cx.update(|_, app| view.read(app).chat.clone());
    cx.update(|_, app| {
        chat.update(app, |c, cx| {
            for u in [
                json!({"sessionUpdate": "tool_call", "toolCallId": "a", "title": "scoutr-chat: server_status",
                       "kind": "other", "status": "completed", "_meta": claude("server_status")}),
                json!({"sessionUpdate": "tool_call", "toolCallId": "p", "title": "scoutr-chat: chat_propose",
                       "kind": "other", "status": "in_progress", "_meta": claude("chat_propose")}),
                json!({"sessionUpdate": "tool_call_update", "toolCallId": "p", "status": "completed",
                       "content": [{"type": "content", "content": {"type": "text", "text": proposal}}]}),
            ] {
                c.feed(Event::Update(Box::new(update(u))), cx);
            }
            c.feed(Event::Blocked { tool_call: Box::new(blocked) }, cx);
            c.feed(
                Event::Permission {
                    request: RequestId::Number(7),
                    params: Box::new(permission),
                    tool: read.name.to_owned(),
                },
                cx,
            );
        })
    });
    cx.run_until_parked();

    let kinds: Vec<String> = entries(&view, cx)
        .iter()
        .filter_map(|e| {
            serde_json::to_value(e).ok()?["kind"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    let at = |k: &str| {
        kinds
            .iter()
            .position(|x| x == k)
            .unwrap_or_else(|| panic!("{k} in {kinds:?}"))
    };
    let (tools, card, foreign, ask) =
        (at("tools"), at("proposal"), at("foreign"), at("permission"));

    // The group opens on a click and lists its calls.
    let closed = bounds(cx, format!("chat-entry-{tools}")).expect("the group");
    let head = bounds(cx, format!("chat-tools-{tools}")).expect("the group's head");
    cx.simulate_click(head.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, app| view.read(app).chat_ui.expanded.contains(&tools)));
    let opened = bounds(cx, format!("chat-entry-{tools}")).expect("the group");
    assert!(
        opened.size.height > closed.size.height,
        "{closed:?} → {opened:?}"
    );
    assert!(bounds(cx, format!("chat-entry-{foreign}")).is_some());

    // The first option answers the request, and the card says so.
    let row = bounds(cx, format!("chat-permission-options-{ask}")).expect("the options");
    let first = row.origin + gpui::point(gpui::px(12.), row.size.height / 2.);
    cx.simulate_click(first, Modifiers::none());
    cx.run_until_parked();
    match &entries(&view, cx)[ask] {
        Entry::Permission(p) => assert!(
            matches!(
                &p.answer,
                Some(crate::chat::thread::Answer::Picked { allowed: true, .. })
            ),
            "{:?}",
            p.answer
        ),
        other => panic!("{other:?}"),
    }

    // The proposal opens its action in Manage, filled in.
    let row = bounds(cx, format!("chat-proposal-actions-{card}")).expect("the proposal's button");
    let open = row.origin + gpui::point(gpui::px(12.), row.size.height / 2.);
    cx.simulate_click(open, Modifiers::none());
    cx.run_until_parked();
    let (view_now, action) = cx.update(|_, app| {
        let t = view.read(app);
        (t.view, t.manage.form.as_ref().map(|f| f.spec.name))
    });
    assert_eq!(view_now, View::Manage);
    assert_eq!(action, Some("game_advice_apply"));
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn opening_the_chat_in_a_narrow_window_keeps_the_save_header_readable(cx: &mut TestAppContext) {
    let catalog = scratch_catalog("chat-narrow-header");
    let (view, cx) = open_with_dead_agent(cx, catalog.clone());
    cx.simulate_resize(gpui::size(gpui::px(940.), gpui::px(900.)));
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.display_preferences.chat.width = 440.0;
            this.saves[0].name = String::from("Miguel Paulo - Benfica (v02)");
            this.saves[0].info = Some(fm_core::SaveInfo {
                game: String::from("FM27"),
                build: String::from("27.1.1+2511875"),
                build_number: 2_511_875,
                known_build: true,
                db_version: String::from("27.0.0+0"),
                game_date: Some(fm_core::Date {
                    year: 2029,
                    month: 12,
                    day: 2,
                }),
                time_slot: 2,
                section_schemas: Vec::new(),
            });
            cx.notify();
        });
    });
    cx.run_until_parked();

    cx.simulate_keystrokes("ctrl-j");
    cx.run_until_parked();

    let panel = cx.debug_bounds("chat-panel").expect("chat panel");
    let header = cx.debug_bounds("save-header").expect("save header");
    assert!(
        f32::from(panel.size.width) <= 330.0,
        "chat panel should leave room for the main view, got width {}",
        f32::from(panel.size.width)
    );
    assert!(
        f32::from(header.size.height) < 180.0,
        "save header should not wrap one character per line, got height {}",
        f32::from(header.size.height)
    );
    let _ = std::fs::remove_file(&catalog);
}

#[gpui::test]
fn history_hides_conversation_notice_and_language_updates_placeholders_and_settings_rewarm(
    cx: &mut TestAppContext,
) {
    let catalog = scratch_catalog("chat-notice-lang-rewarm");
    let (view, cx) = open_with_dead_agent(cx, catalog.clone());
    cx.simulate_keystrokes("ctrl-j");
    cx.run_until_parked();

    // Notice is hidden while the Conversations list is open, and appears once History closes.
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.chat_ui.history_open = true;
            this.chat.update(cx, |c, cx| {
                c.notice = Some(
                    "This agent couldn't resume this conversation. It stays readable here; your \
                     next question will start a new one."
                        .to_owned(),
                );
                cx.notify();
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("chat-notice").is_none());

    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.chat_ui.history_open = false;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("chat-notice").is_some());

    // Changing language updates live placeholders AND keeps an open Chat warmed up (never stuck in Off).
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            this.set_language(crate::i18n::Language::Portuguese, cx);
        });
    });
    cx.run_until_parked();

    let (lang_synced, chat_status) = cx.update(|_, app| {
        let t = view.read(app);
        (t.placeholders_language, t.chat.read(app).status().clone())
    });
    assert_eq!(lang_synced, crate::i18n::Language::Portuguese);
    assert!(
        !matches!(chat_status, crate::chat::session::Status::Off),
        "changing settings while Chat is open must re-warm instead of staying Off, got {chat_status:?}"
    );
    let _ = std::fs::remove_file(&catalog);
}
