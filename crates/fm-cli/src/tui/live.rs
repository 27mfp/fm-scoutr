//! A separate Live workspace: never open a save or a catalog here. One explicit read at a
//! time, off the UI thread, so waiting for navigation in FM never traps the keyboard.
use fm_mcp::engine;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::widgets::Paragraph;
use ratatui::{DefaultTerminal, Frame};
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    Bridge,
    Inbox,
    Standings,
    Staff,
}
impl Read {
    fn spec(self) -> (&'static str, Value) {
        match self {
            Self::Bridge => ("game_state", json!({})),
            Self::Inbox => (
                "game_inbox_list",
                json!({"limit":10,"detail":false,"sender":false}),
            ),
            Self::Standings => ("game_standings_read", json!({})),
            Self::Staff => ("game_staff_read", json!({})),
        }
    }
    fn index(self) -> usize {
        self as usize
    }
    fn label(self) -> &'static str {
        match self {
            Self::Bridge => "Bridge",
            Self::Inbox => "Inbox",
            Self::Standings => "Standings",
            Self::Staff => "Staff",
        }
    }
}
/// Every tab caches its own last result; repainting performs no tool calls.
#[derive(Default)]
pub(super) struct Panel {
    selected: Option<Read>,
    cache: [Option<String>; 4],
    pending: Option<(Read, Receiver<String>)>,
    offset: (u16, u16),
}

pub(super) fn is_shortcut(k: KeyEvent) -> bool {
    k.kind == KeyEventKind::Press
        && k.code == KeyCode::Char('L')
        && !k
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

impl Panel {
    fn begin(&mut self, tab: Read, refresh: bool) {
        self.selected = Some(tab);
        self.offset = (0, 0);
        if self.pending.is_some() || (!refresh && self.cache[tab.index()].is_some()) {
            return;
        }
        let (send, recv) = mpsc::channel();
        self.pending = Some((tab, recv));
        std::thread::spawn(move || {
            let (name, args) = tab.spec();
            let text = match engine::execute(name, &args) {
                Ok(data) => crate::tools::human_text(&data),
                Err(e) => {
                    crate::tools::human_text(&json!({"error":e.message,"next_step":e.next_step}))
                }
            };
            let _ = send.send(text);
        });
    }

    fn collect(&mut self) {
        if let Some((tab, recv)) = &self.pending {
            let message = match recv.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => "Read interrupted; press r to try again.".into(),
            };
            self.cache[tab.index()] = Some(message);
            self.pending = None;
        }
    }

    fn draw(&mut self, f: &mut Frame) {
        let tab = self.selected.unwrap_or(Read::Bridge);
        let [title, tabs, body, status, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(f.area());
        f.render_widget(
            Paragraph::new(format!(" Scoutr · Live · {}", tab.label())),
            title,
        );
        f.render_widget(
            Paragraph::new(" 1 Bridge   2 Inbox   3 Standings   4 Staff"),
            tabs,
        );
        let text = self.cache[tab.index()]
            .as_deref()
            .unwrap_or("No result yet.");
        let max_row = text
            .lines()
            .count()
            .saturating_sub(body.height as usize)
            .min(u16::MAX as usize) as u16;
        let max_col = text
            .lines()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0)
            .saturating_sub(body.width as usize)
            .min(u16::MAX as usize) as u16;
        self.offset = (self.offset.0.min(max_row), self.offset.1.min(max_col));
        f.render_widget(Paragraph::new(text).scroll(self.offset), body);
        let msg = if let Some((p, _)) = &self.pending {
            format!(" Reading {}…", p.label())
        } else {
            " Read-only · r refreshes this tool.".into()
        };
        f.render_widget(Paragraph::new(msg), status);
        f.render_widget(
            Paragraph::new(" 1–4 open   r refresh   arrows/PgUp/PgDn scroll   Esc back"),
            footer,
        );
    }

    /// True asks the surrounding catalog to quit as well (Ctrl-C).
    pub(super) fn show(&mut self, terminal: &mut DefaultTerminal) -> std::io::Result<bool> {
        self.collect();
        if self.selected.is_none() {
            self.begin(Read::Bridge, false);
        }
        loop {
            self.collect();
            terminal.draw(|f| self.draw(f))?;
            if self.pending.is_some() && !event::poll(Duration::from_millis(100))? {
                continue;
            }
            let Event::Key(k) = event::read()? else {
                continue;
            };
            if k.kind != KeyEventKind::Press {
                continue;
            }
            if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                return Ok(true);
            }
            let page = terminal.size()?.height.saturating_sub(4).max(1);
            let tab = match k.code {
                KeyCode::Esc | KeyCode::Char('q' | 'L') => return Ok(false),
                KeyCode::Char('1') => Read::Bridge,
                KeyCode::Char('2') => Read::Inbox,
                KeyCode::Char('3') => Read::Standings,
                KeyCode::Char('4') => Read::Staff,
                KeyCode::Char('r') => self.selected.unwrap_or(Read::Bridge),
                KeyCode::Up => {
                    self.offset.0 = self.offset.0.saturating_sub(1);
                    continue;
                }
                KeyCode::Down => {
                    self.offset.0 = self.offset.0.saturating_add(1);
                    continue;
                }
                KeyCode::PageUp => {
                    self.offset.0 = self.offset.0.saturating_sub(page);
                    continue;
                }
                KeyCode::PageDown => {
                    self.offset.0 = self.offset.0.saturating_add(page);
                    continue;
                }
                KeyCode::Left => {
                    self.offset.1 = self.offset.1.saturating_sub(4);
                    continue;
                }
                KeyCode::Right => {
                    self.offset.1 = self.offset.1.saturating_add(4);
                    continue;
                }
                _ => continue,
            };
            if self.pending.is_none() {
                self.begin(tab, k.code == KeyCode::Char('r'));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_are_read_only_and_never_ask_for_apply() {
        for t in [Read::Bridge, Read::Inbox, Read::Standings, Read::Staff] {
            let (name, args) = t.spec();
            assert!(engine::action(name).unwrap().read_only);
            assert!(args.get("apply").is_none());
        }
    }
    #[test]
    fn renders_cached_result_without_calling_the_game() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut p = Panel::default();
        p.cache[Read::Inbox.index()] = Some("Test inbox message".into());
        p.begin(Read::Inbox, false);
        assert!(p.pending.is_none());
        let mut terminal = Terminal::new(TestBackend::new(72, 10)).unwrap();
        terminal.draw(|f| p.draw(f)).unwrap();
        let screen = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert!(screen.contains("Live · Inbox") && screen.contains("Test inbox message"));
    }
}
