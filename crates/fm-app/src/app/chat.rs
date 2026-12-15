//! The window's side of the Chat: the panel's state, what each question carries from the window,
//! and the ways into the Chat from elsewhere (Ctrl+J, the palette, Home, a player's row).

use super::*;
use crate::chat::session::{self, ChatEvent, ChatSession, Save, Settings};
use crate::chat::{self as agent_chat};
use crate::preferences::ChatPreferences;

/// What the panel keeps between frames that is not the conversation itself.
#[derive(Default)]
pub(crate) struct ChatUi {
    /// Entries whose thought or tool group is open.
    pub(crate) expanded: HashSet<usize>,
    /// The conversation list (≡) is showing.
    pub(crate) history_open: bool,
    /// The highlighted row of the `/` or `@` menu.
    pub(crate) menu_selected: usize,
    /// The people and clubs picked with `@` in the question being typed: the name inserted, and
    /// what the agent is told it means.
    pub(crate) mentions: Vec<(String, String)>,
    /// A width the user dragged to, saved once the drag ends.
    pub(crate) resize: Option<Entity<gpui_component::resizable::ResizableState>>,
    /// Put focus back where it was before opening the drawer, not on a removed input.
    pub(crate) previous_focus: Option<gpui::FocusHandle>,
}

/// What the `@` menu offers for the text after the `@`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mention {
    pub(crate) label: String,
    pub(crate) detail: String,
    /// What goes to the agent with the name.
    pub(crate) meaning: String,
}

