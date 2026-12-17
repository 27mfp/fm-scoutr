//! Recruitment: the scout reports, a player's profile, a transfer offer and a contract
//! negotiation, composed in Rust on `ui_find`, `ui_press`, `ui_follow_link` and `ui_set_value`
//! (ADR 0011). No pointer events.
//!
//! Live (FM27, Houston career, March 2026), the screens and how they are reached:
//!
//! - `RecruitmentScreen` (opened by its tab event) draws side tiles: an `action-name-large-text`
//!   label over an `action-secondary-text` value ("1M € / 23,5m € p/s"), the `TransferWindow`
//!   tile ("Aberta", "Faltam 5 dias") and the scout reports, a `RecruitmentContentBlock` whose
//!   table (`View` under `table`) holds one child per player. The table is virtualised (12 of 16
//!   rows bound), so it is scrolled.
//! - A name is a `<link="0">` text: following the link opens `PlayerReport`, whose title bar names
//!   the player short (`PlayerName` "O. Larraz") and whose `PlayerAttributesBlock` holds the
//!   attribute rows, positions, roles, feet, height, reputation, personality and traits.
//! - A player the scout reports lack is found in the player database (`PlayerSearchReport`, the
//!   recruitment screen's "Base de dados de Jogadores" tab): "Editar Pesquisa" opens
//!   `PlayerSearchConditionFiltersCard`, whose "Adicionar Condição" adds a "Nome" condition with a
//!   `TextField`; "Aplicar" filters the virtualised table. It lists only players the club's
//!   scouting knows.
//! - The report's "Transferência" tab is a dropdown (`FloatingElement`) of `ActionEntry` rows that
//!   depend on the player. No element name tells the rows apart, so the offer entries are matched
//!   by the game's labels, and the caller can name another.
//! - `TransferOfferTool` and `ContractNegotiationTool` are speak-to cards: a sender (`Name`, `Job`),
//!   bubbles (`text` under `NPCBubbleFrame`), actions (`text` under the `TitleFrame` of a
//!   `StandardButton`, in a fixed order: submit, suggest terms, take the director's suggestion; or
//!   finalise, cancel), then terms: a `primary-text` label over values in a `SelectionField`, a
//!   `combobox` or a `fixed-text`. Money is an `FMCombobox` whose `SILongField` takes the number.
//!   After an offer is submitted or a contract finalised, the bubble answers and the actions give
//!   way to a `StandardButton` under `NewsResponseOptionalButtons` with no `TitleFrame` ("Sair"),
//!   which leaves. The actions sit under `NewsResponseOptionalButtons` too.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::career::answer_dialog;
use crate::game::labels;
use crate::game::player_actions;
use crate::game::secondary_tabs;
use crate::game::ui::*;
use crate::reply::{Backend, Code, ToolError, ToolResult};

const RECRUITMENT: &str = "RecruitmentScreen";
const PLAYER_REPORT: &str = "PlayerReport";
const OFFER_TOOL: &str = "TransferOfferTool";
const CONTRACT_TOOL: &str = "ContractNegotiationTool";
const CONFIRM_DIALOG: &str = "GenericModalDialog";
const PLAYER_DATABASE: &str = "PlayerSearchReport";
const GLOBAL_SEARCH_CARD: &str = "GlobalSearchCard";
const GLOBAL_SEARCH_BUTTON: &str = "dashboard-hud-search-button";
const SEARCH_CARD: &str = "PlayerSearchConditionFiltersCard";

const TILE_LABEL: &str = "action-name-large-text";
const TILE_VALUE: &str = "action-secondary-text";
const TILE_EXTRA: &str = "action-secondary-extra-text";
const TRANSFER_WINDOW: &str = "TransferWindow";
const SCOUT_BLOCK: &str = "RecruitmentContentBlock";
const SCOUT_TABLE: &str = "table";
const TABLE_VIEW: &str = "View";
const PLAYER_NAME_CELL: &str = "player-name-button-template";
const NATION_CELL: &str = "NationLink";
const CLUB_CELL: &str = "ClubLink";
const POSITION_CELL: &str = "data_display-cell-combo_cell";
const VALUE_CELL: &str = "data_display-cell-icon-string-transfer-value-unpacked";
const GRADE: &str = "grade-text";
const RECOMMENDATION_CELL: &str = "player-recommendation-cell-gradinginfo-visible";
const STATUS_FLAGS: &str = "StatusFlags";

const TITLE_PLAYER_NAME: &str = "PlayerName";
const ATTRIBUTES_BLOCK: &str = "PlayerAttributesBlock";
const ATTRIBUTE_ROWS: [&str; 2] = ["non-clickable-attributes_row", "attributes_row"];
const ATTRIBUTE_VALUES: [&str; 2] = ["badge-text", "value-text"];
const ATTRIBUTE_SECTIONS: &str = "IsGoalkeeper";
const ROLE_TABLE: &str = "RoleTable";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MENU: &str = "FloatingElement";
const MENU_ACTION: &str = "ActionEntry";
/// The player report's transfer tab, as the game labels it.
const TRANSFER_TAB: &str = "Transferência";
/// The player report's contract tab, as the game labels it (`label_ids.rs` resolves it in any
/// language).
const CONTRACT_TAB: &str = "Contrato";
/// The contract menu's renewal entries, in order of preference (Portuguese and English, #69).
const RENEWAL_ENTRIES: [&str; 4] = [
    "Iniciar negociações contratuais",
    "Enter Contract Negotiations",
    "Offer New Contract",
    "Start contract negotiations",
];
/// Action labels that only leave a contract card when the person refuses to talk (#69). `"exit"`
/// resolves in every language through `label_ids.rs`.
const EXIT_ACTION_LABELS: [&str; 4] = ["exit", "sair", "walk away", "leave"];

/// Whether a contract card offers no negotiation action — either no actions at all or a single
/// exit action ("Sair" / "Exit").
pub(crate) fn is_exit_only(actions: &[String]) -> bool {
    match actions {
        [] => true,
        [only] => crate::game::labels::is_label(only, &EXIT_ACTION_LABELS),
        _ => false,
    }
}
/// The transfer menu's offer entries, as the game labels them, in order of preference: a cash or
/// loan offer, a plain offer (shown for some players instead), then a deal with players in it.
const OFFER_ENTRIES: [&str; 3] = [
    "Fazer proposta de negócio por dinheiro ou de empréstimo",
    "Fazer Proposta",
    "Fazer proposta de negócio",
];

const SENDER_NAME: &str = "Name";
const SENDER_JOB: &str = "Job";
const BUBBLE: &str = "NPCBubbleFrame";
const ACTION_FRAME: &str = "TitleFrame";
const ACTION_BUTTON: &str = "StandardButton";
const RESPONSE_BUTTONS: &str = "NewsResponseOptionalButtons";
/// The offer card's board actions, a `StandardButton` beside the offer's own actions.
const BOARD_ACTIONS: &str = "AdditionalActions";
const TERM_LABEL: &str = "primary-text";
const SQUAD_SCREEN: &str = "SquadScreen";
const TERM_LABEL_FRAME: &str = "primary-text-visible";
const TERM_VALUE_FRAMES: [&str; 3] = ["SelectionField", "combobox", "fixed-text"];
const MONEY_FIELD: &str = "SILongField";
const BACK_BUTTON: &str = "BackButton";
const LOAN_BUTTON: &str = "loan-offer-button-text";
const TRANSFER_BUTTON: &str = "transfer-offer-button-text";
const TRANSFER_COST: &str = "Text_TransferCostValue";
const TOTAL_COST: &str = "Text_TotalCostValue";
const BUDGETS: &str = "RecruitmentBudgets";
const OFFER_PLAYER: &str = "player-text";
const OFFER_CLUB: &str = "club-player-text";
const PLAYER_INFO: &str = "PlayerInfoContent";
const TRANSFER_STATUS: &str = "transfer-status-value-text";
const CONSIDERATIONS: &str = "comments-list";
/// The contract card's staff counts: `<Department>StaffCount` over `<Department>StaffMax`.
const STAFF_DEPARTMENTS: [(&str, &str); 3] = [
    ("coaching", "Coaching"),
    ("recruitment", "Recruitment"),
    ("medical", "Medical"),
];

/// The recruitment screen's secondary tab that opens the player database, as the game labels it.
const DATABASE_TAB: &str = "Base de dados de Jogadores";
/// The database's filters block; its primary button ("Editar Pesquisa") opens the search card.
const SEARCH_FILTERS: &str = "PersonSearchFiltersBlock";
const PRIMARY_LABEL: &str = "button-primary-label";
/// The search card's "Adicionar Condição" combobox and a condition row's label.
const ADD_CONDITION: &str = "add-condition-variables";
const CONDITION_NAME: &str = "condition-name-text";
/// The condition that matches a player's name, as the game labels it.
const NAME_CONDITION: &str = "Nome";
const TEXT_FIELD: &str = "TextField";
/// The search card's confirm buttons; the primary one applies the search.
const CONFIRM_BUTTONS: &str = "confirm-cancel-buttons";
const PRIMARY_ICON_LABEL: &str = "button-primary-leading-icon-label";

/// Pages scrolled at most through the scout reports.
const SCOUT_SCROLLS: u32 = 20;
const SCROLL_STEP: f64 = 400.0;
/// The offer card's action that takes the director of football's suggestion (after submit and
/// suggest terms).
const SUGGESTION_ACTION: usize = 2;
/// What `used_suggestion` says when the card already held the suggestion.
const SUGGESTION_IN_PLACE: &str = "already in the card's terms";
/// Polls for the filtered player database to bind the wanted name.
const DATABASE_TRIES: u32 = 10;
/// Polls for a submitted offer or contract to show its answer.
const ANSWER_TRIES: u32 = 30;

/// A money text in the club's currency, in any client language: "1,9M €", "275m €",
/// "2 900 € p/s" in Portuguese (`m` is thousands), "€1.9M", "€275K", "€2,900 p/w" in English.
/// The last separator is the decimal point unless exactly three digits follow it and no scale
/// does; every other separator groups thousands.
pub(crate) fn parse_money(text: &str) -> Option<i64> {
    let text = strip_markup(text);
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let mut number = String::new();
    // The letter right after the last digit, if one touches it: a scale ("275m", "€23.5K"), not
    // the next word ("€500 bonus").
    let mut suffix = None;
    let mut spaced = false;
    for c in text[start..].chars() {
        match c {
            '0'..='9' | ',' | '.' => {
                number.push(c);
                spaced = false;
            }
            ' ' | '\u{a0}' | '\u{202f}' => spaced = true,
            _ => {
                suffix = (!spaced).then_some(c);
                break;
            }
        }
    }
    let number = number.trim_end_matches([',', '.']);
    let scale = match suffix {
        Some('m' | 'K' | 'k') => 1e3,
        Some('M') => 1e6,
        Some('B' | 'b') => 1e9,
        _ => 1.0,
    };
    let decimal = number.rfind([',', '.']).filter(|&at| {
        let after = number.len() - at - 1;
        after != 3 || scale != 1.0
    });
    let digits: String = number
        .char_indices()
        .filter_map(|(at, c)| match c {
            '0'..='9' => Some(c),
            _ if Some(at) == decimal => Some('.'),
            _ => None,
        })
        .collect();
    let number: f64 = digits.parse().ok()?;
    Some((number * scale).round() as i64)
}

