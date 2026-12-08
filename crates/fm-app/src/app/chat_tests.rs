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