impl FmScoutr {
    pub(super) fn chat_settings(&self) -> Settings {
        let p = &self.display_preferences;
        Settings {
            chat: p.chat.clone(),
            fog_of_war: p.fog_of_war,
            language: p.language,
            bridge_addr: p.bridge_addr.clone(),
            catalog: self.catalog_path.clone(),
            data_dir: session::data_dir(&self.catalog_path),
            exe: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("fm-scoutr")),
        }
    }

    pub(super) fn new_chat(
        cat: &Path,
        prefs: &Preferences,
        w: &mut Win,
        cx: &mut Cx<'_>,
    ) -> (Entity<ChatSession>, Inp, Inp, Vec<Subscription>) {
        let settings = Settings {
            chat: prefs.chat.clone(),
            fog_of_war: prefs.fog_of_war,
            language: prefs.language,
            bridge_addr: prefs.bridge_addr.clone(),
            catalog: cat.to_path_buf(),
            data_dir: session::data_dir(cat),
            exe: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("fm-scoutr")),
        };
        let chat = cx.new(|_| ChatSession::new(settings));
        if prefs.chat.open {
            chat.update(cx, |c, cx| c.warm_up(cx));
        }
        let placeholder = i18n::tr(prefs.language, "Ask about your save…");
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .auto_grow(1, 8)
                .placeholder(placeholder)
        });
        let command = new_input(
            "npx -y my-agent --acp",
            Some(prefs.chat.custom_command.clone()),
            w,
            cx,
        );
        let observe = cx.observe(&chat, |_, _, cx| cx.notify());
        let chose = cx.subscribe(&chat, |t, _, ev: &ChatEvent, _| match ev {
            ChatEvent::Chose {
                agent,
                option,
                value,
            } => {
                let c = &mut t.display_preferences.chat.choices;
                c.entry(agent.clone())
                    .or_default()
                    .insert(option.clone(), value.clone());
                t.save_display_preferences();
            }
        });
        let typed = cx.subscribe_in(&input, w, |t, _, ev: &InputEvent, w, cx| match ev {
            InputEvent::Change => {
                t.chat_ui.menu_selected = 0;
                cx.notify();
            }
            // Enter sends; the multi-line input has already put a line break where the caret
            // was, which goes. Shift+Enter is bound to the secondary Enter and keeps its line.
            InputEvent::PressEnter { secondary: false } => t.chat_enter(w, cx),
            _ => {}
        });
        (chat, input, command, vec![observe, chose, typed])
    }

    /// The save the Chat's conversations belong to: the save shown, by its Career.
    fn chat_save(&self) -> Option<Save> {
        let e = self.selected_entry()?;
        let source = e.path.canonicalize().unwrap_or_else(|_| e.path.clone());
        Some(Save {
            career: e.name.clone(),
            source: Some(source.display().to_string()),
        })
    }

    pub(super) fn sync_chat_save(&mut self, cx: &mut Cx<'_>) {
        let save = self.chat_save();
        let open = self.display_preferences.chat.open;
        self.chat.update(cx, |c, cx| {
            c.set_save(save, cx);
            if open {
                c.warm_up(cx);
            }
        });
    }

    /// Change the Chat's preferences, save them, and let the session restart if it must.
    pub(super) fn set_chat_preferences(
        &mut self,
        cx: &mut Cx<'_>,
        f: impl FnOnce(&mut ChatPreferences),
    ) {
        f(&mut self.display_preferences.chat);
        self.save_display_preferences();
        self.sync_chat_settings(cx);
        cx.notify();
    }

    pub(super) fn sync_chat_settings(&mut self, cx: &mut Cx<'_>) {
        let s = self.chat_settings();
        let open = self.display_preferences.chat.open;
        self.chat.update(cx, |c, cx| {
            c.set_settings(s, cx);
            if open {
                c.warm_up(cx);
            }
        });
    }

    /// What the user is looking at, sent with every question.
    fn chat_context(&self) -> agent_chat::Context {
        let e = self.selected_entry();
        let view = self.tr(self.view.label()).to_owned();
        let selection = if let Some(p) = &self.player_profile {
            Some(format!("player {} (id {})", p.row.name, p.row.uid))
        } else {
            self.compare_candidate
                .as_ref()
                .map(|c| format!("player {}", c.name))
        };
        agent_chat::Context {
            save: e.map(|e| e.path.clone()),
            managed_club: self.managed_club.as_ref().map(|(_, n)| n.clone()),
            in_game_date: e
                .and_then(|e| e.info.as_ref())
                .and_then(|i| i.game_date.as_ref())
                .map(|d| d.to_string()),
            view: Some(if self.show_settings {
                "Settings".to_owned()
            } else {
                view
            }),
            selection,
        }
    }

    /// Show or hide the panel. Opening starts the agent, so a missing login shows at once.
    pub(super) fn toggle_chat(&mut self, w: &mut Win, cx: &mut Cx<'_>) {
        let open = !self.display_preferences.chat.open;
        self.set_chat_open(open, w, cx);
    }

    pub(super) fn set_chat_open(&mut self, open: bool, w: &mut Win, cx: &mut Cx<'_>) {
        if open && !self.display_preferences.chat.open {
            self.chat_ui.previous_focus = w.focused(cx);
        }
        self.display_preferences.chat.open = open;
        self.save_display_preferences();
        if open {
            self.sync_chat_settings(cx);
            self.sync_chat_save(cx);
            self.chat.update(cx, |c, cx| c.warm_up(cx));
            self.chat_input.update(cx, |s, cx| s.focus(w, cx));
        } else {
            self.chat_ui.resize = None;
            if let Some(previous) = self.chat_ui.previous_focus.take() {
                previous.focus(w);
            }
        }
        cx.notify();
    }

    /// Open the panel with `question` asked.
    pub(super) fn ask_chat(&mut self, question: &str, w: &mut Win, cx: &mut Cx<'_>) {
        if !self.display_preferences.chat.open {
            self.set_chat_open(true, w, cx);
        }
        self.send_chat(question.to_owned(), cx);
    }

    /// Open the panel with `text` in the box, for the user to finish.
    pub(super) fn draft_chat(&mut self, text: &str, w: &mut Win, cx: &mut Cx<'_>) {
        if !self.display_preferences.chat.open {
            self.set_chat_open(true, w, cx);
        }
        set_inp(&self.chat_input, text.to_owned(), w, cx);
        self.chat_input.update(cx, |s, cx| s.focus(w, cx));
    }

    fn chat_enter(&mut self, w: &mut Win, cx: &mut Cx<'_>) {
        // A menu open over the box takes Enter.
        let typed = self.chat_input.read(cx).value().to_string();
        let line = typed.trim_end_matches('\n');
        if let Some(pick) = self.chat_menu_pick(line, cx) {
            set_inp(&self.chat_input, pick, w, cx);
            return;
        }
        let text = without_caret_break(&typed, self.chat_input.read(cx).cursor());
        if text.trim().is_empty() {
            set_inp(&self.chat_input, String::new(), w, cx);
            return;
        }
        if self.send_chat(text.clone(), cx) {
            set_inp(&self.chat_input, String::new(), w, cx);
        } else {
            set_inp(&self.chat_input, text, w, cx);
        }
    }

    pub(super) fn send_chat(&mut self, text: String, cx: &mut Cx<'_>) -> bool {
        let text = with_mentions(&text, &self.chat_ui.mentions);
        self.sync_chat_settings(cx);
        self.sync_chat_save(cx);
        let context = self.chat_context();
        let accepted = self.chat.update(cx, |c, cx| c.send(&text, context, cx));
        if accepted {
            self.chat_ui.mentions.clear();
        }
        accepted
    }

    /// When the box shows a `/` or `@` menu, the text Enter puts in the box instead of sending.
    fn chat_menu_pick(&mut self, line: &str, cx: &mut Cx<'_>) -> Option<String> {
        let sel = self.chat_ui.menu_selected;
        if let Some(typed) = slash_word(line) {
            let chat = self.chat.read(cx);
            let pick = match chat.command_matches(typed).get(sel)? {
                agent_chat::commands::Match::Scoutr(c) => format!("/{}", c.name),
                agent_chat::commands::Match::Agent(c) => format!("/{}", c.name),
            };
            // Enter on a command already typed in full sends it.
            return (pick != line.trim()).then_some(pick);
        }
        let (start, typed) = at_word(line)?;
        let m = self.chat_mentions(typed).into_iter().nth(sel)?;
        let text = format!("{}@{} ", &line[..start], m.label);
        self.chat_ui.mentions.push((m.label, m.meaning));
        Some(text)
    }

    /// Players, clubs and staff whose name matches what follows `@`.
    pub(crate) fn chat_mentions(&self, typed: &str) -> Vec<Mention> {
        let q = typed.to_lowercase();
        if q.chars().count() < 2 {
            return Vec::new();
        }
        let has = |s: &str| s.to_lowercase().contains(&q);
        let mut out: Vec<Mention> = self
            .players
            .iter()
            .filter(|p| has(&p.row.name))
            .take(5)
            .map(|p| Mention {
                label: p.row.name.clone(),
                detail: p.row.club.clone().unwrap_or_default(),
                meaning: format!("player id {}", p.row.uid),
            })
            .collect();
        for (rows, kind) in [
            (&self.clubs_catalog.rows, "club"),
            (&self.staff_catalog.rows, "staff"),
        ] {
            let found = rows.iter().filter_map(|r| {
                let name = r.cells.first()?.as_deref()?;
                has(name).then(|| Mention {
                    label: name.to_owned(),
                    detail: kind.to_owned(),
                    meaning: format!("{kind} id {}", r.uid),
                })
            });
            out.extend(found.take(3));
        }
        out
    }

    /// "Ask the Chat" on a player's row.
    pub(super) fn ask_chat_about_player(
        &mut self,
        name: &str,
        uid: i64,
        w: &mut Win,
        cx: &mut Cx<'_>,
    ) {
        self.chat_ui
            .mentions
            .push((name.to_owned(), format!("player id {uid}")));
        self.draft_chat(&format!("@{name} "), w, cx);
    }

    /// Open a proposal's write tool in Manage with its arguments filled in. The write itself
    /// still goes through Manage's preview, the write gate and the confirmation.
    pub(super) fn open_proposal(
        &mut self,
        tool: &str,
        arguments: &serde_json::Value,
        w: &mut Win,
        cx: &mut Cx<'_>,
    ) {
        (self.palette_open, self.show_settings) = (false, false);
        self.set_view(View::Manage, cx);
        self.select_manage_action(tool, Some(arguments), true, w, cx);
    }
}