/// A range ("160m € - 1,6M €") as its bounds; a single amount is both.
pub(crate) fn parse_money_range(text: &str) -> Option<(i64, i64)> {
    let text = strip_markup(text);
    match text.split_once(" - ") {
        Some((low, high)) => Some((parse_money(low)?, parse_money(high)?)),
        None => parse_money(&text).map(|amount| (amount, amount)),
    }
}

fn named(element: &Element, name: &str) -> bool {
    element.name.as_deref() == Some(name)
}

fn first_named(texts: &[Element], name: &str) -> Option<String> {
    texts
        .iter()
        .filter(|text| named(text, name))
        .find_map(plain)
}

/// Where the menu entry `wanted` (a label as the game reads in any language) sits among `options`.
fn entry_position(options: &[String], wanted: &str) -> Option<usize> {
    options
        .iter()
        .position(|option| labels::is_label(option, &[wanted]))
}

fn under_prefix(element: &Element, prefix: &str) -> bool {
    element
        .ancestors
        .iter()
        .any(|name| name.starts_with(prefix))
}

fn words(text: &str) -> Vec<String> {
    strip_markup(text)
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Whether a name as the game shows it ("O. Larraz", "Oliver Larraz") is the player wanted: the
/// same words, or the same last name and first initial when either shortens the first name.
pub(crate) fn same_player(shown: &str, want: &str) -> bool {
    let (shown, want) = (words(shown), words(want));
    if shown.is_empty() || want.is_empty() {
        return false;
    }
    if shown == want {
        return true;
    }
    let initial = |words: &[String]| words[0].chars().next();
    let shortened = |words: &[String]| words.len() > 1 && words[0].ends_with('.');
    shown.len() > 1
        && want.len() > 1
        && shown.last() == want.last()
        && initial(&shown) == initial(&want)
        && (shortened(&shown) || shortened(&want))
}

/// The id of the first `<link="n">` tag in a text's markup.
pub(crate) fn first_link(text: &str) -> Option<u64> {
    let start = text.find("<link=")? + "<link=".len();
    let rest = text[start..].trim_start_matches('"');
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

// ---- the recruitment screen ----

/// One scout report row from the texts under it.
pub(crate) fn parse_scout_row(texts: &[Element]) -> Option<Value> {
    let name = texts
        .iter()
        .filter(|text| text.under(PLAYER_NAME_CELL))
        .find_map(plain)?;
    let in_row = |text: &&Element| text.ancestors.first().map(String::as_str) == Some(TABLE_VIEW);
    let age = texts
        .iter()
        .filter(in_row)
        .filter(|text| named(text, "text"))
        .find_map(plain)
        .and_then(|age| age.parse::<u32>().ok());
    let division = texts
        .iter()
        .filter(in_row)
        .filter(|text| named(text, TERM_LABEL))
        .find_map(plain);
    let in_cell = |cell: &str| texts.iter().filter(|text| text.under(cell)).find_map(plain);
    let position_texts: Vec<&Element> = texts
        .iter()
        .filter(|text| under_prefix(text, POSITION_CELL))
        .collect();
    let positions = position_texts
        .iter()
        .filter(|text| text.name.is_none())
        .find_map(|text| plain(text));
    let role = position_texts
        .iter()
        .filter(|text| named(text, "text"))
        .find_map(|text| plain(text));
    let value = in_cell(VALUE_CELL);
    let range = value.as_deref().and_then(parse_money_range);
    let recommendation = texts
        .iter()
        .filter(|text| text.under(RECOMMENDATION_CELL) && !named(text, GRADE))
        .find_map(plain);
    let flags: Vec<String> = texts
        .iter()
        .filter(|text| text.under(STATUS_FLAGS))
        .filter_map(plain)
        .collect();
    Some(json!({
        "name": name,
        "age": age,
        "nation": in_cell(NATION_CELL),
        "club": in_cell(CLUB_CELL),
        "division": division,
        "positions": positions,
        "role": role,
        "value": value,
        "value_low": range.map(|(low, _)| low),
        "value_high": range.map(|(_, high)| high),
        "grade": first_named(texts, GRADE).and_then(|grade| grade.parse::<u32>().ok()),
        "recommendation": recommendation,
        "flags": flags,
    }))
}

/// The side tiles: each label with its value and extra line, which sit under the label's frame.
pub(crate) fn parse_tiles(
    labels: &[Element],
    values: &[Element],
    extras: &[Element],
) -> Vec<Value> {
    let for_label = |label: &Element, list: &[Element]| {
        let frame = format!("{}/", parent(&label.path));
        list.iter()
            .filter(|value| value.path.starts_with(&frame))
            .find_map(plain)
    };
    labels
        .iter()
        .filter_map(|label| {
            Some(json!({
                "label": plain(label)?,
                "value": for_label(label, values),
                "extra": for_label(label, extras),
            }))
        })
        .collect()
}

fn texts_under(path: &str) -> Result<Vec<Element>, ToolError> {
    shown(json!({ "type": "SIText", "under": path }))
}

fn element_named(name: &str) -> Result<Option<Element>, ToolError> {
    Ok(find(json!({ "name": name }))?
        .into_iter()
        .find(|element| named(element, name) && element.shown))
}

fn open_recruitment() -> Result<Element, ToolError> {
    if !panel_open(RECRUITMENT)? {
        bridge::open_tab(Some(RECRUITMENT))?;
        wait_for_panel("recruitment", RECRUITMENT)?;
    }
    wait_for("recruitment", "the scout reports showing", || {
        element_named(SCOUT_BLOCK)
    })
}

/// The scout report table and its rows' name cells.
fn scout_table(block: &Element) -> Result<Option<(Element, Vec<Element>)>, ToolError> {
    let Some(view) = find(json!({ "name": TABLE_VIEW, "under": block.path }))?
        .into_iter()
        .find(|view| view.ancestors.first().map(String::as_str) == Some(SCOUT_TABLE))
    else {
        return Ok(None);
    };
    let cells = shown(json!({ "name": PLAYER_NAME_CELL, "under": view.path }))?;
    Ok(Some((view, cells)))
}

/// The row a cell belongs to: the table view's child on its path.
fn row_path(view: &Element, cell: &Element) -> Option<String> {
    let rest = cell.path.strip_prefix(&format!("{}/", view.path))?;
    Some(format!("{}/{}", view.path, rest.split('/').next()?))
}

/// Read the scout report rows, scrolling the table, until every row is read or the row of `want`
/// is bound; returns the rows and, when found, that row's name text (a link to the report).
fn read_scout_reports(want: Option<&str>) -> Result<(Vec<Value>, Option<Element>), ToolError> {
    let block = open_recruitment()?;
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    let Some((_, cells)) = scout_table(&block)? else {
        return Ok((rows, None));
    };
    let scroll = match cells.first() {
        Some(cell) => scroll_of(cell)?,
        None => None,
    };
    let max = match &scroll {
        Some(scroll) => bridge::ui_set_value(scroll, json!(0))?["max"]
            .as_f64()
            .unwrap_or(0.0),
        None => 0.0,
    };
    let mut offset = 0.0;
    for _ in 0..SCOUT_SCROLLS {
        pause();
        let Some((view, cells)) = scout_table(&block)? else {
            break;
        };
        for row in cells.iter().filter_map(|cell| row_path(&view, cell)) {
            let texts = texts_under(&row)?;
            let Some(parsed) = parse_scout_row(&texts) else {
                continue;
            };
            let key = format!("{}|{}", parsed["name"], parsed["club"]);
            let wanted = want.is_some_and(|want| {
                parsed["name"]
                    .as_str()
                    .is_some_and(|name| same_player(name, want))
            });
            if seen.insert(key) {
                rows.push(parsed);
            }
            if wanted {
                let link = texts.into_iter().find(|text| {
                    text.under(PLAYER_NAME_CELL)
                        && text
                            .text
                            .as_deref()
                            .is_some_and(|raw| raw.contains("<link="))
                });
                return Ok((rows, link));
            }
        }
        let Some(scroll) = &scroll else { break };
        if offset >= max {
            break;
        }
        offset = (offset + SCROLL_STEP).min(max);
        bridge::ui_set_value(scroll, json!(offset))?;
    }
    if let Some(scroll) = &scroll {
        bridge::ui_set_value(scroll, json!(0))?;
    }
    Ok((rows, None))
}

/// The `game_recruitment_read` tool: the recruitment screen's budgets and tiles, the transfer
/// window and every scout report row.
pub fn recruitment_read(_arguments: &Value) -> ToolResult {
    open_recruitment()?;
    let tiles = parse_tiles(
        &shown(json!({ "name": TILE_LABEL }))?,
        &shown(json!({ "name": TILE_VALUE }))?,
        &shown(json!({ "name": TILE_EXTRA }))?,
    );
    let window: Vec<String> = match element_named(TRANSFER_WINDOW)? {
        Some(tile) => texts_under(&tile.path)?.iter().filter_map(plain).collect(),
        None => Vec::new(),
    };
    let (players, _) = read_scout_reports(None)?;
    Ok(json!({
        "tiles": tiles,
        "transfer_window": window,
        "scout_reports": players,
        "next_step": "Call game_player_read with a name for the player's attributes, or game_transfer_offer to bid for one.",
    }))
}

// ---- the player report ----

/// The player report's title-bar name, when the report is open.
fn report_player() -> Result<Option<String>, ToolError> {
    if !panel_open(PLAYER_REPORT)? {
        return Ok(None);
    }
    Ok(shown(json!({ "name": TITLE_PLAYER_NAME }))?
        .iter()
        .find_map(plain))
}

/// What a list of name links that all match a wanted name comes to.
#[derive(Debug, PartialEq)]
pub(crate) enum Pick {
    /// No link matches.
    None,
    /// One player: the only one, or the only one whose whole name is the name asked for.
    One(Element),
    /// Several distinct players, each `(name, link id)`, and nothing to choose between them.
    Ambiguous(Vec<(String, u64)>),
}

/// Choose between `matches`, links that each pass `same_player` for `name`. Links to the same
/// person (one id) count once. A whole-name match wins over the abbreviated ones ("Jorge Silva"
/// over "J. Silva"'s other readings), but two players behind one name are never guessed between:
/// a write tool acting on the wrong one cannot be taken back.
pub(crate) fn pick_player(matches: Vec<Element>, name: &str) -> Pick {
    let mut distinct: Vec<(String, u64, Element)> = Vec::new();
    for link in matches {
        let Some(label) = plain(&link) else {
            continue;
        };
        let id = link.text.as_deref().and_then(first_link).unwrap_or(0);
        let seen = distinct.iter().any(|(other, other_id, other_el)| {
            if id != 0 && *other_id != 0 {
                *other_id == id
            } else if link.under("PlayerResult") && other_el.under("PlayerResult") {
                // Every PlayerResult row in GlobalSearchCard is a distinct player even though
                // FM 27 uses `<link="0">` (link slot 0 within each SIText) on every row (#71).
                other_el.path == link.path
            } else {
                words(other) == words(&label)
            }
        });
        if !seen {
            distinct.push((label, id, link));
        }
    }
    let whole: Vec<usize> = (0..distinct.len())
        .filter(|&at| words(&distinct[at].0) == words(name))
        .collect();
    let chosen = match (distinct.len(), whole.as_slice()) {
        (0, _) => return Pick::None,
        (1, _) => 0,
        (_, [only]) => *only,
        _ => {
            return Pick::Ambiguous(
                distinct
                    .into_iter()
                    .map(|(label, id, _)| (label, id))
                    .collect(),
            );
        }
    };
    Pick::One(distinct.swap_remove(chosen).2)
}

/// Open `name`'s player report: it is open already, a link with that name is on screen, the
/// game's global search finds one player by it, the scout reports or the player database list the
/// player, or the player is in the club's own squad (which the database leaves out). Returns the
/// name as the report shows it. When the screen or the global search shows several players by
/// the name, the narrower lists are tried with the club's own squad first; if none of them knows
/// the player either, the candidates come back in an error instead of a guess.
fn lookup_player_link(name: &str) -> Result<Result<Element, Vec<(String, u64)>>, ToolError> {
    let last = words(name).pop().unwrap_or_default();
    let on_screen: Vec<Element> = shown(json!({ "type": "SIText", "text": last }))?
        .into_iter()
        .filter(|text| {
            text.text
                .as_deref()
                .is_some_and(|raw| raw.contains("<link="))
                && plain(text).is_some_and(|label| same_player(&label, name))
        })
        .collect();
    let mut candidates: Vec<(String, u64)> = Vec::new();
    let mut found = match pick_player(on_screen, name) {
        Pick::One(link) => Some(link),
        Pick::Ambiguous(seen) => {
            candidates.extend(seen);
            None
        }
        Pick::None => None,
    };
    if found.is_none() && candidates.is_empty() {
        found = match global_search(name)? {
            Pick::One(link) => Some(link),
            Pick::Ambiguous(seen) => {
                candidates.extend(seen);
                None
            }
            Pick::None => None,
        };
    }
    if found.is_none() && !candidates.is_empty() {
        // Several players by this name: the club's own squad is the likeliest one a manager means.
        // Do not fall through to scout reports or the global player database when ambiguous, since
        // those pick the first matching namesake from another club (#71).
        found = squad_link(name)?;
    }
    if found.is_none() && candidates.is_empty() {
        found = read_scout_reports(Some(name))?.1;
    }
    if found.is_none() && candidates.is_empty() {
        found = search_database(name)?;
    }
    if found.is_none() && candidates.is_empty() {
        found = squad_link(name)?;
    }
    Ok(match found {
        Some(link) => Ok(link),
        None => Err(candidates),
    })
}

/// Wait briefly for the game to finish any post-advance refresh before retrying a missed player
/// lookup (#78).
fn wait_for_lookup_settle() -> Result<(), ToolError> {
    let _ = poll_for(WAIT_TRIES, || {
        let state = bridge::game_state()?;
        let ready = state["phase"].as_str() == Some("in_game")
            && !state["is_processing"].as_bool().unwrap_or(false);
        Ok(ready.then_some(()))
    })?;
    pause();
    Ok(())
}

/// Open one of the club's own players' reports: reuse an already-open report for `name`, otherwise
/// search the club's own squads first (first team on `SquadScreen`, then reserve/youth squads via
/// `TeamSquadReport`) before falling back to global search for loaned-out players (#71). Ambiguous
/// matches are never guessed between.
pub(crate) fn open_own_player(name: &str) -> Result<String, ToolError> {
    open_player_with(name, lookup_own_player_link)
}

/// Look up one of the club's own players, checking the club's squads before global search so a
/// common name like "João Silva" or "Rui Silva" never opens another club's player (#71).
fn lookup_own_player_link(name: &str) -> Result<Result<Element, Vec<(String, u64)>>, ToolError> {
    match squad_pick(name)? {
        Pick::One(link) => return Ok(Ok(link)),
        Pick::Ambiguous(seen) => return Ok(Err(seen)),
        Pick::None => {}
    }
    match reserve_squad_pick(name)? {
        Pick::One(link) => return Ok(Ok(link)),
        Pick::Ambiguous(seen) => return Ok(Err(seen)),
        Pick::None => {}
    }
    match global_search(name)? {
        Pick::One(link) => Ok(Ok(link)),
        Pick::Ambiguous(seen) => Ok(Err(seen)),
        Pick::None => Ok(Err(Vec::new())),
    }
}

pub(crate) fn open_player(name: &str) -> Result<String, ToolError> {
    open_player_with(name, lookup_player_link)
}

pub(crate) fn open_player_with(
    name: &str,
    mut lookup: impl FnMut(&str) -> Result<Result<Element, Vec<(String, u64)>>, ToolError>,
) -> Result<String, ToolError> {
    let mut link = None;
    for attempt in 0..2 {
        if let Some(shown_name) = report_player()?
            && same_player(&shown_name, name)
        {
            return Ok(shown_name);
        }
        match lookup(name)? {
            Ok(found) => {
                link = Some(found);
                break;
            }
            Err(candidates) if !candidates.is_empty() => {
                return Err(ToolError::new(
                    Code::InvalidArgument,
                    Backend::GameBridge,
                    format!("{} players match {name:?}", candidates.len()),
                    "Pass the player's full name as the game shows it; when two players share it, pick one through a screen that lists only one of them (the squad, the scout reports, a shortlist).",
                )
                .with_details(json!({
                    "candidates": candidates
                        .iter()
                        .map(|(name, id)| json!({ "name": name, "link": id }))
                        .collect::<Vec<_>>(),
                })));
            }
            Err(_) if attempt == 0 => {
                // Right after `game_advance`, a player who just changed club or a refreshing
                // screen can miss once and succeed on the next pass (#78).
                wait_for_lookup_settle()?;
            }
            Err(_) => {
                return Err(ToolError::new(
                    Code::NotFound,
                    Backend::GameBridge,
                    format!(
                        "no player named {name:?} is on screen, in the global search, in the scout reports, in the player database or in the first-team squad"
                    ),
                    "The player database lists only players the club's scouting knows; check the name with save_transfers_search, pick another target, or have the scouts cover the player's nation.",
                ));
            }
        }
    }
    let link = link.expect("loop exits with link or returns an error");
    let id = link.text.as_deref().and_then(first_link).unwrap_or(0);
    bridge::ui_follow_link(&link.path, None, id)?;
    wait_for("player", &format!("{name}'s player report opening"), || {
        Ok(report_player()?.filter(|shown_name| same_player(shown_name, name)))
    })
}

/// The title bar's global search ("Pesquisar"): any person in the game by name, with none of the
/// player database's filters. The database keeps the game's default "Interesse de jogadores"
/// filter (players persuadable to join), so a star elsewhere is not in it (live 2026-12-02).
/// Every player result that matches is read, once the list has stopped growing, so that two
/// players by one name are told apart rather than the first taken.
fn global_search(name: &str) -> Result<Pick, ToolError> {
    let Some(button) = shown(json!({ "name": GLOBAL_SEARCH_BUTTON, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(Pick::None);
    };
    if !panel_open(GLOBAL_SEARCH_CARD)? {
        press(&button)?;
        wait_for_panel("search", GLOBAL_SEARCH_CARD)?;
    }
    // Look under the card only: the screen behind it can hold hundreds of `primary-text`
    // elements (a squad table), past the bridge's match cap.
    let card = wait_for("search", "the global search card binding", || {
        Ok(find(json!({ "name": GLOBAL_SEARCH_CARD, "limit": 3 }))?
            .into_iter()
            .next()
            .map(|el| el.path))
    })?;
    let field = wait_for("search", "the global search field", || {
        Ok(
            shown(json!({ "type": "TextField", "under": card, "limit": 10 }))?
                .into_iter()
                .find(|field| field.under("SearchInputPanel")),
        )
    })?;
    // The card keeps the last query; the same text again is no change and lists nothing, so the
    // field is cleared first.
    bridge::ui_set_value(&field.path, json!(""))?;
    if field.value.as_deref().is_some_and(|v| !v.is_empty()) {
        pause();
    }
    bridge::ui_set_value(&field.path, json!(search_text(name)))?;
    let matches = || -> Result<Vec<Element>, ToolError> {
        Ok(
            shown(json!({ "name": "primary-text", "under": card, "limit": 60 }))?
                .into_iter()
                .filter(|text| {
                    text.under("PlayerResult")
                        && text
                            .text
                            .as_deref()
                            .is_some_and(|raw| raw.contains("<link="))
                        && plain(text).is_some_and(|label| same_player(&label, name))
                })
                .collect(),
        )
    };
    if poll_for(READ_BACK_TRIES, || {
        Ok(Some(matches()?).filter(|found| !found.is_empty()))
    })?
    .is_none()
    {
        return Ok(Pick::None);
    }
    // The results bind in stages: read until two reads agree, so a second namesake is not missed.
    Ok(pick_player(settled(READ_BACK_TRIES, matches)?, name))
}

/// Tabs on `SquadScreen`'s secondary bar that are not reserve/youth squad dropdowns.
const SQUAD_NON_TEAM_TABS: [&str; 16] = [
    "visão geral",
    "overview",
    "equipa principal",
    "first team",
    "dinâmica",
    "dynamics",
    "empréstimos",
    "loans",
    "camadas jovens",
    "youth",
    "centro médico",
    "medical centre",
    "internacionais",
    "internationals",
    "equipa técnica",
    "staff",
];

/// The squad screen's name link(s) that match `name`, for the club's own first-team players.
fn squad_pick(name: &str) -> Result<Pick, ToolError> {
    bridge::open_tab(Some(SQUAD_SCREEN))?;
    wait_for_panel("player", SQUAD_SCREEN)?;
    table_pick(name, None)
}

/// The squad screen's name link that is `name`, for the club's own first-team players.
fn squad_link(name: &str) -> Result<Option<Element>, ToolError> {
    Ok(match squad_pick(name)? {
        Pick::One(link) => Some(link),
        Pick::None | Pick::Ambiguous(_) => None,
    })
}

/// Search the club's reserve and youth squads (`TeamSquadReport` tabs on `SquadScreen`) for
/// `name`. Assumes `SquadScreen` is already open (called right after `squad_pick`).
fn reserve_squad_pick(name: &str) -> Result<Pick, ToolError> {
    let tab_labels: Vec<String> = shown(json!({ "type": "SIText", "limit": 120 }))?
        .into_iter()
        .filter(|el| el.under(SECONDARY_TABS))
        .filter_map(|el| plain(&el))
        .filter(|label| !labels::is_label(label, &SQUAD_NON_TEAM_TABS))
        .collect();
    for label in tab_labels {
        let Some(tab) = shown(json!({ "type": "SIText", "limit": 120 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|text| text.eq_ignore_ascii_case(&label))
            })
        else {
            continue;
        };
        press(&tab)?;
        let Some(entry) = poll_for(READ_BACK_TRIES, || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            Ok(shown(json!({
                "type": "SIText",
                "under": format!("{}/0", menu.path),
                "limit": 20,
            }))?
            .into_iter()
            .find(|el| named(el, "NavEntry")))
        })?
        else {
            continue;
        };
        press(&entry)?;
        let opened = poll_for(READ_BACK_TRIES, || {
            Ok(panel_open("TeamSquadReport")?.then_some(()))
        })?;
        if opened.is_none() {
            continue;
        }
        pause();
        let Some(root) = find(json!({ "name": "TeamSquadReport", "limit": 3 }))?
            .into_iter()
            .next()
            .map(|el| el.path)
        else {
            continue;
        };
        match table_pick(name, Some(&root))? {
            Pick::None => {
                bridge::open_tab(Some(SQUAD_SCREEN))?;
                wait_for_panel("player", SQUAD_SCREEN)?;
            }
            found => return Ok(found),
        }
    }
    Ok(Pick::None)
}

/// The text field of the condition row labelled `condition`: of the card's fields, the one that
/// shares the longest path with the label, since each row holds its label and its field.
pub(crate) fn condition_field<'a>(
    labels: &[Element],
    fields: &'a [Element],
    condition: &str,
) -> Option<&'a Element> {
    let label = labels
        .iter()
        .find(|label| plain(label).is_some_and(|text| labels::is_label(&text, &[condition])))?;
    let shared = |field: &Element| {
        common_prefix([label.path.as_str(), field.path.as_str()].into_iter())
            .split('/')
            .count()
    };
    fields.iter().max_by_key(|field| shared(field))
}

/// What the name condition is given: the full name, or the last name when the caller passed a
/// short one ("O. Larraz"), which the database's names do not contain.
pub(crate) fn search_text(name: &str) -> String {
    let words = name.split_whitespace().collect::<Vec<_>>();
    if words.iter().any(|word| word.ends_with('.')) {
        words
            .last()
            .map_or_else(String::new, |word| word.to_string())
    } else {
        words.join(" ")
    }
}

/// The search card's name condition field, adding the condition when the card has none.
fn name_condition_field() -> Result<Element, ToolError> {
    let field = || -> Result<Option<Element>, ToolError> {
        let labels = shown(json!({ "name": CONDITION_NAME }))?;
        let fields = shown(json!({ "type": TEXT_FIELD }))?;
        Ok(condition_field(&labels, &fields, NAME_CONDITION).cloned())
    };
    if let Some(field) = field()? {
        return Ok(field);
    }
    let add = shown(json!({ "type": "SIText", "name": "fixed-text" }))?
        .into_iter()
        .find(|text| text.under(ADD_CONDITION))
        .ok_or_else(|| not_confirmed("search", "the search card shows no add-condition list"))?;
    press(&add)?;
    let entry = wait_for("search", "the condition list opening", || {
        let Some(menu) = element_named(MENU)? else {
            return Ok(None);
        };
        Ok(texts_under(&menu.path)?.into_iter().find(|text| {
            plain(text).is_some_and(|label| labels::is_label(&label, &[NAME_CONDITION]))
        }))
    })?;
    press(&entry)?;
    wait_for("search", "the name condition showing", field)
}

/// Open the player database (`PlayerSearchReport`): via `SelectSubtabEvent` on `RecruitmentScreen`
/// first (ADR 0012, item 1), falling back to the `DATABASE_TAB` label id on an older bridge.
fn open_player_database() -> Result<(), ToolError> {
    if secondary_tabs::open_by_event(RECRUITMENT, PLAYER_DATABASE)? {
        return Ok(());
    }
    let database_tab = || -> Result<Option<Element>, ToolError> {
        Ok(
            shown_labelled(json!({ "type": "SIText" }), &[DATABASE_TAB])?
                .into_iter()
                .find(|text| text.under(SECONDARY_TABS)),
        )
    };
    open_recruitment()?;
    // A player report over the recruitment screen shows its own tabs: the recruitment tab
    // brings the screen's back.
    if database_tab()?.is_none() {
        bridge::open_tab(Some(RECRUITMENT))?;
    }
    let tab = wait_for("search", "the player database tab showing", database_tab)?;
    press(&tab)?;
    wait_for_panel("search", PLAYER_DATABASE)
}

/// Find `name` through the player database: open it from the recruitment screen, give the search
/// a name condition, apply it, and return the shown name link that is the player, if any. The
/// full name goes first; the game may hold a longer one ("Daniel Aguirre" is not in every name
/// that player has), so the last name follows, and its longer list is scrolled.
fn search_database(name: &str) -> Result<Option<Element>, ToolError> {
    open_player_database()?;
    let mut queries = vec![search_text(name)];
    let last = words(name).pop().unwrap_or_default();
    if !last.is_empty() && !queries[0].eq_ignore_ascii_case(&last) {
        queries.push(last);
    }
    for query in queries {
        apply_name_search(&query)?;
        if let Some(link) = table_link(name)? {
            return Ok(Some(link));
        }
    }
    Ok(None)
}

/// Give the database's search card the name condition `query` and apply it.
pub(crate) fn apply_name_search(query: &str) -> Result<(), ToolError> {
    let edit = wait_for("search", "the database's edit-search button", || {
        Ok(shown(json!({ "type": "SIText", "name": "label" }))?
            .into_iter()
            .find(|text| text.under(SEARCH_FILTERS) && text.under(PRIMARY_LABEL)))
    })?;
    press(&edit)?;
    wait_for_panel("search", SEARCH_CARD)?;
    let field = name_condition_field()?;
    bridge::ui_set_value(&field.path, json!(query))?;
    let apply = shown(json!({ "type": "SIText", "name": "label" }))?
        .into_iter()
        .find(|text| text.under(CONFIRM_BUTTONS) && text.under(PRIMARY_ICON_LABEL))
        .ok_or_else(|| not_confirmed("search", "the search card shows no apply button"))?;
    press(&apply)?;
    wait_for_panel_closed("search", SEARCH_CARD)
}

/// The name link(s) matching `name` in the player table on screen (the filtered database or a
/// squad), scrolling the table: it binds only the rows in view. Scans the whole table so two
/// teammates matching an abbreviated query ("J. Silva") are reported as `Pick::Ambiguous` rather
/// than guessed between (#71).
fn table_pick(name: &str, under: Option<&str>) -> Result<Pick, ToolError> {
    let names = || -> Result<Vec<Element>, ToolError> {
        let mut query = json!({ "type": "SIText", "name": TERM_LABEL, "limit": 200 });
        if let Some(root) = under {
            query["under"] = json!(root);
        }
        shown(query)
    };
    let is_player = |text: &Element| {
        text.under(PLAYER_NAME_CELL) && plain(text).is_some_and(|label| same_player(&label, name))
    };
    // The table rebinds over a few frames after a search.
    let mut cells = Vec::new();
    for _ in 0..DATABASE_TRIES {
        pause();
        cells = names()?;
        if cells.iter().any(|text| text.under(PLAYER_NAME_CELL)) {
            break;
        }
    }
    let Some(first) = cells.iter().find(|text| text.under(PLAYER_NAME_CELL)) else {
        return Ok(Pick::None);
    };
    let scroll = scroll_of(first)?;
    let max = match &scroll {
        Some(scroll) => bridge::ui_set_value(scroll, json!(0))?["max"]
            .as_f64()
            .unwrap_or(0.0),
        None => 0.0,
    };
    let mut distinct: Vec<(String, u64, f64, Element)> = Vec::new();
    let mut offset = 0.0;
    for _ in 0..SCOUT_SCROLLS {
        pause();
        let visible: Vec<Element> = names()?
            .into_iter()
            .filter(|text| is_player(text))
            .collect();
        // Two matching rows visible simultaneously at different paths are distinct players even
        // when they share the exact same name and `<link="0">`.
        if visible.len() > 1 {
            let mut same_view = Vec::new();
            for link in &visible {
                let Some(label) = plain(link) else { continue };
                let id = link.text.as_deref().and_then(first_link).unwrap_or(0);
                if !same_view
                    .iter()
                    .any(|(_, other_id, other_path): &(String, u64, String)| {
                        (id != 0 && *other_id == id) || other_path == &link.path
                    })
                {
                    same_view.push((label, id, link.path.clone()));
                }
            }
            if same_view.len() > 1 {
                let whole: Vec<usize> = (0..same_view.len())
                    .filter(|&i| words(&same_view[i].0) == words(name))
                    .collect();
                if whole.len() != 1 {
                    return Ok(Pick::Ambiguous(
                        same_view
                            .into_iter()
                            .map(|(label, id, _)| (label, id))
                            .collect(),
                    ));
                }
            }
        }
        for link in visible {
            let Some(label) = plain(&link) else { continue };
            let id = link.text.as_deref().and_then(first_link).unwrap_or(0);
            let seen = distinct.iter().any(|(other, other_id, _, _)| {
                if id != 0 && *other_id != 0 {
                    *other_id == id
                } else {
                    words(other) == words(&label)
                }
            });
            if !seen {
                distinct.push((label, id, offset, link));
            }
        }
        let Some(scroll) = &scroll else { break };
        if offset >= max {
            break;
        }
        offset = (offset + SCROLL_STEP).min(max);
        bridge::ui_set_value(scroll, json!(offset))?;
    }
    let whole: Vec<usize> = (0..distinct.len())
        .filter(|&at| words(&distinct[at].0) == words(name))
        .collect();
    let chosen = match (distinct.len(), whole.as_slice()) {
        (0, _) => return Ok(Pick::None),
        (1, _) => 0,
        (_, [only]) => *only,
        _ => {
            return Ok(Pick::Ambiguous(
                distinct
                    .into_iter()
                    .map(|(label, id, _, _)| (label, id))
                    .collect(),
            ));
        }
    };
    let (label, _, win_offset, el) = distinct.swap_remove(chosen);
    if let Some(scroll) = &scroll
        && (win_offset - offset).abs() > f64::EPSILON
    {
        bridge::ui_set_value(scroll, json!(win_offset))?;
        pause();
        if let Some(refreshed) = names()?.into_iter().find(|text| {
            text.under(PLAYER_NAME_CELL) && plain(text).is_some_and(|l| words(&l) == words(&label))
        }) {
            return Ok(Pick::One(refreshed));
        }
    }
    Ok(Pick::One(el))
}

/// The name link that is `name` in the player table on screen (the filtered database or the
/// squad), scrolling the table: it binds only the rows in view.
fn table_link(name: &str) -> Result<Option<Element>, ToolError> {
    Ok(match table_pick(name, None)? {
        Pick::One(link) => Some(link),
        Pick::None | Pick::Ambiguous(_) => None,
    })
}

/// The report's attribute sections, positions, roles and the profile beside them.
pub(crate) fn parse_player(texts: &[Element]) -> Value {
    let in_row = |text: &Element| ATTRIBUTE_ROWS.iter().any(|row| text.under(row));
    let mut sections: Vec<Value> = Vec::new();
    let mut section: Option<String> = None;
    let mut attributes: Vec<Value> = Vec::new();
    let mut label: Option<String> = None;
    for text in texts {
        let Some(content) = plain(text) else { continue };
        if in_row(text) && named(text, "text") {
            label = Some(content);
        } else if in_row(text) && ATTRIBUTE_VALUES.iter().any(|value| named(text, value)) {
            if let Some(name) = label.take() {
                let value = content.parse::<u32>().map_or(json!(content), |n| json!(n));
                attributes.push(json!({ "name": name, "value": value }));
            }
        } else if text.name.is_none() && text.under(ATTRIBUTE_SECTIONS) {
            if !attributes.is_empty() {
                sections.push(json!({ "section": section, "attributes": attributes }));
                attributes = Vec::new();
            }
            section = Some(content);
        }
    }
    if !attributes.is_empty() {
        sections.push(json!({ "section": section, "attributes": attributes }));
    }
    let all = |name: &str| -> Vec<String> {
        texts
            .iter()
            .filter(|text| named(text, name))
            .filter_map(plain)
            .collect()
    };
    let roles: Vec<String> = texts
        .iter()
        .filter(|text| text.under(ROLE_TABLE) && text.name.is_none())
        .filter_map(plain)
        .collect();
    // A foot's rating is the first text after its label.
    let after = |name: &str| {
        texts
            .iter()
            .skip_while(|text| !named(text, name))
            .skip(1)
            .find_map(plain)
    };
    json!({
        "positions": all("player-pos-text"),
        "roles": roles,
        "attributes": sections,
        "left_foot": after("LeftFootText"),
        "right_foot": after("RightFootText"),
        "height": first_named(texts, "PersonHeightText"),
        "reputation": first_named(texts, "PlayerReputationText"),
        "personality": first_named(texts, "PlayerPersonalityText"),
        "traits": all("TraitsText"),
    })
}

fn required_name(arguments: &Value) -> Result<String, ToolError> {
    arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            ToolError::invalid(
                "name is required",
                "Pass the player's name as the game shows it, for example from game_recruitment_read.",
            )
        })
}

