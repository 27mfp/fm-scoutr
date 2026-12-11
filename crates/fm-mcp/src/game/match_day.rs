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
use crate::game::labels;
use crate::game::lineup;
use crate::game::secondary_tabs::open_by_event;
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
const TALK_STATEMENT: &str = "SpeakToMeetingAnswerActionButton";
const TALK_RECOMMENDED: &str = "TagVisible";
const TALK_ADDITIONAL: &str = "AdditionalActions";
const PLAYER_NAME: &str = "player-name-button-template";
const TALK_REACTION: &str = "TextColourSetter";
const TEAM_NEWS: &str = "TeamNewsPanel";
const TEAM_SELECTION: &str = "FullScreenTeamSelection";
const MATCH_SCREEN: &str = "OverviewPrototype";
const MATCH_TACTICS: &str = "MatchTactics";
const MATCH_HEADER: &str = "OverviewHeader";
const PRESS_CONFERENCE_CARD: &str = "PressConferenceCard";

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
const MATCH_PLAN_DROPDOWN: &str = "MatchPlanPresetDropdown";
const FLOATING_MENU: &str = "FloatingElement";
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
const PAST_MATCH_REPORT: &str = "PastMatchTeamReport";
const CALENDAR_FIXTURES_TAB: &str = "CalendarToolFixturesTab";
/// The embedded sub-dropdown in the live substitution menu ("All Players" / "Todos os Jogadores"),
/// the only `ChildDropdown` in that menu (ADR 0012 item 2).
const CHILD_DROPDOWN: &str = "ChildDropdown";
/// Label-id fallbacks for `CalendarToolFixturesTab` when an older bridge predates
/// `open_bound_secondary_tab` (ADR 0013).
const CALENDAR_TAB_LABELS: [&str; 2] = ["Calendário", "Calendar"];
const AGENDA_LABELS: [&str; 2] = ["Agenda", "Fixtures"];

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

/// Two goal counts, home side first.
type Goals = (u32, u32);

/// A score at the start of `text` ("1 - 1 (3 - 2)" gives 1-1) and what follows it.
fn leading_score(text: &str) -> Option<((u32, u32), &str)> {
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let text = text.trim_start();
    let left_end = digits(text);
    if left_end == 0 {
        return None;
    }
    let rest = text[left_end..]
        .trim_start()
        .strip_prefix(DASHES)?
        .trim_start();
    let right_end = digits(rest);
    if right_end == 0 {
        return None;
    }
    Some((
        (
            text[..left_end].parse().ok()?,
            rest[..right_end].parse().ok()?,
        ),
        &rest[right_end..],
    ))
}

/// The dashes the game prints between two goal counts.
const DASHES: [char; 3] = ['-', '\u{2013}', '\u{2212}'];

/// The most goals one side is taken to score: a larger number beside a dash is a year, a season
/// or a fee, never a score.
const MAX_GOALS: u32 = 30;

/// Every score printed in `text`, in order: a "goals - goals" pair standing on its own. A pair
/// glued to a letter, a digit, `:`, `/`, `.`, `,` or another dash is part of something else: a
/// formation ("4-3-3"), a season ("2026-27"), a date ("2026-08-16", "11/08 - 16/08"), a time
/// range ("18:00 - 20:00") or a fee range ("10-15M").
fn scores_in(text: &str) -> Vec<(u32, u32)> {
    let glued = |c: char| c.is_alphanumeric() || matches!(c, ':' | '/' | '.' | ',');
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let head = &text[..at];
        let starts_number = rest.starts_with(|c: char| c.is_ascii_digit())
            && !head.ends_with(|c: char| glued(c) || DASHES.contains(&c))
            && !head.trim_end().ends_with(DASHES);
        let score = starts_number.then(|| leading_score(rest)).flatten().filter(
            |((left, right), after)| {
                let mut next = after.chars();
                let stands_alone = match next.next() {
                    None => true,
                    Some('.' | ',') => !next.next().is_some_and(|c| c.is_ascii_digit()),
                    Some(c) => !(c.is_alphanumeric() || matches!(c, ':' | '/')),
                };
                *left <= MAX_GOALS
                    && *right <= MAX_GOALS
                    && stands_alone
                    && !after.trim_start().starts_with(DASHES)
            },
        );
        if let Some((goals, after)) = score {
            found.push(goals);
            at = text.len() - after.len();
            continue;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    found
}

/// A played fixture's score cell: the score, and the shoot-out's when the cell prints a second,
/// unequal pair. A note before or after the score is skipped: "1 - 1 p", "p 1 - 1",
/// "a.p. 1 - 1", "1 - 1 g.p." and "1 - 1 (3 - 2)" are all 1-1. "1 - 2 - 3" and "18:00" are no
/// score, and neither is a cell printing three pairs.
///
/// Live (2026-12-09): after the FA Community Shield (1-1, won 3-2 on penalties) the fixtures
/// list and the calendar gave the previous match, "0 - 1" at Strasbourg, as the latest result:
/// only a bare "goals - goals" counted as a score, so today's cell was passed over. The Agenda
/// printed today's cell as "1 - 1 p".
pub(crate) fn parse_result_cell(text: &str) -> Option<(Goals, Option<Goals>)> {
    match scores_in(text)[..] {
        [goals] => Some((goals, None)),
        // A shoot-out never ends level: an equal pair is an aggregate or a half-time score.
        [goals, (home, away)] => Some((goals, (home != away).then_some((home, away)))),
        _ => None,
    }
}

/// The first of `found` that is shown and enabled and sits under one of `prefer`, tried in order.
pub(crate) fn pick<'a>(found: &'a [Element], prefer: &[&str]) -> Option<&'a Element> {
    let usable = || found.iter().filter(|e| e.shown && e.enabled);
    prefer
        .iter()
        .find_map(|anchor| usable().find(|element| element.under(anchor)))
}

/// An instant-result match plan choice for `MatchPlanPresetDropdown` on `InstantResultPanel`:
/// a 0-based option index, a label/substring, or a PT/EN alias (e.g. `"play_for_win"`,
/// `"Jogar para ganhar"`, `"big_win"`, `"counter"`, `"draw"`, `"strangle"`, `"none"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MatchPlanChoice {
    Index(usize),
    Label(String),
}

/// Canonical match-plan alias groups (aliases + PT/EN labels shown in `MatchPlanPresetDropdown`).
const MATCH_PLAN_GROUPS: [&[&str]; 9] = [
    &[
        "none",
        "no_plan",
        "no plan",
        "não usar plano de jogo",
        "nao usar plano de jogo",
        "do not use match plan",
        "do not use",
    ],
    &["play_for_draw", "play for draw", "jogar para o empate"],
    &[
        "settle_for_draw",
        "settle for draw",
        "settle for a draw",
        "draw",
        "contentar-se com um empate",
    ],
    &["play_for_win", "play for win", "win", "jogar para ganhar"],
    &[
        "big_win",
        "go_for_big_win",
        "go for big win",
        "play_for_big_win",
        "tentar uma vitória reforçada",
        "tentar uma vitoria reforcada",
        "vitória reforçada",
        "vitoria reforcada",
    ],
    &[
        "counter",
        "sit_back_and_counter",
        "sit back and counter",
        "park_the_bus",
        "jogar fechado e contra-atacar",
        "contra-atacar",
    ],
    &[
        "leave_late",
        "leave_it_late",
        "leave it late",
        "deixar para tarde",
    ],
    &[
        "weather_the_storm",
        "weather the storm",
        "hold",
        "aguentar a pressão",
        "aguentar a pressao",
    ],
    &[
        "strangle",
        "strangle_the_game",
        "strangle the game",
        "estrangular o jogo",
    ],
];

/// Resolve a `MatchPlanChoice` against the live labels shown in `MatchPlanPresetDropdown`.
pub(crate) fn resolve_match_plan(choice: &MatchPlanChoice, labels: &[String]) -> Option<usize> {
    match choice {
        MatchPlanChoice::Index(idx) => (*idx < labels.len()).then_some(*idx),
        MatchPlanChoice::Label(query) => {
            let q = query.trim().to_lowercase();
            if q.is_empty() {
                return None;
            }
            // 1. Exact case-insensitive match.
            if let Some(i) = labels.iter().position(|l| l.trim().to_lowercase() == q) {
                return Some(i);
            }
            // 2. Substring match on live labels.
            if let Some(i) = labels.iter().position(|l| l.to_lowercase().contains(&q)) {
                return Some(i);
            }
            // 3. Canonical PT/EN alias group match.
            if let Some(group) = MATCH_PLAN_GROUPS
                .iter()
                .find(|g| g.iter().any(|alias| *alias == q))
            {
                return labels.iter().position(|l| {
                    let lower = l.to_lowercase();
                    group.iter().any(|alias| lower.contains(alias))
                });
            }
            None
        }
    }
}