/// The text without the line break the multi-line input added at the caret when Enter was
/// pressed.
/// `caret` is the input's cursor, a UTF-8 byte offset.
fn without_caret_break(text: &str, caret: usize) -> String {
    let mut at = caret.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let before = &text[..at];
    match before.strip_suffix('\n') {
        Some(b) => format!("{b}{}", &text[at..]),
        None => text.trim_end_matches('\n').to_owned(),
    }
}

/// The question with what each `@` name means, so the agent gets the id with the name.
fn with_mentions(text: &str, mentions: &[(String, String)]) -> String {
    let used: Vec<String> = mentions
        .iter()
        .filter(|(name, _)| text.contains(&format!("@{name}")))
        .map(|(name, meaning)| format!("@{name} = {meaning}"))
        .collect();
    if used.is_empty() {
        text.to_owned()
    } else {
        format!("{text}\n\n({})", used.join("; "))
    }
}

/// What follows a `/` at the start of the box, while it is one word.
pub(crate) fn slash_word(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('/')?;
    (!rest.contains(char::is_whitespace)).then_some(rest)
}

/// Where the `@` being typed starts and what follows it, when the line ends inside it.
pub(crate) fn at_word(line: &str) -> Option<(usize, &str)> {
    let start = line.rfind('@')?;
    let word = &line[start + 1..];
    let fresh = start == 0 || line[..start].ends_with(char::is_whitespace);
    // Names have spaces; a mention ends with two words' worth of typing or a newline.
    (fresh && !word.contains('\n') && word.split_whitespace().count() <= 3).then_some((start, word))
}