/// The `game_player_read` tool: open a player's report by name and read it.
pub fn player_read(arguments: &Value) -> ToolResult {
    let name = required_name(arguments)?;
    let shown_name = open_player(&name)?;
    let block = wait_for("player", "the player's attributes showing", || {
        element_named(ATTRIBUTES_BLOCK)
    })?;
    let mut player = parse_player(&texts_under(&block.path)?);
    player["name"] = json!(shown_name);
    player["next_step"] = json!("Call game_transfer_offer with this name to bid for the player.");
    Ok(player)
}

// ---- the speak-to cards: a transfer offer and a contract negotiation ----

/// The terms of an offer or a contract: each label with the values shown under it.
pub(crate) fn parse_terms(texts: &[Element]) -> Vec<Value> {
    let mut terms: Vec<Value> = Vec::new();
    for text in texts {
        let Some(content) = plain(text) else { continue };
        if named(text, TERM_LABEL) && text.under(TERM_LABEL_FRAME) {
            terms.push(json!({ "label": content, "values": [] }));
        } else if TERM_VALUE_FRAMES
            .iter()
            .any(|frame| under_prefix(text, frame))
            && let Some(values) = terms
                .last_mut()
                .and_then(|term| term["values"].as_array_mut())
        {
            values.push(json!(content));
        }
    }
    terms
}

