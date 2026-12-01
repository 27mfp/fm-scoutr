//! Playing a match day, composed in Rust over the UI bridge primitives (ADR 0011).
//!
//! The flow follows the game's own continue flow: fixtures, tactics, team selection, the "go to
//! the match" confirmation, the loading screen, team news, the team talk (skipped), the lineup
//! cutscene and the match screen, where an instant result is asked for. The run resumes from
//! whatever stage is on screen, so a caller that stopped at team selection (`until:
//! "team_selection"`) or at the match screen (`mode: "watch"`) calls the tool again to go on.
//!
//! The stage is read from `game_state` (open panels, flow state, processing); the anchors are
//! panel and element names, never labels, so the flow does not depend on the game's language. The
//! continue button's label is only logged. A press is never reported as a finished step: each one
//! waits for a read that shows the next stage.
//!
//! `game_state`'s phase is wrong during a match (main_menu), so it is not used here.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::lineup;
use crate::game::ui::*;
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// Panels, as `game_state` lists them in `open_panels`.
const INSTANT_RESULT: &str = "InstantResultPanel";
const START_DIALOG: &str = "TeamSelectionInfoDialog";
const LOADING: &str = "MatchLoadingScreen";
const LINEUP_CUTSCENE: &str = "TeamLineupPanel";
const TEAM_TALK: &str = "TeamTalkPanel";
/// On the team talk: the groups' buttons, the players' table, a player's name and his reaction.
const TALK_GROUPS: &str = "GroupsVisible";
const TALK_TABLE: &str = "PreMatchTable";
const PLAYER_NAME: &str = "player-name-button-template";
const TALK_REACTION: &str = "TextColourSetter";
const TEAM_NEWS: &str = "TeamNewsPanel";
const TEAM_SELECTION: &str = "FullScreenTeamSelection";
const MATCH_SCREEN: &str = "OverviewPrototype";

/// Element names that anchor the controls.
const CONTINUE_BUTTON: &str = "continue-button";
const CONTINUE_ANCESTORS: [&str; 2] = ["ContinueButton", "OverviewTitleBar"];
const SELECTION_ANCESTORS: [&str; 1] = ["TeamSelectionTitleBar"];
const PRIMARY_LABEL: &str = "button-primary-label";
/// The start dialog's lone acknowledgement when it warns, and the warning's text.
const SECONDARY_LABEL: &str = "button-secondary-label";
const DIALOG_DESCRIPTION: &str = "dialog-description";
const PLAYBACK_CONTROLS: &str = "MatchPlaybackControls";
const SETTINGS_BUTTON: &str = "settings";
const INSTANT_RESULT_TOGGLE: &str = "InstantResultEnabled";
const SCORE: &str = "Score";
const CLOCK: &str = "time";
const SCORE_BAR: &str = "scorebar";
const FIXTURES_LIST: &str = "FixtureSchedule";
const FIXTURE_CELL: &str = "CellButton";
/// Where a played fixture's score sits: a list's cell, or the portal's large fixtures tile
/// (`tile_states_fixture_schedule_large`), whose score is under `ResultContainer` (live
/// 2026-12-01, the 1-3 home loss to Minnesota, read nowhere else when the game skipped the
/// post-match news).
const FIXTURE_SCORES: [&str; 2] = [FIXTURE_CELL, "ResultContainer"];
/// The club named on a fixture row.
const CLUB_LINK: &str = "ClubLink";
/// The fixtures list, opened after the match when it is not on screen.
const FIXTURES_SCREEN: &str = "CompetitionFixturesTool";
/// The portal, whose overview carries the club's own fixtures list ("Agenda").
const PORTAL_SCREEN: &str = "PortalScreen";
/// The news the game opens after a match ("Notícias de Última Hora"): its top bar names the
/// opponent, and its "Noutros campos" block lists the round's results, the club's among them.
const POST_MATCH_NEWS: &str = "PostMatchNewsPanel";
const POST_MATCH_NEWS_TITLE: &str = "PostMatchNewsPanelTitle";
const POST_MATCH_TOP_BAR: &str = "TopBar";
const POST_MATCH_TEAM: &str = "TeamBlock";
const ROUND_RESULTS: &str = "PostMatchNewsBlock_Fixtures";
const ROUND_HOME: &str = "HomeTeam";
const ROUND_AWAY: &str = "AwayTeam";
const ROUND_SCORE: &str = "ResultLink";

/// Poll budgets, in `pause`s (400 ms outside tests).
const LOADING_TRIES: u32 = 300;
const PREPARE_TRIES: u32 = 100;
/// For a fixtures row on screen to bind its club and venue beside the score.
const BIND_TRIES: u32 = 10;
const SIMULATE_TRIES: u32 = 700;
const TOGGLE_TRIES: u32 = 8;
/// A guard against a flow that keeps cycling: the stages are about ten.
const MAX_STEPS: usize = 40;
/// How many times a continue button is pressed before its stage counts as stuck.
const PRESS_ATTEMPTS: u32 = 3;

/// Where the match-day flow stands, in the order it goes. A stage is reached when a later one
/// shows; `Between` is a frame with no stage of its own and never counts as progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    /// The continue button reads "Jogos de Hoje" (flow state Fixtures).
    Fixtures,
    /// The continue button reads "Confirmar Equipa" (flow state Tactics).
    Tactics,
    /// `FullScreenTeamSelection`: the lineup, with its title-bar continue button.
    TeamSelection,
    /// `TeamSelectionInfoDialog`: "Avançar para o jogo?".
    StartDialog,
    /// `MatchLoadingScreen`.
    Loading,
    /// `TeamNewsPanel`.
    TeamNews,
    /// `TeamTalkPanel`.
    TeamTalk,
    /// `TeamLineupPanel`, the cutscene before kick-off.
    LineupCutscene,
    /// The match screen, `OverviewPrototype`.
    Match,
    /// `InstantResultPanel`.
    InstantResult,
    /// The game is simulating or autosaving after the match: no match panel, processing.
    Busy,
    /// No match panel and not processing: the flow is back to the game's own continue flow.
    Finished,
    /// A frame in transit (team submitted, no panel yet); wait for the next read.
    Between,
}

impl Stage {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fixtures => "fixtures",
            Self::Tactics => "tactics",
            Self::TeamSelection => "team_selection",
            Self::StartDialog => "start_dialog",
            Self::Loading => "loading",
            Self::TeamNews => "team_news",
            Self::TeamTalk => "team_talk",
            Self::LineupCutscene => "lineup_cutscene",
            Self::Match => "match",
            Self::InstantResult => "instant_result",
            Self::Busy => "busy",
            Self::Finished => "finished",
            Self::Between => "between",
        }
    }

    /// Whether `self` is a stage beyond `from`: a press on `from` landed.
    fn is_past(self, from: Stage) -> bool {
        self != Self::Between && self > from
    }
}