/// The tool's arguments, checked.
#[derive(Debug, PartialEq)]
pub(crate) struct Options {
    quick_pick: QuickPick,
    watch: bool,
    until: Until,
    match_plan: Option<MatchPlanChoice>,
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
        let match_plan = match arguments.get("match_plan").filter(|v| !v.is_null()) {
            None => None,
            Some(Value::Number(n)) => {
                let idx = n.as_u64().ok_or_else(|| {
                    ToolError::invalid(
                        format!("match_plan {n} must be a non-negative integer or a plan name"),
                        "Pass match_plan as a 0-based index or a plan name (e.g. \"play_for_win\", \"Jogar para ganhar\", \"big_win\", \"counter\").",
                    )
                })?;
                Some(MatchPlanChoice::Index(idx as usize))
            }
            Some(Value::String(s)) if !s.trim().is_empty() => {
                Some(MatchPlanChoice::Label(s.trim().to_string()))
            }
            Some(other) => {
                return Err(ToolError::invalid(
                    format!(
                        "match_plan {other} must be a non-empty string or non-negative integer"
                    ),
                    "Pass match_plan as a 0-based index or a plan name (e.g. \"play_for_win\", \"Jogar para ganhar\", \"big_win\", \"counter\").",
                ));
            }
        };
        Ok(Self {
            quick_pick,
            watch,
            until,
            match_plan,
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

/// Select a match plan from `MatchPlanPresetDropdown` on `InstantResultPanel`, if present.
/// Returns `(selected_label, available_labels)`. When `choice` is `None`, reads the current
/// selection without touching the dropdown.
fn apply_match_plan(
    choice: Option<&MatchPlanChoice>,
    log: &mut Log,
) -> Result<(Option<String>, Vec<String>), ToolError> {
    let step = "instant_result_match_plan";
    let dropdown = shown(json!({ "name": MATCH_PLAN_DROPDOWN }))?
        .into_iter()
        .find(|el| el.shown && el.enabled && el.under(INSTANT_RESULT));
    let Some(dropdown) = dropdown else {
        if choice.is_some() {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "InstantResultPanel shows no MatchPlanPresetDropdown to select a match_plan",
                "Omit match_plan when confirming instant result from this screen.",
            ));
        }
        return Ok((None, Vec::new()));
    };
    let current_label = || -> Result<Option<String>, ToolError> {
        Ok(
            shown(json!({ "type": "SIText", "name": "text", "under": dropdown.path }))?
                .into_iter()
                .find_map(|el| el.text.filter(|t| !t.trim().is_empty())),
        )
    };
    let current = current_label()?;
    let Some(want) = choice else {
        return Ok((current, Vec::new()));
    };
    let open_floating = || -> Result<Option<Element>, ToolError> {
        Ok(find(json!({ "name": FLOATING_MENU, "limit": 5 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    };
    let menu = if let Some(existing) = open_floating()? {
        existing
    } else {
        press(&dropdown)?;
        wait_tries(
            step,
            "MatchPlanPresetDropdown menu opening",
            WAIT_TRIES,
            open_floating,
        )?
    };
    let option_els: Vec<Element> = shown(json!({
        "type": "SIText",
        "name": "text",
        "under": menu.path,
        "limit": 50
    }))?
    .into_iter()
    .filter(|el| el.shown && el.enabled && el.text.as_deref().is_some_and(|t| !t.trim().is_empty()))
    .collect();
    let labels: Vec<String> = option_els.iter().filter_map(|el| el.text.clone()).collect();
    let Some(picked_idx) = resolve_match_plan(want, &labels) else {
        let _ = press(&dropdown);
        return Err(ToolError::invalid(
            format!("no instant-result match plan matches {want:?}"),
            "Pass match_plan as a 0-based index, an alias (play_for_win, big_win, counter, play_for_draw, settle_for_draw, leave_late, weather_the_storm, strangle, none), or one of details.options.",
        )
        .with_details(json!({ "options": labels })));
    };
    let chosen_label = labels[picked_idx].clone();
    press(&option_els[picked_idx])?;
    wait_tries(
        step,
        "chosen match plan showing in MatchPlanPresetDropdown",
        WAIT_TRIES,
        || {
            Ok(current_label()?
                .filter(|shown| shown.trim().eq_ignore_ascii_case(chosen_label.trim())))
        },
    )?;
    log.push(
        Stage::InstantResult,
        format!("selected match plan: {chosen_label}"),
    );
    Ok((Some(chosen_label), labels))
}

/// Put the instant result on from the match screen: open the match settings, switch "Resultado Instantâneo" on, which
/// opens its confirmation panel, and confirm it. The toggle's own state is not trusted: if the
/// first press does not open the panel (the switch was on and went off), it is pressed again.
fn instant_result(
    log: &mut Log,
    match_plan: Option<&MatchPlanChoice>,
) -> Result<(Screen, Option<String>, Vec<String>), ToolError> {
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
    let (selected_plan, available_plans) = apply_match_plan(match_plan, log)?;
    let confirm = wait_button(step, PRIMARY_LABEL, &[INSTANT_RESULT], true, WAIT_TRIES)?;
    press(&confirm)?;
    let screen = wait_past("simulation", Stage::InstantResult, SIMULATE_TRIES)?;
    log.push(
        Stage::InstantResult,
        "confirmed; the game simulated the match",
    );
    Ok((screen, selected_plan, available_plans))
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
/// Read `TeamTalkPanel`: the groups, the available statements (from the shadow-DOM `hierarchy`
/// drawer exposed via `h<idx>` paths), and each player's current reaction.
fn read_team_talk() -> Result<Value, ToolError> {
    let all_texts = shown(json!({ "type": "SIText", "limit": 200 }))?;
    let groups: Vec<Value> = all_texts
        .iter()
        .filter(|text| text.under(TALK_GROUPS))
        .filter_map(|text| {
            let label = strip_markup(text.text.as_deref()?);
            (!label.is_empty()).then(|| json!({ "label": label, "enabled": text.enabled }))
        })
        .collect();
    let mut players: Vec<Value> = Vec::new();
    for text in all_texts.iter().filter(|text| text.under(TALK_TABLE)) {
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
    let recommended_prefixes: Vec<String> = all_texts
        .iter()
        .filter(|t| t.under(TALK_RECOMMENDED))
        .map(|t| {
            // Strip the last 6 segments inside the statement item so we can match its sibling text.
            let segs: Vec<&str> = t.path.split('/').collect();
            segs[..segs.len().saturating_sub(6)].join("/")
        })
        .collect();
    let statements: Vec<Value> = all_texts
        .iter()
        .filter(|t| t.under(TALK_STATEMENT) && t.name.as_deref() == Some("text"))
        .filter_map(|t| {
            let label = strip_markup(t.text.as_deref()?);
            (!label.is_empty()).then_some((t, label))
        })
        .enumerate()
        .map(|(i, (el, label))| {
            let rec = recommended_prefixes
                .iter()
                .any(|p| !p.is_empty() && el.path.starts_with(p));
            json!({
                "index": i + 1,
                "text": label,
                "assistant_recommended": rec,
            })
        })
        .collect();
    Ok(json!({
        "groups": groups,
        "statements": statements,
        "players": players,
        "talk_supported": true,
    }))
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
    /// The shoot-out, home side first, when the score cell prints one.
    pub(crate) penalties: Option<(u32, u32)>,
    pub(crate) opponent: Option<String>,
    pub(crate) venue: Option<Venue>,
    /// UI path of the score cell, so a neutral venue can open `PastMatchTeamReport`.
    pub(crate) score_path: Option<String>,
    /// Nominal home/away side from an identified match report, independent of physical venue.
    pub(crate) report_home_side: Option<bool>,
}

impl Played {
    /// The row's club and venue were read beside its score.
    pub(crate) fn is_complete(&self) -> bool {
        self.opponent.is_some() && self.venue.is_some()
    }

    /// The managed club's goals and the opponent's, when the venue says which side is which. A
    /// neutral venue uses `report_home_side` once resolved from `PastMatchTeamReport`.
    pub(crate) fn oriented(&self) -> Option<(u32, u32)> {
        self.orient(self.goals)
    }

    /// A home-first pair (the goals, the shoot-out) as the managed club's and the opponent's.
    fn orient(&self, (home, away): (u32, u32)) -> Option<(u32, u32)> {
        let club_is_home = match self.venue {
            Some(Venue::Home) => true,
            Some(Venue::Away) => false,
            Some(Venue::Neutral) | None => self.report_home_side?,
        };
        Some(if club_is_home {
            (home, away)
        } else {
            (away, home)
        })
    }
}

fn is_score_cell(text: &Element) -> bool {
    FIXTURE_SCORES.iter().any(|cell| text.under(cell))
}

// Only team identities printed by the UI. A player's nationality/name, stadium country
// or flag in a ratings row is not a match participant.
fn team_cell(el: &Element) -> bool {
    el.shown
        && ![
            "Player",
            "player-name-button-template",
            "Stadium",
            "column-headers",
        ]
        .iter()
        .any(|a| el.under(a))
        && (matches!(
            el.name.as_deref(),
            Some("ClubName" | "TeamName" | "NationName")
        ) || [CLUB_LINK, "NationLink", "TeamLink"]
            .iter()
            .any(|a| el.under(a)))
}

fn unique<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|other| other == first).then_some(first)
}

// FixtureSchedule/Agenda is the managed team's own schedule: its single team cell is the
// opponent and its C/F/N or H/A/N marker is relative to the manager, not to the scoreboard.
// Limit the search at the previous score or date so a binding row cannot borrow a team.
fn fixture_identity(texts: &[Element], at: usize) -> (Option<String>, Option<Venue>) {
    fn date(el: &Element) -> bool {
        plain(el).is_some_and(|s| {
            s.split_whitespace().any(|word| {
                let fields: Vec<_> = word.split('/').collect();
                (2..=3).contains(&fields.len())
                    && fields
                        .iter()
                        .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
        })
    }
    let from = texts[..at]
        .iter()
        .rposition(|t| is_score_cell(t) || date(t))
        .map_or(0, |i| i + 1);
    let row = &texts[from..at];
    let opponent = unique(row.iter().filter(|t| team_cell(t)).filter_map(plain));
    let venue = unique(
        row.iter()
            .filter(|t| t.shown && !team_cell(t))
            .filter_map(|t| plain(t).as_deref().and_then(Venue::parse)),
    );
    (opponent, venue)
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
    // The newest score cell decides. One that prints a score this parser cannot read is still
    // the newest played row: an older row's result must not stand in for it.
    let mut newest = None;
    for (at, text) in texts.iter().enumerate().rev() {
        let Some(score) = plain(text).filter(|_| is_score_cell(text)) else {
            continue;
        };
        if let Some((goals, penalties)) = parse_result_cell(&score) {
            newest = Some((at, score, goals, penalties));
            break;
        }
        if !scores_in(&score).is_empty() {
            return None;
        }
    }
    let (at, score, goals, penalties) = newest?;
    let (opponent, venue) = fixture_identity(texts, at);
    Some(Played {
        score,
        goals,
        penalties,
        opponent,
        venue,
        score_path: Some(texts[at].path.clone()),
        report_home_side: None,
    })
}

/// The texts of the fixtures lists on screen, searched under each list: a search of the whole
/// screen stops at the bridge's 200 matches, and live (2026-12-01) the portal's other tiles used
/// them up before the list's latest rows (the Minnesota result was missed that way). Do not filter
/// by `text.under(FIXTURES_LIST)`: the bridge caps `ancestors` at 12, and on `PortalScreen` the
/// `ResultContainer` score sits 13+ levels below `FixtureSchedule`, while `"under": list.path`
/// already scopes the query to that list.
fn fixture_texts() -> Result<Vec<Element>, ToolError> {
    let mut texts = Vec::new();
    let lists = find(json!({ "name": FIXTURES_LIST }))?
        .into_iter()
        .filter(|list| list.name.as_deref() == Some(FIXTURES_LIST));
    for list in lists {
        if texts.iter().any(|text: &Element| list.contains(text)) {
            continue;
        }
        // Live (2026-12-06): right after instant-result finishes, the UI can rebind
        // `FixtureSchedule` between `find` and `shown(..., under: list.path)`, raising
        // "no longer resolves"; skip stale roots so `read_result`'s retry loop re-queries cleanly.
        match shown(json!({ "type": "SIText", "under": list.path })) {
            Ok(found) => texts.extend(found),
            Err(err) if is_stale_path(&err) => {}
            Err(err) => return Err(err),
        }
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
        let (goals, penalties) = plain(score)
            .filter(|_| score.under(ROUND_SCORE))
            .and_then(|s| parse_result_cell(&s))?;
        // A scheduled row may not have a score at all. The following home side (or
        // preceding away side) also starts/ends a fixture, even without a score cell.
        let start = rows[..at]
            .iter()
            .rposition(|t| t.under(ROUND_SCORE) || (t.under(ROUND_AWAY) && team_cell(t)))
            .map_or(0, |i| i + 1);
        let end = rows[at + 1..]
            .iter()
            .position(|t| t.under(ROUND_SCORE) || (t.under(ROUND_HOME) && team_cell(t)))
            .map_or(rows.len(), |i| at + 1 + i);
        let home = unique(
            rows[start..at]
                .iter()
                .filter(|t| t.under(ROUND_HOME) && team_cell(t))
                .filter_map(plain),
        )?;
        let away = unique(
            rows[at + 1..end]
                .iter()
                .filter(|t| t.under(ROUND_AWAY) && team_cell(t))
                .filter_map(plain),
        )?;
        if home == away {
            return None;
        }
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
            penalties,
            opponent: Some(opponent.clone()),
            venue: Some(venue),
            score_path: None,
            report_home_side: None,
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
    let shootout = played.penalties.and_then(|pens| {
        let (ours, theirs) = played.orient(pens)?;
        match ours.cmp(&theirs) {
            std::cmp::Ordering::Greater => Some("win"),
            std::cmp::Ordering::Less => Some("loss"),
            std::cmp::Ordering::Equal => None,
        }
    });
    json!({
        "score": played.score,
        "goals": [played.goals.0, played.goals.1],
        "penalties": played.penalties.map(|(home, away)| [home, away]),
        "shootout": shootout,
        "opponent": played.opponent,
        "venue": played.venue.map(Venue::name),
        "goals_for": oriented.map(|goals| goals.0),
        "goals_against": oriented.map(|goals| goals.1),
        "outcome": outcome,
        "source": source,
    })
}

/// What the screen and the inbox held before the match was played, so that what is read after
/// it is today's result and not the one before (#192).
#[derive(Debug, Default)]
pub(crate) struct Before {
    /// The latest played fixture a list on screen showed: its opponent and score. Live, the
    /// match-day entry screens (`PortalMessagesTool`, `TacticalPlannerTool`,
    /// `FullScreenTeamSelection`) show no fixtures list, so this is often unknown.
    fixture: Option<(Option<String>, String)>,
    /// The clubs the team selection named before kick-off: today's opponent is one of them.
    /// Empty when the run never passed the team selection or none was found there.
    clubs: Vec<String>,
    /// The ids of the inbox's messages; `None` when the inbox could not be read.
    inbox: Option<Vec<String>>,
}

impl Before {
    /// A read-only look before the match: a fixtures list already on screen (nothing is opened
    /// for it) and the inbox's message ids.
    fn read() -> Self {
        Self {
            fixture: fixture_texts()
                .ok()
                .and_then(|texts| latest_result(&texts))
                .map(|played| (played.opponent, played.score)),
            clubs: Vec::new(),
            inbox: bridge::inbox_list(false, false).ok().map(|list| {
                list["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|message| message["id"].as_str().map(str::to_string))
                    .collect()
            }),
        }
    }

    /// A fixtures row that is not today's result: the row the list showed before the match,
    /// also while its club is still binding (the score alone matches), or, with no list seen
    /// before, a row against a club the team selection did not name.
    fn is_previous(&self, played: &Played) -> bool {
        match &self.fixture {
            Some((opponent, score)) => {
                *score == played.score
                    && (played.opponent.is_none() || *opponent == played.opponent)
            }
            None => played.opponent.as_deref().is_some_and(|opponent| {
                !self.clubs.is_empty() && !self.clubs.iter().any(|club| same_club(club, opponent))
            }),
        }
    }
}

/// Two names of one club, as two screens may print it ("Man City", "man city"): equal ignoring
/// case, or one inside the other.
fn same_club(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
    !a.is_empty() && !b.is_empty() && (a == b || a.contains(&b) || b.contains(&a))
}

/// The clubs named on the team selection: the managed club and today's opponent.
///
/// Assumption to verify live: the opponent is printed as a `primary-text` under a `ClubLink`
/// inside `FullScreenTeamSelection`, as on every fixtures row. When none is found the list is
/// empty and the guard it feeds is off; a club named there that is not today's opponent only
/// weakens the guard, it never rejects today's row.
fn selection_clubs() -> Vec<String> {
    let mut clubs: Vec<String> = Vec::new();
    let Ok(panels) = find(json!({ "name": TEAM_SELECTION })) else {
        return clubs;
    };
    for panel in panels
        .iter()
        .filter(|panel| panel.name.as_deref() == Some(TEAM_SELECTION))
    {
        let Ok(links) = find(json!({ "name": CLUB_LINK, "under": panel.path })) else {
            continue;
        };
        for link in links
            .iter()
            .filter(|link| link.name.as_deref() == Some(CLUB_LINK))
        {
            let texts = shown(json!({ "type": "SIText", "under": link.path, "limit": 4 }))
                .unwrap_or_default();
            for name in texts
                .iter()
                .filter(|text| text.under(CLUB_LINK))
                .filter_map(|text| text.text.as_deref().map(strip_markup))
            {
                if !name.is_empty() && !clubs.contains(&name) {
                    clubs.push(name);
                }
            }
        }
    }
    clubs
}

/// The inbox message that reports the match, from those that arrived with it: the newest that
/// prints a score in its title or body ("vitória confortável por 5-0 sobre o Vitesse"), else the
/// newest that arrived. With no list from before the match, only the five newest are looked at,
/// and the newest stands in when none prints a score. Returns the message, the score it prints.
///
/// Live (2026-12-09, a friendly tournament against Vitesse won 5-0) the newest message was the
/// training plan for the coming weeks, which the fallback reported as the match's headline.
pub(crate) fn result_message<'a>(
    list: &'a Value,
    before: Option<&[String]>,
) -> Option<(&'a Value, Option<(u32, u32)>)> {
    let messages = list["messages"].as_array()?;
    let arrived: Vec<&Value> = match before {
        Some(known) => messages
            .iter()
            .filter(|message| {
                message["id"]
                    .as_str()
                    .is_none_or(|id| !known.iter().any(|seen| seen == id))
            })
            .collect(),
        None => messages.iter().take(5).collect(),
    };
    let printed = |message: &Value| {
        ["title", "body"]
            .iter()
            .filter_map(|field| message[*field].as_str())
            .find_map(|text| scores_in(&strip_markup(text)).first().copied())
    };
    arrived
        .iter()
        .find_map(|message| printed(message).map(|score| (*message, Some(score))))
        .or_else(|| arrived.first().map(|message| (*message, None)))
}

/// The result, read after the match: the post-match news when the game holds on it, else the latest played fixture from a fixtures list on screen,
/// else the portal's own ("Agenda", also under `FixtureSchedule`), else the competition fixtures
/// screen, else the inbox message that came with the match. Live (2026-12-01) the tab event for
/// `CompetitionFixturesTool` was ignored from the tactics screen and from the portal, while
/// opening `PortalScreen` worked from both.
///
/// A fixtures row that `before` saw is the previous match's result, never today's.
fn read_result(log: &mut Log, before: &Before) -> Result<Value, ToolError> {
    let mut previous: Option<String> = None;
    let mut fresh = |played: Option<Played>| {
        played.filter(|played| {
            let stale = before.is_previous(played);
            if stale {
                previous = Some(format!(
                    "{} {}",
                    played.opponent.as_deref().unwrap_or("?"),
                    played.score
                ));
            }
            !stale
        })
    };
    // Live (2026-12-01) a list read as it was being bound had the score but not yet the club and
    // venue beside it: a row counts once it has all three, after a short wait.
    let mut complete = || -> Result<Option<Played>, ToolError> {
        Ok(fresh(latest_result(&fixture_texts()?)).filter(Played::is_complete))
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
    let mut fallback =
        latest_result(&fixture_texts()?).filter(|played| !before.is_previous(played));
    let mut played = if fallback.is_some() {
        wait_tries(
            "result",
            "the fixtures row binding",
            BIND_TRIES,
            &mut complete,
        )
        .ok()
    } else {
        None
    };
    for screen in [PORTAL_SCREEN, FIXTURES_SCREEN] {
        if played.is_some() {
            break;
        }
        // The current partial fixture's score path is only actionable on this screen.
        if let Some(mut pending) =
            latest_result(&fixture_texts()?).filter(|row| !before.is_previous(row))
        {
            orient_via_report(&mut pending, log);
            if pending.report_home_side.is_some() && !before.is_previous(&pending) {
                return Ok(result_json(pending, "fixtures"));
            }
        }
        bridge::open_tab(Some(screen))?;
        played = wait_tries(
            "result",
            "a fixtures list showing a result",
            WAIT_TRIES / 2,
            &mut complete,
        )
        .ok();
        if played.is_none() && fallback.is_none() {
            fallback =
                latest_result(&fixture_texts()?).filter(|played| !before.is_previous(played));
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
    drop(complete);
    let previous_seen = previous.is_some();
    if let Some(previous) = previous {
        log.push(
            Stage::Finished,
            format!("the fixtures list still showed the previous match ({previous}); not taken"),
        );
    }
    if played.is_none() {
        // The panel can open while the tabs were tried.
        if let Some(played) = from_news(BIND_TRIES)? {
            log.push(Stage::Finished, "read the post-match news");
            return Ok(result_json(played, "post_match_news"));
        }
    }
    // A row the binding wait rejected as the previous match must not come back half-bound.
    if previous_seen {
        fallback = fallback.filter(Played::is_complete);
    }
    if let Some(mut played) = played.or(fallback) {
        orient_via_report(&mut played, log);
        return Ok(result_json(played, "fixtures"));
    }
    let list = bridge::inbox_list(false, false).ok();
    let found = list
        .as_ref()
        .and_then(|list| result_message(list, before.inbox.as_deref()));
    let headline = found.and_then(|(message, _)| message["title"].as_str());
    Ok(json!({
        "score": null,
        "goals": null,
        "opponent": null,
        "headline": headline,
        "message_index": found.and_then(|(message, _)| message["index"].as_i64()),
        "scoreline": found
            .and_then(|(_, score)| score)
            .map(|(left, right)| format!("{left} - {right}")),
        "source": if headline.is_some() { "inbox" } else { "none" },
        "next_step": if headline.is_some() {
            "The fixtures lists showed no result for this match: read the message named by message_index with game_inbox_view for the score."
        } else {
            "No result could be read: call game_match_report_read or game_inbox_list."
        },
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
    // Only a run that reads the result needs to know what was there before the match, and only
    // from before kick-off: a run resumed mid-match has nothing to compare against.
    let reads_result = options.until == Until::Result && !options.watch;
    let mut before = if reads_result && screen.stage <= Stage::TeamSelection {
        Before::read()
    } else {
        Before::default()
    };
    let mut repicked = false;
    let mut simulating = false;
    let mut selected_plan: Option<String> = None;
    let mut available_plans: Vec<String> = Vec::new();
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
                if reads_result && before.clubs.is_empty() {
                    before.clubs = selection_clubs();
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
                    // A simulated match keeps the team selection open beneath the game's
                    // processing overlay until the result is in (live 2026-12-07), which can
                    // outlast WAIT_TRIES; the stage only moves on once it is over.
                    let tries = if simulating {
                        SIMULATE_TRIES
                    } else {
                        WAIT_TRIES
                    };
                    let screen = wait_past(stage.name(), stage, tries)?;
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
                let (next_screen, plan, plans) =
                    instant_result(&mut log, options.match_plan.as_ref())?;
                selected_plan = plan;
                available_plans = plans;
                next_screen
            }
            Stage::InstantResult => {
                let (plan, plans) = apply_match_plan(options.match_plan.as_ref(), &mut log)?;
                selected_plan = plan;
                available_plans = plans;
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
                let mut result = read_result(&mut log, &before)?;
                if let Some(obj) = result.as_object_mut() {
                    if let Some(plan) = selected_plan.take() {
                        obj.insert("match_plan".into(), json!(plan));
                    }
                    if !available_plans.is_empty() {
                        obj.insert("match_plans".into(), json!(available_plans));
                    }
                }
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

/// The `game_team_talk` tool: read or deliver a team talk on `TeamTalkPanel` (reached via
/// `game_match_play` with `until: "team_talk"` or at half-time/full-time).
pub fn team_talk(arguments: &Value) -> ToolResult {
    let panels = open_panels()?;
    if !panels.iter().any(|p| p == TEAM_TALK) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no team talk is open (TeamTalkPanel is not in open_panels)",
            "Call game_match_play with until: \"team_talk\" first, then call game_team_talk.",
        ));
    }
    let want_group = arguments
        .get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let hand_over = arguments
        .get("hand_over")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let statement_arg = arguments.get("statement").filter(|v| !v.is_null());

    if let Some(group_q) = want_group {
        let q = group_q.to_lowercase();
        let group_el = shown(json!({ "type": "SIText", "limit": 200 }))?
            .into_iter()
            .find(|t| {
                t.under(TALK_GROUPS)
                    && t.enabled
                    && t.text
                        .as_deref()
                        .map(strip_markup)
                        .is_some_and(|s| s.to_lowercase() == q || s.to_lowercase().contains(&q))
            })
            .ok_or_else(|| {
                ToolError::invalid(
                    format!("no enabled team talk group matching {group_q:?}"),
                    "Call game_team_talk with no arguments to see enabled groups.",
                )
            })?;
        press(&group_el)?;
        pause();
    }

    if hand_over {
        let btn = shown(json!({ "type": "SIText", "limit": 200 }))?
            .into_iter()
            .find(|t| t.under(TALK_ADDITIONAL) && t.enabled)
            .ok_or_else(|| {
                not_confirmed(
                    TEAM_TALK,
                    "no hand-over button found under AdditionalActions",
                )
            })?;
        press(&btn)?;
        pause();
        return Ok(json!({
            "delivered": true,
            "handed_over": true,
            "team_talk": read_team_talk()?,
        }));
    }

    let Some(stmt) = statement_arg else {
        return Ok(json!({
            "delivered": false,
            "team_talk": read_team_talk()?,
        }));
    };

    let candidates: Vec<(String, Element)> = shown(json!({ "type": "SIText", "limit": 200 }))?
        .into_iter()
        .filter(|t| t.under(TALK_STATEMENT) && t.name.as_deref() == Some("text"))
        .filter_map(|t| {
            let label = strip_markup(t.text.as_deref()?);
            (!label.is_empty()).then_some((label, t))
        })
        .collect();
    if candidates.is_empty() {
        return Err(not_confirmed(
            TEAM_TALK,
            "no statements are currently shown on TeamTalkPanel",
        ));
    }

    let chosen_idx = if let Some(n) = stmt.as_u64() {
        let idx = (n as usize).saturating_sub(1);
        if idx >= candidates.len() {
            return Err(ToolError::invalid(
                format!("statement {n} out of range (1..={})", candidates.len()),
                "Call game_team_talk with no arguments to see the available statements.",
            ));
        }
        idx
    } else if let Some(s) = stmt.as_str() {
        let q = s.trim().to_lowercase();
        candidates
            .iter()
            .position(|(label, _)| label.to_lowercase().contains(&q))
            .ok_or_else(|| {
                ToolError::invalid(
                    format!("no statement matching {s:?}"),
                    "Call game_team_talk with no arguments to see the available statements.",
                )
            })?
    } else {
        return Err(ToolError::invalid(
            "statement must be a 1-based integer or string",
            "Pass statement as 1 or a substring of the statement text.",
        ));
    };

    let (chosen_text, chosen_el) = candidates[chosen_idx].clone();
    press(&chosen_el)?;
    pause();
    pause();

    Ok(json!({
        "delivered": true,
        "index": chosen_idx + 1,
        "statement": chosen_text,
        "team_talk": read_team_talk()?,
    }))
}

fn ensure_match_tactics_open() -> Result<String, ToolError> {
    let panels = open_panels()?;
    if !panels.iter().any(|p| p == MATCH_TACTICS) {
        if !panels
            .iter()
            .any(|p| p == MATCH_SCREEN || p == MATCH_HEADER)
        {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "not in a live match (OverviewPrototype / MatchTactics is not open)",
                "Enter a live match with game_match_play (mode: \"watch\") first.",
            ));
        }
        // Try the normal `tactic` button first; if tactical changes are pending, use the edit
        // button inside PendingChanges.
        let open_btn = find(json!({ "name": "tactic", "limit": 5 }))?
            .into_iter()
            .find(|el| el.shown && el.enabled)
            .or_else(|| {
                find(json!({ "type": "SIButton", "limit": 40 }))
                    .ok()?
                    .into_iter()
                    .find(|el| el.shown && el.enabled && el.under("PendingChanges"))
            })
            .ok_or_else(|| {
                not_confirmed(MATCH_TACTICS, "no Tactics button found on OverviewHeader")
            })?;
        press(&open_btn)?;
        wait_for_panel(MATCH_TACTICS, MATCH_TACTICS)?;
        pause();
    }
    find(json!({ "name": MATCH_TACTICS, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(MATCH_TACTICS, "MatchTactics panel not found in UI tree"))
}

fn confirm_match_tactics(root: &str) -> Result<bool, ToolError> {
    // Search `confirmbutton` by name instead of scanning all `SIText` under `MatchTactics`, which
    // can exceed `ui_find`'s 200-match cap once the pitch and bench rows bind.
    for _ in 0..2 {
        let Some(wrap) = shown(json!({ "name": "confirmbutton", "under": root, "limit": 3 }))?
            .into_iter()
            .next()
        else {
            return Ok(false);
        };
        let Some(btn) = shown(json!({ "type": "SIText", "under": wrap.path, "limit": 5 }))?
            .into_iter()
            .find(|el| el.enabled)
        else {
            return Ok(false);
        };
        press(&btn)?;
        if panel_closes(MATCH_TACTICS, MODAL_TRIES)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read_match_tactics_rows(
    root: &str,
) -> Result<Vec<(String, String, Option<String>, Option<String>, String)>, ToolError> {
    let rows = find(json!({ "name": "row-remapper", "under": root, "limit": 30 }))?;
    let mut out = Vec::new();
    for row in rows {
        if !row.shown {
            continue;
        }
        let texts = shown(json!({ "type": "SIText", "under": row.path, "limit": 25 }))?;
        let mut slot = String::new();
        let mut name = String::new();
        let mut rating: Option<String> = None;
        let mut body_lang: Option<String> = None;
        for t in texts {
            let Some(val) = t
                .text
                .as_deref()
                .map(strip_markup)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if t.name.as_deref() == Some("StartingXI") || t.name.as_deref() == Some("Sub") {
                slot = val;
            } else if t.under("PlayerValid") {
                name = val;
            } else if t.under("ValidRating") {
                rating = Some(val);
            } else if t.under("TextColourSetter") && t.under("DragObject") {
                body_lang = Some(val);
            }
        }
        if !name.is_empty() {
            out.push((slot, name, rating, body_lang, row.path));
        }
    }
    Ok(out)
}

/// The `game_match_sub` tool: inspect the live match lineup/bench in `MatchTactics` (when `out`
/// and `in` are omitted) or make a live substitution (`out` starter -> `in` bench player) and
/// optionally confirm changes (`confirm: true`, default).
pub fn match_sub(arguments: &Value) -> ToolResult {
    let want_out = arguments
        .get("out")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_in = arguments
        .get("in")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    if want_out.is_some() != want_in.is_some() {
        return Err(ToolError::invalid(
            "pass both `out` and `in` to make a substitution, or omit both to read the live lineup",
            "Example: {\"out\": \"Foster\", \"in\": \"Duncan McGuire\"}.",
        ));
    }

    let root = ensure_match_tactics_open()?;
    let rows = read_match_tactics_rows(&root)?;

    let (Some(out_q), Some(in_q)) = (want_out, want_in) else {
        let players: Vec<Value> = rows
            .into_iter()
            .map(|(slot, name, rating, body_lang, _)| {
                json!({
                    "slot": slot,
                    "name": name,
                    "rating": rating,
                    "body_language": body_lang,
                })
            })
            .collect();
        return Ok(json!({
            "substituted": false,
            "count": players.len(),
            "players": players,
        }));
    };

    let out_lower = out_q.to_lowercase();
    let Some((out_slot, out_name, _, _, row_path)) = rows.iter().find(|(slot, name, ..)| {
        name.to_lowercase() == out_lower
            || name.to_lowercase().contains(&out_lower)
            || slot.to_lowercase() == out_lower
    }) else {
        return Err(ToolError::invalid(
            format!("no player or slot matching {out_q:?} in MatchTactics"),
            "Call game_match_sub with no arguments to see live players and slots.",
        ));
    };

    // Each row has role dropdowns first and the player substitution dropdown last.
    let dd = find(json!({
        "name": "dropdown-base-no-background",
        "under": row_path,
        "limit": 10,
    }))?
    .into_iter()
    .filter(|el| el.shown)
    .last()
    .ok_or_else(|| {
        not_confirmed(
            MATCH_TACTICS,
            format!("no substitution dropdown found on row for {out_name}"),
        )
    })?;
    press(&dd)?;

    let menu = wait_for(MATCH_TACTICS, "substitution dropdown opening", || {
        Ok(find(json!({ "name": "FloatingElement", "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;
    let in_lower = in_q.to_lowercase();
    let mut sub_pick = shown(json!({ "name": "playertext", "under": menu.path, "limit": 50 }))?
        .into_iter()
        .find(|el| {
            el.text.as_deref().map(strip_markup).is_some_and(|s| {
                s.to_lowercase() == in_lower || s.to_lowercase().contains(&in_lower)
            })
        });

    // If not in the top recommended list, expand the "All Players" sub-dropdown — the only
    // `ChildDropdown` inside the substitution menu (ADR 0012 item 2).
    if sub_pick.is_none() {
        if let Some(all_btn) = shown(json!({
            "name": CHILD_DROPDOWN,
            "under": menu.path,
            "limit": 5,
        }))?
        .into_iter()
        .find(|el| el.enabled)
        {
            let before_children = menu.children;
            press(&all_btn)?;
            let expanded = poll_for(MENU_TRIES, || {
                Ok(find(json!({ "name": "FloatingElement", "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > before_children))
            })?;
            let sub_root = expanded
                .as_ref()
                .map(|el| el.path.as_str())
                .unwrap_or(menu.path.as_str());
            sub_pick = shown(json!({ "name": "playertext", "under": sub_root, "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.text.as_deref().map(strip_markup).is_some_and(|s| {
                        s.to_lowercase() == in_lower || s.to_lowercase().contains(&in_lower)
                    })
                });
        }
    }

    let Some(in_el) = sub_pick else {
        return Err(ToolError::invalid(
            format!("no substitute matching {in_q:?} in dropdown for {out_name}"),
            "Call game_match_sub with no arguments to see available bench players.",
        ));
    };
    let in_name = in_el
        .text
        .as_deref()
        .map(strip_markup)
        .unwrap_or_else(|| in_q.to_string());
    press(&in_el)?;
    pause();

    let confirmed = if confirm {
        confirm_match_tactics(&root)?
    } else {
        false
    };

    Ok(json!({
        "substituted": true,
        "out": out_name,
        "out_slot": out_slot,
        "in": in_name,
        "confirmed": confirmed,
    }))
}

/// Index of a canonical mentality name in `MatchTactics`'s 7-entry mentality dropdown, which always
/// runs from Very Defensive (0) to Very Attacking (6) regardless of client language (ADR 0012
/// item 2).
fn canonical_mentality_index(want: &str) -> Option<usize> {
    let key = want
        .trim()
        .to_lowercase()
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match key.as_str() {
        "very defensive" => Some(0),
        "defensive" => Some(1),
        "cautious" => Some(2),
        "balanced" => Some(3),
        "positive" => Some(4),
        "attacking" => Some(5),
        "very attacking" => Some(6),
        _ => None,
    }
}

/// Choose the mentality option matching `want`:
/// 1. exact case-insensitive match against the live labels (caller-supplied);
/// 2. canonical schema/English name by fixed dropdown slot `0..7` (language-independent);
/// 3. string-table match (`label_ids.rs`) so a Portuguese key works on any client language;
/// 4. substring match against the live labels (caller-supplied).
pub(crate) fn pick_mentality_index(options: &[String], want: &str) -> Option<usize> {
    let w = want
        .trim()
        .to_lowercase()
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if w.is_empty() {
        return None;
    }
    if let Some(idx) = options.iter().position(|l| l.trim().to_lowercase() == w) {
        return Some(idx);
    }
    if let Some(idx) = canonical_mentality_index(&w).filter(|_| options.len() == 7) {
        return Some(idx);
    }
    if let Some(idx) = options.iter().position(|l| labels::is_label(l, &[want])) {
        return Some(idx);
    }
    options
        .iter()
        .position(|l| l.trim().to_lowercase().contains(&w))
}

/// The `game_match_tactics` tool: read or change live match tactics (`mentality` and/or
/// `tactic_slot` 1..=3) in `MatchTactics`, and optionally confirm changes (`confirm: true`).
pub fn match_tactics(arguments: &Value) -> ToolResult {
    let want_mentality = arguments
        .get("mentality")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_slot = arguments
        .get("tactic_slot")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    if let Some(s) = want_slot {
        if !(1..=3).contains(&s) {
            return Err(ToolError::invalid(
                format!("tactic_slot {s} out of range (1..=3)"),
                "Pass tactic_slot as 1, 2 or 3.",
            ));
        }
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let root = ensure_match_tactics_open()?;

    // Read current mentality from mentality-tweaked-state dropdown.
    let ment_wrap = find(json!({ "name": "mentality-tweaked-state", "under": root, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| not_confirmed(MATCH_TACTICS, "mentality-tweaked-state not found"))?;
    let current_mentality =
        shown(json!({ "type": "SIText", "under": ment_wrap.path, "limit": 10 }))?
            .into_iter()
            .filter_map(|t| {
                t.text
                    .as_deref()
                    .map(strip_markup)
                    .filter(|s| !s.is_empty())
            })
            .next();

    if want_mentality.is_none() && want_slot.is_none() {
        return Ok(json!({
            "changed": false,
            "mentality": current_mentality,
        }));
    }

    let mut applied_slot: Option<usize> = None;
    if let Some(slot) = want_slot {
        let picker_btns: Vec<Element> =
            find(json!({ "type": "SIButton", "under": root, "limit": 20 }))?
                .into_iter()
                .filter(|el| el.shown && el.under("tactics-picker"))
                .collect();
        if let Some(btn) = picker_btns.get(slot - 1) {
            press(btn)?;
            pause();
            applied_slot = Some(slot);
        }
    }

    let mut applied_mentality: Option<String> = None;
    if let Some(m_want) = want_mentality {
        let dd = find(json!({
            "name": "dropdown-base-no-background",
            "under": ment_wrap.path,
            "limit": 3,
        }))?
        .into_iter()
        .find(|el| el.shown)
        .ok_or_else(|| not_confirmed(MATCH_TACTICS, "mentality dropdown not found"))?;
        press(&dd)?;
        let menu = wait_for(MATCH_TACTICS, "mentality dropdown opening", || {
            Ok(find(json!({ "name": "FloatingElement", "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let opts: Vec<(String, Element)> =
            shown(json!({ "type": "SIText", "under": menu.path, "limit": 20 }))?
                .into_iter()
                .filter_map(|t| {
                    let s = strip_markup(t.text.as_deref()?);
                    (!s.is_empty()).then_some((s, t))
                })
                .collect();
        let opt_labels: Vec<String> = opts.iter().map(|(label, _)| label.clone()).collect();
        let Some((matched_label, opt_el)) =
            pick_mentality_index(&opt_labels, m_want).map(|idx| opts[idx].clone())
        else {
            let names = opts
                .iter()
                .map(|(s, _)| s.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(ToolError::invalid(
                format!("unknown mentality {m_want:?}"),
                format!("Available mentalities: {names}"),
            ));
        };
        press(&opt_el)?;
        pause();
        applied_mentality = Some(matched_label);
    }

    let confirmed = if confirm {
        confirm_match_tactics(&root)?
    } else {
        false
    };

    Ok(json!({
        "changed": true,
        "before_mentality": current_mentality,
        "mentality": applied_mentality,
        "tactic_slot": applied_slot,
        "confirmed": confirmed,
    }))
}

fn read_press_conference(
    root: &str,
) -> Result<
    (
        Vec<String>,
        Vec<(String, Element)>,
        Option<Element>,
        Option<Element>,
    ),
    ToolError,
> {
    let texts = shown(json!({ "type": "SIText", "under": root, "limit": 200 }))?;
    let mut questions: Vec<String> = Vec::new();
    let mut choices: Vec<(String, Element)> = Vec::new();
    let mut start_btn: Option<Element> = None;
    let mut exit_btn: Option<Element> = None;

    for el in texts {
        let Some(text) = el
            .text
            .as_deref()
            .map(strip_markup)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if el.name.as_deref() == Some("continue-text") {
            exit_btn = Some(el);
        } else if el.under(TALK_STATEMENT) && el.name.as_deref() == Some("text") {
            choices.push((text, el));
        } else if el.name.as_deref() == Some("text")
            && el.enabled
            && start_btn.is_none()
            && el.under("TitleFrame")
            && el.under("StandardButton")
            && el.under("SimpleButton")
        {
            // Intro action ("Start Press Conference" / "Iniciar Conferência de Imprensa"): the
            // only `TitleFrame` text inside a `SimpleButton`/`StandardButton` on the card (neither
            // question choices nor the end screen's Exit button carry `TitleFrame`, ADR 0012 item 2).
            start_btn = Some(el);
        } else if el.name.as_deref() == Some("text")
            && el.under("unity-content-container")
            && !el.under("NonPlayerInfo")
            && !el.under("Info")
            && !el.under("SubActions")
            && !el.under("StandardButton")
            && !el.under("TextColourSetter")
            && text.len() > 20
            && !questions.contains(&text)
        {
            questions.push(text);
        }
    }
    Ok((questions, choices, start_btn, exit_btn))
}

/// The `game_press_conference` tool: attend and answer a live press conference on
/// `PressConferenceCard`. Automatically clicks "Iniciar Conferência de Imprensa" if waiting at
/// the intro; omits `choices`/`auto` to read the current question and all answer options; passes
/// `choices` (1-based indices or substrings), `auto: true` (answer all questions with option 1),
/// or `leave: true` to walk out ("Sair da Conferência").
pub fn press_conference(arguments: &Value) -> ToolResult {
    let auto = arguments
        .get("auto")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let leave = arguments
        .get("leave")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let choices_arg: Vec<Value> = arguments
        .get("choices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if !open_panels()?.iter().any(|p| p == PRESS_CONFERENCE_CARD) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no press conference is open (PressConferenceCard is not in open_panels)",
            "Open the press conference message via game_inbox_open_action (\"Ir à Conferência de Imprensa\"), then call game_press_conference.",
        ));
    }

    let root = find(json!({ "name": PRESS_CONFERENCE_CARD, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                PRESS_CONFERENCE_CARD,
                "PressConferenceCard is open but not found in UI tree",
            )
        })?;

    if leave {
        let (_, _, _, exit_btn) = read_press_conference(&root)?;
        let Some(btn) = exit_btn else {
            return Err(not_confirmed(
                PRESS_CONFERENCE_CARD,
                "no exit button (continue-text) found on PressConferenceCard",
            ));
        };
        press(&btn)?;
        let closed = panel_closes(PRESS_CONFERENCE_CARD, 15)?;
        return Ok(json!({
            "finished": closed,
            "left_early": true,
            "transcript": [],
        }));
    }

    let mut transcript: Vec<Value> = Vec::new();
    let mut choice_iter = choices_arg.into_iter();

    for _round in 0..30 {
        if !open_panels()?.iter().any(|p| p == PRESS_CONFERENCE_CARD) {
            return Ok(json!({
                "finished": true,
                "transcript": transcript,
            }));
        }
        let (questions, choices, start_btn, exit_btn) = read_press_conference(&root)?;

        if choices.is_empty() {
            if let Some(start_el) = start_btn {
                press(&start_el)?;
                pause();
                pause();
                continue;
            }
            // No more questions: press exit button if shown.
            let mut closed = false;
            if let Some(exit_el) = exit_btn {
                press(&exit_el)?;
                closed = panel_closes(PRESS_CONFERENCE_CARD, 15)?;
            }
            return Ok(json!({
                "finished": closed,
                "questions": questions,
                "transcript": transcript,
            }));
        }

        let current_question = questions.last().cloned();
        let next_pick = choice_iter.next();
        let pick_idx = match next_pick {
            Some(ref v) => {
                if let Some(n) = v.as_u64() {
                    let idx = (n as usize).saturating_sub(1);
                    if idx >= choices.len() {
                        return Err(ToolError::invalid(
                            format!("choice {n} out of range (1..={})", choices.len()),
                            "Pass a 1-based index or substring of one of the available answers.",
                        ));
                    }
                    Some(idx)
                } else if let Some(s) = v.as_str() {
                    let q = s.trim().to_lowercase();
                    choices
                        .iter()
                        .position(|(label, _)| label.to_lowercase().contains(&q))
                        .ok_or_else(|| {
                            ToolError::invalid(
                                format!("no answer matching {s:?}"),
                                "Call game_press_conference with no arguments to see available answers.",
                            )
                        })
                        .map(Some)?
                } else {
                    return Err(ToolError::invalid(
                        "each choice must be a 1-based integer or string",
                        "Pass choices as [1] or [\"expectativas\"].",
                    ));
                }
            }
            None if auto => Some(0),
            None => None,
        };

        let Some(idx) = pick_idx else {
            let option_list: Vec<Value> = choices
                .iter()
                .enumerate()
                .map(|(i, (label, _))| json!({ "index": i + 1, "text": label }))
                .collect();
            return Ok(json!({
                "finished": false,
                "question": current_question,
                "choices": option_list,
                "transcript": transcript,
                "note": "PressConferenceCard is open; call game_press_conference with `choices` (1-based index or substring), `auto: true`, or `leave: true`.",
            }));
        };

        let (chosen_text, chosen_el) = choices[idx].clone();
        press(&chosen_el)?;
        pause();
        pause();
        transcript.push(json!({
            "question": current_question,
            "index": idx + 1,
            "said": chosen_text,
        }));
    }

    Ok(json!({
        "finished": !open_panels()?.iter().any(|p| p == PRESS_CONFERENCE_CARD),
        "transcript": transcript,
    }))
}

/// Extract `(home_team, away_team, score)` from the shown `SIText` elements of `PastMatchTeamReport`.
pub(crate) fn past_match_report_sides(
    texts: &[Element],
) -> Option<(String, String, Option<String>)> {
    let plain = |el: &Element| -> Option<String> {
        let s = strip_markup(el.text.as_deref()?);
        (!s.is_empty()).then_some(s)
    };
    let side = |anchor| {
        unique(
            texts
                .iter()
                .filter(|el| el.under(anchor) && team_cell(el))
                .filter_map(plain),
        )
    };
    let home = side(ROUND_HOME)?;
    let away = side(ROUND_AWAY)?;
    if home.eq_ignore_ascii_case(&away) {
        return None;
    }
    let score = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("IsMatch"))
        .and_then(plain);
    Some((home, away, score))
}

// The bridge returns at most twelve ancestors per text. In a deeply nested team link the
// side can fall off the list. Re-query each *unique visible side of this report* by path,
// never pair two unconstrained team labels by their display order.
fn read_report_sides(
    report: &Element,
    texts: &[Element],
) -> Result<Option<(String, String, Option<String>)>, ToolError> {
    if let Some(sides) = past_match_report_sides(texts) {
        return Ok(Some(sides));
    }
    let side = |anchor| -> Result<Option<String>, ToolError> {
        let roots = shown(json!({"name":anchor,"under":report.path,"limit":8}))?;
        let mut roots = roots
            .iter()
            .filter(|n| n.name.as_deref() == Some(anchor) && report.contains(n));
        let Some(root) = roots.next() else {
            return Ok(None);
        };
        if roots.next().is_some() {
            return Ok(None);
        }
        let cells = shown(json!({"type":"SIText","under":root.path,"limit":80}))?;
        Ok(unique(
            cells
                .iter()
                .filter(|n| root.contains(n) && team_cell(n))
                .filter_map(plain),
        ))
    };
    let (Some(home), Some(away)) = (side(ROUND_HOME)?, side(ROUND_AWAY)?) else {
        return Ok(None);
    };
    if home.eq_ignore_ascii_case(&away) {
        return Ok(None);
    }
    let score = unique(
        texts
            .iter()
            .filter(|t| t.shown && t.name.as_deref() == Some("IsMatch"))
            .filter_map(plain),
    );
    Ok(Some((home, away, score)))
}

/// A visible link/name *inside* the manager's own nation button, not any national team
/// the user might happen to be viewing. A generic navigation caption isn't an identity.
pub(super) fn managed_nation_name() -> Option<String> {
    let controls = shown(json!({"name":"NationButton","limit":12})).ok()?;
    let mut own = controls
        .iter()
        .filter(|n| n.name.as_deref() == Some("NationButton") && n.under("ManagingNationButtons"));
    let button = own.next()?;
    if own.next().is_some() {
        return None;
    }
    let labels = shown(json!({"type":"SIText","under":button.path,"limit":20})).ok()?;
    unique(
        labels
            .iter()
            .filter(|n| button.contains(n) && team_cell(n))
            .filter_map(plain),
    )
}

fn resolve_report(played: &mut Played, home: &str, away: &str, managed: Option<&str>) -> bool {
    let side_of = |name: &str| match (
        name.trim().eq_ignore_ascii_case(home),
        name.trim().eq_ignore_ascii_case(away),
    ) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    };
    let us = managed.and_then(side_of);
    let via_opponent = played
        .opponent
        .as_deref()
        .and_then(side_of)
        .map(|side| !side);
    let via_venue = match played.venue {
        Some(Venue::Home) => Some(true),
        Some(Venue::Away) => Some(false),
        _ => None,
    };
    // A named participant contradicting the report means it is not safe to orient this row.
    if managed.is_some() && us.is_none() || played.opponent.is_some() && via_opponent.is_none() {
        return false;
    }
    let Some(is_home) = unique([us, via_opponent, via_venue].into_iter().flatten()) else {
        return false;
    };
    played.opponent = Some(if is_home { away } else { home }.to_owned());
    played.report_home_side = Some(is_home);
    // A nominal home side need not have home venue (international tournament games).
    true
}

fn orient_via_report(played: &mut Played, log: &mut Log) {
    if played.is_complete() && played.venue != Some(Venue::Neutral) {
        return;
    }
    let Some(score_path) = &played.score_path else {
        return;
    };
    // A fallback row may have come from a screen since replaced by the retry loop.
    // Re-check the current score cell before touching that transient path.
    let Ok(current) = fixture_texts() else { return };
    let Some(current) = latest_result(&current) else {
        return;
    };
    if current.score_path != played.score_path
        || current.score != played.score
        || current.venue != played.venue
        || current.opponent != played.opponent
    {
        return;
    }
    let managed = if played.opponent.is_none() {
        managed_nation_name()
    } else {
        None
    };
    if played.opponent.is_none()
        && managed.is_none()
        && !matches!(played.venue, Some(Venue::Home | Venue::Away))
    {
        return;
    }
    if bridge::ui_press(score_path, None, false).is_err() {
        return;
    }
    let Ok(report) = wait_tries(
        "result",
        "PastMatchTeamReport opening for fixture orientation",
        BIND_TRIES,
        || {
            Ok(find(json!({ "name": PAST_MATCH_REPORT, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.name.as_deref() == Some(PAST_MATCH_REPORT)))
        },
    ) else {
        return;
    };
    let Ok(texts) = shown(json!({ "type": "SIText", "under": report.path, "limit": 60 })) else {
        return;
    };
    if let Ok(Some((home, away, score))) = read_report_sides(&report, &texts)
        && match score.as_deref() {
            Some(s) => parse_result_cell(s) == Some((played.goals, played.penalties)),
            None => played.venue == Some(Venue::Neutral) && played.opponent.is_some(),
        }
        && resolve_report(played, &home, &away, managed.as_deref())
    {
        log.push(
            Stage::Finished,
            format!("oriented fixture via PastMatchTeamReport ({home} vs {away})"),
        );
    }
}

/// The `game_match_report_read` tool: read the open `PastMatchTeamReport` (or open a played
/// fixture from `PortalScreen` -> `Calendário` -> `Agenda` by `opponent` substring, or the
/// latest played fixture) and return home/away teams, score, stadium, date, weather, player of
/// the match, and player ratings.
pub fn match_report_read(arguments: &Value) -> ToolResult {
    let want_opponent = arguments
        .get("opponent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let need_open =
        want_opponent.is_some() || !open_panels()?.iter().any(|p| p == PAST_MATCH_REPORT);

    if need_open {
        if !panel_open(CALENDAR_FIXTURES_TAB)?
            && !open_by_event(PORTAL_SCREEN, CALENDAR_FIXTURES_TAB)?
        {
            bridge::open_tab(Some(PORTAL_SCREEN))?;
            wait_for_panel(PORTAL_SCREEN, PORTAL_SCREEN)?;
            let cal_tab = wait_for(PORTAL_SCREEN, "Calendário tab on PortalScreen", || {
                Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                    .into_iter()
                    .find(|el| {
                        el.under("SecondaryNavigationBarTabs")
                            && plain(el)
                                .as_deref()
                                .is_some_and(|s| labels::is_label(s, &CALENDAR_TAB_LABELS))
                    }))
            })?;
            press(&cal_tab)?;
            let menu = wait_for(PORTAL_SCREEN, "Calendário dropdown opening", || {
                Ok(find(json!({ "name": "FloatingElement", "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0))
            })?;
            let agenda = shown(json!({ "type": "SIText", "under": menu.path, "limit": 20 }))?
                .into_iter()
                .find(|el| {
                    plain(el)
                        .as_deref()
                        .is_some_and(|s| labels::is_label(s, &AGENDA_LABELS))
                })
                .ok_or_else(|| {
                    not_confirmed(PORTAL_SCREEN, "Agenda entry not found in Calendário")
                })?;
            press(&agenda)?;
            wait_for_panel(CALENDAR_FIXTURES_TAB, CALENDAR_FIXTURES_TAB)?;
        }

        let cal = wait_for(
            CALENDAR_FIXTURES_TAB,
            "CalendarToolFixturesTab showing",
            || {
                Ok(find(json!({ "name": CALENDAR_FIXTURES_TAB, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.name.as_deref() == Some(CALENDAR_FIXTURES_TAB)))
            },
        )?;
        let texts = shown(json!({ "type": "SIText", "under": cal.path, "limit": 200 }))?;
        let plain = |el: &Element| -> Option<String> {
            let s = strip_markup(el.text.as_deref()?);
            (!s.is_empty()).then_some(s)
        };
        let mut played_rows: Vec<(String, Option<String>, String, Element)> = Vec::new();
        for (at, el) in texts.iter().enumerate() {
            if !el.under(FIXTURE_CELL) {
                continue;
            }
            // Any cell printing a score is a played row, read or not: a newest score this
            // parser cannot read must be opened, never passed over for the match before.
            let Some(score) = plain(el).filter(|s| !scores_in(s).is_empty()) else {
                continue;
            };
            let (opponent, venue) = fixture_identity(&texts, at);
            let opp = opponent.unwrap_or_default();
            let venue = venue.map(|v| v.name().to_owned());
            played_rows.push((opp, venue, score, el.clone()));
        }

        let chosen = if let Some(q) = want_opponent {
            let ql = q.to_lowercase();
            played_rows
                .into_iter()
                .rev()
                .find(|(opp, ..)| opp.to_lowercase().contains(&ql))
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("no played fixture matching opponent {q:?}"),
                        "Pass a substring of a played opponent name, or omit opponent for the latest match.",
                    )
                })?
        } else {
            played_rows.into_iter().last().ok_or_else(|| {
                not_confirmed(CALENDAR_FIXTURES_TAB, "no played fixtures found in Agenda")
            })?
        };
        press(&chosen.3)?;
        wait_for_panel(PAST_MATCH_REPORT, PAST_MATCH_REPORT)?;
    }

    let report = wait_for(PAST_MATCH_REPORT, "PastMatchTeamReport showing", || {
        Ok(find(json!({ "name": PAST_MATCH_REPORT, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(PAST_MATCH_REPORT)))
    })?;
    let texts = shown(json!({ "type": "SIText", "under": report.path, "limit": 120 }))?;
    let plain = |el: &Element| -> Option<String> {
        let s = strip_markup(el.text.as_deref()?);
        (!s.is_empty()).then_some(s)
    };
    let (home_team, away_team, score) = read_report_sides(&report, &texts)?.ok_or_else(|| {
        not_confirmed(
            PAST_MATCH_REPORT,
            "could not read HomeTeam/AwayTeam on PastMatchTeamReport",
        )
    })?;
    let result = score.as_deref().and_then(parse_result_cell);
    let competition = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("ClubText"))
        .and_then(plain);
    let stadium = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("Stadium"))
        .and_then(plain);

    let mut ratings: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        if texts[i].name.as_deref() == Some("Name") && texts[i].under("Player") {
            let player_name = plain(&texts[i]).unwrap_or_default();
            // Preceding rating + position, following shirt number.
            let rating = texts[i.saturating_sub(4)..i]
                .iter()
                .rev()
                .find(|el| el.under("Rating"))
                .and_then(plain);
            let position = texts[i.saturating_sub(4)..i]
                .iter()
                .rev()
                .find(|el| el.under("PositionContainer"))
                .and_then(plain);
            let shirt = texts
                .get(i + 1)
                .filter(|el| el.name.as_deref() == Some("fm-tactics-shirt-number"))
                .and_then(plain);
            ratings.push(json!({
                "player": player_name,
                "position": position,
                "shirt": shirt,
                "rating": rating,
            }));
        }
        i += 1;
    }

    Ok(json!({
        "competition": competition,
        "home_team": home_team,
        "away_team": away_team,
        "score": score,
        "goals": result.map(|((h, a), _)| json!([h, a])),
        "penalties": result.and_then(|(_, pens)| pens).map(|(h, a)| json!([h, a])),
        "stadium": stadium,
        "ratings_count": ratings.len(),
        "ratings": ratings,
    }))
}

fn read_team_pitch_stats(block_name: &str) -> Result<serde_json::Map<String, Value>, ToolError> {
    let mut map = serde_json::Map::new();
    let Some(block) = find(json!({ "name": block_name, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(map);
    };
    let texts = find(json!({ "type": "SIText", "under": block.path, "limit": 60 }))?;
    let stat_keys = [
        ("Shots", "shots"),
        ("ShotsOnTarget", "shots_on_target"),
        ("xG", "xg"),
        ("DistanceCovered", "distance_covered"),
        ("PassesCompleted", "passes_completed"),
        ("Corners", "corners"),
        ("Tackles", "tackles"),
        ("Fouls", "fouls"),
        ("YellowCards", "yellow_cards"),
        ("RedCards", "red_cards"),
        ("Possession", "possession"),
    ];
    for (ancestor, key) in stat_keys {
        // Each stat container holds [label, value]; take the last non-empty text under `ancestor`.
        let vals: Vec<String> = texts
            .iter()
            .filter(|el| el.under(ancestor))
            .filter_map(|el| {
                let s = strip_markup(el.text.as_deref()?);
                (!s.is_empty()).then_some(s)
            })
            .collect();
        if vals.len() >= 2 {
            map.insert(key.to_string(), json!(vals.last().unwrap()));
        }
    }
    Ok(map)
}

/// The `game_match_stats_read` tool: read live in-match stats (clock, score, teams, mentality,
/// shots, shots on target, xG, possession, passes, corners, tackles, fouls, cards, dugout advice,
/// and live player ratings) from `OverviewPrototype` / `OverviewHeader`.
pub fn match_stats_read(_arguments: &Value) -> ToolResult {
    let panels = open_panels()?;
    if !panels.iter().any(|p| p == MATCH_SCREEN) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the live match screen (OverviewPrototype) is not open",
            "Start a match with game_match_play (mode: watch) before calling game_match_stats_read.",
        ));
    }

    let header_texts = shown(json!({ "type": "SIText", "limit": 80 }))?;
    let plain = |el: &Element| -> Option<String> {
        let s = strip_markup(el.text.as_deref()?);
        (!s.is_empty()).then_some(s)
    };

    let clock = header_texts
        .iter()
        .find(|el| el.name.as_deref() == Some(CLOCK) && el.under(SCORE_BAR))
        .and_then(plain);
    let home_team = header_texts
        .iter()
        .find(|el| el.name.as_deref() == Some("ClubHomeTeamText"))
        .and_then(plain);
    let away_team = header_texts
        .iter()
        .find(|el| el.name.as_deref() == Some("ClubAwayTeamText"))
        .and_then(plain);
    let score_parts: Vec<String> = header_texts
        .iter()
        .filter(|el| el.under("time-bar") && el.under(SCORE_BAR))
        .filter_map(plain)
        .collect();
    let score = if score_parts.is_empty() {
        header_texts
            .iter()
            .find(|el| el.name.as_deref() == Some(SCORE))
            .and_then(plain)
    } else {
        Some(score_parts.join(" "))
    };
    let mentality = header_texts
        .iter()
        .find(|el| el.name.as_deref() == Some("StringValueHighlighted"))
        .and_then(plain);
    let dugout_advice = header_texts
        .iter()
        .find(|el| el.under("NPCBubbleFrame") && el.name.as_deref() == Some("text"))
        .and_then(plain);

    let home_stats = read_team_pitch_stats("homestats")?;
    let away_stats = read_team_pitch_stats("awaystats")?;

    let xg_vals: Vec<String> = shown(json!({ "name": "ExpectedGoals", "limit": 4 }))?
        .into_iter()
        .filter_map(|el| plain(&el))
        .collect();

    Ok(json!({
        "clock": clock,
        "home_team": home_team,
        "away_team": away_team,
        "score": score,
        "mentality": mentality,
        "xg": {
            "home": xg_vals.first(),
            "away": xg_vals.get(1),
        },
        "home_stats": home_stats,
        "away_stats": away_stats,
        "dugout_advice": dugout_advice,
    }))
}

/// The `game_match_shout` tool: open touchline shouts (`Ordens` / `shouts-label`) during a live
/// match, list available team shouts (when `shout` is omitted), or deliver a shout by 1-based
/// index or substring.
pub fn match_shout(arguments: &Value) -> ToolResult {
    let panels = open_panels()?;
    if !panels.iter().any(|p| p == MATCH_SCREEN) {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the live match screen (OverviewPrototype) is not open",
            "Start a match with game_match_play (mode: watch) before calling game_match_shout.",
        ));
    }

    let want_shout = arguments.get("shout").filter(|v| !v.is_null());

    // Open shouts popover if not already open.
    let menu = if let Some(m) = find(json!({ "name": "FloatingElement", "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.children > 0)
    {
        m
    } else {
        let trigger = shown(json!({ "name": "shouts-label", "limit": 3 }))?
            .into_iter()
            .next()
            .ok_or_else(|| {
                not_confirmed(
                    MATCH_SCREEN,
                    "shouts-label (Ordens) is not available (may be on cooldown)",
                )
            })?;
        press(&trigger)?;
        wait_for(MATCH_SCREEN, "shouts menu opening", || {
            Ok(find(json!({ "name": "FloatingElement", "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?
    };

    let shouts: Vec<(String, Element)> =
        shown(json!({ "type": "SIText", "under": menu.path, "limit": 30 }))?
            .into_iter()
            .filter(|el| el.name.as_deref() == Some("title"))
            .filter_map(|el| {
                let s = strip_markup(el.text.as_deref()?);
                (!s.is_empty()).then_some((s, el))
            })
            .collect();

    let available: Vec<String> = shouts.iter().map(|(s, _)| s.clone()).collect();

    let Some(pick) = want_shout else {
        return Ok(json!({
            "delivered": false,
            "available": available,
            "note": "Pass `shout` (1-based index or label substring) to deliver a touchline shout.",
        }));
    };

    let idx = if let Some(n) = pick.as_u64() {
        let i = (n as usize).saturating_sub(1);
        if i >= shouts.len() {
            return Err(ToolError::invalid(
                format!("shout index {n} out of range (1..={})", shouts.len()),
                format!("Available shouts: {}", available.join(", ")),
            ));
        }
        i
    } else if let Some(q) = pick.as_str() {
        let ql = q.trim().to_lowercase();
        shouts
            .iter()
            .position(|(label, _)| label.to_lowercase().contains(&ql))
            .ok_or_else(|| {
                ToolError::invalid(
                    format!("no shout matching {q:?}"),
                    format!("Available shouts: {}", available.join(", ")),
                )
            })?
    } else {
        return Err(ToolError::invalid(
            "shout must be a 1-based integer index or string",
            format!("Available shouts: {}", available.join(", ")),
        ));
    };

    let (chosen_label, chosen_el) = &shouts[idx];
    press(chosen_el)?;
    pause();

    Ok(json!({
        "delivered": true,
        "shout": chosen_label,
        "index": idx + 1,
        "available": available,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    fn panels(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_neutral_venue_result_is_oriented_from_past_match_report() {
        let mut played = Played {
            score: "0 - 1".into(),
            goals: (0, 1),
            penalties: None,
            opponent: Some("Chigaco Fire".into()),
            venue: Some(Venue::Neutral),
            score_path: Some("0/6/0/score".into()),
            report_home_side: None,
        };
        assert_eq!(played.oriented(), None);

        let report_texts = vec![
            Element {
                path: "0/6/0/home".into(),
                name: Some("ClubName".into()),
                text: Some("<link=\"0\">Chigaco Fire</link>".into()),
                value: None,
                enabled: true,
                shown: true,
                children: 0,
                ancestors: vec!["HomeTeam".into(), "Container".into()],
                classes: Vec::new(),
            },
            Element {
                path: "0/6/0/score".into(),
                name: Some("IsMatch".into()),
                text: Some("0 - 1".into()),
                value: None,
                enabled: true,
                shown: true,
                children: 0,
                ancestors: vec!["Container".into()],
                classes: Vec::new(),
            },
            Element {
                path: "0/6/0/away".into(),
                name: Some("ClubName".into()),
                text: Some("<link=\"0\">Houston</link>".into()),
                value: None,
                enabled: true,
                shown: true,
                children: 0,
                ancestors: vec!["AwayTeam".into(), "Container".into()],
                classes: Vec::new(),
            },
        ];
        let (home, away, score) = past_match_report_sides(&report_texts).unwrap();
        assert_eq!(home, "Chigaco Fire");
        assert_eq!(away, "Houston");
        assert_eq!(score.as_deref(), Some("0 - 1"));
        if home.eq_ignore_ascii_case(played.opponent.as_deref().unwrap()) {
            played.report_home_side = Some(false);
        }
        assert_eq!(played.oriented(), Some((1, 0)));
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
    fn resolve_match_plan_handles_index_exact_substring_and_pt_en_aliases() {
        let labels: Vec<String> = vec![
            "Não usar plano de jogo",
            "Jogar para o empate",
            "Contentar-se com um empate",
            "Jogar para ganhar",
            "Tentar uma vitória reforçada",
            "Jogar fechado e contra-atacar",
            "Deixar para tarde",
            "Aguentar a pressão",
            "Estrangular o jogo",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Index(0), &labels),
            Some(0)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Index(8), &labels),
            Some(8)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Index(9), &labels),
            None
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("Jogar para ganhar".into()), &labels),
            Some(3)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("contra-atacar".into()), &labels),
            Some(5)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("play_for_win".into()), &labels),
            Some(3)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("big_win".into()), &labels),
            Some(4)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("counter".into()), &labels),
            Some(5)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("strangle".into()), &labels),
            Some(8)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("none".into()), &labels),
            Some(0)
        );
        assert_eq!(
            resolve_match_plan(&MatchPlanChoice::Label("unknown_plan".into()), &labels),
            None
        );

        let parsed = Options::parse(&json!({"match_plan": "play_for_win"})).unwrap();
        assert_eq!(
            parsed.match_plan,
            Some(MatchPlanChoice::Label("play_for_win".into()))
        );
        let parsed_idx = Options::parse(&json!({"match_plan": 4})).unwrap();
        assert_eq!(parsed_idx.match_plan, Some(MatchPlanChoice::Index(4)));
        assert!(Options::parse(&json!({"match_plan": ""})).is_err());
        assert!(Options::parse(&json!({"match_plan": -1})).is_err());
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
                until: Until::Result,
                match_plan: None,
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
                "inbox_list" => json!({"messages": []}),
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

    #[test]
    fn mentality_maps_canonical_names_by_slot_in_any_language() {
        labels::testing::set(&[]);
        let german: Vec<String> = [
            "Sehr Defensiv",
            "Defensiv",
            "Vorsichtig",
            "Ausgewogen",
            "Positiv",
            "Offensiv",
            "Sehr Offensiv",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        assert_eq!(pick_mentality_index(&german, "very_defensive"), Some(0));
        assert_eq!(pick_mentality_index(&german, "defensive"), Some(1));
        assert_eq!(pick_mentality_index(&german, "cautious"), Some(2));
        assert_eq!(pick_mentality_index(&german, "balanced"), Some(3));
        assert_eq!(pick_mentality_index(&german, "positive"), Some(4));
        assert_eq!(pick_mentality_index(&german, "attacking"), Some(5));
        assert_eq!(pick_mentality_index(&german, "very attacking"), Some(6));
        // Caller-supplied label in the client's current language still matches, and exact
        // match beats substring ("Defensiv" picks slot 1, not "Sehr Defensiv" at 0).
        assert_eq!(pick_mentality_index(&german, "Vorsichtig"), Some(2));
        assert_eq!(pick_mentality_index(&german, "Defensiv"), Some(1));
        assert_eq!(pick_mentality_index(&german, "gewog"), Some(3));
        assert_eq!(pick_mentality_index(&german, "ultra"), None);
        assert_eq!(pick_mentality_index(&german, "  "), None);

        // Non-7-option list does not index by fixed slot, but exact/normalized labels still match.
        let short = vec!["Very Defensive".to_string(), "Balanced".to_string()];
        assert_eq!(pick_mentality_index(&short, "very_defensive"), Some(0));
        assert_eq!(pick_mentality_index(&short, "attacking"), None);

        // In English, "defensive" must pick slot 1, not substring-match "Very Defensive" at 0.
        let english: Vec<String> = [
            "Very Defensive",
            "Defensive",
            "Cautious",
            "Balanced",
            "Positive",
            "Attacking",
            "Very Attacking",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        assert_eq!(pick_mentality_index(&english, "defensive"), Some(1));
        assert_eq!(pick_mentality_index(&english, "attacking"), Some(5));

        // Portuguese label key resolves through label_ids.rs in any client language.
        labels::testing::translate("atacar", "Offensiv");
        assert_eq!(pick_mentality_index(&german, "Atacar"), Some(5));
        labels::testing::set(&[]);
    }

    #[test]
    fn press_conference_start_button_is_found_by_structure_not_label() {
        let mut stage = 0usize;
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            assert_eq!(request["op"], json!("ui_find"));
            let matches = match stage {
                0 => {
                    stage = 1;
                    json!([
                        {
                            "path": "0/5/0/exit", "name": "continue-text", "type": "SIText",
                            "text": "Pressekonferenz verlassen", "shown": true, "enabled": true,
                            "ancestors": ["continue-button", PRESS_CONFERENCE_CARD]
                        },
                        {
                            "path": "0/5/0/start-disabled", "name": "text", "type": "SIText",
                            "text": "Gesperrt", "shown": true, "enabled": false,
                            "ancestors": ["TitleFrame", "DataContainer", "TemplateContainer", "RecommendedActionStyleSetter", "StandardButton", "SimpleButton"]
                        },
                        {
                            "path": "0/5/0/start", "name": "text", "type": "SIText",
                            "text": "Pressekonferenz starten", "shown": true, "enabled": true,
                            "ancestors": ["TitleFrame", "DataContainer", "TemplateContainer", "RecommendedActionStyleSetter", "StandardButton", "SimpleButton"]
                        },
                        {
                            "path": "0/5/0/secondary", "name": "text", "type": "SIText",
                            "text": "Abbrechen", "shown": true, "enabled": true,
                            "ancestors": ["TitleFrame", "DataContainer", "TemplateContainer", "StandardButton", "SimpleButton"]
                        }
                    ])
                }
                1 => {
                    stage = 2;
                    json!([
                        {
                            "path": "0/5/0/exit", "name": "continue-text", "type": "SIText",
                            "text": "Pressekonferenz verlassen", "shown": true, "enabled": true,
                            "ancestors": ["continue-button", PRESS_CONFERENCE_CARD]
                        },
                        {
                            "path": "0/5/0/ans", "name": "text", "type": "SIText",
                            "text": "Gutes Spiel heute.", "shown": true, "enabled": true,
                            "ancestors": ["SimpleButton", TALK_STATEMENT]
                        }
                    ])
                }
                _ => json!([
                    {
                        "path": "0/5/0/exit", "name": "continue-text", "type": "SIText",
                        "text": "Pressekonferenz verlassen", "shown": true, "enabled": true,
                        "ancestors": ["continue-button", PRESS_CONFERENCE_CARD]
                    },
                    {
                        "path": "0/5/0/end-opt", "name": "text", "type": "SIText",
                        "text": "Beenden", "shown": true, "enabled": true,
                        "ancestors": ["StandardButton", "View", "NewsResponseOptionalButtons"]
                    }
                ]),
            };
            json!({"id": id_of(line), "ok": true, "result": {"matches": matches}}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        let (_, choices, start_btn, exit_btn) = read_press_conference("0/5/0").unwrap();
        assert!(choices.is_empty());
        assert_eq!(start_btn.unwrap().path, "0/5/0/start");
        assert_eq!(exit_btn.unwrap().path, "0/5/0/exit");

        let (_, choices, start_btn, _) = read_press_conference("0/5/0").unwrap();
        assert_eq!(choices.len(), 1);
        assert!(start_btn.is_none());

        let (_, choices, start_btn, exit_btn) = read_press_conference("0/5/0").unwrap();
        assert!(choices.is_empty());
        assert!(
            start_btn.is_none(),
            "end button has no TitleFrame/SimpleButton"
        );
        assert_eq!(exit_btn.unwrap().path, "0/5/0/exit");
    }

    #[test]
    fn match_sub_expands_all_players_via_child_dropdown_not_text() {
        let mut expanded = false;
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => json!({"phase": "in_match", "open_panels": [MATCH_TACTICS]}),
                "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                    (Some(MATCH_TACTICS), _) => json!({"matches": [
                        {"path": "0/6/0", "name": MATCH_TACTICS, "shown": true, "enabled": true}
                    ]}),
                    (Some("row-remapper"), _) => json!({"matches": [
                        {"path": "0/6/0/row0", "name": "row-remapper", "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/6/0/row0")) => json!({"matches": [
                        {"path": "0/6/0/row0/slot", "name": "StartingXI", "text": "D (R)", "shown": true, "enabled": true},
                        {"path": "0/6/0/row0/name", "name": "text", "text": "D. Banjaqui", "shown": true, "enabled": true, "ancestors": ["PlayerValid"]}
                    ]}),
                    (Some("dropdown-base-no-background"), Some("0/6/0/row0")) => {
                        json!({"matches": [
                            {"path": "0/6/0/row0/dd", "name": "dropdown-base-no-background", "shown": true, "enabled": true}
                        ]})
                    }
                    (Some("FloatingElement"), _) => json!({"matches": [
                        {"path": "0/19", "name": "FloatingElement", "shown": true, "enabled": true, "children": if expanded { 2 } else { 1 }}
                    ]}),
                    (Some("playertext"), Some("0/19")) => {
                        if expanded {
                            json!({"matches": [
                                {"path": "0/19/p1", "name": "playertext", "text": "Alexander Bah", "shown": true, "enabled": true},
                                {"path": "0/19/p2", "name": "playertext", "text": "Simão Lopes", "shown": true, "enabled": true}
                            ]})
                        } else {
                            json!({"matches": [
                                {"path": "0/19/p1", "name": "playertext", "text": "Alexander Bah", "shown": true, "enabled": true}
                            ]})
                        }
                    }
                    (Some(CHILD_DROPDOWN), Some("0/19")) => json!({"matches": [
                        {"path": "0/19/3/3", "name": CHILD_DROPDOWN, "type": "SIDropdown", "shown": true, "enabled": true}
                    ]}),
                    _ => json!({"matches": []}),
                },
                "ui_press" => {
                    if request["path"] == json!("0/19/3/3") {
                        expanded = true;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply =
            match_sub(&json!({"out": "Banjaqui", "in": "Simão Lopes", "confirm": false})).unwrap();
        assert_eq!(reply["substituted"], json!(true));
        assert_eq!(reply["in"], json!("Simão Lopes"));
        let pressed: Vec<Value> = server
            .requests()
            .into_iter()
            .filter(|r| r["op"] == json!("ui_press"))
            .collect();
        assert!(pressed.iter().any(|r| r["path"] == json!("0/19/3/3")));
        assert!(pressed.iter().any(|r| r["path"] == json!("0/19/p2")));
    }

    #[test]
    fn match_report_read_opens_calendar_by_select_subtab_event() {
        let mut cal_open = false;
        let mut report_open = false;
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec![PORTAL_SCREEN];
                    if cal_open {
                        panels.push(CALENDAR_FIXTURES_TAB);
                    }
                    if report_open {
                        panels.push(PAST_MATCH_REPORT);
                    }
                    json!({"phase": "in_game", "open_panels": panels})
                }
                "open_tab" => json!({"dispatched": true}),
                "open_bound_secondary_tab" => {
                    assert_eq!(request["panel"], json!(CALENDAR_FIXTURES_TAB));
                    cal_open = true;
                    json!({"dispatched": true})
                }
                "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                    (Some(CALENDAR_FIXTURES_TAB), _) => json!({"matches": [
                        {"path": "0/6/0", "name": CALENDAR_FIXTURES_TAB, "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/6/0")) => json!({"matches": [
                        {"path": "0/6/0/club", "name": "primary-text", "text": "Santa Clara", "shown": true, "enabled": true, "ancestors": [CLUB_LINK]},
                        {"path": "0/6/0/venue", "name": "SIText", "text": "H", "shown": true, "enabled": true, "ancestors": ["View"]},
                        {"path": "0/6/0/score", "name": "primary-text", "text": "4 - 0", "shown": true, "enabled": true, "ancestors": [FIXTURE_CELL]}
                    ]}),
                    (Some(PAST_MATCH_REPORT), _) => json!({"matches": [
                        {"path": "0/7/0", "name": PAST_MATCH_REPORT, "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/7/0")) => json!({"matches": [
                        {"path": "0/7/0/h", "name": "ClubName", "text": "Benfica", "shown": true, "enabled": true, "ancestors": [ROUND_HOME]},
                        {"path": "0/7/0/a", "name": "ClubName", "text": "Santa Clara", "shown": true, "enabled": true, "ancestors": [ROUND_AWAY]},
                        {"path": "0/7/0/s", "name": "IsMatch", "text": "4 - 0", "shown": true, "enabled": true, "ancestors": ["Container"]}
                    ]}),
                    _ => json!({"matches": []}),
                },
                "ui_press" => {
                    assert_eq!(request["path"], json!("0/6/0/score"));
                    report_open = true;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = match_report_read(&json!({})).unwrap();
        assert_eq!(reply["home_team"], json!("Benfica"));
        assert_eq!(reply["away_team"], json!("Santa Clara"));
        assert_eq!(reply["score"], json!("4 - 0"));
        assert!(
            server
                .requests()
                .iter()
                .any(|r| r["op"] == json!("open_bound_secondary_tab"))
        );
    }

    #[test]
    fn match_report_read_falls_back_to_label_ids_on_older_bridges() {
        labels::testing::set(&[]);
        labels::testing::translate("calendário", "Kalender");
        labels::testing::translate("agenda", "Spielplan");
        let mut menu_open = false;
        let mut cal_open = false;
        let mut report_open = false;
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let op = request["op"].as_str().unwrap();
            if op == "open_bound_secondary_tab" {
                return json!({"id": id_of(line), "ok": false, "error": "NotSupportedException: unknown op 'open_bound_secondary_tab'"})
                    .to_string();
            }
            let result = match op {
                "game_state" => {
                    let mut panels = vec![PORTAL_SCREEN];
                    if cal_open {
                        panels.push(CALENDAR_FIXTURES_TAB);
                    }
                    if report_open {
                        panels.push(PAST_MATCH_REPORT);
                    }
                    json!({"phase": "in_game", "open_panels": panels})
                }
                "open_tab" => json!({"dispatched": true}),
                "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                    (None, None) => json!({"matches": [
                        {"path": "0/3/tab", "name": "text", "text": "Kalender", "shown": true, "enabled": true, "ancestors": ["SecondaryNavigationBarTabs"]}
                    ]}),
                    (Some("FloatingElement"), _) => json!({"matches": if menu_open {
                        vec![json!({"path": "0/19", "name": "FloatingElement", "shown": true, "enabled": true, "children": 1})]
                    } else {
                        vec![]
                    }}),
                    (None, Some("0/19")) => json!({"matches": [
                        {"path": "0/19/agenda", "name": "text", "text": "Spielplan", "shown": true, "enabled": true, "ancestors": ["FloatingElement"]}
                    ]}),
                    (Some(CALENDAR_FIXTURES_TAB), _) => json!({"matches": [
                        {"path": "0/6/0", "name": CALENDAR_FIXTURES_TAB, "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/6/0")) => json!({"matches": [
                        {"path": "0/6/0/club", "name": "primary-text", "text": "Santa Clara", "shown": true, "enabled": true, "ancestors": [CLUB_LINK]},
                        {"path": "0/6/0/venue", "name": "SIText", "text": "H", "shown": true, "enabled": true, "ancestors": ["View"]},
                        {"path": "0/6/0/score", "name": "primary-text", "text": "4 - 0", "shown": true, "enabled": true, "ancestors": [FIXTURE_CELL]}
                    ]}),
                    (Some(PAST_MATCH_REPORT), _) => json!({"matches": [
                        {"path": "0/7/0", "name": PAST_MATCH_REPORT, "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/7/0")) => json!({"matches": [
                        {"path": "0/7/0/h", "name": "ClubName", "text": "Benfica", "shown": true, "enabled": true, "ancestors": [ROUND_HOME]},
                        {"path": "0/7/0/a", "name": "ClubName", "text": "Santa Clara", "shown": true, "enabled": true, "ancestors": [ROUND_AWAY]},
                        {"path": "0/7/0/s", "name": "IsMatch", "text": "4 - 0", "shown": true, "enabled": true, "ancestors": ["Container"]}
                    ]}),
                    _ => json!({"matches": []}),
                },
                "ui_press" => {
                    match request["path"].as_str() {
                        Some("0/3/tab") => menu_open = true,
                        Some("0/19/agenda") => cal_open = true,
                        Some("0/6/0/score") => report_open = true,
                        other => panic!("unexpected press {other:?}"),
                    }
                    json!({"pressed": true})
                }
                _ => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = match_report_read(&json!({})).unwrap();
        labels::testing::set(&[]);
        assert_eq!(reply["home_team"], json!("Benfica"));
        assert_eq!(reply["score"], json!("4 - 0"));
    }

    #[test]
    fn confirm_match_tactics_searches_confirmbutton_by_name_not_all_texts() {
        let mut open = true;
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => json!({
                    "phase": "in_match",
                    "open_panels": if open { vec![MATCH_TACTICS] } else { vec![] }
                }),
                "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                    (Some("confirmbutton"), Some("0/6/0")) => json!({"matches": [
                        {"path": "0/6/0/confirm", "name": "confirmbutton", "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/6/0/confirm")) => json!({"matches": [
                        {"path": "0/6/0/confirm/2", "name": "label", "type": "SIText", "text": "Confirm Changes", "shown": true, "enabled": true}
                    ]}),
                    // Scanning all SIText under root would hit the 200 cap before reaching confirmbutton.
                    _ => json!({"matches": []}),
                },
                "ui_press" => {
                    assert_eq!(request["path"], json!("0/6/0/confirm/2"));
                    open = false;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        assert!(confirm_match_tactics("0/6/0").unwrap());
    }

    #[test]
    fn fixture_texts_keeps_portal_result_container_beyond_12_ancestors() {
        // Live FM 27 PortalScreen puts `ResultContainer` 13+ levels below `FixtureSchedule`, so
        // the bridge's 12-ancestor cap omits `FixtureSchedule` from `ancestors`. `fixture_texts`
        // already scopes its query with `"under": list.path` and must not filter by
        // `text.under(FIXTURES_LIST)`.
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                    (Some(FIXTURES_LIST), None) => json!({"matches": [
                        {"path": "0/1/fixtures", "name": FIXTURES_LIST, "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/1/fixtures")) => json!({"matches": [
                        {
                            "path": "0/1/fixtures/0/club",
                            "name": "primary-text",
                            "type": "SIText",
                            "text": "Farense",
                            "shown": true,
                            "enabled": true,
                            "ancestors": [CLUB_LINK, "Row", "View"]
                        },
                        {
                            "path": "0/1/fixtures/0/venue",
                            "name": "text",
                            "type": "SIText",
                            "text": "C",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["VenueBadge", "Row"]
                        },
                        {
                            "path": "0/1/fixtures/0/deep/score",
                            "name": "primary-text",
                            "type": "SIText",
                            "text": "2 - 1",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["ResultContainer", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K"]
                        }
                    ]}),
                    _ => json!({"matches": []}),
                },
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let texts = fixture_texts().unwrap();
        assert_eq!(texts.len(), 3);
        let played = latest_result(&texts).expect("deep ResultContainer score must be parsed");
        assert_eq!(played.opponent.as_deref(), Some("Farense"));
        assert_eq!(played.score, "2 - 1");
        assert_eq!(played.goals, (2, 1));
    }

    #[test]
    fn fixture_texts_skips_stale_list_path_while_ui_rebinds() {
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let op = request["op"].as_str().unwrap();
            if op == "ui_find" && request["under"].as_str() == Some("0/stale/fixtures") {
                return json!({
                    "id": id_of(line),
                    "ok": false,
                    "error": "ArgumentException: path 0/stale/fixtures no longer resolves at step 2; call ui_find again"
                })
                .to_string();
            }
            let result = match (op, request["name"].as_str(), request["under"].as_str()) {
                ("ui_find", Some(FIXTURES_LIST), None) => json!({"matches": [
                    {"path": "0/stale/fixtures", "name": FIXTURES_LIST, "shown": true, "enabled": true},
                    {"path": "0/fresh/fixtures", "name": FIXTURES_LIST, "shown": true, "enabled": true}
                ]}),
                ("ui_find", None, Some("0/fresh/fixtures")) => json!({"matches": [
                    {
                        "path": "0/fresh/fixtures/0/score",
                        "name": "primary-text",
                        "type": "SIText",
                        "text": "3 - 1",
                        "shown": true,
                        "enabled": true,
                        "ancestors": ["ResultContainer"]
                    }
                ]}),
                _ => json!({"matches": []}),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let texts = fixture_texts().unwrap();
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].text.as_deref(), Some("3 - 1"));
    }

    #[test]
    fn a_score_cell_with_a_shootout_is_still_a_played_score() {
        assert_eq!(parse_result_cell("0 - 1"), Some(((0, 1), None)));
        assert_eq!(
            parse_result_cell("1 - 1 (3 - 2 g.p.)"),
            Some(((1, 1), Some((3, 2))))
        );
        assert_eq!(parse_result_cell("1 - 1 gp"), Some(((1, 1), None)));
        assert_eq!(
            parse_result_cell("2-2 (4-5 pen.)"),
            Some(((2, 2), Some((4, 5))))
        );
        assert_eq!(parse_result_cell("1 - 2 - 3"), None);
        assert_eq!(parse_result_cell("18:00"), None);
        assert_eq!(parse_result_cell("-"), None);
        assert_eq!(scores_in("Sub-21"), Vec::<(u32, u32)>::new());
        assert_eq!(scores_in("vitória por 5-0 sobre o Vitesse"), vec![(5, 0)]);
        // Live (2026-12-09): the Agenda printed the Community Shield as "1 - 1 p".
        for cell in ["1 - 1 p", "p 1 - 1", "a.p. 1 - 1", "1 - 1 g.p.", "1-1 a.p."] {
            assert_eq!(parse_result_cell(cell), Some(((1, 1), None)), "{cell}");
        }
        assert_eq!(
            parse_result_cell("1 - 1 (3 - 2)"),
            Some(((1, 1), Some((3, 2))))
        );
        // An equal second pair is an aggregate or half-time score, never a shoot-out.
        assert_eq!(parse_result_cell("1 - 0 (2 - 2)"), Some(((1, 0), None)));
        assert_eq!(parse_result_cell("1 - 1 (3 - 2) (4 - 4)"), None);
    }

    #[test]
    fn scores_in_skips_dashes_that_are_not_scores() {
        for text in [
            "4-3-3",
            "Mudar para 4-2-3-1",
            "Época 2026-27",
            "2026-08-16",
            "Treino 18:00 - 20:00",
            "11/08 - 16/08",
            "Valor 10-15M",
            "1.5-2",
            "31 - 0",
            "1 - 2 - 3",
        ] {
            assert_eq!(scores_in(text), Vec::<(u32, u32)>::new(), "{text}");
        }
        assert_eq!(scores_in("venceu por 2-1."), vec![(2, 1)]);
        assert_eq!(scores_in("(3 - 2)"), vec![(3, 2)]);
        assert_eq!(
            scores_in("empate 1-1, depois 4-3 g.p."),
            vec![(1, 1), (4, 3)]
        );
    }

    #[test]
    fn a_tied_second_pair_is_no_shootout() {
        let played = Played {
            score: "1 - 0 (2 - 2)".into(),
            goals: (1, 0),
            penalties: Some((2, 2)),
            opponent: Some("Benfica".into()),
            venue: Some(Venue::Home),
            score_path: None,
            report_home_side: None,
        };
        assert_eq!(result_json(played, "fixtures")["shootout"], Value::Null);
    }

    #[test]
    fn a_half_bound_previous_row_is_still_the_previous_match() {
        let before = Before {
            fixture: Some((Some("Strasbourg".into()), "0 - 1".into())),
            ..Before::default()
        };
        let mut row = Played {
            score: "0 - 1".into(),
            goals: (0, 1),
            penalties: None,
            opponent: None,
            venue: None,
            score_path: None,
            report_home_side: None,
        };
        assert!(before.is_previous(&row));
        row.opponent = Some("Strasbourg".into());
        assert!(before.is_previous(&row));
        row.opponent = Some("Man City".into());
        assert!(!before.is_previous(&row));

        // No list before the match: the team selection's clubs decide.
        let before = Before {
            clubs: vec!["Arsenal".into(), "Man City".into()],
            ..Before::default()
        };
        assert!(!before.is_previous(&row));
        row.opponent = Some("Strasbourg".into());
        assert!(before.is_previous(&row));
        row.opponent = None;
        assert!(!before.is_previous(&row));
    }

    fn row(path: &str, text: &str, ancestors: &[&str]) -> Element {
        Element::parse(&json!({
            "path": path, "type": "SIText", "text": text, "shown": true, "enabled": true,
            "ancestors": ancestors,
        }))
    }

    #[test]
    fn national_fixture_has_manager_relative_home_away_and_outcome_in_both_languages() {
        for (away, home_marker, away_marker) in [("Denmark", "H", "A"), ("Dinamarca", "C", "F")] {
            for (marker, goals, venue, outcome) in [
                (home_marker, (2, 0), "home", "win"),
                (away_marker, (0, 2), "away", "loss"),
            ] {
                let texts = [
                    row("0/2/0", "24/9/2026", &["View"]),
                    row(
                        "0/2/1",
                        &format!("<link=\"0\">{away}</link>"),
                        &["NationLink"],
                    ),
                    row("0/2/2", marker, &["VenueBadge"]),
                    row("0/2/3", "2 - 0", &[FIXTURE_CELL]),
                ];
                let played = result_json(latest_result(&texts).unwrap(), "fixtures");
                assert_eq!(played["opponent"], away);
                assert_eq!(played["venue"], venue);
                assert_eq!(
                    (
                        played["goals_for"].as_i64().unwrap(),
                        played["goals_against"].as_i64().unwrap()
                    ),
                    goals
                );
                assert_eq!(played["outcome"], outcome);
            }
        }
    }

    #[test]
    fn report_reads_deep_international_side_links_and_the_visible_managers_own_nation() {
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let nodes = match (req["op"].as_str(),req["name"].as_str(),req["under"].as_str()) {
                (Some("game_state"),_,_) => return json!({"id":id_of(line),"ok":true,"result":{"open_panels":[PAST_MATCH_REPORT]}}).to_string(),
                (Some("ui_find"),Some(PAST_MATCH_REPORT),_) => json!([{"path":"0/r","name":PAST_MATCH_REPORT,"shown":true}]),
                (Some("ui_find"),Some("NationButton"),_) => json!([{"path":"0/nav","name":"NationButton","shown":true,"ancestors":["ManagingNationButtons"]}]),
                (Some("ui_find"),None,Some("0/nav")) => json!([{"path":"0/nav/1","shown":true,"name":"NationName","text":"Portugal"}, {"path":"0/other/1","shown":true,"name":"NationName","text":"Spain"}, {"path":"0/nav/2","shown":true,"name":"label","text":"Nation"}]),
                (Some("ui_find"),None,Some("0/r")) => json!([{"path":"0/r/s","name":"IsMatch","text":"2 - 0","shown":true}]),
                (Some("ui_find"),Some(ROUND_HOME),Some("0/r")) => json!([{"path":"0/r/h","name":ROUND_HOME,"shown":true}]),
                (Some("ui_find"),Some(ROUND_AWAY),Some("0/r")) => json!([{"path":"0/r/a","name":ROUND_AWAY,"shown":true}]),
                (Some("ui_find"),None,Some("0/r/h")) => json!([{"path":"0/r/h/name","name":"primary-text","text":"Portugal","shown":true,"ancestors":["NationLink","View"]}]),
                (Some("ui_find"),None,Some("0/r/a")) => json!([{"path":"0/r/a/name","name":"primary-text","text":"Dinamarca","shown":true,"ancestors":["TeamLink","View"]}]),
                other => panic!("unexpected bridge request: {other:?}"),
            };
            json!({"id":id_of(line),"ok":true,"result":{"matches":nodes}}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        assert_eq!(managed_nation_name().as_deref(), Some("Portugal"));
        let answer = match_report_read(&json!({})).unwrap();
        assert_eq!(answer["home_team"], "Portugal");
        assert_eq!(answer["away_team"], "Dinamarca");
        assert_eq!(answer["goals"], json!([2, 0]));
    }

    #[test]
    fn a_binding_national_fixture_does_not_borrow_its_neighbours_team_or_guess_between_nations() {
        let mut texts = vec![
            row("r1/name", "Denmark", &["NationLink"]),
            row("r1/venue", "H", &["VenueBadge"]),
            row("r1/score", "2 - 0", &[FIXTURE_CELL]),
            row("r2/score", "0 - 0", &[FIXTURE_CELL]),
        ];
        let played = latest_result(&texts).unwrap();
        assert_eq!((played.opponent, played.venue), (None, None));
        texts.insert(3, row("r2/name1", "Portugal", &["NationLink"]));
        texts.insert(4, row("r2/name2", "France", &["NationLink"]));
        assert_eq!(latest_result(&texts).unwrap().opponent, None);
    }

    #[test]
    fn report_identifies_nations_on_their_own_sides_ignoring_hidden_and_player_links() {
        for away in ["Denmark", "Dinamarca"] {
            let mut cells = vec![
                row("a", "Portugal", &["NationLink", ROUND_HOME]),
                row("b", away, &["NationLink", ROUND_AWAY]),
                row("c", "Wrong", &["NationLink", "Player", ROUND_HOME]),
                row("d", "Hidden", &["NationLink", ROUND_AWAY]),
            ];
            cells[3].shown = false;
            let (h, a, _) = past_match_report_sides(&cells).unwrap();
            assert_eq!((h.as_str(), a.as_str()), ("Portugal", away));
            let mut played = latest_result(&[
                row("r/v", "N", &["VenueBadge"]),
                row("r/s", "2 - 0", &[FIXTURE_CELL]),
            ])
            .unwrap();
            assert!(!resolve_report(&mut played, &h, &a, None));
            assert!(!resolve_report(&mut played, &h, &a, Some("Port")));
            assert!(resolve_report(&mut played, &h, &a, Some("Portugal")));
            assert_eq!(played.opponent.as_deref(), Some(away));
            assert_eq!(played.oriented(), Some((2, 0)));
            assert_eq!(played.venue, Some(Venue::Neutral));
            assert!(!resolve_report(&mut played, &h, &a, Some(away)));
            cells.push(row("e", "Spain", &["NationLink", ROUND_HOME]));
            assert!(past_match_report_sides(&cells).is_none());
        }
    }

    #[test]
    fn todays_shootout_is_the_latest_result_not_the_match_before() {
        // Live (2026-12-09): Strasbourg 0-1 on 11/8, then the FA Community Shield on 16/8.
        let texts = [
            row("0/1/club", "Strasbourg", &[CLUB_LINK, "Row"]),
            row("0/1/venue", "F", &["VenueBadge", "Row"]),
            row("0/1/score", "0 - 1", &[FIXTURE_CELL, "Row"]),
            row("0/2/club", "Man City", &[CLUB_LINK, "Row"]),
            row("0/2/venue", "N", &["VenueBadge", "Row"]),
            row("0/2/score", "1 - 1 (3 - 2)", &[FIXTURE_CELL, "Row"]),
            row("0/3/club", "Coventry", &[CLUB_LINK, "Row"]),
            row("0/3/venue", "C", &["VenueBadge", "Row"]),
            row("0/3/score", "15:00", &[FIXTURE_CELL, "Row"]),
        ];
        let played = latest_result(&texts).unwrap();
        assert_eq!(played.opponent.as_deref(), Some("Man City"));
        assert_eq!(played.goals, (1, 1));
        assert_eq!(played.penalties, Some((3, 2)));
        let mut away = played;
        away.venue = Some(Venue::Neutral);
        away.report_home_side = Some(false);
        let reply = result_json(away, "fixtures");
        assert_eq!(reply["outcome"], json!("draw"));
        assert_eq!(reply["shootout"], json!("loss"));

        // A note around the score still reads as today's row ("1 - 1 p" live in the Agenda).
        let mut noted = texts[..6].to_vec();
        for cell in ["1 - 1 p", "a.p. 1 - 1"] {
            noted[5] = row("0/2/score", cell, &[FIXTURE_CELL, "Row"]);
            let played = latest_result(&noted).unwrap();
            assert_eq!(played.opponent.as_deref(), Some("Man City"), "{cell}");
            assert_eq!(played.goals, (1, 1), "{cell}");
        }

        // A newest score this parser cannot read never lets the row before stand in for it.
        let mut unreadable = texts[..6].to_vec();
        unreadable[5] = row("0/2/score", "1 - 1 (3 - 2) (4 - 4)", &[FIXTURE_CELL, "Row"]);
        assert_eq!(latest_result(&unreadable), None);
    }

    #[test]
    fn the_inbox_fallback_takes_the_message_that_came_with_the_match() {
        // Live (2026-12-09), after the Vitesse friendly: the training plan arrived last.
        let list = json!({"messages": [
            {"index": 0, "id": "m4195", "title": "Plano de treinos para as próximas semanas",
             "body": "Por favor, reveja o plano de treino definido anteriormente."},
            {"index": 1, "id": "m4191", "title": "Sete jogadores precisam de descanso",
             "body": "na sequência do uma vitória confortável por 5-0 sobre o Vitesse"},
            {"index": 2, "id": "m4192", "title": "Arsenal vence nas calmas",
             "body": "Queria reencaminhar o seguinte artigo noticioso para seu conhecimento:"},
            {"index": 3, "id": "m4178", "title": "Quansah assina pelo Arsenal",
             "body": "Contratámos o central por 58 000 000 €."},
        ]});
        let known = vec!["m4178".to_string()];
        let (message, score) = result_message(&list, Some(&known)).unwrap();
        assert_eq!(message["index"], json!(1));
        assert_eq!(score, Some((5, 0)));
        // Only messages from before the match: nothing to report.
        let all: Vec<String> = ["m4195", "m4191", "m4192", "m4178"]
            .map(String::from)
            .to_vec();
        assert!(result_message(&list, Some(&all)).is_none());
        // No score printed anywhere new: the newest message that arrived with the match.
        let known = vec!["m4191".to_string(), "m4178".to_string()];
        let (message, score) = result_message(&list, Some(&known)).unwrap();
        assert_eq!(message["index"], json!(0));
        assert_eq!(score, None);
    }

    #[test]
    fn the_previous_matchs_row_is_never_reported_as_todays_result() {
        use std::sync::{Arc, Mutex};

        // Live (2026-12-09): after the FA Community Shield the lists still showed Strasbourg 0-1
        // from five days earlier, which game_match_play reported as the result.
        let element = |name: &str, kind: &str, ancestors: &[&str]| {
            json!({"path": "0/9", "type": kind, "name": name, "text": "",
                   "shown": true, "enabled": true, "ancestors": ancestors})
        };
        let fixture = |text: &str, under: &str| {
            json!({"path": "0/1", "type": "SIText", "name": "primary-text", "text": text,
                   "shown": true, "enabled": true, "ancestors": [under, FIXTURES_LIST]})
        };
        let previous = [
            element(FIXTURES_LIST, "GameObject", &[]),
            fixture("Strasbourg", CLUB_LINK),
            fixture("F", "View"),
            fixture("0 - 1", FIXTURE_CELL),
        ];
        let mut selection = continue_found("TeamSelectionTitleBar");
        selection.as_array_mut().unwrap().push(element(
            "label",
            "SIText",
            &[INSTANT_RESULT_TOGGLE, "TeamSelectionTitleBar"],
        ));
        // The team selection shows no fixtures list (live): it names today's two clubs.
        let club = |text: &str| {
            json!({"path": "0/7/0", "type": "SIText", "name": "primary-text", "text": text,
                   "shown": true, "enabled": true, "ancestors": [CLUB_LINK, TEAM_SELECTION]})
        };
        selection.as_array_mut().unwrap().extend([
            json!({"path": "0/7", "type": "GameObject", "name": TEAM_SELECTION, "text": "",
                   "shown": true, "enabled": true, "ancestors": []}),
            json!({"path": "0/7/0", "type": "GameObject", "name": CLUB_LINK, "text": "",
                   "shown": true, "enabled": true, "ancestors": [TEAM_SELECTION]}),
            club("Arsenal"),
            club("Man City"),
        ]);
        let in_game = |panels: &[&str], flow: &str| json!({"phase": "in_game", "flow_state": flow, "open_panels": panels});
        let frames = [
            json!({"state": in_game(&[TEAM_SELECTION], "SubmitTeam"), "find": selection}),
            json!({"state": in_game(&[TEAM_SELECTION, INSTANT_RESULT], "SubmitTeam"),
                   "find": [element(PRIMARY_LABEL, "SIText", &[INSTANT_RESULT])]}),
            json!({"state": in_game(&[TEAM_SELECTION, START_DIALOG], "SubmitTeam"),
                   "find": [element(PRIMARY_LABEL, "SIText", &[START_DIALOG])]}),
            json!({"state": in_game(&[], "CanContinue"), "find": previous}),
        ];
        let eleven: Vec<Value> = (0..11)
            .map(|slot| json!({"person": format!("p{slot}"), "selection_index": slot}))
            .collect();
        let played = Arc::new(Mutex::new(false));
        let after = played.clone();
        let mut frame = 0usize;
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let current = &frames[frame.min(frames.len() - 1)];
            let result = match request["op"].as_str().unwrap() {
                "game_state" => current["state"].clone(),
                "ui_find" => json!({"matches": current["find"].clone()}),
                "squad_read" => json!({"people": eleven.clone()}),
                "open_tab" => json!({"opened": true}),
                "inbox_list" => {
                    let mut messages = vec![json!({"index": 0, "id": "old",
                        "title": "Testes Físicos", "body": "antes do jogo contra o Manchester City."})];
                    if *after.lock().unwrap() {
                        messages.insert(0, json!({"index": 0, "id": "new",
                            "title": "Arsenal conquista a FA Community Shield",
                            "body": "Queria reencaminhar o seguinte artigo noticioso para seu conhecimento:"}));
                        messages[1]["index"] = json!(1);
                    }
                    json!({"messages": messages})
                }
                "ui_press" => {
                    frame += 1;
                    if frame >= 3 {
                        *after.lock().unwrap() = true;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = play(&json!({})).unwrap();
        assert_eq!(reply["stopped_at"], json!("finished"), "{reply}");
        assert_ne!(reply["opponent"], json!("Strasbourg"), "{reply}");
        assert_eq!(reply["source"], json!("inbox"), "{reply}");
        assert_eq!(
            reply["headline"],
            json!("Arsenal conquista a FA Community Shield")
        );
        assert!(
            reply["stages"]
                .to_string()
                .contains("previous match (Strasbourg 0 - 1)"),
            "{reply}"
        );
        assert!(*played.lock().unwrap());
    }
}