fn action_texts(texts: &[Element]) -> Vec<&Element> {
    texts
        .iter()
        .filter(|text| {
            named(text, "text")
                && text.under(ACTION_FRAME)
                && text.under(ACTION_BUTTON)
                && !text.under(BOARD_ACTIONS)
                && plain(text).is_some()
        })
        .collect()
}

/// The button that leaves a card once it has answered: a response button without a title frame.
pub(crate) fn exit_text(texts: &[Element]) -> Option<&Element> {
    texts.iter().find(|text| {
        text.under(RESPONSE_BUTTONS)
            && text.under(ACTION_BUTTON)
            && !text.under(ACTION_FRAME)
            && plain(text).is_some()
    })
}

/// The parts both cards share: who speaks, what they say, and the actions in screen order.
pub(crate) fn parse_card(texts: &[Element]) -> Value {
    let says: Vec<String> = texts
        .iter()
        .filter(|text| text.under(BUBBLE))
        .filter_map(plain)
        .collect();
    let action_els = action_texts(texts);
    let actions: Vec<String> = action_els.iter().copied().filter_map(plain).collect();
    let action_states: Vec<Value> = action_els
        .iter()
        .copied()
        .filter_map(|el| {
            plain(el).map(|label| {
                json!({
                    "label": label,
                    "enabled": el.enabled,
                })
            })
        })
        .collect();
    let can_propose = action_states
        .first()
        .and_then(|s| s["enabled"].as_bool())
        .unwrap_or(false);
    json!({
        "speaker": first_named(texts, SENDER_NAME),
        "role": first_named(texts, SENDER_JOB),
        "says": says,
        "actions": actions,
        "action_states": action_states,
        "can_propose": can_propose,
        "terms": parse_terms(texts),
    })
}