/// Something on Home worth a question, worked out by Scoutr itself without an agent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Signal {
    pub(crate) text: String,
    /// The question the Chat box is opened with.
    pub(crate) question: String,
    /// The question asked straight away by "Briefing", for the next match.
    pub(crate) briefing: Option<String>,
}

/// Home's signals from the dashboard: contracts ending, injuries, suspensions, the next match.
pub(crate) fn home_signals(d: &dashboard_view::DashboardData, lang: i18n::Language) -> Vec<Signal> {
    let pt = lang == i18n::Language::Portuguese;
    let pick = |en: String, p: String| if pt { p } else { en };
    let mut out = Vec::new();
    let n = d.expiring_6m;
    if n > 0 {
        out.push(Signal {
            text: pick(
                match n {
                    1 => String::from("1 contract ends within six months"),
                    n => format!("{n} contracts end within six months"),
                },
                format!(
                    "{n} contrato{} acaba{} nos próximos seis meses",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "" } else { "m" }
                ),
            ),
            question: pick(
                "Whose contract ends within six months, and whom should I renew first?".into(),
                "Que contratos acabam nos próximos seis meses, e quem devo renovar primeiro?"
                    .into(),
            ),
            briefing: None,
        });
    }
    if d.injured_count > 0 {
        let names: Vec<&str> = d
            .injured_players
            .iter()
            .take(3)
            .map(|(n, _)| n.as_str())
            .collect();
        let more = d.injured_count.saturating_sub(names.len());
        let mut who = names.join(", ");
        if more > 0 {
            who.push_str(&pick(
                format!(" and {more} more"),
                format!(" e mais {more}"),
            ));
        }
        out.push(Signal {
            text: pick(
                format!("{} injured · {who}", d.injured_count),
                format!(
                    "{} lesionado{} · {who}",
                    d.injured_count,
                    if d.injured_count == 1 { "" } else { "s" }
                ),
            ),
            question: pick(
                format!("How do the injuries ({who}) change my next lineup?"),
                format!("Como é que as lesões ({who}) mudam o meu próximo onze?"),
            ),
            briefing: None,
        });
    }
    if d.suspended > 0 {
        out.push(Signal {
            text: pick(
                format!("{} suspended", d.suspended),
                format!(
                    "{} castigado{}",
                    d.suspended,
                    if d.suspended == 1 { "" } else { "s" }
                ),
            ),
            question: pick(
                "Who is suspended, and who covers for them?".into(),
                "Quem está castigado, e quem o substitui?".into(),
            ),
            briefing: None,
        });
    }
    if let Some(m) = &d.next_match {
        let venue = match (m.venue.to_lowercase().as_str(), pt) {
            ("home" | "h", false) => " (home)",
            ("away" | "a", false) => " (away)",
            ("home" | "h", true) => " (casa)",
            ("away" | "a", true) => " (fora)",
            _ => "",
        };
        let opp = &m.opponent;
        out.push(Signal {
            text: pick(format!("Next match: {opp}{venue} · {}", m.competition), format!("Próximo jogo: {opp}{venue} · {}", m.competition)),
            question: pick(
                format!("What should I watch for against {opp}?"),
                format!("A que devo estar atento contra o {opp}?"),
            ),
            briefing: Some(pick(
                format!("Give me a briefing for the next match against {opp}{venue}: their form, their danger men, and my best lineup."),
                format!("Faz-me um briefing do próximo jogo contra o {opp}{venue}: a forma deles, os jogadores perigosos e o meu melhor onze."),
            )),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_signals_come_from_the_dashboard_in_the_window_language() {
        let mut d = dashboard_view::DashboardData::default();
        assert!(home_signals(&d, i18n::Language::English).is_empty());
        d.expiring_6m = 3;
        d.injured_count = 4;
        d.injured_players = ["Trincão", "Rui Silva", "St. Juste", "Hjulmand"]
            .map(|n| (n.to_owned(), String::new()))
            .to_vec();
        d.next_match = Some(crate::fixtures_view::FixtureRow {
            opponent: "SL Benfica".into(),
            venue: "Away".into(),
            competition: "Liga".into(),
            fixture_uid: None,
            opponent_uid: None,
            competition_id: None,
            date: String::new(),
            played: false,
            score: None,
            result_tag: None,
            goals_for: None,
            goals_against: None,
        });
        let en = home_signals(&d, i18n::Language::English);
        assert_eq!(en.len(), 3);
        assert_eq!(en[0].text, "3 contracts end within six months");
        assert_eq!(
            en[1].text,
            "4 injured · Trincão, Rui Silva, St. Juste and 1 more"
        );
        assert_eq!(en[2].text, "Next match: SL Benfica (away) · Liga");
        assert!(
            en[2]
                .briefing
                .as_deref()
                .is_some_and(|b| b.contains("SL Benfica (away)"))
        );
        let pt = home_signals(&d, i18n::Language::Portuguese);
        assert_eq!(pt[0].text, "3 contratos acabam nos próximos seis meses");
        assert_eq!(pt[2].text, "Próximo jogo: SL Benfica (fora) · Liga");
        assert!(pt.iter().take(2).all(|s| s.briefing.is_none()));
    }

    #[test]
    fn enter_drops_the_break_it_added_and_keeps_the_others() {
        // The caret is a byte offset: "olá" is four bytes.
        assert_eq!(without_caret_break("olá\n", "olá\n".len()), "olá");
        assert_eq!(without_caret_break("a\nb\n", 4), "a\nb");
        assert_eq!(without_caret_break("ab\ncd", 3), "abcd");
        assert_eq!(without_caret_break("é\nça", "é\n".len()), "éça");
        assert_eq!(without_caret_break("é\nça", 1), "é\nça");
    }

    #[test]
    fn a_mention_goes_with_its_id_and_an_unused_one_does_not() {
        let m = vec![
            ("Quenda".to_owned(), "player id 7".to_owned()),
            ("Trincão".to_owned(), "player id 9".to_owned()),
        ];
        assert_eq!(
            with_mentions("como está o @Quenda?", &m),
            "como está o @Quenda?\n\n(@Quenda = player id 7)"
        );
        assert_eq!(with_mentions("olá", &m), "olá");
    }

    #[test]
    fn menus_open_on_a_slash_word_and_a_fresh_at() {
        assert_eq!(slash_word("/sq"), Some("sq"));
        assert_eq!(slash_word("/squad now"), None);
        assert_eq!(slash_word("hi /sq"), None);
        assert_eq!(at_word("ver @Que"), Some((4, "Que")));
        assert_eq!(at_word("mail@x"), None);
        assert_eq!(at_word("no mention"), None);
    }
}