/// The stage on screen, from the panels open, the flow state and whether the game is processing.
///
/// Panels win over the flow state, most specific first. The flow state only decides the stages
/// that have no panel of their own (the fixtures and tactics buttons). The match screen is last
/// among the panels because it stays open underneath the lineup cutscene and the instant result
/// panel. The continue button's label is not read: it is language-dependent and the flow state
/// says the same.
pub(crate) fn detect(panels: &[String], flow_state: &str, processing: bool) -> Stage {
    let open = |name: &str| panels.iter().any(|panel| panel == name);
    let flow = flow_state.trim().to_lowercase();
    if open(INSTANT_RESULT) {
        Stage::InstantResult
    } else if open(START_DIALOG) {
        Stage::StartDialog
    } else if open(LOADING) {
        Stage::Loading
    } else if open(LINEUP_CUTSCENE) {
        Stage::LineupCutscene
    } else if open(TEAM_TALK) {
        Stage::TeamTalk
    } else if open(TEAM_NEWS) {
        Stage::TeamNews
    } else if open(TEAM_SELECTION) {
        Stage::TeamSelection
    } else if flow == "fixtures" {
        Stage::Fixtures
    } else if flow == "tactics" {
        Stage::Tactics
    } else if flow == "submitteam" {
        Stage::Between
    } else if open(MATCH_SCREEN) {
        Stage::Match
    } else if processing {
        Stage::Busy
    } else {
        Stage::Finished
    }
}

/// A stage read while the career's continue module is not active. Between two match screens (team
/// news to team talk, live 2026-12-01) the game reports no continue module and no match panel for a
/// moment, which [`detect`] would read as the match being over: outside the career it is a
/// transition, never the end.
pub(crate) fn outside_career(stage: Stage, in_game: bool) -> Stage {
    if stage == Stage::Finished && !in_game {
        Stage::Between
    } else {
        stage
    }
}

/// A score as the game prints it, "0 - 5": the two goal counts, in the order shown.
pub(crate) fn parse_score(text: &str) -> Option<(u32, u32)> {
    let text = text.trim();
    let (left, right) = text.split_once(['-', '\u{2013}', '\u{2212}'])?;
    let (left, right) = (left.trim(), right.trim());
    let digits = |side: &str| !side.is_empty() && side.chars().all(|c| c.is_ascii_digit());
    if !(digits(left) && digits(right)) {
        return None;
    }
    Some((left.parse().ok()?, right.parse().ok()?))
}

/// The first of `found` that is shown and enabled and sits under one of `prefer`, tried in order.
pub(crate) fn pick<'a>(found: &'a [Element], prefer: &[&str]) -> Option<&'a Element> {
    let usable = || found.iter().filter(|e| e.shown && e.enabled);
    prefer
        .iter()
        .find_map(|anchor| usable().find(|element| element.under(anchor)))
}

/// The tool's arguments, checked.
#[derive(Debug, PartialEq)]
pub(crate) struct Options {
    quick_pick: QuickPick,
    watch: bool,
    until: Until,
}

/// Where the run stops before the result, to let the caller act.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Until {
    Result,
    TeamSelection,
    TeamTalk,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum QuickPick {
    IfEmpty,
    Always,
    Never,
}

impl Options {
    pub(crate) fn parse(arguments: &Value) -> Result<Self, ToolError> {
        let text = |key: &str| arguments.get(key).and_then(Value::as_str);
        let quick_pick = match text("quick_pick").unwrap_or("if_empty") {
            "if_empty" => QuickPick::IfEmpty,
            "always" => QuickPick::Always,
            "never" => QuickPick::Never,
            other => {
                return Err(ToolError::invalid(
                    format!("quick_pick {other:?} is not if_empty, always or never"),
                    "Pass one of if_empty, always or never.",
                ));
            }
        };
        if let Some(talk) = text("team_talk").filter(|talk| *talk != "skip") {
            return Err(ToolError::invalid(
                format!("team_talk {talk:?} is not supported; only \"skip\" is"),
                "Leave team_talk out or pass skip; the team talk is skipped.",
            ));
        }
        let watch = match text("mode").unwrap_or("instant_result") {
            "instant_result" => false,
            "watch" => true,
            other => {
                return Err(ToolError::invalid(
                    format!("mode {other:?} is not instant_result or watch"),
                    "Pass instant_result or watch.",
                ));
            }
        };
        let until = match text("until").unwrap_or("result") {
            "result" => Until::Result,
            "team_selection" => Until::TeamSelection,
            "team_talk" => Until::TeamTalk,
            other => {
                return Err(ToolError::invalid(
                    format!("until {other:?} is not result, team_selection or team_talk"),
                    "Pass result, team_selection or team_talk.",
                ));
            }
        };
        Ok(Self {
            quick_pick,
            watch,
            until,
        })
    }
}

/// What `game_state` says about the screen.
struct Screen {
    stage: Stage,
    flow_state: String,
}