/// Rows whose label's element name starts with `Text` ("TextClub"): each value is the next text.
fn labelled_rows(texts: &[Element]) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut label: Option<String> = None;
    for text in texts {
        let Some(content) = plain(text) else { continue };
        if text
            .name
            .as_deref()
            .is_some_and(|name| name.starts_with("Text"))
        {
            label = Some(content);
        } else if let Some(label) = label.take() {
            rows.push(json!({ "label": label, "value": content }));
        }
    }
    rows
}

/// The budgets tile: each label with the amount after it ("Transferência" … "1,03M €").
pub(crate) fn parse_budgets(texts: &[Element]) -> Vec<Value> {
    let mut budgets = Vec::new();
    let mut label: Option<String> = None;
    for content in texts.iter().filter_map(plain) {
        match parse_money(&content) {
            Some(euros) => {
                if let Some(label) = label.take() {
                    budgets.push(json!({ "label": label, "available": content, "euros": euros }));
                }
            }
            None => {
                label.get_or_insert(content);
            }
        }
    }
    budgets
}

/// The transfer offer card.
pub(crate) fn parse_offer(texts: &[Element]) -> Value {
    let mut offer = parse_card(texts);
    let under = |anchor: &str| -> Vec<Element> {
        texts
            .iter()
            .filter(|text| text.under(anchor))
            .cloned()
            .collect()
    };
    let cost = |name: &str| {
        first_named(texts, name).map(|text| json!({ "text": text, "euros": parse_money(&text) }))
    };
    offer["player"] = json!(
        first_named(texts, OFFER_PLAYER)
            .map(|player| player.trim_matches(|c| c == '(' || c == ')').to_string())
    );
    offer["club"] = json!(first_named(texts, OFFER_CLUB));
    offer["transfer_cost"] = json!(cost(TRANSFER_COST));
    offer["total_cost"] = json!(cost(TOTAL_COST));
    offer["budgets"] = json!(parse_budgets(&under(BUDGETS)));
    offer["transfer_status"] = json!(first_named(texts, TRANSFER_STATUS));
    offer["player_info"] = json!(labelled_rows(&under(PLAYER_INFO)));
    offer["considerations"] = json!(
        under(CONSIDERATIONS)
            .iter()
            .filter_map(plain)
            .collect::<Vec<_>>()
    );
    offer
}

/// The contract negotiation card.
pub(crate) fn parse_contract(texts: &[Element]) -> Value {
    let mut contract = parse_card(texts);
    let mut staff = serde_json::Map::new();
    for (key, department) in STAFF_DEPARTMENTS {
        let count = first_named(texts, &format!("{department}StaffCount"));
        let max = first_named(texts, &format!("{department}StaffMax"));
        if let (Some(count), Some(max)) = (count, max) {
            staff.insert(key.into(), json!(format!("{count}/{max}")));
        }
    }
    contract["staff"] = Value::Object(staff);
    contract
}

/// The document a card draws in: the one holding an element only that card draws.
fn card_root(panel: &str, anchor: &str) -> Result<String, ToolError> {
    let anchor = element_named(anchor)?
        .ok_or_else(|| not_confirmed(panel, format!("the {panel} screen shows no {anchor}")))?;
    Ok(anchor.path.split('/').take(2).collect::<Vec<_>>().join("/"))
}

fn card_texts(root: &str) -> Result<Vec<Element>, ToolError> {
    texts_under(root)
}

/// Set a card's first money field (an offer's fee, a contract's wage) and confirm it by reading
/// back with [`shows_set`] against the amounts shown before, so a stale amount already within the
/// rounding margin never passes as the new value (#69).
fn set_money(root: &str, euros: i64) -> Result<Value, ToolError> {
    let field = find(json!({ "type": MONEY_FIELD, "under": root }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("money", "the card shows no money field"))?;
    let frame = parent(parent(&field.path)).to_string();
    let amounts = |texts: &[Element]| -> Vec<i64> {
        texts
            .iter()
            .filter_map(plain)
            .filter_map(|text| parse_money(&text))
            .collect()
    };
    let before = amounts(&texts_under(&frame)?);
    bridge::ui_set_value(&field.path, json!(euros))?;
    let shows = wait_for("money", "the amount showing on the card", || {
        Ok(texts_under(&frame)?
            .iter()
            .filter_map(plain)
            .find(|text| parse_money(text).is_some_and(|amount| shows_set(amount, euros, &before))))
    })?;
    Ok(json!({ "euros": euros, "shows": shows }))
}

/// Whether a shown amount is the one set: the card rounds ("1,9M €"), so within 5%.
pub(crate) fn close_to(shown: i64, set: i64) -> bool {
    (shown - set).abs() * 20 <= set.abs().max(1)
}

/// Whether a shown amount is the one just set over `before`, the amounts that showed until then:
/// the exact amount, or one within the rounding that was not showing already. An old amount within
/// 5% of the new one ("48 000 €" under a wage of 50 000 €) would otherwise read as the change.
pub(crate) fn shows_set(shown: i64, set: i64, before: &[i64]) -> bool {
    shown == set || (close_to(shown, set) && !before.contains(&shown))
}

/// Press a card's `n`th action (screen order) and return its label.
fn press_action(root: &str, n: usize) -> Result<String, ToolError> {
    let texts = card_texts(root)?;
    let actions = action_texts(&texts);
    let action = actions.get(n).ok_or_else(|| {
        not_confirmed(
            "action",
            format!("the card shows {} actions, not {}", actions.len(), n + 1),
        )
    })?;
    let label = plain(action).unwrap_or_default();
    press(action)?;
    Ok(label)
}

/// A card that did not answer in time after its main action was pressed: the offer or the terms
/// went out all the same, so saying so keeps the caller from sending them twice.
fn already_sent(error: ToolError) -> ToolError {
    let mut details = error
        .details
        .as_deref()
        .cloned()
        .unwrap_or_else(|| json!({}));
    details["submitted"] = json!(true);
    let mut error = error
        .next("The action was sent: wait for the answer in the inbox (game_advance, then game_inbox_list) instead of sending it again.")
        .with_details(details);
    error.retryable = false;
    error
}

/// How a card answered its main action.
pub(crate) enum Answer {
    /// It answered and was left by its exit, or it closed by itself.
    Closed,
    /// It answered and moved to its next stage, with these actions and no exit: a player's agent
    /// takes the promises ("Finalizar Promessas") before the contract ("Negociar Contrato").
    Stage(Vec<String>),
}

/// After a card's main action: accept a confirmation if one opens, wait for the card to answer
/// (a new bubble and either its exit or a new set of actions) or close, then leave by the exit.
/// Returns the dialog answered, what the card said and how it answered.
fn await_answer(
    panel: &str,
    root: &str,
    before: &Value,
) -> Result<(Option<Value>, Value, Answer), ToolError> {
    let mut dialog = None;
    let answered = wait_tries(panel, "the card answering", ANSWER_TRIES, || {
        if dialog.is_none() && panel_open(CONFIRM_DIALOG)? {
            dialog = Some(answer_dialog(true)?);
            return Ok(None);
        }
        if !panel_open(panel)? {
            return Ok(Some((None, json!([]), Vec::new())));
        }
        Ok(card_answer(&card_texts(root)?, before))
    })
    .map_err(already_sent)?;
    let (exit, says, actions) = answered;
    if let Some(exit) = exit {
        press(&exit)?;
        wait_for_panel_closed(panel, panel)?;
        return Ok((dialog, says, Answer::Closed));
    }
    let answer = if actions.is_empty() {
        Answer::Closed
    } else {
        Answer::Stage(actions)
    };
    Ok((dialog, says, answer))
}

/// Whether a card has answered since `before`: a new bubble, then either its exit (to press) or a
/// new set of actions. Returns the exit, what it said and its actions (empty with an exit).
pub(crate) fn card_answer(
    texts: &[Element],
    before: &Value,
) -> Option<(Option<Element>, Value, Vec<String>)> {
    let card = parse_card(texts);
    let says = card["says"].clone();
    if !(says.as_array().is_some_and(|says| !says.is_empty()) && says != before["says"]) {
        return None;
    }
    if let Some(exit) = exit_text(texts) {
        return Some((Some(exit.clone()), says, Vec::new()));
    }
    let actions: Vec<String> = card["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|action| action.as_str().map(str::to_string))
        .collect();
    let moved = !actions.is_empty() && json!(actions) != before["actions"];
    moved.then_some((None, says, actions))
}

/// Leave a card with the title bar's back button, which sends nothing.
fn leave_card(panel: &str) -> Result<(), ToolError> {
    let back = element_named(BACK_BUTTON)?
        .ok_or_else(|| not_confirmed(panel, "the title bar shows no back button"))?;
    press(&back)?;
    wait_for_panel_closed(panel, panel)
}

/// Close an open dropdown menu. The tab that opened it only ever shows it again, so the title
/// bar's back button closes it, leaving the player report as well.
fn close_menu(panel: &str) -> Result<(), ToolError> {
    let back = element_named(BACK_BUTTON)?
        .ok_or_else(|| not_confirmed(panel, "the title bar shows no back button"))?;
    press(&back)?;
    wait_for(panel, "the menu closing", || {
        let open = match element_named(MENU)? {
            Some(menu) => texts_under(&menu.path)?
                .iter()
                .any(|text| text.under(MENU_ACTION)),
            None => false,
        };
        Ok((!open).then_some(()))
    })
}

/// Open the transfer offer card for `name` through the player report's transfer menu; returns the
/// menu entry pressed.
fn open_offer(name: &str, entry: Option<&str>) -> Result<String, ToolError> {
    open_player(name)?;
    let tab = shown_labelled(json!({ "type": "SIText" }), &[TRANSFER_TAB])?
        .into_iter()
        .find(|text| text.under(SECONDARY_TABS))
        .ok_or_else(|| not_confirmed("offer", "the player report shows no transfer tab"))?;
    press(&tab)?;
    let entries = wait_for("offer", "the transfer menu opening", || {
        let Some(menu) = element_named(MENU)? else {
            return Ok(None);
        };
        let entries: Vec<Element> = texts_under(&menu.path)?
            .into_iter()
            .filter(|text| {
                (text.under(MENU_ACTION) || text.name.as_deref() == Some("NavEntry"))
                    && plain(text).is_some()
            })
            .collect();
        Ok((!entries.is_empty()).then_some(entries))
    })?;
    let labels: Vec<String> = entries.iter().filter_map(plain).collect();
    let chosen = match entry {
        Some(want) => position(&labels, want),
        None => OFFER_ENTRIES
            .iter()
            .find_map(|wanted| entry_position(&labels, wanted)),
    };
    let Some(chosen) = chosen else {
        // Read before close_menu: the back button leaves the player report as well.
        let live_withdraw = subtab_action_label("PersonWithdrawPlayerTransferOffer");
        close_menu("offer")?;
        let live_withdraw = live_withdraw?;
        // While an offer is out the menu lists withdrawing it in place of making one.
        let offer_out = labels.iter().any(|label| {
            live_withdraw
                .as_deref()
                .is_some_and(|want| crate::game::labels::is_label(label, &[want]))
                || crate::game::labels::is_label(label, &player_actions::WITHDRAW_ENTRY)
        });
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!(
                "the transfer menu holds no {:?}",
                entry.unwrap_or("offer entry")
            ),
            if offer_out {
                "An offer for this player is already out: read it with game_transfer_activity_read, or withdraw it with game_transfer_offer_withdraw before making another."
            } else {
                "Pass entry with one of the menu's entries."
            },
        )
        .with_details(json!({ "entries": labels })));
    };
    press(&entries[chosen])?;
    wait_for_panel("offer", OFFER_TOOL)?;
    // A transfer offer shows its costs; a card left as a loan offer shows the loan terms instead.
    wait_for("offer", "the offer's costs or loan terms showing", || {
        Ok(element_named(TOTAL_COST)?.or(element_named(offer_terms::LOAN_FRAME)?))
    })?;
    Ok(labels[chosen].clone())
}

fn offer_root() -> Result<String, ToolError> {
    match element_named(TOTAL_COST)? {
        Some(_) => card_root(OFFER_TOOL, TOTAL_COST),
        None => card_root(OFFER_TOOL, offer_terms::LOAN_FRAME),
    }
}

/// The refusal for a loan the card does not allow: the game disables its loan button (outside
/// the transfer window, live 2026-12-02) and says why among the card's considerations ("O Houston
/// não pode receber jogadores por empréstimo fora do período de transferências").
fn loan_refused(button: &Element, offer: &Value) -> Option<ToolError> {
    if button.enabled {
        return None;
    }
    Some(
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the offer card has its loan offer disabled; nothing was sent",
            "Read considerations for the game's reason; a loan can be offered once the game allows it, for example in the transfer window.",
        )
        .with_details(json!({
            "player": offer["player"],
            "club": offer["club"],
            "considerations": offer["considerations"],
        })),
    )
}

/// What [`shape_transfer`] set on the card, each as read back.
struct Shaped {
    used_suggestion: Option<String>,
    fee_set: Option<Value>,
    terms_set: Vec<Value>,
}

/// Shape the open transfer offer: the director's suggestion or a fee, then the requested fees and
/// clauses.
fn shape_transfer(
    root: &str,
    fee: Option<i64>,
    suggestion: bool,
    requests: &[offer_terms::TermRequest],
) -> Result<Shaped, ToolError> {
    let used_suggestion = if suggestion {
        // The card keeps the terms it last showed: once the suggestion is in them (an earlier
        // read pressed it), the card drops its third action.
        if action_texts(&card_texts(root)?).len() == SUGGESTION_ACTION {
            Some(SUGGESTION_IN_PLACE.to_string())
        } else {
            let label = press_action(root, SUGGESTION_ACTION)?;
            pause();
            Some(label)
        }
    } else {
        None
    };
    let fee_set = match fee {
        Some(fee) => Some(set_money(root, fee)?),
        None => None,
    };
    let mut terms_set = Vec::new();
    for request in requests {
        let mut set = offer_terms::apply(request)?;
        set["section"] = json!(request.section.key());
        terms_set.push(set);
    }
    Ok(Shaped {
        used_suggestion,
        fee_set,
        terms_set,
    })
}

/// Undo this call's edits to the card and leave it. Returns the Undo presses.
fn undo_and_leave(before: &Value) -> Result<u32, ToolError> {
    let undone = offer_terms::restore(before);
    let left = leave_card(OFFER_TOOL);
    let undone = undone?;
    left?;
    Ok(undone)
}

/// The error to report when shaping failed: `error`, unless undoing the edits failed too, which
/// comes first since the card then still holds them.
fn abandon(before: &Value, error: ToolError) -> ToolError {
    match undo_and_leave(before) {
        Ok(_) => error,
        Err(undo) => {
            let mut details = undo
                .details
                .as_deref()
                .cloned()
                .unwrap_or_else(|| json!({}));
            details["cause"] = json!(error.message);
            undo.with_details(details)
        }
    }
}