fn read_screen() -> Result<Screen, ToolError> {
    let state = bridge::game_state()?;
    let panels: Vec<String> = state["open_panels"]
        .as_array()
        .map(|panels| {
            panels
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let flow_state = state["flow_state"].as_str().unwrap_or_default().to_string();
    let processing = state["is_processing"].as_bool().unwrap_or(false);
    let in_game = state["phase"].as_str() == Some("in_game");
    let mut stage = outside_career(detect(&panels, &flow_state, processing), in_game);
    // Assumption to verify live: the instant result panel is listed in open_panels. If it is
    // not, an element of that name on the match screen shows it.
    if stage == Stage::Match && !shown(json!({ "name": INSTANT_RESULT }))?.is_empty() {
        stage = Stage::InstantResult;
    }
    Ok(Screen { stage, flow_state })
}

/// Poll until the stage is any other than `from`, never a frame in transit, within `tries`.
fn wait_off(step: &str, from: Stage, tries: u32) -> Result<Screen, ToolError> {
    let screen = wait_tries(
        step,
        &format!("the flow moving on from {}", from.name()),
        tries,
        || {
            let screen = read_screen()?;
            Ok((screen.stage != from && screen.stage != Stage::Between).then_some(screen))
        },
    )?;
    dismiss_tutorials()?;
    Ok(screen)
}

/// Poll until the stage is past `from`, within `tries`.
fn wait_past(step: &str, from: Stage, tries: u32) -> Result<Screen, ToolError> {
    let screen = wait_tries(
        step,
        &format!("the flow moving on from {}", from.name()),
        tries,
        || {
            let screen = read_screen()?;
            Ok(screen.stage.is_past(from).then_some(screen))
        },
    )?;
    dismiss_tutorials()?;
    Ok(screen)
}

/// Poll for an enabled, shown button named `name`, preferring the ones under `prefer`.
/// `strict` refuses a button under none of them, for names the whole game reuses.
fn wait_button(
    step: &str,
    name: &str,
    prefer: &[&str],
    strict: bool,
    tries: u32,
) -> Result<Element, ToolError> {
    wait_tries(step, &format!("the {name} button"), tries, || {
        let found = shown(json!({ "name": name }))?;
        Ok(pick(&found, prefer).cloned().or_else(|| {
            (!strict)
                .then(|| found.iter().find(|e| e.shown && e.enabled).cloned())
                .flatten()
        }))
    })
}

/// A button's own label: the `text` SIText below it, for the log. Never an anchor.
fn label_of(button: &Element) -> Option<String> {
    find(json!({ "type": "SIText", "name": "text", "under": button.path }))
        .ok()?
        .into_iter()
        .find_map(|text| text.text.filter(|text| !text.trim().is_empty()))
}

/// The tool's stage log: one entry per step, naming the stage it ran in.
struct Log(Vec<Value>);

impl Log {
    fn push(&mut self, stage: Stage, did: impl Into<String>) {
        self.0
            .push(json!({ "stage": stage.name(), "did": did.into() }));
    }
}

/// Press the continue button of `stage` and wait for the flow to move past it.
fn press_continue(
    stage: Stage,
    prefer: &[&str],
    tries: u32,
    log: &mut Log,
) -> Result<Screen, ToolError> {
    let step = stage.name();
    // Live (2026-12-01) a press that lands while the panel is still settling is dropped: the
    // button stays enabled and the panel stays open. The button is found and pressed again.
    let mut attempt = 0;
    let (screen, label) = loop {
        attempt += 1;
        let button = wait_button(step, CONTINUE_BUTTON, prefer, false, tries)?;
        let label = label_of(&button);
        press(&button)?;
        match wait_past(step, stage, WAIT_TRIES) {
            Ok(screen) => break (screen, label),
            Err(error) if attempt >= PRESS_ATTEMPTS => return Err(error),
            Err(_) => continue,
        }
    };
    log.push(
        stage,
        match label {
            Some(label) => format!("pressed continue ({label})"),
            None => "pressed continue".to_string(),
        },
    );
    Ok(screen)
}

/// The team selection's own "Resultado Instantâneo" button: the `label` text under the element
/// named `InstantResultEnabled` in `TeamSelectionTitleBar`, beside "Ir para o Jogo".
///
/// Live (2026-12-01) it opens `InstantResultPanel` over the team selection; confirming it brings
/// the start dialog ("Continuar com a simulação de jogo?"), and "Sim" simulates the match in
/// seconds with no match screen at all: no loading, team news, team talk or match.
fn selection_instant_result() -> Result<Option<Element>, ToolError> {
    Ok(shown(json!({ "type": "SIText", "name": "label" }))?
        .into_iter()
        .find(|label| label.under(INSTANT_RESULT_TOGGLE) && label.under(SELECTION_ANCESTORS[0])))
}

/// Put the instant result on from the match screen: open the match settings, switch "Resultado Instantâneo" on, which
/// opens its confirmation panel, and confirm it. The toggle's own state is not trusted: if the
/// first press does not open the panel (the switch was on and went off), it is pressed again.
fn instant_result(log: &mut Log) -> Result<Screen, ToolError> {
    let step = "instant_result";
    let settings = wait_button(
        step,
        SETTINGS_BUTTON,
        &[PLAYBACK_CONTROLS],
        true,
        WAIT_TRIES,
    )?;
    press(&settings)?;
    let toggle = wait_tries(step, "the match settings card opening", WAIT_TRIES, || {
        Ok(shown(json!({ "name": INSTANT_RESULT_TOGGLE }))?
            .into_iter()
            .next())
    })?;
    log.push(Stage::Match, "opened the match settings");
    let mut screen = None;
    for _ in 0..2 {
        press(&toggle)?;
        let landed = wait_tries(
            step,
            "the instant result panel opening",
            TOGGLE_TRIES,
            || {
                let screen = read_screen()?;
                Ok((screen.stage == Stage::InstantResult).then_some(screen))
            },
        );
        if let Ok(landed) = landed {
            screen = Some(landed);
            break;
        }
    }
    if screen.is_none() {
        return Err(not_confirmed(
            step,
            "instant_result: switching the instant result on did not open its confirmation panel",
        ));
    }
    log.push(Stage::Match, "switched the instant result on");
    let confirm = wait_button(step, PRIMARY_LABEL, &[INSTANT_RESULT], true, WAIT_TRIES)?;
    press(&confirm)?;
    let screen = wait_past("simulation", Stage::InstantResult, SIMULATE_TRIES)?;
    log.push(
        Stage::InstantResult,
        "confirmed; the game simulated the match",
    );
    Ok(screen)
}

/// What the start dialog offers: the start of the match, or only an acknowledgement of a warning.
enum DialogButton {
    Start(Element),
    Warning(Element, String),
}

/// The start dialog's button. Live (2026-12-01) the dialog either asks "Avançar para o jogo?"
/// with a primary "Sim", or warns ("… está lesionado e assim indisponível para este jogo.") with a
/// lone secondary "Ok"; its `dialog-description` text is the warning.
fn start_dialog_button(step: &str) -> Result<DialogButton, ToolError> {
    wait_tries(step, "the start dialog's button", WAIT_TRIES, || {
        let in_dialog = |name: &str| -> Result<Option<Element>, ToolError> {
            Ok(shown(json!({ "name": name }))?
                .into_iter()
                .find(|element| element.under(START_DIALOG)))
        };
        if let Some(yes) = in_dialog(PRIMARY_LABEL)? {
            return Ok(Some(DialogButton::Start(yes)));
        }
        let Some(ok) = in_dialog(SECONDARY_LABEL)? else {
            return Ok(None);
        };
        let warning = in_dialog(DIALOG_DESCRIPTION)?
            .and_then(|text| text.text)
            .unwrap_or_default();
        Ok(Some(DialogButton::Warning(ok, warning)))
    })
}

/// The quick pick for the team selection screen, as the argument asks.
///
/// Assumption to verify live: with the screen open, `game_people` (`squad_read`) lists the
/// selection, and a lineup is filled when each of the eleven pitch slots holds one person, the
/// check `game_quick_pick` confirms its own work with.
fn pick_team(mode: QuickPick, log: &mut Log) -> Result<(), ToolError> {
    let run = match mode {
        QuickPick::Never => false,
        QuickPick::Always => true,
        QuickPick::IfEmpty => !lineup::pitch_filled()?,
    };
    if !run {
        let filled = lineup::pitch_filled()?;
        log.push(
            Stage::TeamSelection,
            if filled {
                "kept the lineup (quick pick not needed)"
            } else {
                "left the lineup alone (quick pick never), and it is not full"
            },
        );
        return Ok(());
    }
    lineup::quick_pick(&json!({}))?;
    log.push(Stage::TeamSelection, "quick pick; the eleven are filled");
    Ok(())
}

/// The match screen's clock and score, as printed.
fn read_match_screen() -> Result<Value, ToolError> {
    let score = shown(json!({ "name": SCORE }))?
        .into_iter()
        .find_map(|element| element.text);
    let clock = shown(json!({ "name": CLOCK }))?
        .into_iter()
        .filter(|element| element.under(SCORE_BAR))
        .find_map(|element| element.text);
    let goals = score.as_deref().and_then(parse_score);
    Ok(json!({
        "clock": clock,
        "score": score,
        "goals": goals.map(|(left, right)| json!([left, right])),
    }))
}

/// The team talk screen as it reads: the groups it can address (`SIButton`s under
/// `GroupsVisible`, enabled or not) and each player's name with his reaction so far, from the
/// `PreMatchTable` rows (`primary-text` under `player-name-button-template`, then the reaction
/// `text` under `TextColourSetter`, in tree order).
///
/// Live (2026-12-01, a friendly): only "Plantel" was enabled, and pressing it changed nothing the
/// bridge could see; the talk's statements and tones never showed. Giving a talk is not composed.
fn read_team_talk() -> Result<Value, ToolError> {
    let groups: Vec<Value> = shown(json!({ "type": "SIText" }))?
        .into_iter()
        .filter(|text| text.under(TALK_GROUPS))
        .filter_map(|text| {
            let label = strip_markup(text.text.as_deref()?);
            (!label.is_empty()).then(|| json!({ "label": label, "enabled": text.enabled }))
        })
        .collect();
    let mut players: Vec<Value> = Vec::new();
    for text in shown(json!({ "type": "SIText" }))?
        .into_iter()
        .filter(|text| text.under(TALK_TABLE))
    {
        let Some(value) = text.text.as_deref().map(strip_markup) else {
            continue;
        };
        if text.under(PLAYER_NAME) {
            players.push(json!({ "name": value, "reaction": null }));
        } else if text.under(TALK_REACTION) {
            if let Some(last) = players.last_mut().filter(|last| last["reaction"].is_null()) {
                last["reaction"] = json!(value);
            }
        }
    }
    Ok(json!({ "groups": groups, "players": players, "talk_supported": false }))
}

/// Where the managed club played a fixture, from the list's one-letter venue column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Venue {
    Home,
    Away,
    Neutral,
}

impl Venue {
    /// The column's letter, in the languages seen: Portuguese "C"/"F"/"N" (casa, fora, neutro) and
    /// English "H"/"A"/"N".
    pub(crate) fn parse(letter: &str) -> Option<Self> {
        match letter.trim().to_uppercase().as_str() {
            "C" | "H" => Some(Self::Home),
            "F" | "A" => Some(Self::Away),
            "N" => Some(Self::Neutral),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Away => "away",
            Self::Neutral => "neutral",
        }
    }
}

/// The latest played fixture in a fixtures list.
#[derive(Debug, PartialEq)]
pub(crate) struct Played {
    /// As printed, markup stripped: home side first.
    pub(crate) score: String,
    pub(crate) goals: (u32, u32),
    pub(crate) opponent: Option<String>,
    pub(crate) venue: Option<Venue>,
}

impl Played {
    /// The row's club and venue were read beside its score.
    pub(crate) fn is_complete(&self) -> bool {
        self.opponent.is_some() && self.venue.is_some()
    }

    /// The managed club's goals and the opponent's, when the venue says which side is which. A
    /// neutral venue keeps the printed order, which is then not known to be the club's.
    pub(crate) fn oriented(&self) -> Option<(u32, u32)> {
        match self.venue? {
            Venue::Home => Some(self.goals),
            Venue::Away => Some((self.goals.1, self.goals.0)),
            Venue::Neutral => None,
        }
    }
}

fn is_score_cell(text: &Element) -> bool {
    FIXTURE_SCORES.iter().any(|cell| text.under(cell))
}

/// The latest played fixture in a fixtures list, read in tree order.
///
/// Live (2026-12-01) a row runs: the date, the club (`primary-text` under `ClubLink`), the venue
/// letter (an `SIText` of one character), the score once played (`primary-text` under
/// `CellButton`, "-" before), the competition. The texts carry rich-text markup. The score is
/// printed home side first: on the Houston career a 1-3 home loss to St. Louis read "1 - 3", a
/// win away at Toronto (New England) "1 - 4". At a neutral venue the nominal home side is not
/// known: a 1-0 win over Chicago Fire read "0 - 1", so the score is left unoriented there.
pub(crate) fn latest_result(texts: &[Element]) -> Option<Played> {
    let plain = |element: &Element| element.text.as_deref().map(strip_markup);
    let (at, score, goals) = texts.iter().enumerate().rev().find_map(|(at, text)| {
        let score = plain(text).filter(|_| is_score_cell(text))?;
        let goals = parse_score(&score)?;
        Some((at, score, goals))
    })?;
    let club_at = texts[..at].iter().rposition(|text| text.under(CLUB_LINK));
    let opponent = club_at.and_then(|club| plain(&texts[club]));
    let venue = club_at.and_then(|club| {
        texts[club + 1..at]
            .iter()
            .filter(|text| !text.under(CLUB_LINK) && !is_score_cell(text))
            .find_map(|text| plain(text).as_deref().and_then(Venue::parse))
    });
    Some(Played {
        score,
        goals,
        opponent,
        venue,
    })
}

/// The texts of the fixtures lists on screen, searched under each list: a search of the whole
/// screen stops at the bridge's 200 matches, and live (2026-12-01) the portal's other tiles used
/// them up before the list's latest rows (the Minnesota result was missed that way).
fn fixture_texts() -> Result<Vec<Element>, ToolError> {
    let mut texts = Vec::new();
    let lists = find(json!({ "name": FIXTURES_LIST }))?
        .into_iter()
        .filter(|list| list.name.as_deref() == Some(FIXTURES_LIST));
    for list in lists {
        if texts.iter().any(|text: &Element| list.contains(text)) {
            continue;
        }
        texts.extend(
            shown(json!({ "type": "SIText", "under": list.path }))?
                .into_iter()
                .filter(|text| text.under(FIXTURES_LIST)),
        );
    }
    Ok(texts)
}

/// The club's result from the post-match news: the row of the round's results that has the
/// opponent the top bar names, oriented by the side the opponent is on.
///
/// Live (2026-12-01, Houston career): after the instant result the game holds on this panel
/// (flow state `PressConference`) and ignores the portal's tab event, so the fixtures lists are
/// out of reach. The top bar, in the separate `PostMatchNewsPanelTitle` document, named the opponent after a loss away ("Minnesota", 2-1) and after a
/// win at home ("Charlotte FC"); the row read `Houston` (under `HomeTeam`), "4 - 0" (under
/// `ResultLink`), `Charlotte FC` (under `AwayTeam`).
pub(crate) fn post_match_result(title: &[Element], rows: &[Element]) -> Option<Played> {
    let plain = |element: &Element| element.text.as_deref().map(strip_markup);
    let opponent = title
        .iter()
        .find(|text| text.under(POST_MATCH_TEAM) && text.under(POST_MATCH_TOP_BAR))
        .and_then(plain)?;
    rows.iter().enumerate().find_map(|(at, score)| {
        let goals = plain(score)
            .filter(|_| score.under(ROUND_SCORE))
            .and_then(|s| parse_score(&s))?;
        let home = rows[..at]
            .iter()
            .rev()
            .find(|text| text.under(ROUND_HOME) && text.under(CLUB_LINK))
            .and_then(plain)?;
        let away = rows[at + 1..]
            .iter()
            .find(|text| text.under(ROUND_AWAY) && text.under(CLUB_LINK))
            .and_then(plain)?;
        let venue = if away == opponent {
            Venue::Home
        } else if home == opponent {
            Venue::Away
        } else {
            return None;
        };
        Some(Played {
            score: plain(score)?,
            goals,
            opponent: Some(opponent.clone()),
            venue: Some(venue),
        })
    })
}

/// The shown texts under every element named `name`, searched by its path: the bridge lists at
/// most twelve ancestors, too few for a row of the round's results to name the block it sits in.
fn texts_under_named(name: &str) -> Result<Vec<Element>, ToolError> {
    let mut texts = Vec::new();
    for root in find(json!({ "name": name }))?
        .into_iter()
        .filter(|element| element.name.as_deref() == Some(name))
    {
        texts.extend(shown(json!({ "type": "SIText", "under": root.path }))?);
    }
    Ok(texts)
}

/// The post-match news as [`post_match_result`] reads it: the texts of its title, a separate
/// document holding the top bar, and those of the round's results block.
fn post_match_texts() -> Result<(Vec<Element>, Vec<Element>), ToolError> {
    Ok((
        texts_under_named(POST_MATCH_NEWS_TITLE)?,
        texts_under_named(ROUND_RESULTS)?,
    ))
}

fn result_json(played: Played, source: &str) -> Value {
    let oriented = played.oriented();
    let outcome = oriented.map(|(ours, theirs)| match ours.cmp(&theirs) {
        std::cmp::Ordering::Greater => "win",
        std::cmp::Ordering::Equal => "draw",
        std::cmp::Ordering::Less => "loss",
    });
    json!({
        "score": played.score,
        "goals": [played.goals.0, played.goals.1],
        "opponent": played.opponent,
        "venue": played.venue.map(Venue::name),
        "goals_for": oriented.map(|goals| goals.0),
        "goals_against": oriented.map(|goals| goals.1),
        "outcome": outcome,
        "source": source,
    })
}

/// The result, read after the match: the post-match news when the game holds on it, else the latest played fixture from a fixtures list on screen,
/// else the portal's own ("Agenda", also under `FixtureSchedule`), else the competition fixtures
/// screen, else the newest inbox headline. Live (2026-12-01) the tab event for
/// `CompetitionFixturesTool` was ignored from the tactics screen and from the portal, while
/// opening `PortalScreen` worked from both.
fn read_result(log: &mut Log) -> Result<Value, ToolError> {
    // Live (2026-12-01) a list read as it was being bound had the score but not yet the club and
    // venue beside it: a row counts once it has all three, after a short wait.
    let complete = || -> Result<Option<Played>, ToolError> {
        Ok(latest_result(&fixture_texts()?).filter(Played::is_complete))
    };
    let from_news = |tries: u32| {
        if !open_panels()?.iter().any(|panel| panel == POST_MATCH_NEWS) {
            return Ok(None);
        }
        Ok::<_, ToolError>(
            wait_tries(
                "result",
                "the post-match news binding the round's results",
                tries,
                || {
                    let (title, rows) = post_match_texts()?;
                    Ok(post_match_result(&title, &rows))
                },
            )
            .ok(),
        )
    };
    if let Some(played) = from_news(BIND_TRIES)? {
        log.push(Stage::Finished, "read the post-match news");
        return Ok(result_json(played, "post_match_news"));
    }
    let mut fallback = latest_result(&fixture_texts()?);
    let mut played = if fallback.is_some() {
        wait_tries("result", "the fixtures row binding", BIND_TRIES, complete).ok()
    } else {
        None
    };
    for screen in [PORTAL_SCREEN, FIXTURES_SCREEN] {
        if played.is_some() {
            break;
        }
        bridge::open_tab(Some(screen))?;
        played = wait_tries(
            "result",
            "a fixtures list showing a result",
            WAIT_TRIES / 2,
            complete,
        )
        .ok();
        if played.is_none() && fallback.is_none() {
            fallback = latest_result(&fixture_texts()?);
        }
        log.push(
            Stage::Finished,
            format!(
                "opened {screen} for the fixtures list{}",
                if played.is_some() {
                    ""
                } else {
                    " (no complete result there)"
                }
            ),
        );
    }
    if played.is_none() {
        // The panel can open while the tabs were tried.
        if let Some(played) = from_news(BIND_TRIES)? {
            log.push(Stage::Finished, "read the post-match news");
            return Ok(result_json(played, "post_match_news"));
        }
    }
    if let Some(played) = played.or(fallback) {
        return Ok(result_json(played, "fixtures"));
    }
    let headline = bridge::inbox_list(false, false)
        .ok()
        .and_then(|inbox| inbox["messages"][0]["title"].as_str().map(str::to_string));
    Ok(json!({
        "score": null,
        "goals": null,
        "opponent": null,
        "headline": headline,
        "source": if headline.is_some() { "inbox" } else { "none" },
    }))
}

fn finish(log: Log, stopped_at: Stage, screen: &Screen, extra: Value) -> ToolResult {
    let mut reply = json!({
        "stages": log.0,
        "stopped_at": stopped_at.name(),
        "flow_state": screen.flow_state,
    });
    if let (Some(reply), Some(extra)) = (reply.as_object_mut(), extra.as_object()) {
        reply.extend(extra.clone());
    }
    Ok(reply)
}

/// The `game_match_play` tool: play the match due today, from whatever stage is on screen.
pub fn play(arguments: &Value) -> ToolResult {
    let options = Options::parse(arguments)?;
    let mut log = Log(Vec::new());
    let mut screen = read_screen()?;
    if matches!(screen.stage, Stage::Between | Stage::Busy) {
        screen = wait_tries("start", "the game to settle", WAIT_TRIES, || {
            let screen = read_screen()?;
            Ok((!matches!(screen.stage, Stage::Between | Stage::Busy)).then_some(screen))
        })?;
    }
    if screen.stage == Stage::Finished {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "no match is being played: the continue flow is {:?} with no match-day screen open",
                screen.flow_state
            ),
            "Call game_continue with stop_on_match_day true until the flow state is Fixtures, then call game_match_play.",
        ));
    }
    let stop = match options.until {
        Until::Result => None,
        Until::TeamSelection => Some(Stage::TeamSelection),
        Until::TeamTalk => Some(Stage::TeamTalk),
    };
    if let Some(stop) = stop.filter(|stop| screen.stage > *stop) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the {} is behind: the flow is at {}",
                stop.name().replace('_', " "),
                screen.stage.name()
            ),
            "Call game_match_play without until to go on from here.",
        ));
    }
    let mut repicked = false;
    let mut simulating = false;
    for _ in 0..MAX_STEPS {
        let stage = screen.stage;
        screen = match stage {
            Stage::Fixtures | Stage::Tactics => {
                press_continue(stage, &CONTINUE_ANCESTORS, WAIT_TRIES, &mut log)?
            }
            Stage::TeamSelection => {
                if options.until == Until::TeamSelection {
                    log.push(stage, "stopped on the team selection, as asked");
                    return finish(log, stage, &screen, json!({}));
                }
                pick_team(options.quick_pick, &mut log)?;
                match selection_instant_result()? {
                    Some(button) if !options.watch && options.until == Until::Result => {
                        press(&button)?;
                        simulating = true;
                        let screen = wait_past(stage.name(), stage, WAIT_TRIES)?;
                        log.push(
                            stage,
                            "asked for the instant result from the team selection",
                        );
                        screen
                    }
                    _ => press_continue(stage, &SELECTION_ANCESTORS, WAIT_TRIES, &mut log)?,
                }
            }
            Stage::StartDialog => match start_dialog_button(stage.name())? {
                DialogButton::Start(yes) => {
                    press(&yes)?;
                    let screen = wait_past(stage.name(), stage, WAIT_TRIES)?;
                    log.push(
                        stage,
                        if simulating {
                            "confirmed the simulation of the match"
                        } else {
                            "confirmed the start of the match"
                        },
                    );
                    screen
                }
                DialogButton::Warning(ok, warning) => {
                    // The same dialog warns instead of asking when the lineup cannot play (an
                    // injured or suspended player in it): it then holds only an acknowledgement.
                    if repicked || options.quick_pick == QuickPick::Never {
                        return Err(ToolError::new(
                            Code::PreconditionFailed,
                            Backend::GameBridge,
                            format!("the game will not start the match with this lineup: {warning}"),
                            "Fix the lineup with game_lineup_set or game_quick_pick, then call game_match_play again.",
                        )
                        .with_details(json!({ "step": stage.name(), "warning": warning })));
                    }
                    press(&ok)?;
                    wait_tries(stage.name(), "the warning closing", WAIT_TRIES, || {
                        Ok((read_screen()?.stage == Stage::TeamSelection).then_some(()))
                    })?;
                    log.push(stage, format!("the game warned: {warning}"));
                    lineup::quick_pick(&json!({}))?;
                    log.push(
                        Stage::TeamSelection,
                        "quick pick after the warning; the eleven are filled",
                    );
                    repicked = true;
                    // back on the team selection: the next round presses its continue button
                    read_screen()?
                }
            },
            Stage::Loading => {
                let screen = wait_past(stage.name(), stage, LOADING_TRIES)?;
                log.push(stage, "waited for the match to load");
                screen
            }
            Stage::TeamNews => press_continue(stage, &[TEAM_NEWS], PREPARE_TRIES, &mut log)?,
            Stage::TeamTalk => {
                if options.until == Until::TeamTalk {
                    let talk = read_team_talk()?;
                    log.push(stage, "stopped on the team talk, as asked");
                    return finish(log, stage, &screen, json!({ "team_talk": talk }));
                }
                press_continue(stage, &[TEAM_TALK], PREPARE_TRIES, &mut log)?
            }
            Stage::LineupCutscene => {
                press_continue(stage, &[LINEUP_CUTSCENE], PREPARE_TRIES, &mut log)?
            }
            Stage::Match => {
                if options.watch {
                    let read = read_match_screen()?;
                    log.push(stage, "stopped on the match screen, as asked");
                    return finish(log, stage, &screen, json!({ "match_screen": read }));
                }
                instant_result(&mut log)?
            }
            Stage::InstantResult => {
                let confirm = wait_button(
                    stage.name(),
                    PRIMARY_LABEL,
                    &[INSTANT_RESULT],
                    true,
                    WAIT_TRIES,
                )?;
                press(&confirm)?;
                // Asked for from the team selection, the panel gives way to the start dialog, an
                // earlier stage: any stage but this one shows the press landed.
                let screen = wait_off("simulation", stage, SIMULATE_TRIES)?;
                log.push(stage, "confirmed the instant result");
                screen
            }
            Stage::Busy | Stage::Between => wait_tries(
                stage.name(),
                "the game to finish processing",
                SIMULATE_TRIES,
                || {
                    let screen = read_screen()?;
                    Ok((!matches!(screen.stage, Stage::Between | Stage::Busy)).then_some(screen))
                },
            )?,
            Stage::Finished => {
                let result = read_result(&mut log)?;
                log.push(stage, "read the result");
                return finish(log, stage, &screen, result);
            }
        };
    }
    Err(not_confirmed(
        "match_day",
        format!(
            "match_day: the flow kept cycling; it is at {} after {MAX_STEPS} steps",
            screen.stage.name()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    fn panels(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_stage_is_read_from_panels_then_the_flow_state() {
        let none = panels(&[]);
        assert_eq!(detect(&none, "Fixtures", false), Stage::Fixtures);
        assert_eq!(detect(&none, "Tactics", false), Stage::Tactics);
        assert_eq!(detect(&none, "CanContinue", false), Stage::Finished);
        assert_eq!(detect(&none, "Messages", true), Stage::Busy);
        assert_eq!(detect(&none, "SubmitTeam", false), Stage::Between);
        let selection = panels(&["CompetitionFixturesTool", TEAM_SELECTION]);
        assert_eq!(
            detect(&selection, "SubmitTeam", false),
            Stage::TeamSelection
        );
        let dialog = panels(&[TEAM_SELECTION, START_DIALOG]);
        assert_eq!(detect(&dialog, "SubmitTeam", false), Stage::StartDialog);
        assert_eq!(detect(&panels(&[LOADING]), "", true), Stage::Loading);
        assert_eq!(detect(&panels(&[TEAM_NEWS]), "", false), Stage::TeamNews);
        assert_eq!(detect(&panels(&[TEAM_TALK]), "", false), Stage::TeamTalk);
    }

    #[test]
    fn the_match_screen_is_told_from_what_opens_over_it() {
        let screen = panels(&[MATCH_SCREEN]);
        assert_eq!(detect(&screen, "CanContinue", false), Stage::Match);
        let cutscene = panels(&[MATCH_SCREEN, LINEUP_CUTSCENE]);
        assert_eq!(detect(&cutscene, "", false), Stage::LineupCutscene);
        let instant = panels(&[MATCH_SCREEN, INSTANT_RESULT]);
        assert_eq!(detect(&instant, "", false), Stage::InstantResult);
    }

    #[test]
    fn progress_is_a_later_stage_and_never_a_frame_in_transit() {
        assert!(Stage::Tactics.is_past(Stage::Fixtures));
        assert!(!Stage::Fixtures.is_past(Stage::Fixtures));
        assert!(!Stage::Between.is_past(Stage::Fixtures));
        assert!(Stage::Finished.is_past(Stage::InstantResult));
        assert!(Stage::Busy.is_past(Stage::InstantResult));
        assert!(Stage::Match.is_past(Stage::LineupCutscene));
    }

    #[test]
    fn a_score_reads_in_the_games_form() {
        assert_eq!(parse_score("0 - 5"), Some((0, 5)));
        assert_eq!(parse_score(" 12-3 "), Some((12, 3)));
        assert_eq!(parse_score("2 \u{2013} 2"), Some((2, 2)));
        assert_eq!(parse_score("18:00"), None);
        assert_eq!(parse_score("New England vence"), None);
        assert_eq!(parse_score("- 1"), None);
        assert_eq!(parse_score("1 - 2 - 3"), None);
    }

    #[test]
    fn the_post_match_news_gives_the_clubs_row_by_the_opponent_it_names() {
        let text = |name: Option<&str>, text: &str, ancestors: &[&str]| {
            Element::parse(
                &json!({"name": name, "text": text, "shown": true, "ancestors": ancestors}),
            )
        };
        // Live ancestors stop at twelve, short of the results block: the rows come from a search
        // under it, and a goalscorer sits under the same side without a club link.
        let side = |club: &str, frame: &str, side: &str| {
            text(
                Some("primary-text"),
                club,
                &[CLUB_LINK, "Club", frame, side, "Horizontal"],
            )
        };
        let rows = vec![
            text(None, "Noutros campos", &["Fixtures", ROUND_RESULTS]),
            side("Colorado", "Frame1", ROUND_HOME),
            text(Some("text"), "1 - 0", &[ROUND_SCORE, "isLive", "hasResult"]),
            side("Sporting KC", "Frame3", ROUND_AWAY),
            text(
                Some("text"),
                "J. Sands",
                &["TileBindingExpect", "View", ROUND_HOME],
            ),
            side("Houston", "Frame1", ROUND_HOME),
            text(
                Some("text"),
                "<link=\"0\">4 - 0</link>",
                &[ROUND_SCORE, "isLive", "hasResult"],
            ),
            side("Charlotte FC", "Frame3", ROUND_AWAY),
            side("Minnesota", "Frame1", ROUND_HOME),
            text(Some("text"), "2 - 1", &[ROUND_SCORE, "isLive", "hasResult"]),
            side("Toronto FC", "Frame3", ROUND_AWAY),
            side("Cincinnati", "Frame1", ROUND_HOME),
            side("NY Red Bulls", "Frame3", ROUND_AWAY),
        ];
        let title = |club: &str| {
            vec![text(
                None,
                club,
                &[
                    POST_MATCH_TEAM,
                    "Team",
                    "BottomInfo",
                    "non-phone",
                    "TeamInfo",
                    POST_MATCH_TOP_BAR,
                ],
            )]
        };
        let played = post_match_result(&title("Charlotte FC"), &rows).expect("the club's row");
        assert_eq!(played.score, "4 - 0");
        assert_eq!(played.venue, Some(Venue::Home));
        assert_eq!(played.oriented(), Some((4, 0)));
        // Away: the opponent is the home side, and the score turns round.
        let played = post_match_result(&title("Minnesota"), &rows).expect("the club's row");
        assert_eq!(played.venue, Some(Venue::Away));
        assert_eq!(played.oriented(), Some((1, 2)));
        // A fixture still to play has no score to read.
        assert_eq!(post_match_result(&title("NY Red Bulls"), &rows), None);
        assert_eq!(
            post_match_result(&[], &rows),
            None,
            "no top bar, no opponent"
        );
    }

    #[test]
    fn the_fixtures_are_searched_under_their_list_not_across_the_screen() {
        let server = ScriptedServer::start(|line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let text = |path: &str, name: &str, text: &str, ancestors: &[&str]| {
                json!({"path": path, "name": name, "type": "SIText", "text": text,
                       "shown": true, "ancestors": ancestors})
            };
            let matches = match (request["name"].as_str(), request["under"].as_str()) {
                (Some(FIXTURES_LIST), None) => json!([
                    {"path": "0/9", "name": FIXTURES_LIST, "shown": true, "ancestors": []}
                ]),
                (None, Some("0/9")) => json!([
                    text("0/9/0", "text", "28/2/26", &["View", FIXTURES_LIST]),
                    text(
                        "0/9/1",
                        "primary-text",
                        "Minnesota",
                        &[CLUB_LINK, FIXTURES_LIST]
                    ),
                    text("0/9/2", "SIText", "F", &["View", FIXTURES_LIST]),
                    text(
                        "0/9/3",
                        "primary-text",
                        "2 - 1",
                        &[FIXTURE_CELL, FIXTURES_LIST]
                    ),
                ]),
                // The whole screen: the cap is spent on other tiles.
                _ => json!(
                    (0..200)
                        .map(|n| text(&format!("0/1/{n}"), "text", "x", &["Tile"]))
                        .collect::<Vec<_>>()
                ),
            };
            json!({"id": id_of(line), "ok": true, "result": {"matches": matches}}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let played = latest_result(&fixture_texts().unwrap()).expect("the Minnesota row");
        assert_eq!(played.opponent.as_deref(), Some("Minnesota"));
        assert_eq!(played.oriented(), Some((1, 2)));
    }

    fn button(path: &str, ancestors: &[&str], shown: bool, enabled: bool) -> Element {
        Element::parse(&json!({
            "path": path, "name": CONTINUE_BUTTON, "shown": shown, "enabled": enabled,
            "ancestors": ancestors,
        }))
    }

    #[test]
    fn a_button_is_picked_by_its_ancestor_and_must_be_usable() {
        let found = vec![
            button("0/1", &["OverviewTitleBar"], false, true),
            button("0/2", &["TeamNewsPanel"], true, false),
            button("0/3", &["TeamNewsPanel"], true, true),
            button("0/4", &["ContinueButton"], true, true),
        ];
        assert_eq!(pick(&found, &["TeamNewsPanel"]).unwrap().path, "0/3");
        assert_eq!(
            pick(&found, &["OverviewTitleBar", "ContinueButton"])
                .unwrap()
                .path,
            "0/4"
        );
        assert!(pick(&found, &["TeamTalkPanel"]).is_none());
    }

    #[test]
    fn the_latest_result_is_the_last_score_with_its_club_and_venue() {
        let cell = |text: &str, under: &str| {
            Element::parse(&json!({"path": "0/1", "text": text, "shown": true,
                                   "ancestors": [under, "FixtureSchedule"]}))
        };
        let styled = |text: &str| {
            format!("<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">{text}</style></link></color>")
        };
        let texts = vec![
            cell("3/1/26", "View"),
            cell(&styled("LA Force"), "ClubLink"),
            cell("C", "View"),
            cell(&styled("0 - 5"), "CellButton"),
            cell(&styled("AMG"), "View"),
            cell("10/1/26", "View"),
            cell(&styled("Toronto FC"), "ClubLink"),
            cell("F", "View"),
            cell(&styled("1 - 4"), "CellButton"),
            cell(&styled("AMG"), "View"),
            cell(&styled("Portland"), "ClubLink"),
            cell("N", "View"),
            cell("-", "NoData"),
            cell(&styled("AMG"), "View"),
        ];
        let played = latest_result(&texts).unwrap();
        assert_eq!(played.score, "1 - 4");
        assert_eq!(played.goals, (1, 4));
        assert_eq!(played.opponent.as_deref(), Some("Toronto FC"));
        assert_eq!(played.venue, Some(Venue::Away));
        assert_eq!(played.oriented(), Some((4, 1)));
        let home = latest_result(&texts[..5]).unwrap();
        assert_eq!(home.venue, Some(Venue::Home));
        assert_eq!(home.oriented(), Some((0, 5)));
        assert!(latest_result(&texts[9..]).is_none());
        assert!(played.is_complete());
        let unbound = latest_result(&texts[7..9]).unwrap();
        assert_eq!(unbound.opponent, None, "the score bound before its club");
        assert!(!unbound.is_complete());
        assert_eq!(strip_markup(&styled("1 - 4")), "1 - 4");
        assert_eq!(Venue::parse("h"), Some(Venue::Home));
        assert_eq!(Venue::parse("AMG"), None);
    }

    #[test]
    fn the_portals_large_tile_gives_its_score_under_the_result_container() {
        let cell = |text: &str, ancestors: &[&str]| {
            Element::parse(&json!({"path": "0/1", "text": text, "shown": true,
                                   "ancestors": ancestors}))
        };
        let row = ["Container", "BindingRoot_FixtureRow", "View", FIXTURES_LIST];
        let score = [
            "ResultContainer",
            "BindableSwitchElement_HasResult",
            "Container",
        ];
        let upcoming = [
            "BindableSwitchElement_HasResult",
            "Container",
            "BindingRoot_FixtureRow",
        ];
        let texts = vec![
            cell("Qua 29/7", &row),
            cell("MLS", &["CompRemapper", "Container"]),
            cell("Nashville", &[CLUB_LINK, "ClubSwitchElement"]),
            cell("C", &row),
            cell("1 - 0", &score),
            cell("Sáb 1/8", &row),
            cell("MLS", &["CompRemapper", "Container"]),
            cell("Minnesota", &[CLUB_LINK, "ClubSwitchElement"]),
            cell("C", &row),
            cell("1 - 3", &score),
            cell("Sáb 8/8", &row),
            cell("MLS", &["CompRemapper", "Container"]),
            cell("Sporting KC", &[CLUB_LINK, "ClubSwitchElement"]),
            cell("C", &row),
            cell("16:00", &upcoming),
        ];
        let played = latest_result(&texts).unwrap();
        assert_eq!(played.opponent.as_deref(), Some("Minnesota"));
        assert_eq!(played.venue, Some(Venue::Home));
        assert_eq!(played.oriented(), Some((1, 3)));
        assert!(played.is_complete());
    }

    #[test]
    fn options_default_to_an_instant_result_and_reject_what_is_unsupported() {
        let options = Options::parse(&json!({})).unwrap();
        assert_eq!(
            options,
            Options {
                quick_pick: QuickPick::IfEmpty,
                watch: false,
                until: Until::Result
            }
        );
        let options = Options::parse(
            &json!({"quick_pick": "never", "mode": "watch", "until": "team_selection"}),
        )
        .unwrap();
        assert!(options.watch && options.until == Until::TeamSelection);
        assert_eq!(options.quick_pick, QuickPick::Never);
        let error = Options::parse(&json!({"team_talk": "praise"})).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert!(error.message.contains("skip"), "{}", error.message);
        assert!(Options::parse(&json!({"mode": "fast"})).is_err());
        assert!(Options::parse(&json!({"until": "kickoff"})).is_err());
        let options = Options::parse(&json!({"until": "team_talk"})).unwrap();
        assert_eq!(options.until, Until::TeamTalk);
        assert!(Options::parse(&json!({"quick_pick": "some"})).is_err());
    }

    /// A game that moves one frame on at each `ui_press`: fixtures, tactics, team selection.
    fn game(frames: Vec<Value>) -> ScriptedServer {
        let mut frame = 0usize;
        ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let current = &frames[frame.min(frames.len() - 1)];
            let result = match request["op"].as_str().unwrap() {
                "game_state" => current["state"].clone(),
                "ui_find" => json!({"matches": current["find"].clone()}),
                "ui_press" => {
                    frame += 1;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        })
    }

    fn continue_found(ancestor: &str) -> Value {
        json!([{
            "path": "0/1", "type": "SIButton", "name": CONTINUE_BUTTON,
            "shown": true, "enabled": true, "ancestors": [ancestor],
        }])
    }

    #[test]
    fn it_walks_from_the_fixtures_to_the_team_selection_and_stops_there() {
        let server = game(vec![
            json!({"state": {"phase": "in_game", "flow_state": "Fixtures", "open_panels": []},
                   "find": continue_found("ContinueButton")}),
            json!({"state": {"phase": "in_game", "flow_state": "Tactics", "open_panels": ["CompetitionFixturesTool"]},
                   "find": continue_found("ContinueButton")}),
            json!({"state": {"phase": "in_game", "flow_state": "SubmitTeam", "open_panels": [TEAM_SELECTION]},
                   "find": continue_found("TeamSelectionTitleBar")}),
        ]);
        let _env = BridgeEnv::set(server.addr());
        let reply = play(&json!({"until": "team_selection"})).unwrap();
        assert_eq!(reply["stopped_at"], json!("team_selection"));
        assert_eq!(reply["flow_state"], json!("SubmitTeam"));
        let stages: Vec<&str> = reply["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["stage"].as_str().unwrap())
            .collect();
        assert_eq!(stages, ["fixtures", "tactics", "team_selection"]);
        let presses = server
            .requests()
            .iter()
            .filter(|request| request["op"] == json!("ui_press"))
            .count();
        assert_eq!(presses, 2);
    }

    #[test]
    fn the_instant_result_is_asked_for_from_the_team_selection_without_a_match_screen() {
        let element = |name: &str, kind: &str, ancestors: &[&str]| {
            json!({"path": "0/9", "type": kind, "name": name, "text": "",
                   "shown": true, "enabled": true, "ancestors": ancestors})
        };
        let fixture = |text: &str, under: &str| {
            json!({"path": "0/1", "type": "SIText", "name": "primary-text", "text": text,
                   "shown": true, "enabled": true, "ancestors": [under, FIXTURES_LIST]})
        };
        let mut selection = continue_found("TeamSelectionTitleBar");
        selection.as_array_mut().unwrap().push(element(
            "label",
            "SIText",
            &[INSTANT_RESULT_TOGGLE, "TeamSelectionTitleBar"],
        ));
        let in_game = |panels: &[&str], flow: &str| json!({"phase": "in_game", "flow_state": flow, "open_panels": panels});
        let frames = [
            json!({"state": in_game(&[TEAM_SELECTION], "SubmitTeam"), "find": selection}),
            json!({"state": in_game(&[TEAM_SELECTION, INSTANT_RESULT], "SubmitTeam"),
                   "find": [element(PRIMARY_LABEL, "SIText", &[INSTANT_RESULT])]}),
            json!({"state": in_game(&[TEAM_SELECTION, START_DIALOG], "SubmitTeam"),
                   "find": [element(PRIMARY_LABEL, "SIText", &[START_DIALOG])]}),
            json!({"state": in_game(&[], "CanContinue"),
                   "find": [element(FIXTURES_LIST, "GameObject", &[]),
                            fixture("Austin FC", "ClubLink"), fixture("C", "View"),
                            fixture("1 - 2", "CellButton")]}),
        ];
        let mut frame = 0usize;
        let eleven: Vec<Value> = (0..11)
            .map(|slot| json!({"person": format!("p{slot}"), "selection_index": slot}))
            .collect();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let current = &frames[frame.min(frames.len() - 1)];
            let result = match request["op"].as_str().unwrap() {
                "game_state" => current["state"].clone(),
                "ui_find" => json!({"matches": current["find"].clone()}),
                "squad_read" => json!({"people": eleven.clone()}),
                "ui_press" => {
                    frame += 1;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = play(&json!({})).unwrap();
        assert_eq!(reply["stopped_at"], json!("finished"), "{reply}");
        assert_eq!(reply["outcome"], json!("loss"));
        let stages: Vec<&str> = reply["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["stage"].as_str().unwrap())
            .collect();
        assert!(
            stages
                .iter()
                .all(|stage| !["loading", "team_news", "team_talk", "match"].contains(stage)),
            "{stages:?}"
        );
        assert!(
            reply["stages"]
                .to_string()
                .contains("instant result from the team selection"),
            "{reply}"
        );
        let presses: Vec<String> = server
            .requests()
            .iter()
            .filter(|request| request["op"] == json!("ui_press"))
            .map(|request| request.to_string())
            .collect();
        assert_eq!(presses.len(), 3, "{presses:?}");
        assert!(!presses[0].contains(CONTINUE_BUTTON), "{}", presses[0]);
    }

    #[test]
    fn it_refuses_when_no_match_is_on_screen() {
        let server = game(vec![json!({
            "state": {"phase": "in_game", "flow_state": "CanContinue", "open_panels": []}, "find": []
        })]);
        let _env = BridgeEnv::set(server.addr());
        let error = play(&json!({})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert!(error.next_step.contains("game_continue"));
        assert!(
            server
                .requests()
                .iter()
                .all(|r| r["op"] != json!("ui_press"))
        );
    }

    #[test]
    fn a_press_that_does_not_move_the_flow_names_its_step() {
        let frame = json!({"state": {"phase": "in_game", "flow_state": "Fixtures", "open_panels": []},
                           "find": continue_found("ContinueButton")});
        let stuck = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => frame["state"].clone(),
                "ui_find" => json!({"matches": frame["find"].clone()}),
                _ => json!({"pressed": true}),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(stuck.addr());
        let error = play(&json!({})).unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert_eq!(error.details.as_ref().unwrap()["step"], json!("fixtures"));
    }

    #[test]
    fn no_match_panel_outside_the_career_is_a_transition() {
        assert_eq!(outside_career(Stage::Finished, false), Stage::Between);
        assert_eq!(outside_career(Stage::Finished, true), Stage::Finished);
        assert_eq!(outside_career(Stage::TeamTalk, false), Stage::TeamTalk);
    }
}