/// The refusal for an offer card the game has locked.
fn locked_card() -> ToolError {
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        "the offer card cannot be edited, so no offer was sent",
        "Read the card with apply: false: it opened this way after an offer for the player was withdrawn, and the game then takes no new offer on it.",
    )
}

/// Switch a card that opened as a loan offer back to a transfer offer.
fn switch_to_transfer(root: &str) -> Result<(), ToolError> {
    let button = shown(json!({ "name": TRANSFER_BUTTON, "under": root }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("offer", "the offer card shows no transfer button"))?;
    if !button.enabled {
        return Err(locked_card());
    }
    press(&button)?;
    wait_for(OFFER_TOOL, "the transfer terms showing", || {
        element_named(TOTAL_COST)
    })?;
    pause();
    Ok(())
}

/// Switch the open card to a loan offer, unless the game disables its loan button.
fn switch_to_loan(root: &str, advice: &Value) -> Result<(), ToolError> {
    let button = shown(json!({ "name": LOAN_BUTTON, "under": root }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("offer", "the offer card shows no loan button"))?;
    if let Some(refusal) = loan_refused(&button, advice) {
        return Err(refusal);
    }
    press(&button)?;
    wait_for(OFFER_TOOL, "the loan terms showing", || {
        Ok(element_named(offer_terms::LOAN_FRAME)?.map(|_| ()))
    })?;
    pause();
    Ok(())
}

/// The offer on the open card, a transfer or a loan: shape it, then submit it or undo the edits.
/// A loan's switch is one of the edits, so a loan preview leaves the card as it opened.
#[allow(clippy::too_many_arguments)]
fn offer_with_terms(
    root: &str,
    menu_entry: String,
    advice: &Value,
    fee: Option<i64>,
    suggestion: bool,
    submit: bool,
    requests: &[offer_terms::TermRequest],
    loan: bool,
) -> ToolResult {
    let before = offer_terms::snapshot()?;
    // The card keeps its offer type between visits, like its terms; the switch is one more edit.
    let opened_as_loan = before["texts"]["loan"].is_array();
    let switched = match (loan, opened_as_loan) {
        (true, false) => switch_to_loan(root, advice),
        (false, true) => switch_to_transfer(root),
        _ => Ok(()),
    };
    if let Err(error) = switched {
        return Err(abandon(&before, error));
    }
    let sections: &[offer_terms::Section] = if loan {
        &offer_terms::Section::LOAN
    } else {
        &offer_terms::Section::TRANSFER
    };
    let types = match offer_terms::types(sections) {
        Ok(types) => types,
        Err(error) => return Err(abandon(&before, error)),
    };
    if let Err(error) = offer_terms::validate(requests, &types) {
        return Err(abandon(&before, error));
    }
    let editable = if loan {
        offer_terms::loan_editable()
    } else {
        Ok(offer_terms::editable(&types))
    };
    match editable {
        // Its only action leaves the card; pressing it would report an offer that was never made.
        Ok(false) if submit => return Err(abandon(&before, locked_card())),
        Ok(_) => {}
        Err(error) => return Err(abandon(&before, error)),
    }
    let shaped = match shape_transfer(root, fee, suggestion, requests) {
        Ok(shaped) => shaped,
        Err(error) => return Err(abandon(&before, error)),
    };
    pause();
    let read = offer_terms::read_all(sections).and_then(|read| Ok((read, card_texts(root)?)));
    let (read, offer) = match read {
        Ok((read, texts)) => (read, parse_offer(&texts)),
        Err(error) => return Err(abandon(&before, error)),
    };
    let mut reply = json!({
        "player": offer["player"],
        "club": offer["club"],
        "menu_entry": menu_entry,
        "kind": if loan { "loan" } else { "transfer" },
        "director_advice": advice["says"],
        "used_suggestion": shaped.used_suggestion,
        "fee": shaped.fee_set,
        "terms": offer["terms"],
        "terms_set": shaped.terms_set,
        "transfer_cost": offer["transfer_cost"],
        "total_cost": offer["total_cost"],
        "budgets": offer["budgets"],
        "transfer_status": offer["transfer_status"],
        "player_info": offer["player_info"],
        "considerations": offer["considerations"],
    });
    for section in sections {
        reply[section.key()] = read[section.key()].clone();
        if *section != offer_terms::Section::LoanTerms {
            reply[section.types_key()] = types[section.key()].clone();
        }
    }
    if !submit {
        let undone = undo_and_leave(&before)?;
        reply["submitted"] = json!(false);
        reply["undone"] = json!(undone);
        reply["next_step"] = json!(
            "Nothing was sent, and the card's terms were undone to what they were. Call again with apply: true to make this offer."
        );
        return Ok(reply);
    }
    let pressed = press_action(root, 0)?;
    let (dialog, says, _) = await_answer(OFFER_TOOL, root, &offer)?;
    reply["submitted"] = json!(true);
    reply["pressed"] = json!(pressed);
    reply["dialog"] = json!(dialog);
    reply["response"] = says;
    reply["next_step"] = json!(
        "game_transfer_activity_read shows the offer as sent. The club answers over the next days: \
         call game_advance, then read its reply with game_inbox_list."
    );
    Ok(reply)
}

/// The `game_transfer_offer` tool: open a player's transfer offer, shape it and submit it.
pub fn transfer_offer(arguments: &Value) -> ToolResult {
    let name = required_name(arguments)?;
    let fee = arguments.get("fee").and_then(Value::as_i64);
    let suggestion = arguments
        .get("use_suggestion")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let loan = match arguments.get("kind").and_then(Value::as_str) {
        None | Some("transfer") => false,
        Some("loan") => true,
        Some(other) => {
            return Err(ToolError::invalid(
                format!("kind {other:?} is not transfer or loan"),
                "Pass kind transfer or loan.",
            ));
        }
    };
    let submit = arguments
        .get("submit")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if fee.is_some() && suggestion {
        return Err(ToolError::invalid(
            "fee and use_suggestion exclude each other",
            "Pass a fee, or use_suggestion to take the director of football's terms.",
        ));
    }
    if loan && fee.is_some() {
        // A loan's first money term is a monthly fee, not a transfer fee.
        return Err(ToolError::invalid(
            "fee is a transfer fee and a loan has none",
            "Leave fee out for a loan, or pass use_suggestion; read the loan terms with apply: false.",
        ));
    }
    if fee.is_some_and(|fee| fee < 0) {
        return Err(ToolError::invalid(
            "fee must not be negative",
            "Pass the fee in euros.",
        ));
    }
    let entry = arguments.get("entry").and_then(Value::as_str);
    let (sections, other): (&[offer_terms::Section], &[&str]) = if loan {
        (&offer_terms::Section::LOAN, &["fees"])
    } else {
        (
            &offer_terms::Section::TRANSFER,
            &["loan_terms", "loan_options"],
        )
    };
    if let Some(key) = other
        .iter()
        .find(|key| arguments.get(**key).is_some_and(|value| !value.is_null()))
    {
        return Err(ToolError::invalid(
            format!(
                "{key} is set on a {} offer only",
                if loan { "transfer" } else { "loan" }
            ),
            "Leave it out, or pass the kind it belongs to.",
        ));
    }
    let requests = offer_terms::parse_requests(arguments, sections)?;

    let menu_entry = open_offer(&name, entry)?;
    let root = offer_root()?;
    let advice = parse_offer(&card_texts(&root)?);
    offer_with_terms(
        &root, menu_entry, &advice, fee, suggestion, submit, &requests, loan,
    )
}

/// Open a player's contract renewal from his report's "Contrato" menu, answering its
/// confirmation dialog if the game shows one, and wait for `ContractNegotiationTool`.
fn open_contract_renewal(
    name: &str,
    entry: Option<&str>,
) -> Result<(String, Option<Value>), ToolError> {
    open_player(name)?;
    let mut live_renewal = Vec::new();
    if entry.is_none() {
        if let Some(label) = subtab_action_label("PersonOfferContract")? {
            live_renewal.push(label);
        }
        if live_renewal.is_empty()
            && let Some(label) = subtab_action_label("PersonApproachToSign")?
        {
            live_renewal.push(label);
        }
    }
    let tab = shown_labelled(json!({ "type": "SIText" }), &[CONTRACT_TAB])?
        .into_iter()
        .find(|text| text.under(SECONDARY_TABS))
        .ok_or_else(|| not_confirmed(CONTRACT_TOOL, "the player report shows no contract tab"))?;
    press(&tab)?;
    let entries = wait_for(CONTRACT_TOOL, "the contract menu opening", || {
        let Some(menu) = element_named(MENU)? else {
            return Ok(None);
        };
        let entries: Vec<Element> = texts_under(&menu.path)?
            .into_iter()
            .filter(|text| {
                (text.under(MENU_ACTION) || text.name.as_deref() == Some("NavEntry"))
                    && plain(text).is_some()
            })
            .collect();
        Ok((!entries.is_empty()).then_some(entries))
    })?;
    let labels: Vec<String> = entries.iter().filter_map(plain).collect();
    let chosen = match entry {
        Some(want) => position(&labels, want),
        None => live_renewal
            .iter()
            .find_map(|wanted| entry_position(&labels, wanted))
            .or_else(|| {
                RENEWAL_ENTRIES
                    .iter()
                    .find_map(|wanted| entry_position(&labels, wanted))
            }),
    };
    let Some(chosen) = chosen else {
        close_menu(CONTRACT_TOOL)?;
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!(
                "the contract menu holds no {:?}",
                entry.unwrap_or("contract renewal entry")
            ),
            "Pass entry with one of the menu's entries.",
        )
        .with_details(json!({ "entries": labels })));
    };
    press(&entries[chosen])?;
    let opened_dialog = wait_for(
        CONTRACT_TOOL,
        "the contract negotiation or confirmation dialog opening",
        || {
            if panel_open(CONFIRM_DIALOG)? {
                return Ok(Some(true));
            }
            if panel_open(CONTRACT_TOOL)? {
                return Ok(Some(false));
            }
            Ok(None)
        },
    )?;
    let dialog = if opened_dialog {
        let answer = answer_dialog(true)?;
        wait_for_panel(CONTRACT_TOOL, CONTRACT_TOOL)?;
        Some(answer)
    } else {
        None
    };
    Ok((labels[chosen].clone(), dialog))
}

/// Rows whose notes warn that a term exceeds the board's maximum allowed cap (#132).
pub(crate) fn capped_term_rows(rows: Option<&Value>) -> Vec<Value> {
    let Some(items) = rows.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|row| {
            row.get("notes")
                .and_then(Value::as_array)
                .is_some_and(|notes| {
                    notes.iter().filter_map(Value::as_str).any(|note| {
                        let lower = note.to_lowercase();
                        lower.contains("exced")
                            || lower.contains("exceed")
                            || lower.contains("máximo")
                            || lower.contains("maximum")
                            || lower.contains("limite")
                            || lower.contains("limit")
                    })
                })
        })
        .map(|row| {
            json!({
                "index": row.get("index"),
                "occurrence": row.get("occurrence"),
                "term": row.get("term"),
                "value": row.get("value"),
                "removable": row.get("removable"),
                "notes": row.get("notes"),
            })
        })
        .collect()
}

/// A sign whose action the game greys out: seen live with only the wage changed, far below the ask
/// (3 000 € against 8 000 €, 10 000 € against 48 000 €), or when a term exceeds the board wage cap
/// (#132). Nothing was sent, and the edits made before it stay on the card, which has no Undo.
fn disabled_sign(error: ToolError, action: Option<&str>, reply: &Value) -> ToolError {
    if !error.message.contains("is disabled") {
        return error;
    }
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        format!(
            "the card's {:?} action is disabled, so nothing was sent",
            action.unwrap_or_default()
        ),
        "The game takes no proposal on these terms (e.g. a wage far below the ask or a term exceeding the board cap in details.capped_terms). The card has no Undo: read it, adjust or remove capped rows (by index/occurrence) or raise the wage, then sign again, or cancel.",
    )
    .with_details(json!({
        "wage": reply["wage"],
        "terms_set": reply["terms_set"],
        "action_states": reply["action_states"],
        "capped_terms": reply["capped_terms"],
    }))
}

/// A failed observation after sign is not permission to submit the same terms twice.
fn sign_sent(error: ToolError) -> ToolError {
    let mut error = already_sent(error).next(
        "Sign was pressed. Do not resubmit. Inspect the negotiation or the person's contract independently.",
    );
    if let Some(details) = error.details.as_deref_mut() {
        details["contract_verified"] = json!(false);
    }
    error
}

/// The `game_contract_negotiate` tool: read, shape, sign or cancel the open contract negotiation,
/// optionally opening a renewal from a player's report first.
pub fn contract_negotiate(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read");
    if !["read", "sign", "cancel"].contains(&action) {
        return Err(ToolError::invalid(
            format!("action {action:?} is not read, sign or cancel"),
            "Pass action read, sign or cancel.",
        ));
    }
    let wage = arguments.get("wage").and_then(Value::as_i64);
    let edits = contract_terms::parse_edits(arguments)?;
    if action == "cancel" && !edits.is_empty() {
        return Err(ToolError::invalid(
            "cancel takes no term edits",
            "Leave promises, bonuses, clauses, set_terms and remove_terms out to cancel, or pass action read or sign.",
        ));
    }
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let entry = arguments
        .get("entry")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|entry| !entry.is_empty());

    let mut opened_entry = None;
    let mut open_dialog = None;
    if !panel_open(CONTRACT_TOOL)? {
        if let Some(name) = player {
            let (chosen, dialog) = open_contract_renewal(name, entry)?;
            opened_entry = Some(chosen);
            open_dialog = dialog;
        } else {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "no contract negotiation is open",
                "Pass player to open a contract renewal from his report, or open a negotiation first via game_advice_apply or an accepted transfer offer.",
            ));
        }
    }
    let root = card_root(CONTRACT_TOOL, CONTRACT_TOOL)?;
    // Every edit is checked before the first one, the wage included, since the card has no Undo.
    if !edits.is_empty() {
        contract_terms::validate(&root, &edits)?;
    }
    let wage_set = match wage {
        Some(wage) => Some(set_money(&root, wage).map_err(|error| {
            error.next(
                "The card kept its wage: a contract type such as a minimum-wage contract fixes it. Read the terms, then sign without wage or cancel.",
            )
        })?),
        None => None,
    };
    let terms_set = if edits.is_empty() {
        None
    } else {
        Some(contract_terms::apply(&root, &edits).map_err(|error| {
            let mut details = error
                .details
                .as_deref()
                .cloned()
                .unwrap_or_else(|| json!({}));
            details["wage"] = json!(wage_set);
            error.with_details(details)
        })?)
    };
    pause();
    let before = parse_contract(&card_texts(&root)?);
    // A partial scan must not turn into a proposal. Reading and cancelling remain possible.
    let full = action == "read" && edits.is_empty() && wage.is_none();
    let rows = match contract_terms::read(&root, full) {
        Ok(rows) => rows,
        Err(error) if action == "sign" => return Err(error.next(
            "Sign was not pressed. Earlier edits may remain on the card. Read the terms again or cancel.",
        )),
        Err(error) => json!({ "rows": null, "error": error.message }),
    };
    let capped_terms = capped_term_rows(rows.get("rows"));
    let mut reply = json!({
        "person": before["speaker"],
        "job": before["role"],
        "says": before["says"],
        "actions": before["actions"],
        "action_states": before["action_states"],
        "can_propose": before["can_propose"],
        "capped_terms": capped_terms,
        "terms": before["terms"],
        "staff": before["staff"],
        "wage": wage_set,
        "term_rows": rows["rows"],
        "term_rows_error": rows.get("error"),
        "terms_set": terms_set,
        "opened_entry": opened_entry,
        "open_dialog": open_dialog,
    });
    for key in ["promise_types", "bonus_types", "clause_types"] {
        if let Some(types) = rows.get(key) {
            reply[key] = types.clone();
        }
    }
    let actions_list: Vec<String> = before["actions"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    match action {
        "sign" => {
            if is_exit_only(&actions_list) {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "the person will not negotiate: the contract card only offers to exit",
                    "Nothing was sent and the card is still open: read says in details, then call again with action cancel to close the card.",
                )
                .with_details(reply));
            }
            let was_promises = contract_terms::on_promises_stage(&root)?;
            let pressed = press_action(&root, 0)
                .map_err(|error| disabled_sign(error, before["actions"][0].as_str(), &reply))?;
            let (dialog, says, answer) =
                await_answer(CONTRACT_TOOL, &root, &before).map_err(sign_sent)?;
            reply["pressed"] = json!(pressed);
            reply["dialog"] = json!(dialog);
            // An answer that keeps two actions is a proposal answered on the same stage, unless
            // the promises gave way to the contract (its clause menu showing) without the
            // single "Negociar Contrato" step between them.
            let proposed = match &answer {
                Answer::Stage(actions) if actions.len() > 1 => {
                    !was_promises || contract_terms::on_promises_stage(&root).map_err(sign_sent)?
                }
                _ => false,
            };
            match answer {
                Answer::Closed => {
                    reply["outcome"] = json!({ "closed": true, "response": says });
                    reply["next_step"] = json!(
                        "Only the negotiation card closed. No signed contract was read back. Check the person's contract independently or look for a later inbox decision; do not resubmit on closure alone."
                    );
                }
                Answer::Stage(actions) if proposed => {
                    // Changed terms turn the main action into a proposal (Sugerir Termos): the
                    // person answers it and the card stays on the same stage, now offering to
                    // finalise the terms as they stand.
                    reply["outcome"] = json!({
                        "closed": false,
                        "stage_agreed": false,
                        "proposed": true,
                        "response": says,
                        "actions": actions,
                    });
                    reply["next_step"] = json!(
                        "The terms were proposed and the person answered (response); the card is still open on the same stage. Read it, then sign again to finalise the terms as they stand, change them first, or cancel."
                    );
                }
                Answer::Stage(actions) => {
                    // The promises are agreed; the card's one action opens the contract's terms,
                    // which are the caller's to read before agreeing them.
                    let mut opened = None;
                    if actions.len() == 1 {
                        let staged = parse_contract(&card_texts(&root).map_err(sign_sent)?);
                        opened = Some(press_action(&root, 0).map_err(sign_sent)?);
                        wait_tries(
                            CONTRACT_TOOL,
                            "the contract terms showing",
                            ANSWER_TRIES,
                            || {
                                let card = parse_contract(&card_texts(&root)?);
                                Ok((card["actions"] != staged["actions"]).then_some(()))
                            },
                        )
                        .map_err(sign_sent)?;
                    }
                    let now = parse_contract(&card_texts(&root).map_err(sign_sent)?);
                    reply["outcome"] = json!({
                        "closed": false,
                        "stage_agreed": true,
                        "response": says,
                        "opened": opened,
                    });
                    reply["next_terms"] = json!({
                        "says": now["says"],
                        "actions": now["actions"],
                        "terms": now["terms"],
                    });
                    reply["next_step"] = json!(
                        "That stage is agreed and the card shows its next terms (next_terms): call again with sign to agree them, wage to change the wage first, or cancel."
                    );
                }
            }
            // The negotiation UI can report a proposal, a stage transition or closure.
            // None is an independent read of the person's signed contract.
            reply["outcome"]["verification_scope"] = json!("negotiation_card_only");
            reply["outcome"]["contract_verified"] = json!(false);
        }
        "cancel" => {
            let (pressed, dialog) = if is_exit_only(&actions_list) {
                let pressed = if actions_list.len() == 1 {
                    press_action(&root, 0)?
                } else {
                    let texts = card_texts(&root)?;
                    let exit = exit_text(&texts).ok_or_else(|| {
                        not_confirmed("contract", "the card shows no exit action")
                    })?;
                    let label = plain(exit).unwrap_or_default();
                    press(exit)?;
                    label
                };
                let dialog = if panel_opens(CONFIRM_DIALOG, 2)? {
                    Some(answer_dialog(true)?)
                } else {
                    None
                };
                wait_for_panel_closed("contract", CONTRACT_TOOL)?;
                (pressed, dialog.unwrap_or(Value::Null))
            } else {
                let pressed = press_action(&root, 1)?;
                let dialog = answer_dialog(true)?;
                wait_for_panel_closed("contract", CONTRACT_TOOL)?;
                (pressed, dialog)
            };
            reply["pressed"] = json!(pressed);
            reply["dialog"] = dialog;
            reply["outcome"] = json!({ "closed": true, "cancelled": true });
            reply["next_step"] = json!("The negotiation is over.");
        }
        _ if rows["rows"].is_null() => {
            reply["next_step"] = json!(
                "The contract rows could not be read. Inspect term_rows_error and read the card again before offering terms."
            );
        }
        _ => {
            reply["next_step"] = json!(
                "Call again with action sign to agree these terms or cancel to walk away; first, wage changes the wage, set_terms a row's amount or option, promises, bonuses and clauses add rows from promise_types, bonus_types and clause_types, and remove_terms drops removable rows."
            );
        }
    }
    Ok(reply)
}

mod contract_terms;
mod offer_terms;
mod offer_to_clubs;
mod selling;
mod trade;
pub use offer_to_clubs::offer_to_clubs;
pub use selling::transfer_status;
pub(crate) use trade::TRADE_TOOL;
pub use trade::trade_offer;

#[cfg(test)]
mod tests;
