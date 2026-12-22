//! Live club screens composed in Rust on the UI bridge primitives (ADR 0011): club vision and
//! board objectives (`ClubVisionCard`).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::labels::{contains_label, is_label, localized};
use crate::game::secondary_tabs::open_by_event;
use crate::game::ui::{
    Element, LIST_STEP, LIST_VIEWS, MENU_TRIES, MODAL_TRIES, READ_BACK_TRIES, common_prefix, find,
    matches_any, more_tab, nav_entry, not_confirmed, panel_closes, panel_open, panel_opens, parent,
    pause, plain, poll_for, press, read_until, scan_list, shared_segments, shown, wait_for,
    wait_for_panel,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const CLUB_SCREEN: &str = "ClubScreen";
const CLUB_VISION_CARD: &str = "ClubVisionCard";
const BUDGET_DIALOG: &str = "ClubBudgetAdjustmentDialog";
const ACTIONS_PANEL: &str = "HumanActionsControlPanelBlock";
const SQUAD_SCREEN: &str = "SquadScreen";
const SQUAD_ATMOSPHERE_CARD: &str = "SquadAtmosphereCard";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const MENU: &str = "FloatingElement";
const VISION_LABELS: [&str; 2] = ["visão do clube", "club vision"];
const DYNAMICS_LABELS: [&str; 2] = ["dinâmica", "dynamics"];
const OVERVIEW_LABELS: [&str; 2] = ["visão geral", "overview"];
/// The USS class on the budget tile's `action-icon`. The tile's name is built from game data and
/// has no label id ("Transfer/Wage Budget" in English), so the icon tells the tiles apart.
const BUDGET_TILE_ICON: &str = "game-concepts-transfer_large";
/// The USS class on the responsibilities tile's `action-icon` (the game's own spelling).
const RESP_TILE_ICON: &str = "game-concepts-responsibilites_large";
const MAKE_BOARD_REQUEST_BUTTON: &str = "MakeBoardRequestButton";
const CHILD_DROPDOWN: &str = "ChildDropdown";
pub(crate) const MODAL_DIALOG: &str = "GenericModalDialog";

fn is_vision_label(label: &str) -> bool {
    is_label(label, &VISION_LABELS)
}

/// Ensure `ClubVisionCard` is open, navigating via `ClubScreen` -> "Visão do Clube" ->
/// "Visão do Clube" (`NavEntry`) when needed.
fn open_club_vision() -> Result<String, ToolError> {
    if !open_by_event(CLUB_SCREEN, CLUB_VISION_CARD)? {
        if !panel_open(CLUB_SCREEN)? {
            bridge::open_tab(Some(CLUB_SCREEN))?;
            wait_for_panel(CLUB_VISION_CARD, CLUB_SCREEN)?;
            pause();
        }
        let tab = wait_for(CLUB_VISION_CARD, "the Club Vision tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS) && plain(el).as_deref().is_some_and(is_vision_label)
                }))
        })?;
        press(&tab)?;
        let entry = wait_for(CLUB_VISION_CARD, "the Club Vision menu opening", || {
            let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
                return Ok(None);
            };
            Ok(
                shown(json!({"type": "SIText", "under": menu.path, "limit": 30}))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el).as_deref().is_some_and(is_vision_label)
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(CLUB_VISION_CARD, CLUB_VISION_CARD)?;
        pause();
    }
    find(json!({"name": CLUB_VISION_CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                CLUB_VISION_CARD,
                "ClubVisionCard is open but no element carries its name",
            )
        })
}

/// Parse the text elements of `ClubVisionCard` into board rating, culture, objectives and
/// highlights.
pub(crate) fn parse_club_vision(texts: &[(Option<String>, String)]) -> Value {
    let mut board_grade: Option<String> = None;
    let mut grades_text: Vec<String> = Vec::new();
    let mut culture: Vec<String> = Vec::new();
    let mut objectives: Vec<Value> = Vec::new();
    let mut highlights: Vec<String> = Vec::new();

    let mut in_highlights = false;
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        if contains_label(text, &["maiores destaques", "highlights"]) {
            in_highlights = true;
            i += 1;
            continue;
        }
        if in_highlights
            && contains_label(
                text,
                &["plano para 5 anos", "five year plan", "fazer pedido"],
            )
        {
            in_highlights = false;
        }

        match name.as_deref() {
            Some("grade-value") => {
                if board_grade.is_none() {
                    board_grade = Some(text.clone());
                }
            }
            Some("grade-text") => grades_text.push(text.clone()),
            Some("ClubVisionName") => {
                // Objectives are immediately followed by ImportanceText and ObjectiveProgressText.
                let next_imp = texts
                    .get(i + 1)
                    .filter(|(n, _)| n.as_deref() == Some("ImportanceText"))
                    .map(|(_, t)| t.clone());
                let next_prog = texts
                    .get(i + 2)
                    .filter(|(n, _)| n.as_deref() == Some("ObjectiveProgressText"))
                    .map(|(_, t)| t.clone());
                if next_imp.is_some() || next_prog.is_some() {
                    objectives.push(json!({
                        "objective": text,
                        "importance": next_imp,
                        "progress": next_prog,
                    }));
                    i += 1 + usize::from(next_imp.is_some()) + usize::from(next_prog.is_some());
                    continue;
                }
                culture.push(text.clone());
            }
            None if in_highlights => {
                highlights.push(text.clone());
            }
            _ => {}
        }
        i += 1;
    }

    json!({
        "board_grade": board_grade,
        "board_mood": grades_text.first().cloned(),
        "supporters_mood": grades_text.get(1).cloned(),
        "culture": culture,
        "objectives": objectives,
        "highlights": highlights,
    })
}

/// The `game_club_vision_read` tool: open `ClubVisionCard` and read the board's rating, club
/// culture, current objectives (with importance and progress) and board highlights/criticisms.
pub fn club_vision_read(_arguments: &Value) -> ToolResult {
    let card = open_club_vision()?;
    let raw = shown(json!({"type": "SIText", "under": card, "limit": 120}))?;
    let texts: Vec<(Option<String>, String)> = raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    Ok(parse_club_vision(&texts))
}

const CLUB_VISION_NEGOTIATION_CARD: &str = "ClubVisionNegotiationCard";

/// One parsed objective row on `ClubVisionNegotiationCard` with its optional remove button path.
#[derive(Debug, Clone)]
pub(crate) struct VisionNegotiationRow {
    pub index: usize,
    pub name: String,
    pub importance: Option<String>,
    pub remove_path: Option<String>,
}

/// One competition row on Stage 2 (`ClubVisionNegotiationExpectations`) of
/// `ClubVisionNegotiationCard`.
#[derive(Debug, Clone)]
pub(crate) struct VisionExpectationRow {
    pub competition: String,
    pub importance: Option<String>,
    pub options: Vec<(String, String)>,
}

/// Parse Stage 2 (`ClubVisionNegotiationExpectations`) of `ClubVisionNegotiationCard`:
/// per-competition expectation buttons and the live transfer/wage budget preview.
pub(crate) fn parse_vision_expectations(
    texts: &[Element],
    buttons: &[Element],
) -> (Vec<VisionExpectationRow>, Value) {
    // Competition headers live under `Values` with a `<link=` tag; option buttons sit as sibling
    // unnamed `SIButton`s under the same competition item container (`/3/0/...`).
    let comp_els: Vec<(&Element, String)> = texts
        .iter()
        .filter(|el| {
            el.shown
                && (el.under("Values") || el.under("values"))
                && !el.under("RightAlignedValues")
                && el.text.as_deref().is_some_and(|t| t.contains("<link="))
        })
        .filter_map(|el| Some((el, plain(el)?)))
        .collect();

    let importances: Vec<(&Element, String)> = texts
        .iter()
        .filter(|el| el.shown && el.name.as_deref() == Some("ImportanceText"))
        .filter_map(|el| Some((el, plain(el)?)))
        .collect();

    let opt_btns: Vec<&Element> = buttons
        .iter()
        .filter(|b| {
            b.shown
                && b.enabled
                && b.name.is_none()
                && !b.under("Tab-Buttons")
                && !b.under("RemoveVisible")
                && !b.under("FrameRemove")
                && b.under("View")
        })
        .collect();

    let mut rows = Vec::new();
    for (comp_el, competition) in comp_els {
        // Competition container sits two levels above `Values` (drop `.../2/0/1` -> `...`).
        let item_prefix = parent(&parent(&parent(&comp_el.path)));
        let prefix_slash = format!("{item_prefix}/");
        let importance = importances
            .iter()
            .find(|(imp, _)| imp.path.starts_with(&prefix_slash))
            .map(|(_, s)| s.clone());
        let mut options = Vec::new();
        for btn in opt_btns
            .iter()
            .filter(|b| b.path.starts_with(&prefix_slash))
        {
            let btn_prefix = format!("{}/", btn.path);
            if let Some(label) = texts
                .iter()
                .find(|t| t.shown && t.path.starts_with(&btn_prefix))
                .and_then(plain)
            {
                options.push((label, btn.path.clone()));
            }
        }
        rows.push(VisionExpectationRow {
            competition,
            importance,
            options,
        });
    }

    let mut transfer_budget: Option<String> = None;
    let mut wage_budget: Option<String> = None;
    for el in texts
        .iter()
        .filter(|e| e.shown && e.name.as_deref() == Some("AvailableValueText"))
    {
        let Some(val) = plain(el) else { continue };
        let lower = val.to_lowercase();
        if el.under("tile-states-wage-budget-medium")
            || el.under("tile-states-wage-budget-small")
            || lower.contains("p/s")
            || lower.contains("p/w")
            || lower.contains("p/m")
        {
            if wage_budget.is_none() {
                wage_budget = Some(val);
            }
        } else if transfer_budget.is_none() {
            transfer_budget = Some(val);
        }
    }
    let budgets = json!({
        "transfer_budget": transfer_budget,
        "wage_budget": wage_budget,
    });
    (rows, budgets)
}

/// Parse the live `ClubVisionNegotiationCard` snapshot: board dialogue bubbles, objectives (each
/// paired with its `ImportanceText` and optional `RemoveVisible` button), five-year-plan season
/// tabs, and action-button enable states.
pub(crate) fn parse_club_vision_negotiation(
    texts: &[Element],
    buttons: &[Element],
) -> (Vec<String>, Vec<VisionNegotiationRow>, Vec<String>, Value) {
    let board_messages: Vec<String> = texts
        .iter()
        .filter(|el| el.shown && el.under("BubbleBackground"))
        .filter_map(plain)
        .collect();

    let seasons: Vec<String> = texts
        .iter()
        .filter(|el| el.shown && el.under("Season-Selection"))
        .filter_map(plain)
        .collect();

    let importances: Vec<(&Element, String)> = texts
        .iter()
        .filter(|el| el.shown && el.name.as_deref() == Some("ImportanceText"))
        .filter_map(|el| Some((el, plain(el)?)))
        .collect();

    let remove_btns: Vec<&Element> = buttons
        .iter()
        .filter(|el| {
            el.shown && el.enabled && (el.under("RemoveVisible") || el.under("FrameRemove"))
        })
        .collect();

    let name_els: Vec<(&Element, String)> = texts
        .iter()
        .filter(|el| el.shown && el.name.as_deref() == Some("ClubVisionName"))
        .filter_map(|el| Some((el, plain(el)?)))
        .collect();

    // Assign each `RemoveVisible` button to the unique `ClubVisionName` sharing the deepest
    // common row container prefix with it (prevents a neighbour's remove button from binding to
    // a non-removable sibling row).
    let mut assigned_remove: Vec<Option<String>> = vec![None; name_els.len()];
    for btn in &remove_btns {
        let mut best_idx: Option<usize> = None;
        let mut best_shared: usize = 0;
        let mut tie = false;
        for (idx, (name_el, _)) in name_els.iter().enumerate() {
            let shared = shared_segments(&name_el.path, &btn.path);
            if shared > best_shared {
                best_shared = shared;
                best_idx = Some(idx);
                tie = false;
            } else if shared == best_shared && shared > 0 {
                tie = true;
            }
        }
        if let Some(idx) = best_idx
            && !tie
            && best_shared > 0
            && assigned_remove[idx].is_none()
        {
            assigned_remove[idx] = Some(btn.path.clone());
        }
    }

    let mut rows = Vec::new();
    for (index, (name_el, name)) in name_els.into_iter().enumerate() {
        let row_prefix = parent(&name_el.path);
        let importance = importances
            .iter()
            .find(|(imp_el, _)| imp_el.path.starts_with(&format!("{row_prefix}/")))
            .map(|(_, s)| s.clone());
        rows.push(VisionNegotiationRow {
            index,
            name,
            importance,
            remove_path: assigned_remove[index].clone(),
        });
    }

    let btn_enabled = |pred: fn(&Element) -> bool| -> bool {
        buttons.iter().any(|b| b.shown && b.enabled && pred(b))
    };
    let next_label = texts
        .iter()
        .find(|el| {
            el.shown
                && (el.under("GoToSeasonExpectationsButton")
                    || el.under("EndExpectationsMeetingButton"))
        })
        .and_then(plain);

    let button_state = json!({
        "confirm_enabled": btn_enabled(|b| b.under("SIEnabledConfirmButton")),
        "suggest_enabled": btn_enabled(|b| b.under("SIEnabledSuggestButton")),
        "undo_enabled": btn_enabled(|b| b.name.as_deref() == Some("undo") || b.under("UndoEnabled")),
        "reset_enabled": btn_enabled(|b| b.name.as_deref() == Some("reset") || b.under("ResetEnabled")),
        "next_enabled": btn_enabled(|b| b.name.as_deref() == Some("GoToSeasonExpectationsButton")),
        "finish_enabled": btn_enabled(|b| b.name.as_deref() == Some("EndExpectationsMeetingButton")),
        "next_label": next_label,
    });

    (board_messages, rows, seasons, button_state)
}

/// The `game_club_vision_negotiate` tool: read and drive `ClubVisionNegotiationCard` (opened from
/// the offseason "Reunião de visão e expectativas do clube" inbox message via `Negociar`).
/// Covers Stage 1 (Visão do Clube / Plano para 5 anos: `read`, `remove`, `suggest`, `confirm`,
/// `undo`, `reset`, `next`) and Stage 2 (Expectativas da Direcção: `select_expectation`, `finish`).
pub fn club_vision_negotiate(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "read".into());
    if !matches!(
        action.as_str(),
        "read"
            | "remove"
            | "suggest"
            | "confirm"
            | "select_expectation"
            | "next"
            | "finish"
            | "undo"
            | "reset"
    ) {
        return Err(ToolError::invalid(
            format!("unknown action {action:?}"),
            "Pass action: read, remove, suggest, confirm, select_expectation, next, finish, undo, or reset.",
        ));
    }
    let want_tab = arguments
        .get("tab")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(ref t) = want_tab
        && !matches!(t.as_str(), "vision" | "five_year_plan")
    {
        return Err(ToolError::invalid(
            format!("unknown tab {t:?}"),
            "Pass tab: \"vision\" or \"five_year_plan\".",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .or_else(|| arguments.get("apply"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if !panel_open(CLUB_VISION_NEGOTIATION_CARD)? {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "ClubVisionNegotiationCard is not open",
            "Open the board vision negotiation via game_inbox_open_action with action \"Negociar\" (or \"Negotiate\") first.",
        ));
    }
    let root = wait_for(
        CLUB_VISION_NEGOTIATION_CARD,
        "ClubVisionNegotiationCard root",
        || {
            Ok(
                find(json!({"name": CLUB_VISION_NEGOTIATION_CARD, "limit": 3}))?
                    .into_iter()
                    .find(|el| el.shown)
                    .map(|el| el.path),
            )
        },
    )?;

    if let Some(ref tab) = want_tab {
        let tab_btns: Vec<Element> =
            shown(json!({"type": "SIButton", "under": root, "limit": 40}))?
                .into_iter()
                .filter(|b| b.under("Tab-Buttons"))
                .collect();
        let target = if tab == "five_year_plan" {
            tab_btns
                .iter()
                .find(|b| b.name.as_deref() == Some("Board-Vision-Button"))
                .or_else(|| tab_btns.get(1))
        } else {
            tab_btns.first()
        };
        if let Some(btn) = target {
            press(btn)?;
            pause();
        }
    }

    type CardSnap = (
        Vec<String>,
        Vec<VisionNegotiationRow>,
        Vec<String>,
        Vec<VisionExpectationRow>,
        Value,
        Value,
        Vec<Element>,
    );
    let read_card = |root: &str| -> Result<CardSnap, ToolError> {
        let texts = shown(json!({"type": "SIText", "under": root, "limit": 160}))?;
        let buttons = shown(json!({"type": "SIButton", "under": root, "limit": 80}))?;
        let (msgs, rows, seasons, btn_state) = parse_club_vision_negotiation(&texts, &buttons);
        let (expectations, budgets) = parse_vision_expectations(&texts, &buttons);
        Ok((
            msgs,
            rows,
            seasons,
            expectations,
            budgets,
            btn_state,
            buttons,
        ))
    };

    let (board_messages, rows, seasons, expectations, budgets, buttons_state, buttons) =
        read_card(&root)?;
    let rows_json = |rows: &[VisionNegotiationRow]| -> Vec<Value> {
        rows.iter()
            .map(|r| {
                json!({
                    "index": r.index,
                    "name": r.name,
                    "importance": r.importance,
                    "removable": r.remove_path.is_some(),
                })
            })
            .collect()
    };
    let exps_json = |exps: &[VisionExpectationRow]| -> Vec<Value> {
        exps.iter()
            .map(|e| {
                json!({
                    "competition": e.competition,
                    "importance": e.importance,
                    "options": e.options.iter().map(|(lbl, _)| lbl).collect::<Vec<_>>(),
                })
            })
            .collect()
    };

    if action == "read" || !confirm {
        return Ok(json!({
            "panel": CLUB_VISION_NEGOTIATION_CARD,
            "action": action,
            "applied": false,
            "dry_run": action != "read",
            "board_messages": board_messages,
            "objectives": rows_json(&rows),
            "seasons": seasons,
            "expectations": exps_json(&expectations),
            "budgets": budgets,
            "buttons": buttons_state,
            "closed": false,
            "next_step": if action == "read" {
                "Call game_club_vision_negotiate with action confirm/suggest/remove/select_expectation/next/finish and apply: true."
            } else {
                "Dry run: pass apply: true to execute this action on ClubVisionNegotiationCard."
            },
        }));
    }

    let target_btn: Element = match action.as_str() {
        "remove" => {
            let want = arguments.get("objective").ok_or_else(|| {
                ToolError::invalid(
                    "objective is required for action \"remove\"",
                    "Pass objective as a 0-based index or substring of an objective name from objectives.",
                )
            })?;
            let matched = if let Some(idx) = want.as_u64() {
                rows.get(idx as usize)
            } else if let Some(q) = want.as_str() {
                let ql = q.trim().to_lowercase();
                rows.iter().find(|r| r.name.to_lowercase().contains(&ql))
            } else {
                None
            };
            let Some(row) = matched else {
                return Err(ToolError::invalid(
                    format!("no objective matching {want}"),
                    "Pass an index or substring from objectives.",
                ));
            };
            let Some(ref path) = row.remove_path else {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!("objective {:?} is not removable on this card", row.name),
                    "Only objectives with removable: true can be removed.",
                ));
            };
            buttons
                .iter()
                .find(|b| b.path == *path)
                .cloned()
                .ok_or_else(|| not_confirmed(CLUB_VISION_NEGOTIATION_CARD, "remove button vanished"))?
        }
        "select_expectation" => {
            let want_comp = arguments
                .get("competition")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());
            let comp_row = if let Some(ref cq) = want_comp {
                expectations
                    .iter()
                    .find(|e| e.competition.to_lowercase().contains(cq))
            } else {
                expectations.first()
            }
            .ok_or_else(|| {
                ToolError::invalid(
                    format!("no expectation row matching competition {want_comp:?}"),
                    "Pass competition from expectations[].competition.",
                )
            })?;
            let want_opt = arguments.get("expectation").ok_or_else(|| {
                ToolError::invalid(
                    "expectation is required for action \"select_expectation\"",
                    "Pass expectation as a 0-based index or substring from expectations[].options.",
                )
            })?;
            let opt = if let Some(idx) = want_opt.as_u64() {
                comp_row.options.get(idx as usize)
            } else if let Some(q) = want_opt.as_str() {
                let ql = q.trim().to_lowercase();
                comp_row
                    .options
                    .iter()
                    .find(|(lbl, _)| lbl.to_lowercase().contains(&ql))
            } else {
                None
            };
            let Some((_, path)) = opt else {
                return Err(ToolError::invalid(
                    format!(
                        "no expectation option matching {want_opt} for {}",
                        comp_row.competition
                    ),
                    "Pass an index or substring from expectations[].options.",
                ));
            };
            buttons
                .iter()
                .find(|b| b.path == *path)
                .cloned()
                .ok_or_else(|| {
                    not_confirmed(CLUB_VISION_NEGOTIATION_CARD, "expectation button vanished")
                })?
        }
        "confirm" => buttons
            .iter()
            .find(|b| b.enabled && b.under("SIEnabledConfirmButton"))
            .cloned()
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "Confirm button is not enabled on ClubVisionNegotiationCard",
                    "Check buttons.confirm_enabled / buttons.next_enabled / buttons.finish_enabled.",
                )
            })?,
        "suggest" => buttons
            .iter()
            .find(|b| b.enabled && b.under("SIEnabledSuggestButton"))
            .cloned()
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "Suggest button is not enabled on ClubVisionNegotiationCard",
                    "Remove or modify an objective before calling suggest.",
                )
            })?,
        "undo" => buttons
            .iter()
            .find(|b| b.enabled && (b.name.as_deref() == Some("undo") || b.under("UndoEnabled")))
            .cloned()
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "Undo button is not enabled on ClubVisionNegotiationCard",
                    "No pending vision edits to undo.",
                )
            })?,
        "reset" => buttons
            .iter()
            .find(|b| b.enabled && (b.name.as_deref() == Some("reset") || b.under("ResetEnabled")))
            .cloned()
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "Reset button is not enabled on ClubVisionNegotiationCard",
                    "No pending vision edits to reset.",
                )
            })?,
        "next" | "finish" => buttons
            .iter()
            .find(|b| {
                b.enabled
                    && matches!(
                        b.name.as_deref(),
                        Some("EndExpectationsMeetingButton" | "GoToSeasonExpectationsButton")
                    )
            })
            .cloned()
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "Next / Finish button is not enabled on ClubVisionNegotiationCard",
                    "Call action \"confirm\" first so the Next/Finish button enables.",
                )
            })?,
        _ => unreachable!(),
    };

    press(&target_btn)?;
    pause();
    pause();

    let closed = !panel_open(CLUB_VISION_NEGOTIATION_CARD)?;
    if closed {
        return Ok(json!({
            "panel": CLUB_VISION_NEGOTIATION_CARD,
            "action": action,
            "applied": true,
            "closed": true,
            "open_panels": crate::game::ui::open_panels()?,
            "next_step": "The board vision negotiation closed. Call game_advance or inspect the next screen.",
        }));
    }

    let (msgs_after, rows_after, seasons_after, exps_after, budgets_after, buttons_after, _) =
        read_card(&root)?;
    Ok(json!({
        "panel": CLUB_VISION_NEGOTIATION_CARD,
        "action": action,
        "applied": true,
        "closed": false,
        "board_messages": msgs_after,
        "objectives": rows_json(&rows_after),
        "seasons": seasons_after,
        "expectations": exps_json(&exps_after),
        "budgets": budgets_after,
        "buttons": buttons_after,
        "next_step": "Check buttons.next_enabled / buttons.finish_enabled to proceed or finish the meeting.",
    }))
}

/// The `game_season_expectations_set` tool: open an inbox "Expectativas da Época" / "Season
/// Expectations" message (`MessageAttachments`), read per-competition expectations and live
/// transfer/wage budget preview, optionally select one or more competition expectations, and
/// confirm the inbox decision when `apply: true` and `submit_decision` (default true) is set.
pub fn season_expectations_set(arguments: &Value) -> ToolResult {
    let index = arguments.get("index").and_then(Value::as_i64);
    let selections: Vec<(Option<String>, Value)> = arguments
        .get("selections")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let obj = item.as_object()?;
                    let comp = obj
                        .get("competition")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let exp = obj.get("expectation")?.clone();
                    Some((comp, exp))
                })
                .collect()
        })
        .unwrap_or_default();
    let apply = arguments
        .get("confirm")
        .or_else(|| arguments.get("apply"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let submit_decision = arguments
        .get("submit_decision")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let (message, actions) = crate::game::career::open_message(index)?;
    let att_root = wait_for("season_expectations", "MessageAttachments binding", || {
        Ok(find(json!({"name": "MessageAttachments", "limit": 5}))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })?;

    let read_att =
        |root: &str| -> Result<(Vec<VisionExpectationRow>, Value, Vec<Element>), ToolError> {
            let texts = shown(json!({"type": "SIText", "under": root, "limit": 160}))?;
            let buttons = shown(json!({"type": "SIButton", "under": root, "limit": 80}))?;
            let (exps, budgets) = parse_vision_expectations(&texts, &buttons);
            Ok((exps, budgets, buttons))
        };

    let (expectations, budgets, buttons) = read_att(&att_root)?;
    let exps_json = |exps: &[VisionExpectationRow]| -> Vec<Value> {
        exps.iter()
            .map(|e| {
                json!({
                    "competition": e.competition,
                    "importance": e.importance,
                    "options": e.options.iter().map(|(lbl, _)| lbl).collect::<Vec<_>>(),
                })
            })
            .collect()
    };

    // Validate all requested selections upfront before pressing anything.
    let mut planned: Vec<(String, String, String)> = Vec::new();
    for (comp_opt, want_exp) in &selections {
        let comp_row = if let Some(cq) = comp_opt {
            let cql = cq.to_lowercase();
            expectations
                .iter()
                .find(|e| e.competition.to_lowercase().contains(&cql))
        } else {
            expectations.first()
        }
        .ok_or_else(|| {
            ToolError::invalid(
                format!("no competition matching {comp_opt:?} on this expectations message"),
                "Pass competition from expectations[].competition.",
            )
        })?;
        let opt = if let Some(i) = want_exp.as_u64() {
            comp_row.options.get(i as usize)
        } else if let Some(q) = want_exp.as_str() {
            let ql = q.trim().to_lowercase();
            comp_row
                .options
                .iter()
                .find(|(lbl, _)| lbl.to_lowercase().contains(&ql))
        } else {
            None
        };
        let Some((label, path)) = opt else {
            return Err(ToolError::invalid(
                format!(
                    "no expectation option matching {want_exp} for {}",
                    comp_row.competition
                ),
                "Pass an index or substring from expectations[].options.",
            ));
        };
        planned.push((comp_row.competition.clone(), label.clone(), path.clone()));
    }

    if !apply {
        return Ok(json!({
            "message": { "index": message.index, "title": message.title },
            "actions": actions.iter().filter_map(plain).collect::<Vec<_>>(),
            "applied": false,
            "dry_run": true,
            "expectations": exps_json(&expectations),
            "budgets": budgets,
            "planned": planned.iter().map(|(c, l, _)| json!({"competition": c, "expectation": l})).collect::<Vec<_>>(),
            "next_step": "Dry run: call game_season_expectations_set with selections and apply: true to select and confirm.",
        }));
    }

    let mut applied_list = Vec::new();
    for (comp, label, path) in &planned {
        let btn = buttons
            .iter()
            .find(|b| b.path == *path)
            .cloned()
            .ok_or_else(|| not_confirmed("season_expectations", "expectation button vanished"))?;
        press(&btn)?;
        pause();
        applied_list.push(json!({"competition": comp, "expectation": label}));
    }

    let (exps_after, budgets_after, _) = read_att(&att_root)?;

    let confirmed_reply = if submit_decision {
        Some(bridge::inbox_respond(message.index, 0, true, true)?)
    } else {
        None
    };

    Ok(json!({
        "message": { "index": message.index, "title": message.title },
        "applied": true,
        "selected": applied_list,
        "expectations": exps_json(&exps_after),
        "budgets_before": budgets,
        "budgets_after": budgets_after,
        "confirmed": confirmed_reply,
        "next_step": if submit_decision {
            "Season expectations confirmed: continue with game_advance."
        } else {
            "Selections applied without confirming: call again with apply: true (submit_decision: true) to confirm."
        },
    }))
}

/// One competition's collective win-bonus section on `CollectiveWinBonusBlocks`.
#[derive(Debug, Clone)]
pub(crate) struct BonusSection {
    pub key: &'static str,
    pub title: Option<String>,
    pub low: Option<(String, String)>,
    pub normal: Option<(String, String)>,
    pub high: Option<(String, String)>,
}

/// Parse `CollectiveWinBonusBlocks` (`LeagueData`, `CupsData`, `ContinentalData`) from an open
/// inbox "Prémios colectivos a serem decididos" / "Squad Bonuses" message.
pub(crate) fn parse_squad_bonuses(texts: &[Element], buttons: &[Element]) -> Vec<BonusSection> {
    const SECTIONS: [(&str, &str); 3] = [
        ("league", "LeagueData"),
        ("cups", "CupsData"),
        ("continental", "ContinentalData"),
    ];
    let mut out = Vec::new();
    for (key, anchor) in SECTIONS {
        let find_btn = |btn_name: &str| -> Option<(String, String)> {
            let btn = buttons.iter().find(|b| {
                b.shown && b.enabled && b.name.as_deref() == Some(btn_name) && b.under(anchor)
            })?;
            let prefix = format!("{}/", btn.path);
            let label = texts
                .iter()
                .find(|t| t.shown && t.path.starts_with(&prefix))
                .and_then(plain)
                .unwrap_or_else(|| btn_name.to_string());
            Some((label, btn.path.clone()))
        };
        let low = find_btn("low-button");
        let normal = find_btn("middle-button");
        let high = find_btn("trailing-button");
        if low.is_none() && normal.is_none() && high.is_none() {
            continue;
        }
        let title = texts
            .iter()
            .find(|t| {
                t.shown
                    && t.under(anchor)
                    && !t.under("low-button")
                    && !t.under("middle-button")
                    && !t.under("trailing-button")
            })
            .and_then(plain);
        out.push(BonusSection {
            key,
            title,
            low,
            normal,
            high,
        });
    }
    out
}

fn parse_bonus_tier(arguments: &Value, key: &str) -> Result<Option<String>, ToolError> {
    let Some(raw) = arguments.get(key) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let Some(s) = raw.as_str() else {
        return Err(ToolError::invalid(
            format!("{key} must be \"low\", \"normal\", or \"high\""),
            "Pass low, normal, or high (or PT aliases fraco/normal/alto).",
        ));
    };
    let norm = match s.trim().to_lowercase().as_str() {
        "low" | "fraco" | "baixo" => "low",
        "normal" | "médio" | "medio" | "middle" => "normal",
        "high" | "alto" => "high",
        other => {
            return Err(ToolError::invalid(
                format!("unknown {key} tier {other:?}"),
                "Pass low (fraco), normal, or high (alto).",
            ));
        }
    };
    Ok(Some(norm.to_string()))
}

/// The `game_squad_bonuses_set` tool: read and set per-competition squad collective win bonuses
/// (`league`, `cups`, `continental`: `low` / `normal` / `high`) on the inbox
/// "Prémios colectivos a serem decididos" / "Squad Bonuses" message (`CollectiveWinBonusBlocks`),
/// and confirm when `apply: true` and `submit_decision` (default true) is set.
pub fn squad_bonuses_set(arguments: &Value) -> ToolResult {
    let index = arguments.get("index").and_then(Value::as_i64);
    let want_league = parse_bonus_tier(arguments, "league")?;
    let want_cups = parse_bonus_tier(arguments, "cups")?;
    let want_continental = parse_bonus_tier(arguments, "continental")?;
    let apply = arguments
        .get("confirm")
        .or_else(|| arguments.get("apply"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let submit_decision = arguments
        .get("submit_decision")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let (message, actions) = crate::game::career::open_message(index)?;
    let att_root = wait_for("squad_bonuses", "MessageAttachments binding", || {
        Ok(find(json!({"name": "MessageAttachments", "limit": 5}))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })?;

    let texts = shown(json!({"type": "SIText", "under": att_root, "limit": 120}))?;
    let buttons = shown(json!({"type": "SIButton", "under": att_root, "limit": 40}))?;
    let sections = parse_squad_bonuses(&texts, &buttons);
    if sections.is_empty() {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the open inbox message has no CollectiveWinBonusBlocks bonus controls",
            "Pass index of the \"Prémios colectivos a serem decididos\" / \"Squad Bonuses\" message.",
        ));
    }

    let sections_json = |secs: &[BonusSection]| -> Vec<Value> {
        secs.iter()
            .map(|s| {
                json!({
                    "competition": s.key,
                    "title": s.title,
                    "options": {
                        "low": s.low.as_ref().map(|(l, _)| l),
                        "normal": s.normal.as_ref().map(|(l, _)| l),
                        "high": s.high.as_ref().map(|(l, _)| l),
                    },
                })
            })
            .collect()
    };

    let mut planned: Vec<(&'static str, String, String, String)> = Vec::new();
    for (key, want) in [
        ("league", want_league),
        ("cups", want_cups),
        ("continental", want_continental),
    ] {
        let Some(tier) = want else { continue };
        let Some(sec) = sections.iter().find(|s| s.key == key) else {
            return Err(ToolError::invalid(
                format!("no {key} bonus section on this message"),
                "Only pass tiers for competition sections listed in sections[].competition.",
            ));
        };
        let picked = match tier.as_str() {
            "low" => sec.low.as_ref(),
            "normal" => sec.normal.as_ref(),
            "high" => sec.high.as_ref(),
            _ => None,
        };
        let Some((label, path)) = picked else {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("bonus tier {tier:?} is not available for {key}"),
                "Choose an available tier listed under sections[].options.",
            ));
        };
        planned.push((key, tier, label.clone(), path.clone()));
    }

    if !apply {
        return Ok(json!({
            "message": { "index": message.index, "title": message.title },
            "actions": actions.iter().filter_map(plain).collect::<Vec<_>>(),
            "applied": false,
            "dry_run": true,
            "sections": sections_json(&sections),
            "planned": planned.iter().map(|(k, t, l, _)| json!({"competition": k, "tier": t, "label": l})).collect::<Vec<_>>(),
            "next_step": "Dry run: call game_squad_bonuses_set with league/cups/continental tiers and apply: true.",
        }));
    }

    let mut applied_list = Vec::new();
    for (key, tier, label, path) in &planned {
        let btn = buttons
            .iter()
            .find(|b| b.path == *path)
            .cloned()
            .ok_or_else(|| not_confirmed("squad_bonuses", "bonus button vanished"))?;
        press(&btn)?;
        pause();
        applied_list.push(json!({"competition": key, "tier": tier, "label": label}));
    }

    let confirmed_reply = if submit_decision {
        Some(bridge::inbox_respond(message.index, 0, true, true)?)
    } else {
        None
    };

    Ok(json!({
        "message": { "index": message.index, "title": message.title },
        "applied": true,
        "selected": applied_list,
        "sections": sections_json(&sections),
        "confirmed": confirmed_reply,
        "next_step": if submit_decision {
            "Squad bonuses confirmed: continue with game_advance."
        } else {
            "Bonus tiers clicked without confirming: call again with apply: true (submit_decision: true) to confirm."
        },
    }))
}

/// Ensure `SquadAtmosphereCard` is open via `SquadScreen` -> "Dinâmica" -> "Visão Geral".
fn open_squad_dynamics() -> Result<String, ToolError> {
    if !panel_open(SQUAD_ATMOSPHERE_CARD)? && !open_by_event(SQUAD_SCREEN, SQUAD_ATMOSPHERE_CARD)? {
        if !panel_open(SQUAD_SCREEN)? {
            bridge::open_tab(Some(SQUAD_SCREEN))?;
            wait_for_panel(SQUAD_ATMOSPHERE_CARD, SQUAD_SCREEN)?;
            pause();
        }
        let tab = wait_for(SQUAD_ATMOSPHERE_CARD, "the Dynamics tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|l| matches_any(l, &DYNAMICS_LABELS))
                }))
        })?;
        press(&tab)?;
        let entry = wait_for(SQUAD_ATMOSPHERE_CARD, "the Dynamics menu opening", || {
            let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
                return Ok(None);
            };
            Ok(
                shown(json!({"type": "SIText", "under": menu.path, "limit": 30}))?
                    .into_iter()
                    .find(|el| {
                        el.name.as_deref() == Some("NavEntry")
                            && plain(el)
                                .as_deref()
                                .is_some_and(|l| matches_any(l, &OVERVIEW_LABELS))
                    }),
            )
        })?;
        press(&entry)?;
        wait_for_panel(SQUAD_ATMOSPHERE_CARD, SQUAD_ATMOSPHERE_CARD)?;
        pause();
    }
    find(json!({"name": SQUAD_ATMOSPHERE_CARD, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                SQUAD_ATMOSPHERE_CARD,
                "SquadAtmosphereCard is open but no element carries its name",
            )
        })
}

/// Parse the text elements of `SquadAtmosphereCard` into squad issues, unhappy summary, social
/// groups and player happiness entries.
pub(crate) fn parse_squad_dynamics(texts: &[(Option<String>, String)]) -> Value {
    let mut issues: Vec<Value> = Vec::new();
    let mut social_groups: Vec<Value> = Vec::new();
    let mut players: Vec<Value> = Vec::new();
    let mut unhappy_summary: Option<String> = None;
    let mut squad_size: Option<String> = None;

    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];

        // Issue row pattern: (None, severity), (Some("primary-text"), player), (None, reason),
        // (None, support), (None, oppose), (None, promise).
        if name.is_none()
            && texts
                .get(i + 1)
                .is_some_and(|(n, _)| n.as_deref() == Some("primary-text"))
            && texts.get(i + 2).is_some_and(|(n, _)| n.is_none())
            && texts.get(i + 5).is_some()
        {
            issues.push(json!({
                "severity": text,
                "player": texts[i + 1].1,
                "reason": texts[i + 2].1,
                "support": texts[i + 3].1,
                "oppose": texts[i + 4].1,
                "promise": texts[i + 5].1,
            }));
            i += 6;
            continue;
        }

        // "0 jogadores descontentes" / "2 unhappy players": a count, unlike a player's happiness
        // ("Descontente"), which the table's singular would also match.
        if text.chars().any(|c| c.is_ascii_digit())
            && contains_label(text, &["descontentes", "unhappy"])
        {
            unhappy_summary = Some(text.clone());
            i += 1;
            continue;
        }
        // "Jogadores da equipa 23" in Portuguese, "23 squad players" in English: the number moves,
        // so the text is matched anywhere. The sibling "Senior Squad Players (23)" heading has no
        // element name; this one is named `text`.
        if name.as_deref() == Some("text")
            && contains_label(text, &["jogadores da equipa", "squad players"])
        {
            squad_size = Some(text.clone());
            i += 1;
            continue;
        }
        // Social group pair: ("text", group_name) followed by ("text", numeric count).
        if name.as_deref() == Some("text")
            && text.parse::<u32>().is_err()
            && let Some((Some(next_name), next_text)) = texts.get(i + 1)
            && next_name == "text"
            && let Ok(count) = next_text.parse::<u32>()
        {
            social_groups.push(json!({
                "group": text,
                "count": count,
            }));
            i += 2;
            continue;
        }
        // Player happiness pair: ("primary-text", player_name) followed by ("text", mood).
        if name.as_deref() == Some("primary-text") {
            let mood = texts
                .get(i + 1)
                .filter(|(n, _)| n.as_deref() == Some("text"))
                .map(|(_, t)| t.clone());
            players.push(json!({
                "player": text,
                "happiness": mood,
            }));
            i += 1 + usize::from(mood.is_some());
            continue;
        }
        i += 1;
    }

    json!({
        "unhappy_summary": unhappy_summary,
        "squad_size": squad_size,
        "issues_count": issues.len(),
        "issues": issues,
        "social_groups": social_groups,
        "players": players,
    })
}

/// The `game_squad_dynamics_read` tool: open `SquadAtmosphereCard` (`SquadScreen` -> Dinâmica ->
/// Visão Geral) and read player issues, unhappy summary, social groups and squad happiness.
pub fn squad_dynamics_read(_arguments: &Value) -> ToolResult {
    let card = open_squad_dynamics()?;
    let raw = super::secondary_tabs::squad_report_texts(SQUAD_ATMOSPHERE_CARD, &card, 120)?;
    let texts: Vec<(Option<String>, String)> = raw
        .into_iter()
        .filter_map(|el| {
            let text = plain(&el)?;
            Some((el.name, text))
        })
        .collect();
    Ok(parse_squad_dynamics(&texts))
}

const TRAINING_SCREEN: &str = "TrainingScreen";
/// Every top-level screen whose `HumanActionsControlPanelBlock` carries a Responsibilities tile
/// (`game-concepts-responsibilites_large`), in reading order. In FM 27 responsibilities are split
/// by area rather than collected in one popup (#73): `ClubScreen` holds staff hiring/selection,
/// `RecruitmentScreen` holds transfers/sales/contracts for every squad (first team, B, U23, U19),
/// `SquadScreen` holds match-day and friendlies, and `TrainingScreen` holds training.
const RESP_SCREENS: [(&str, &str); 4] = [
    ("staff", CLUB_SCREEN),
    ("recruitment", RECRUITMENT_SCREEN),
    ("squad", SQUAD_SCREEN),
    ("training", TRAINING_SCREEN),
];
const RESP_SCROLL_STEP: f64 = 450.0;

/// Press one of the action tiles on `screen`'s `HumanActionsControlPanelBlock`: the tile whose
/// `action-icon` carries the USS class `icon`. Each tile's `item-binding-setter` holds both its
/// icon and its `action-button`.
fn press_action_tile(screen: &str, step: &str, icon: &str) -> Result<(), ToolError> {
    if !panel_open(screen)? {
        bridge::open_tab(Some(screen))?;
        wait_for_panel(step, screen)?;
        pause();
    }
    let screen_root = wait_for(step, &format!("{screen} showing"), || {
        Ok(find(json!({"name": screen, "limit": 3}))?
            .into_iter()
            .find(|el| el.shown))
    })?;
    let panel = wait_for(step, "HumanActionsControlPanelBlock showing", || {
        Ok(
            find(json!({"name": ACTIONS_PANEL, "under": screen_root.path, "limit": 3}))?
                .into_iter()
                .find(|el| el.shown),
        )
    })?;
    let icons = shown(json!({"name": "action-icon", "under": panel.path, "limit": 20}))?;
    let tiles = find(json!({"name": "item-binding-setter", "under": panel.path, "limit": 20}))?;
    let tile = tile_with_icon(&icons, &tiles, icon)
        .ok_or_else(|| not_confirmed(step, format!("no {screen} action tile shows {icon}")))?;
    let btn = find(json!({
        "name": "action-button",
        "type": "SIButton",
        "under": tile.path,
        "limit": 2
    }))?
    .into_iter()
    .next()
    .ok_or_else(|| not_confirmed(step, format!("the {screen} tile has no action-button")))?;
    press(&btn)?;
    pause();
    Ok(())
}

fn press_club_action_tile(step: &str, icon: &str) -> Result<(), ToolError> {
    press_action_tile(CLUB_SCREEN, step, icon)
}

/// The tile among `tiles` that holds the `action-icon` carrying `class`.
fn tile_with_icon<'a>(icons: &[Element], tiles: &'a [Element], class: &str) -> Option<&'a Element> {
    let icon = icons
        .iter()
        .find(|icon| icon.classes.iter().any(|c| c == class))?;
    tiles.iter().find(|tile| tile.contains(icon))
}

fn read_budget_dialog(dlg: &str) -> Result<Value, ToolError> {
    let texts: Vec<(Option<String>, String)> =
        shown(json!({"type": "SIText", "under": dlg, "limit": 30}))?
            .into_iter()
            .filter_map(|el| {
                let text = plain(&el)?;
                Some((el.name, text))
            })
            .collect();
    let mut wage_budget = None;
    let mut transfer_budget = None;
    let mut scouting_budget = None;
    let mut current_spend = None;
    for (i, (name, text)) in texts.iter().enumerate() {
        if is_label(text, &["salários", "wage budget"])
            && let Some((_, next)) = texts.get(i + 1)
        {
            wage_budget = Some(next.clone());
        } else if is_label(text, &["transferências", "transfer budget"])
            && let Some((_, next)) = texts.get(i + 1)
        {
            transfer_budget = Some(next.clone());
        } else if is_label(text, &["orçamento de observação", "scouting budget"])
            && let Some((_, next)) = texts.get(i + 1)
        {
            scouting_budget = Some(next.clone());
        } else if name.as_deref() == Some("CurrentSpendText") {
            current_spend = Some(text.clone());
        }
    }
    Ok(json!({
        "wage_budget": wage_budget,
        "transfer_budget": transfer_budget,
        "scouting_budget": scouting_budget,
        "current_spend": current_spend,
    }))
}

fn close_budget_dialog(dlg: &str, confirm: bool) -> Result<String, ToolError> {
    // "Got It" in English has no label id of its own; the dialog names its two buttons.
    let button = if confirm {
        "ConfirmButton"
    } else {
        "CancelButton"
    };
    let btn = shown(json!({"name": "label", "under": dlg, "limit": 10}))?
        .into_iter()
        .find(|el| el.under(button))
        .ok_or_else(|| {
            not_confirmed(
                BUDGET_DIALOG,
                format!("ClubBudgetAdjustmentDialog shows no {button}"),
            )
        })?;
    if !btn.enabled {
        return Err(not_confirmed(
            BUDGET_DIALOG,
            format!("ClubBudgetAdjustmentDialog's {button} is disabled"),
        ));
    }
    let label = plain(&btn).unwrap_or_default();
    press(&btn)?;
    pause();
    Ok(label)
}

fn open_scouting_budget_dialog() -> Result<(), ToolError> {
    const FINANCES_CARD: &str = "ClubFinancesCard";
    if !crate::game::secondary_tabs::open_by_event(CLUB_SCREEN, FINANCES_CARD)? {
        bridge::open_tab(Some(CLUB_SCREEN))?;
        wait_for_panel(FINANCES_CARD, CLUB_SCREEN)?;
        pause();
    }
    dismiss_tutorial_dialog()?;
    let card = wait_for(FINANCES_CARD, "ClubFinancesCard showing", || {
        Ok(find(json!({ "name": FINANCES_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown))
    })?;
    let btn = wait_for(
        BUDGET_DIALOG,
        "Adjust Scouting Budget button on ClubFinancesCard",
        || {
            let texts = shown(json!({ "type": "SIText", "under": card.path, "limit": 200 }))?;
            Ok(texts.into_iter().find(|el| {
                el.under("GenericActionButtonDataPopupWidget")
                    && plain(el).is_some_and(|t| {
                        let l = t.to_lowercase();
                        (l.contains("observa") || l.contains("scout"))
                            && (l.contains("ajustar") || l.contains("adjust"))
                    })
            }))
        },
    )?;
    press(&btn)?;
    wait_for_panel(BUDGET_DIALOG, BUDGET_DIALOG)?;
    pause();
    Ok(())
}

/// The `game_budget_adjust` tool: open `ClubBudgetAdjustmentDialog` from `ClubScreen` (either the
/// Transfer/Wage budget split or `kind: "scouting"` for Scouting/Transfer budget on
/// `ClubFinancesCard`), read the budgets, optionally move the `SISlider` to `ratio` (0.0..=1.0),
/// and either confirm (`confirm: true`) or cancel (`confirm: false`, default).
pub fn budget_adjust(arguments: &Value) -> ToolResult {
    let kind = arguments
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("transfer_wage");
    if !matches!(kind, "transfer_wage" | "scouting") {
        return Err(ToolError::invalid(
            format!("unknown budget_adjust kind {kind:?}"),
            "Pass kind as \"transfer_wage\" or \"scouting\".",
        ));
    }
    let ratio = arguments.get("ratio").and_then(Value::as_f64);
    if let Some(r) = ratio
        && !(0.0..=1.0).contains(&r)
    {
        return Err(ToolError::invalid(
            format!("ratio {r} must be between 0.0 and 1.0"),
            "Pass ratio as a fraction between 0.0 and 1.0.",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if !panel_open(BUDGET_DIALOG)? {
        if kind == "scouting" {
            open_scouting_budget_dialog()?;
        } else {
            press_club_action_tile(BUDGET_DIALOG, BUDGET_TILE_ICON)?;
            wait_for_panel(BUDGET_DIALOG, BUDGET_DIALOG)?;
            pause();
        }
    }
    let dlg = find(json!({"name": BUDGET_DIALOG, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(BUDGET_DIALOG, "ClubBudgetAdjustmentDialog has no root"))?;

    let before = read_budget_dialog(&dlg)?;
    let slider_reply = if let Some(r) = ratio {
        let slider = find(json!({"type": "SISlider", "under": dlg, "limit": 3}))?
            .into_iter()
            .next()
            .ok_or_else(|| not_confirmed(BUDGET_DIALOG, "no SISlider on budget dialog"))?;
        // Probe current range, then set value = min + r * (max - min). When the bridge omits
        // `max` on a Unity Slider, probing a large number discovers the clamped upper bound.
        let probe_low = bridge::ui_set_value(&slider.path, json!(0.0))?;
        let min = probe_low["min"]
            .as_f64()
            .or_else(|| probe_low["value"].as_f64())
            .unwrap_or(0.0);
        let max = if let Some(explicit_max) = probe_low["max"].as_f64() {
            explicit_max
        } else {
            let probe_high = bridge::ui_set_value(&slider.path, json!(1_000_000.0))?;
            probe_high["value"].as_f64().unwrap_or(100.0)
        };
        let target = min + r * (max - min);
        let set = bridge::ui_set_value(&slider.path, json!(target))?;
        pause();
        Some(set)
    } else {
        None
    };

    let after = read_budget_dialog(&dlg)?;
    let closed_with = close_budget_dialog(&dlg, confirm)?;

    Ok(json!({
        "kind": kind,
        "confirmed": confirm,
        "closed_with": closed_with,
        "before": before,
        "after": after,
        "slider": slider_reply,
    }))
}

fn has_resp_rows(menu: &str) -> Result<bool, ToolError> {
    Ok(!shown(json!({"name": "RespNameText", "under": menu, "limit": 3}))?.is_empty())
}

/// Open the Responsibilities popup attached to `screen` (`ClubScreen`, `RecruitmentScreen`,
/// `SquadScreen`, or `TrainingScreen`). When `screen` is not the active tab, switching to it
/// closes any popup left open on another screen first.
fn open_responsibilities_for(screen: &str) -> Result<String, ToolError> {
    let step = "open staff responsibilities";
    if panel_open(screen)?
        && let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next()
        && has_resp_rows(&menu.path)?
    {
        return Ok(menu.path);
    }
    bridge::open_tab(Some(screen))?;
    wait_for_panel(step, screen)?;
    pause();
    press_action_tile(screen, step, RESP_TILE_ICON)?;
    let menu = wait_for(step, "the Responsibilities menu opening", || {
        let Some(menu) = find(json!({"name": MENU, "limit": 3}))?.into_iter().next() else {
            return Ok(None);
        };
        Ok(has_resp_rows(&menu.path)?.then_some(menu.path))
    })?;
    Ok(menu)
}

/// The outer virtualised `SIScrollView` of a Responsibilities popup (excluding each group's inner
/// `StreamedObjectList_IndividualResponsibilities` scroll views).
fn outer_responsibilities_scroll(menu: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        find(json!({"type": "SIScrollView", "under": menu, "limit": 12}))?
            .into_iter()
            .find(|el| el.shown && !el.under("StreamedObjectList_IndividualResponsibilities")),
    )
}

pub(crate) fn parse_responsibilities(texts: &[(Option<String>, String)]) -> Vec<Value> {
    parse_responsibilities_with_group(texts, None).0
}

pub(crate) fn parse_responsibilities_with_group(
    texts: &[(Option<String>, String)],
    initial_group: Option<String>,
) -> (Vec<Value>, Option<String>) {
    let mut group = initial_group;
    let mut items = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let (name, text) = &texts[i];
        match name.as_deref() {
            Some("ResponsibilityGroupName") => {
                group = Some(text.clone());
                i += 1;
            }
            Some("RespNameText") => {
                let mut description = None;
                let mut person = None;
                let mut job = None;
                let mut action = None;
                let mut j = i + 1;
                while j < texts.len() {
                    match texts[j].0.as_deref() {
                        Some("RespNameText") | Some("ResponsibilityGroupName") => break,
                        Some("RespDescription") => description = Some(texts[j].1.clone()),
                        Some("PersonName") => person = Some(texts[j].1.clone()),
                        Some("PersonJob") => job = Some(texts[j].1.clone()),
                        Some("text") if is_delegate_action(&texts[j].1) => {
                            action = Some(texts[j].1.clone());
                        }
                        _ => {}
                    }
                    j += 1;
                }
                items.push(json!({
                    "group": group,
                    "responsibility": text,
                    "description": description,
                    "person": person,
                    "job": job,
                    "action": action,
                }));
                i = j;
            }
            _ => i += 1,
        }
    }
    (items, group)
}

fn read_responsibilities_in_popup(menu: &str, area: &str) -> Result<Vec<Value>, ToolError> {
    let mut items: Vec<Value> = Vec::new();
    let mut last_group: Option<String> = None;
    let mut collect_viewport = || -> Result<(), ToolError> {
        let raw = shown(json!({"type": "SIText", "under": menu, "limit": 200}))?;
        let texts: Vec<(Option<String>, String)> = raw
            .into_iter()
            .filter_map(|el| {
                let text = plain(&el)?;
                Some((el.name, text))
            })
            .collect();
        let (batch, next_group) = parse_responsibilities_with_group(&texts, last_group.clone());
        last_group = next_group;
        for mut item in batch {
            item["area"] = json!(area);
            let resp = item["responsibility"].as_str();
            let grp = item["group"].as_str();
            if !items.iter().any(|existing| {
                existing["responsibility"].as_str() == resp && existing["group"].as_str() == grp
            }) {
                items.push(item);
            }
        }
        Ok(())
    };
    if let Some(scroll) = outer_responsibilities_scroll(menu)? {
        scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, || {
            collect_viewport()?;
            Ok(None::<()>)
        })?;
    } else {
        collect_viewport()?;
    }
    Ok(items)
}

/// The `game_staff_responsibilities_read` tool: open each Responsibilities popup (`ClubScreen`,
/// `RecruitmentScreen`, `SquadScreen`, `TrainingScreen`), scroll its virtualised list, and read
/// every responsibility group, item, current assignee and available action ("Delegar" / "Assumir
/// controlo").
pub fn staff_responsibilities_read(_arguments: &Value) -> ToolResult {
    let mut items = Vec::new();
    for (area, screen) in RESP_SCREENS {
        let menu = open_responsibilities_for(screen)?;
        items.extend(read_responsibilities_in_popup(&menu, area)?);
    }
    Ok(json!({
        "count": items.len(),
        "responsibilities": items,
    }))
}

/// Search across all Responsibilities popups (scrolling each popup's outer virtualised list) until
/// a row matching `want` is in view and return `(menu_path, matched_name, action_button,
/// before_person)`. Exact matches take precedence over substring matches within a viewport.
fn locate_responsibility_action(
    want: &str,
) -> Result<(String, String, Element, Option<String>), ToolError> {
    let needle = want.to_lowercase();
    let find_in_viewport =
        |menu: &str| -> Result<Option<(String, Element, Option<String>)>, ToolError> {
            let raw = shown(json!({"type": "SIText", "under": menu, "limit": 200}))?;
            let exact_idx = raw.iter().position(|el| {
                el.name.as_deref() == Some("RespNameText")
                    && plain(el).is_some_and(|t| t.to_lowercase() == needle)
            });
            let found_idx = exact_idx.or_else(|| {
                raw.iter().position(|el| {
                    el.name.as_deref() == Some("RespNameText")
                        && plain(el).is_some_and(|t| t.to_lowercase().contains(&needle))
                })
            });
            let Some(start) = found_idx else {
                return Ok(None);
            };
            let matched_name = plain(&raw[start]).unwrap_or_default();
            let mut action_el: Option<Element> = None;
            let mut before_person = None;
            for el in &raw[start + 1..] {
                if matches!(
                    el.name.as_deref(),
                    Some("RespNameText") | Some("ResponsibilityGroupName")
                ) {
                    break;
                }
                if el.name.as_deref() == Some("PersonName") {
                    before_person = plain(el);
                }
                if el.name.as_deref() == Some("text")
                    && let Some(t) = plain(el)
                    && is_delegate_action(&t)
                {
                    action_el = Some(el.clone());
                    break;
                }
            }
            let Some(btn) = action_el else {
                return Err(not_confirmed(
                    "set responsibility",
                    format!("{matched_name:?} has no Delegar / Assumir controlo button"),
                ));
            };
            Ok(Some((matched_name, btn, before_person)))
        };

    for (_, screen) in RESP_SCREENS {
        let menu = open_responsibilities_for(screen)?;
        let found = if let Some(scroll) = outer_responsibilities_scroll(&menu)? {
            scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, || {
                find_in_viewport(&menu)
            })?
        } else {
            find_in_viewport(&menu)?
        };
        if let Some((matched_name, btn, before_person)) = found {
            return Ok((menu, matched_name, btn, before_person));
        }
    }

    Err(ToolError::new(
        crate::reply::Code::NotFound,
        crate::reply::Backend::GameBridge,
        format!("no responsibility matches {want:?}"),
        "Call game_staff_responsibilities_read to see the available responsibilities.",
    ))
}

/// The `game_staff_responsibilities_set` tool: find a responsibility matching `responsibility`
/// across the Responsibilities popups (`ClubScreen`, `RecruitmentScreen`, `SquadScreen`,
/// `TrainingScreen`) and toggle it by pressing its "Delegar" / "Assumir controlo" button,
/// confirming by reading the assignee/action back.
pub fn staff_responsibilities_set(arguments: &Value) -> ToolResult {
    let want = arguments
        .get("responsibility")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "responsibility must be a non-empty name or substring",
                "Call game_staff_responsibilities_read to see the responsibility names.",
            )
        })?;
    let (menu, matched_name, btn, before_person) = locate_responsibility_action(want)?;
    let pressed_action = plain(&btn).unwrap_or_default();
    press(&btn)?;

    // Read the row back in the current viewport until its action flips: Delegar becomes Assumir
    // controlo and back.
    let (confirmed, after_item) = read_until(
        READ_BACK_TRIES,
        || {
            let after_texts: Vec<(Option<String>, String)> =
                shown(json!({"type": "SIText", "under": menu, "limit": 200}))?
                    .into_iter()
                    .filter_map(|el| {
                        let text = plain(&el)?;
                        Some((el.name, text))
                    })
                    .collect();
            Ok(parse_responsibilities(&after_texts)
                .into_iter()
                .find(|row| row["responsibility"] == json!(matched_name)))
        },
        |row: &Option<Value>| {
            row.as_ref()
                .and_then(|row| row["action"].as_str())
                .is_some_and(|action| action != pressed_action)
        },
    )?;
    if !confirmed {
        return Err(not_confirmed(
            "set responsibility",
            format!(
                "pressed {pressed_action:?} for {matched_name:?} but the row still reads {after_item:?}"
            ),
        ));
    }

    Ok(json!({
        "confirmed": true,
        "responsibility": matched_name,
        "pressed": pressed_action,
        "before_person": before_person,
        "after": after_item,
    }))
}

const ASSIGNABLE_STAFF: &str = "SIDropdown_AssignableStaff";

/// The responsibility rows whose name matches `want`: the exact name when one row has it, else
/// every row whose name contains it.
fn responsibility_matches<'a>(names: &'a [Element], want: &str) -> Vec<&'a Element> {
    let want = want.trim().to_lowercase();
    let named = |el: &&Element| plain(el).map(|text| text.to_lowercase());
    let exact: Vec<&Element> = names
        .iter()
        .filter(|el| named(el).is_some_and(|text| text == want))
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    names
        .iter()
        .filter(|el| named(el).is_some_and(|text| text.contains(&want)))
        .collect()
}

/// The dropdown of the row named by `name`: the one whose path shares the most segments with the
/// name's. Each row holds its name and its dropdown side by side.
fn row_dropdown<'a>(name: &Element, dropdowns: &'a [Element]) -> Option<&'a Element> {
    dropdowns
        .iter()
        .max_by_key(|dropdown| shared_segments(&name.path, &dropdown.path))
}

/// One responsibility row as the popup shows it: its name, its dropdown and who holds it.
#[derive(Clone, Debug, Default)]
struct RespRow {
    name: String,
    dropdown: Option<Element>,
    person: Option<String>,
    job: Option<String>,
}

fn responsibility_row(menu: &str, want: &str) -> Result<RespRow, ToolError> {
    let names = shown(json!({ "name": "RespNameText", "under": menu, "limit": 60 }))?;
    let matches = responsibility_matches(&names, want);
    let name = match matches.as_slice() {
        [one] => (*one).clone(),
        [] => {
            return Err(ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("no responsibility matches {want:?}"),
                "Call game_staff_responsibilities_read to see the responsibility names; nothing was pressed.",
            ));
        }
        many => {
            let names: Vec<String> = many.iter().filter_map(|el| plain(el)).collect();
            return Err(ToolError::invalid(
                format!("{want:?} matches {} responsibilities", names.len()),
                "Pass one of the names exactly; nothing was pressed.",
            )
            .with_details(json!({ "matches": names })));
        }
    };
    let dropdowns = shown(json!({ "name": ASSIGNABLE_STAFF, "under": menu, "limit": 60 }))?;
    let dropdown = row_dropdown(&name, &dropdowns).cloned();
    let (person, job) = match &dropdown {
        Some(dropdown) => {
            let texts = shown(json!({ "type": "SIText", "under": dropdown.path, "limit": 8 }))?;
            let named = |wanted: &str| {
                texts
                    .iter()
                    .find(|el| el.name.as_deref() == Some(wanted))
                    .and_then(plain)
            };
            (named("PersonName"), named("PersonJob"))
        }
        None => (None, None),
    };
    Ok(RespRow {
        name: plain(&name).unwrap_or_default(),
        dropdown,
        person,
        job,
    })
}

/// The popup's own element (`FloatingElement`), whose last child is an open dropdown's list.
fn floating_menu() -> Result<Option<Element>, ToolError> {
    Ok(find(json!({ "name": MENU, "limit": 3 }))?
        .into_iter()
        .next())
}

/// The people an open responsibility dropdown offers: (name, job, the name's text to press).
fn assignable_options(menu: &Element) -> Result<Vec<(String, Option<String>, Element)>, ToolError> {
    if menu.children < 2 {
        return Ok(Vec::new());
    }
    let list = format!("{}/{}", menu.path, menu.children - 1);
    let texts = shown(json!({ "type": "SIText", "under": list, "limit": 120 }))?;
    let mut options: Vec<(String, Option<String>, Element)> = Vec::new();
    for el in texts {
        match el.name.as_deref() {
            Some("SIText-Person") => {
                if let Some(name) = plain(&el) {
                    options.push((name, None, el));
                }
            }
            Some("SIText-Job") => {
                if let Some(last) = options.last_mut()
                    && last.1.is_none()
                {
                    last.1 = plain(&el)
                        .map(|job| job.trim_matches(|c| c == '(' || c == ')').to_string());
                }
            }
            _ => {}
        }
    }
    Ok(options)
}

/// Close an open dropdown list by pressing the dropdown's own label (`SIDropdown.HideDropdown`).
fn close_assignable_list(dropdown: &Element) -> Result<bool, ToolError> {
    let open = |menu: &Option<Element>| menu.as_ref().is_some_and(|menu| menu.children > 1);
    if !open(&floating_menu()?) {
        return Ok(true);
    }
    if let Some(label) = shown(json!({ "type": "SIText", "under": dropdown.path, "limit": 8 }))?
        .into_iter()
        .find(|el| el.name.as_deref() == Some("PersonName"))
    {
        press(&label)?;
    }
    Ok(read_until(MENU_TRIES, floating_menu, |menu| !open(menu))?.0)
}

/// The popup's edit-session button under `anchor` ("ConfirmEnabled", "ResetEnabled").
fn edit_session_button(menu: &str, anchor: &str) -> Result<Option<Element>, ToolError> {
    Ok(
        shown(json!({ "type": "SIText", "under": menu, "limit": 200 }))?
            .into_iter()
            .find(|el| el.under("TeamSettingsEditSessionActionsButtons") && el.under(anchor)),
    )
}

fn scroll_to_responsibility_row(menu: &str, exact_name: &str) -> Result<RespRow, ToolError> {
    let find_exact = || -> Result<Option<RespRow>, ToolError> {
        let names = shown(json!({ "name": "RespNameText", "under": menu, "limit": 80 }))?;
        if names
            .iter()
            .any(|el| plain(el).as_deref() == Some(exact_name))
        {
            return Ok(Some(responsibility_row(menu, exact_name)?));
        }
        Ok(None)
    };
    let row = if let Some(scroll) = outer_responsibilities_scroll(menu)? {
        scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, find_exact)?
    } else {
        find_exact()?
    };
    row.ok_or_else(|| {
        not_confirmed(
            "assign responsibility",
            format!("{exact_name:?} could not be scrolled into view"),
        )
    })
}

/// Locate the unique responsibility matching `want` across all four Responsibilities popups
/// (scrolling each popup's outer virtualised list), returning `(screen, menu, row)` with that row
/// visible in view so its dropdown can be pressed immediately.
fn locate_responsibility_for_assign(
    want: &str,
) -> Result<(&'static str, String, RespRow), ToolError> {
    let needle = want.trim().to_lowercase();
    let mut matches: Vec<(&'static str, String)> = Vec::new();
    for (_, screen) in RESP_SCREENS {
        let menu = open_responsibilities_for(screen)?;
        let mut collect = || -> Result<Option<(&'static str, String, RespRow)>, ToolError> {
            let names = shown(json!({ "name": "RespNameText", "under": menu, "limit": 80 }))?;
            for el in &names {
                let Some(text) = plain(el) else { continue };
                let lower = text.to_lowercase();
                if lower == needle {
                    let row = responsibility_row(&menu, &text)?;
                    return Ok(Some((screen, menu.clone(), row)));
                }
                if lower.contains(&needle)
                    && !matches
                        .iter()
                        .any(|(_, seen)| seen.eq_ignore_ascii_case(&text))
                {
                    matches.push((screen, text));
                }
            }
            Ok(None)
        };
        let exact = if let Some(scroll) = outer_responsibilities_scroll(&menu)? {
            scan_list(&scroll.path, RESP_SCROLL_STEP, LIST_VIEWS, collect)?
        } else {
            collect()?
        };
        if let Some(found) = exact {
            return Ok(found);
        }
    }

    match matches.as_slice() {
        [] => Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("no responsibility matches {want:?}"),
            "Call game_staff_responsibilities_read to see the responsibility names; nothing was pressed.",
        )),
        [(screen, exact_name)] => {
            let menu = open_responsibilities_for(screen)?;
            let row = scroll_to_responsibility_row(&menu, exact_name)?;
            Ok((screen, menu, row))
        }
        many => {
            let names: Vec<String> = many.iter().map(|(_, n)| n.clone()).collect();
            Err(ToolError::invalid(
                format!("{want:?} matches {} responsibilities", names.len()),
                "Pass one of the names exactly; nothing was pressed.",
            )
            .with_details(json!({ "matches": names })))
        }
    }
}

/// The `game_staff_responsibility_assign` tool: give one responsibility to a named member of
/// staff through the row's dropdown in the Responsibilities popup, then Confirm the popup's edit.
pub fn staff_responsibility_assign(arguments: &Value) -> ToolResult {
    let text_arg = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let want = text_arg("responsibility").ok_or_else(|| {
        ToolError::invalid(
            "responsibility is required",
            "Pass a responsibility's name from game_staff_responsibilities_read.",
        )
    })?;
    let person = text_arg("person").ok_or_else(|| {
        ToolError::invalid(
            "person is required",
            "Pass the staff member's name; without confirm the tool lists who the dropdown offers.",
        )
    })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let step = "assign responsibility";

    let (screen, menu, row) = locate_responsibility_for_assign(want)?;
    let before = json!({ "person": row.person, "job": row.job });
    let Some(dropdown) = row.dropdown.clone() else {
        return Err(not_confirmed(
            step,
            format!("{:?} shows no staff dropdown", row.name),
        ));
    };
    if !dropdown.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("{:?} cannot be reassigned: its dropdown is disabled", row.name),
            "The game fixes who holds it (for example the team selection of a side the manager does not run); nothing was pressed.",
        )
        .with_details(json!({ "responsibility": row.name, "before": before })));
    }
    if row
        .person
        .as_deref()
        .is_some_and(|held| same_name(held, person))
    {
        return Ok(json!({
            "responsibility": row.name,
            "confirmed": confirm,
            "changed": false,
            "before": before,
            "after": before,
        }));
    }

    press(&dropdown)?;
    let opened = poll_for(MENU_TRIES, || {
        Ok(floating_menu()?.filter(|menu| menu.children > 1))
    })?
    .ok_or_else(|| not_confirmed(step, format!("the dropdown of {:?} did not open", row.name)))?;
    let options = assignable_options(&opened)?;
    let offered: Vec<Value> = options
        .iter()
        .map(|(name, job, _)| json!({ "name": name, "job": job }))
        .collect();
    let choice = options
        .iter()
        .find(|(name, _, _)| same_name(name, person))
        .map(|(_, _, el)| el.clone());
    let Some(choice) = choice.filter(|_| confirm) else {
        let closed = close_assignable_list(&dropdown)?;
        if choice_missing(&options, person) {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("the dropdown of {:?} does not offer {person:?}", row.name),
                "Pass one of the offered names; nothing was changed.",
            )
            .with_details(json!({ "offered": offered, "list_closed": closed })));
        }
        return Ok(json!({
            "responsibility": row.name,
            "confirmed": false,
            "changed": false,
            "before": before,
            "offered": offered,
            "list_closed": closed,
        }));
    };
    press(&choice)?;
    let (picked, after) = read_until(
        READ_BACK_TRIES,
        || responsibility_row(&menu, &row.name).map(Some),
        |after: &Option<RespRow>| {
            after
                .as_ref()
                .and_then(|after| after.person.as_deref())
                .is_some_and(|held| same_name(held, person))
        },
    )?;
    close_assignable_list(&dropdown)?;
    if !picked {
        // Undo whatever the press did before reporting it.
        if let Some(reset) = edit_session_button(&menu, "ResetEnabled")? {
            press(&reset)?;
        }
        return Err(not_confirmed(
            step,
            format!(
                "picking {person:?} for {:?} did not show in the row; Reset was pressed",
                row.name
            ),
        )
        .with_details(
            json!({ "after": after.map(|a| json!({ "person": a.person, "job": a.job })) }),
        ));
    }
    let confirm_button = edit_session_button(&menu, "ConfirmEnabled")?
        .ok_or_else(|| not_confirmed(step, "the popup shows no Confirm button"))?;
    press(&confirm_button)?;
    // Confirm closes the popup; read the row back from a fresh one.
    read_until(MENU_TRIES, floating_menu, |menu| {
        menu.as_ref().is_none_or(|menu| menu.children == 0)
    })?;
    let reopened = open_responsibilities_for(screen)?;
    let after = scroll_to_responsibility_row(&reopened, &row.name)?;
    let held = after
        .person
        .as_deref()
        .is_some_and(|held| same_name(held, person));
    let after = json!({ "person": after.person, "job": after.job });
    if !held {
        return Err(not_confirmed(
            step,
            format!("after Confirm, {:?} is not held by {person:?}", row.name),
        )
        .with_details(json!({ "before": before, "after": after })));
    }
    Ok(json!({
        "responsibility": row.name,
        "confirmed": true,
        "changed": true,
        "before": before,
        "after": after,
    }))
}

fn choice_missing(options: &[(String, Option<String>, Element)], person: &str) -> bool {
    !options.iter().any(|(name, _, _)| same_name(name, person))
}

fn match_label_score(label: &str, query: &str) -> Option<u8> {
    let l = label.trim().to_lowercase();
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    if l == q {
        Some(2)
    } else if l.contains(&q) {
        Some(1)
    } else {
        None
    }
}

pub(super) fn dropdown_rows_under(
    menu_child_path: &str,
) -> Result<Vec<(String, Element, Option<Element>)>, ToolError> {
    let rows = find(json!({ "type": "DropdownRow", "under": menu_child_path, "limit": 50 }))?;
    let mut out = Vec::new();
    for row in rows {
        if !row.shown {
            continue;
        }
        let label = shown(json!({ "type": "SIText", "under": row.path, "limit": 10 }))?
            .into_iter()
            .find(|t| t.name.as_deref() != Some("TooltipLabel") && plain(t).is_some());
        let Some(label_el) = label else {
            continue;
        };
        let Some(text) = plain(&label_el) else {
            continue;
        };
        let child_dd = find(json!({
            "name": CHILD_DROPDOWN,
            "under": row.path,
            "limit": 3,
        }))?
        .into_iter()
        .find(|el| el.shown);
        out.push((text, label_el, child_dd));
    }
    Ok(out)
}

type MenuRow = (String, Element, Option<Element>);

/// The open board request menu: a shown `Menu` whose first level lists dropdown rows. Every
/// candidate is looked at, since other shown `FloatingElement`s with children may come first:
/// a tooltip, or the Club Vision navigation menu, whose entries are `NavEntry` texts.
fn board_request_menu() -> Result<Option<Element>, ToolError> {
    for menu in find(json!({ "name": MENU, "limit": 5 }))? {
        if !menu.shown || menu.children == 0 {
            continue;
        }
        let first = format!("{}/0", menu.path);
        let nav =
            shown(json!({ "type": "SIText", "name": "NavEntry", "under": first, "limit": 1 }))?;
        if nav.is_empty() && !dropdown_rows_under(&first)?.is_empty() {
            return Ok(Some(menu));
        }
    }
    Ok(None)
}

/// The open menu's category submenu: its last level, when it has more than one, with its rows.
fn board_request_submenu() -> Result<Option<(String, Vec<MenuRow>)>, ToolError> {
    let Some(menu) = board_request_menu()? else {
        return Ok(None);
    };
    if menu.children < 2 {
        return Ok(None);
    }
    let path = format!("{}/{}", menu.path, menu.children - 1);
    let rows = dropdown_rows_under(&path)?;
    Ok((!rows.is_empty()).then_some((path, rows)))
}

fn row_labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter().map(|(label, _, _)| label.clone()).collect()
}

/// The label inside `MakeBoardRequestButton`, the target that makes `SIDropdown.ShowDropdown`
/// trigger cleanly. Pressing it toggles the menu: it opens a closed menu and closes an open one.
fn board_request_button(vision_root: &str) -> Result<Element, ToolError> {
    let button = wait_for(CLUB_VISION_CARD, "MakeBoardRequestButton showing", || {
        Ok(find(json!({
            "name": MAKE_BOARD_REQUEST_BUTTON,
            "under": vision_root,
            "limit": 5,
        }))?
        .into_iter()
        .find(|el| el.shown))
    })?;
    Ok(
        shown(json!({ "type": "SIText", "under": button.path, "limit": 5 }))?
            .into_iter()
            .next()
            .unwrap_or(button),
    )
}

/// Open the board request menu, or take it as it is when it is already open: the button toggles
/// it, so a press would close a menu an earlier call left open (#170).
fn open_board_request_menu(vision_root: &str) -> Result<Element, ToolError> {
    if let Some(menu) = board_request_menu()? {
        return Ok(menu);
    }
    press(&board_request_button(vision_root)?)?;
    wait_for(
        CLUB_VISION_CARD,
        "board request menu opening",
        board_request_menu,
    )
}

/// Close the board request menu if it is open, so the card is left as it was found. Best effort:
/// a menu that stays open is taken as it is by the next call.
fn close_board_request_menu(vision_root: &str) -> Result<(), ToolError> {
    if board_request_menu()?.is_none() {
        return Ok(());
    }
    press(&board_request_button(vision_root)?)?;
    let _ = poll_for(MENU_TRIES, || {
        Ok(board_request_menu()?.is_none().then_some(()))
    })?;
    Ok(())
}

/// Open a category's submenu by pressing its `ChildDropdown`, and return the submenu's path and
/// rows. A submenu already open for another category is replaced, which a read tells apart by
/// its rows changing.
///
/// `expect_change` says another category's submenu is the open one, so its rows must change:
/// rows that stay the same mean the press was dropped or is slow, and are never taken as this
/// category's. The press is tried once more, then the call fails. Without it, the open submenu
/// may be this category's own (a menu an earlier call left open): pressing it toggles it closed
/// (#135 for the player's Interacção menu), so unchanged rows are taken, or a closed submenu is
/// pressed once more.
fn open_board_request_category(
    dd: &Element,
    expect_change: bool,
) -> Result<(String, Vec<MenuRow>), ToolError> {
    let before = board_request_submenu()?.map(|(_, rows)| row_labels(&rows));
    let changed =
        || Ok(board_request_submenu()?.filter(|(_, rows)| Some(row_labels(rows)) != before));
    press(dd)?;
    if let Some(found) = poll_for(MENU_TRIES, changed)? {
        return Ok(found);
    }
    if expect_change {
        press(dd)?;
        return poll_for(MENU_TRIES, changed)?.ok_or_else(|| {
            not_confirmed(
                CLUB_VISION_CARD,
                "board request category submenu did not replace the one open before it",
            )
        });
    }
    // The rows did not change: either this category's submenu was the open one and is still
    // shown, or the press toggled it closed.
    if let Some(found) = board_request_submenu()? {
        return Ok(found);
    }
    press(dd)?;
    wait_for(
        CLUB_VISION_CARD,
        "board request submenu opening",
        board_request_submenu,
    )
}

/// The `game_board_request_make` tool: list available board requests under `ClubVisionCard` ->
/// "Fazer Pedido à Direcção" (expanding each category's `ChildDropdown` submenu), or submit a
/// matching request and confirm the resulting `GenericModalDialog`. A listing, or a request that
/// matches nothing, closes the menu again.
pub fn board_request_make(arguments: &Value) -> ToolResult {
    let want_request = arguments
        .get("request")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_category = arguments
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let vision_root = open_club_vision()?;
    let menu = open_board_request_menu(&vision_root)?;
    let root_menu_path = format!("{}/0", menu.path);
    let top_rows = dropdown_rows_under(&root_menu_path)?;

    let mut categories_out: Vec<Value> = Vec::new();
    let mut flat_requests: Vec<Value> = Vec::new();

    // Candidate to submit: (score, category_name, label_text, optional_child_dd_to_reopen, item_element)
    let mut best_match: Option<(u8, Option<String>, String, Option<Element>, Element)> = None;
    // The category whose submenu is open now, with the submenu's path.
    let mut last_opened: Option<(String, String)> = None;

    for (top_label, top_el, child_dd) in top_rows {
        if let Some(cat_filter) = want_category {
            if match_label_score(&top_label, cat_filter).is_none() {
                continue;
            }
        }
        if let Some(dd) = child_dd {
            // Category with nested submenu.
            let (sub_menu, sub_rows) = open_board_request_category(&dd, last_opened.is_some())?;
            last_opened = Some((top_label.clone(), sub_menu));
            let mut sub_names = Vec::new();
            for (sub_label, sub_el, _) in sub_rows {
                sub_names.push(sub_label.clone());
                flat_requests.push(json!({
                    "category": top_label,
                    "request": sub_label,
                }));
                if let Some(q) = want_request {
                    if let Some(score) = match_label_score(&sub_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((
                                score,
                                Some(top_label.clone()),
                                sub_label,
                                Some(dd.clone()),
                                sub_el,
                            ));
                        }
                    }
                }
            }
            categories_out.push(json!({
                "category": top_label,
                "requests": sub_names,
            }));
        } else {
            // Direct top-level leaf request.
            flat_requests.push(json!({
                "category": null,
                "request": top_label,
            }));
            categories_out.push(json!({
                "category": null,
                "requests": [top_label],
            }));
            if let Some(q) = want_request {
                if let Some(score) = match_label_score(&top_label, q) {
                    if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best_match = Some((score, None, top_label, None, top_el));
                    }
                }
            }
        }
    }

    let Some(want) = want_request else {
        close_board_request_menu(&vision_root)?;
        return Ok(json!({
            "submitted": false,
            "count": flat_requests.len(),
            "categories": categories_out,
            "requests": flat_requests,
            "note": "Pass `request` (and optionally `category`) to submit one of these board requests.",
        }));
    };

    let Some((_, matched_cat, matched_req, reopen_dd, matched_el)) = best_match else {
        close_board_request_menu(&vision_root)?;
        return Err(ToolError::invalid(
            format!("no board request matching \"{want}\""),
            format!(
                "Available requests: {}",
                flat_requests
                    .iter()
                    .filter_map(|v| v["request"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };

    // A request inside a category is pressed in its live submenu. When that submenu is the one
    // still open (the category filter scanned only it, or it was scanned last), pressing its
    // `ChildDropdown` again would toggle it closed (#170): its rows are re-read instead.
    // Otherwise the category is opened again and its rows read once they replace the last
    // category's, so a stale row at the same path is never pressed.
    let target_el = if let Some(dd) = reopen_dd {
        let open_path = last_opened
            .filter(|(label, _)| matched_cat.as_deref() == Some(label.as_str()))
            .map(|(_, path)| path);
        let rows = match open_path {
            Some(path) => dropdown_rows_under(&path)?,
            // Another category's submenu is open: its rows must be replaced.
            None => open_board_request_category(&dd, true)?.1,
        };
        rows.into_iter()
            .find(|(label, _, _)| label == &matched_req)
            .map(|(_, el, _)| el)
            .ok_or_else(|| {
                not_confirmed(
                    CLUB_VISION_CARD,
                    format!(
                        "board request {matched_req:?} is not in the {} submenu once reopened",
                        matched_cat.as_deref().unwrap_or("category")
                    ),
                )
            })?
    } else {
        matched_el
    };

    press(&target_el)?;
    pause();

    // Handle confirmation/acknowledgement modal dialog if one opened.
    let mut dialog_title: Option<String> = None;
    let mut dialog_message: Option<String> = None;
    let mut dialog_confirmed = false;
    if panel_open(MODAL_DIALOG)? {
        if let Some(modal) = find(json!({ "name": MODAL_DIALOG, "limit": 3 }))?
            .into_iter()
            .next()
        {
            let modal_texts = shown(json!({ "type": "SIText", "under": modal.path, "limit": 30 }))?;
            for t in &modal_texts {
                match t.name.as_deref() {
                    Some("dialog-title") => dialog_title = plain(t),
                    Some("dialog-description") => dialog_message = plain(t),
                    _ => {}
                }
            }
            if let Some(ok_btn) = crate::game::career::dialog_button(&modal_texts, true) {
                press(&ok_btn)?;
                dialog_confirmed = panel_closes(MODAL_DIALOG, MODAL_TRIES)?;
            }
        }
    }

    Ok(json!({
        "submitted": true,
        "category": matched_cat,
        "request": matched_req,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

const RECRUITMENT_SCREEN: &str = "RecruitmentScreen";
const JOB_CENTRE_CARD: &str = "JobCentreCard";
const CLUB_ALL_STAFF_TOOL: &str = "ClubAllStaffTool";
const NON_PLAYER_REPORT: &str = "NonPlayerReport";
const STAFF_RECRUITMENT_LABELS: [&str; 2] = ["recrutamento de equipa técnica", "staff recruitment"];
const JOB_ADVERTS_LABELS: [&str; 2] = ["anúncios para elementos da equipa técnica", "job centre"];
const STAFF_TAB_LABELS: [&str; 2] = ["equipa técnica", "staff"];
const ALL_STAFF_TAB_LABELS: [&str; 2] = ["todos os funcionários", "all staff"];
const CONTRACT_TAB_LABELS: [&str; 2] = ["contrato", "contract"];
const TERMINATE_LABELS: [&str; 2] = ["terminar contrato", "terminate contract"];
/// The menu builds this entry's text from game data: neither language's text has a label id, and
/// its `DropdownRow` carries no name or class the other entries lack (#50).
const MUTUAL_LABELS: [&str; 2] = ["rescisão amigável", "mutual termination"];

/// Whether `text` is the responsibility row's delegate or take-control button.
fn is_delegate_action(text: &str) -> bool {
    is_label(text, &["delegar", "delegate"])
        || contains_label(text, &["assumir controlo", "take control"])
}

fn matches_any_label(text: &str, labels: &[&str]) -> bool {
    crate::game::labels::contains_label(text, labels)
}

/// Open RecruitmentScreen's "Recrutamento de Equipa Técnica" menu and return the path of the
/// menu level that lists its entries. A wide window shows it on the bar as a dropdown; a narrow
/// one folds it under "Mais", where it is a submenu.
fn staff_recruitment_menu(step: &str) -> Result<String, ToolError> {
    let (target, folded) = wait_for(step, "Staff Recruitment or the More tab", || {
        if let Some(entry) = nav_entry(&STAFF_RECRUITMENT_LABELS)? {
            return Ok(Some((entry, false)));
        }
        Ok(more_tab()?.map(|more| (more, true)))
    })?;
    press(&target)?;
    if folded {
        let menu = wait_for(step, "More menu opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
        let Some((_, _, Some(child_dd))) = top_rows
            .into_iter()
            .find(|(label, _, _)| matches_any_label(label, &STAFF_RECRUITMENT_LABELS))
        else {
            return Err(not_confirmed(
                step,
                "Staff Recruitment submenu not found under RecruitmentScreen -> More",
            ));
        };
        press(&child_dd)?;
    }
    // Folded, the submenu opens as the menu's second level; on the bar, as its only one.
    let levels = if folded { 2 } else { 1 };
    wait_for(step, "Staff Recruitment menu opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children >= levels)
            .map(|m| format!("{}/{}", m.path, m.children - 1)))
    })
}

fn open_job_centre() -> Result<String, ToolError> {
    if !panel_open(JOB_CENTRE_CARD)? && !open_by_event(RECRUITMENT_SCREEN, JOB_CENTRE_CARD)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(JOB_CENTRE_CARD, RECRUITMENT_SCREEN)?;
        pause();
        let sub_menu = staff_recruitment_menu(JOB_CENTRE_CARD)?;
        let advert_entry = dropdown_rows_under(&sub_menu)?
            .into_iter()
            .find(|(label, _, _)| matches_any_label(label, &JOB_ADVERTS_LABELS))
            .map(|(_, el, _)| el)
            .ok_or_else(|| {
                not_confirmed(
                    JOB_CENTRE_CARD,
                    "Job Adverts entry not found under Staff Recruitment submenu",
                )
            })?;
        press(&advert_entry)?;
        wait_for_panel(JOB_CENTRE_CARD, JOB_CENTRE_CARD)?;
        pause();
    }
    find(json!({ "name": JOB_CENTRE_CARD, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(JOB_CENTRE_CARD, "JobCentreCard not found in UI tree"))
}

pub(crate) fn wait_for_modal_and_handle(
    confirm: bool,
) -> Result<(Option<String>, Option<String>, bool), ToolError> {
    let Some(modal) = wait_for_modal()? else {
        return Ok((None, None, false));
    };
    let closed = answer_modal(&modal, confirm)?;
    Ok((modal.title, modal.message, closed))
}

/// A `GenericModalDialog` the game shows: its title, its message, and its texts (the buttons
/// among them).
pub(crate) struct Modal {
    pub(crate) title: Option<String>,
    pub(crate) message: Option<String>,
    texts: Vec<Element>,
}

/// Wait for the game's modal dialog and read it, answering nothing. `None` when no dialog opens.
pub(crate) fn wait_for_modal() -> Result<Option<Modal>, ToolError> {
    if !panel_opens(MODAL_DIALOG, 10)? {
        return Ok(None);
    }
    read_modal()
}

/// Read the modal dialog on screen now, or `None` when there is none.
fn read_modal() -> Result<Option<Modal>, ToolError> {
    let Some(modal) = find(json!({ "name": MODAL_DIALOG, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    let texts = shown(json!({ "type": "SIText", "under": modal.path, "limit": 30 }))?;
    let mut title = None;
    let mut message = None;
    for t in &texts {
        match t.name.as_deref() {
            Some("dialog-title") => title = plain(t),
            Some("dialog-description") => message = plain(t),
            _ => {}
        }
    }
    Ok(Some(Modal {
        title,
        message,
        texts,
    }))
}

/// Answer `modal` with its confirm button (`confirm`) or its cancel button, and return whether
/// the dialog closed. `false` when the dialog has no such button.
pub(crate) fn answer_modal(modal: &Modal, confirm: bool) -> Result<bool, ToolError> {
    let Some(button) = crate::game::career::dialog_button(&modal.texts, confirm) else {
        return Ok(false);
    };
    press(&button)?;
    panel_closes(MODAL_DIALOG, 10)
}

/// What a modal left behind once answered: a different dialog that replaced it.
enum AfterAnswer {
    Closed,
    Replaced(Modal),
}

/// Answer `modal` like [`answer_modal`], and when the game swaps it for a second, informational
/// dialog (one confirm button, no cancel: "Teste Proposto … [Ok]" after "Oferecer período de
/// experiência a …?", live 2026-12-09) press that dialog's button too, so no modal is left on
/// screen. Returns whether every dialog closed and the follow-up dialog's title and message. A
/// follow-up that asks a question (it has a cancel button) is left open and reported unanswered.
pub(crate) fn answer_modal_chain(
    modal: &Modal,
    confirm: bool,
) -> Result<(bool, Option<Modal>), ToolError> {
    let Some(button) = crate::game::career::dialog_button(&modal.texts, confirm) else {
        return Ok((false, None));
    };
    press(&button)?;
    let after = poll_for(10, || {
        if !panel_open(MODAL_DIALOG)? {
            return Ok(Some(AfterAnswer::Closed));
        }
        // A dialog still drawing its texts has no button yet; poll again until it does.
        Ok(read_modal()?
            .filter(|next| next.title != modal.title || next.message != modal.message)
            .filter(|next| crate::game::career::dialog_button(&next.texts, true).is_some())
            .map(AfterAnswer::Replaced))
    })?;
    let next = match after {
        None => return Ok((false, None)),
        Some(AfterAnswer::Closed) => return Ok((true, None)),
        Some(AfterAnswer::Replaced(next)) => next,
    };
    let informational = crate::game::career::dialog_button(&next.texts, false).is_none();
    let closed = match crate::game::career::dialog_button(&next.texts, true) {
        Some(ok) if informational => {
            press(&ok)?;
            panel_closes(MODAL_DIALOG, 10)?
        }
        _ => false,
    };
    Ok((closed, Some(next)))
}

/// The open `Colocar Anúncio` menu: a shown `Menu` whose first level lists dropdown rows. Other
/// shown `FloatingElement`s with children (a tooltip, a navigation menu of `NavEntry` texts) are
/// skipped.
fn job_advert_menu() -> Result<Option<Element>, ToolError> {
    for menu in find(json!({ "name": MENU, "limit": 5 }))? {
        if !menu.shown || menu.children == 0 {
            continue;
        }
        let first = format!("{}/0", menu.path);
        let nav =
            shown(json!({ "type": "SIText", "name": "NavEntry", "under": first, "limit": 1 }))?;
        if nav.is_empty() && !dropdown_rows_under(&first)?.is_empty() {
            return Ok(Some(menu));
        }
    }
    Ok(None)
}

/// The open department submenu: the menu's last level, when it has more than one, with its rows.
fn job_advert_submenu() -> Result<Option<(String, Vec<JobMenuRow>)>, ToolError> {
    let Some(menu) = job_advert_menu()? else {
        return Ok(None);
    };
    if menu.children < 2 {
        return Ok(None);
    }
    let path = format!("{}/{}", menu.path, menu.children - 1);
    let rows = dropdown_rows_under(&path)?;
    Ok((!rows.is_empty()).then_some((path, rows)))
}

type JobMenuRow = (String, Element, Option<Element>);

/// The label inside `place-advert-action-button`. Pressing it toggles the menu.
fn job_advert_button(root: &str) -> Result<Element, ToolError> {
    let wrap = wait_for(
        JOB_CENTRE_CARD,
        "place-advert-action-button showing",
        || {
            Ok(find(json!({
                "name": "place-advert-action-button",
                "under": root,
                "limit": 5,
            }))?
            .into_iter()
            .find(|el| el.shown))
        },
    )?;
    Ok(
        shown(json!({ "type": "SIText", "under": wrap.path, "limit": 5 }))?
            .into_iter()
            .next()
            .unwrap_or(wrap),
    )
}

/// Open the `Colocar Anúncio` menu, or take it as it is when an earlier call left it open: the
/// button toggles it, so a press would close it.
fn open_job_advert_menu(root: &str) -> Result<Element, ToolError> {
    if let Some(menu) = job_advert_menu()? {
        return Ok(menu);
    }
    press(&job_advert_button(root)?)?;
    wait_for(
        JOB_CENTRE_CARD,
        "Colocar Anúncio dropdown opening",
        job_advert_menu,
    )
}

/// Close the `Colocar Anúncio` menu if it is open. Best effort: a menu that stays open is taken as
/// it is by the next call.
fn close_job_advert_menu(root: &str) -> Result<(), ToolError> {
    if job_advert_menu()?.is_none() {
        return Ok(());
    }
    press(&job_advert_button(root)?)?;
    let _ = poll_for(MENU_TRIES, || {
        Ok(job_advert_menu()?.is_none().then_some(()))
    })?;
    Ok(())
}

/// Open a department's submenu by pressing its `ChildDropdown`, and return its path and rows.
///
/// `expect_change` says another department's submenu is the open one, so the rows must change:
/// rows that stay the same are never taken as this department's; the press is tried once more,
/// then the call fails. Without it, a submenu an earlier call left open may be this department's
/// own or another's: the press toggles its own closed, so a submenu that closes is pressed open
/// again (#186). Rows that stay as they were are never taken either: they may be another
/// department's under a dropped press. The press is tried once more, and the call fails when
/// they still have not changed.
fn open_job_advert_department(
    dd: &Element,
    expect_change: bool,
) -> Result<(String, Vec<JobMenuRow>), ToolError> {
    let labels = |rows: &[JobMenuRow]| -> Vec<String> {
        rows.iter().map(|(label, _, _)| label.clone()).collect()
    };
    let before = job_advert_submenu()?.map(|(_, rows)| labels(&rows));
    let changed = || Ok(job_advert_submenu()?.filter(|(_, rows)| Some(labels(rows)) != before));
    let unchanged = || {
        not_confirmed(
            JOB_CENTRE_CARD,
            "job advert department submenu did not replace the one open before it",
        )
    };
    press(dd)?;
    if let Some(found) = poll_for(MENU_TRIES, changed)? {
        return Ok(found);
    }
    if expect_change {
        press(dd)?;
        return poll_for(MENU_TRIES, changed)?.ok_or_else(unchanged);
    }
    if before.is_some() && job_advert_submenu()?.is_some() {
        // The rows open before still show: the press was dropped, or met this department's own
        // submenu without closing it. One more press either opens this department's rows or
        // closes its own submenu, which is then opened below.
        press(dd)?;
        let changed_or_closed = || {
            Ok(match job_advert_submenu()? {
                None => Some(None),
                Some((_, rows)) if Some(labels(&rows)) == before => None,
                found => Some(found),
            })
        };
        match poll_for(MENU_TRIES, changed_or_closed)? {
            Some(Some(found)) => return Ok(found),
            Some(None) => {}
            None => return Err(unchanged()),
        }
    } else if let Some(found) = job_advert_submenu()? {
        return Ok(found);
    }
    press(dd)?;
    wait_for(
        JOB_CENTRE_CARD,
        "job advert department submenu opening",
        job_advert_submenu,
    )
}

/// The `game_staff_advert_place` tool: open `JobCentreCard` (`RecruitmentScreen` -> Mais ->
/// Recrutamento de Equipa Técnica -> Anúncios), list available roles under `Colocar Anúncio`
/// (`place-advert-action-button`), or place a job advert for a matching `role` (and optional
/// `department`) and confirm the resulting `GenericModalDialog`.
pub fn staff_advert_place(arguments: &Value) -> ToolResult {
    let want_role = arguments
        .get("role")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_dept = arguments
        .get("department")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let root = open_job_centre()?;
    open_job_advert_menu(&root)?;
    let menu = job_advert_menu()?
        .ok_or_else(|| not_confirmed(JOB_CENTRE_CARD, "the Colocar Anúncio menu closed"))?;
    let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;

    let mut departments_out: Vec<Value> = Vec::new();
    let mut flat_roles: Vec<Value> = Vec::new();
    let mut best_match: Option<(u8, Option<String>, String, Option<Element>, Element)> = None;
    // The department whose submenu is open now, with the submenu's path.
    let mut last_opened: Option<(String, String)> = None;

    for (dept_label, dept_el, child_dd) in top_rows {
        if let Some(df) = want_dept {
            if match_label_score(&dept_label, df).is_none() {
                continue;
            }
        }
        if let Some(dd) = child_dd {
            let (sub_menu, sub_rows) = open_job_advert_department(&dd, last_opened.is_some())?;
            last_opened = Some((dept_label.clone(), sub_menu));
            let mut role_names = Vec::new();
            for (role_label, role_el, _) in sub_rows {
                role_names.push(role_label.clone());
                flat_roles.push(json!({
                    "department": dept_label,
                    "role": role_label,
                }));
                if let Some(q) = want_role {
                    if let Some(score) = match_label_score(&role_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((
                                score,
                                Some(dept_label.clone()),
                                role_label,
                                Some(dd.clone()),
                                role_el,
                            ));
                        }
                    }
                }
            }
            departments_out.push(json!({
                "department": dept_label,
                "roles": role_names,
            }));
        } else {
            flat_roles.push(json!({
                "department": null,
                "role": dept_label,
            }));
            if let Some(q) = want_role {
                if let Some(score) = match_label_score(&dept_label, q) {
                    if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best_match = Some((score, None, dept_label, None, dept_el));
                    }
                }
            }
        }
    }

    let Some(want) = want_role else {
        close_job_advert_menu(&root)?;
        return Ok(json!({
            "placed": false,
            "count": flat_roles.len(),
            "departments": departments_out,
            "roles": flat_roles,
            "note": "Pass `role` (and optionally `department`) to place a job advert.",
        }));
    };

    let Some((_, matched_dept, matched_role, reopen_dd, matched_el)) = best_match else {
        close_job_advert_menu(&root)?;
        return Err(ToolError::invalid(
            format!("no staff role matching \"{want}\""),
            format!(
                "Available roles: {}",
                flat_roles
                    .iter()
                    .filter_map(|v| v["role"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };

    // A role inside a department is pressed in its live submenu. When that submenu is the one
    // still open (`department` scanned only it, or it was scanned last), pressing its
    // `ChildDropdown` again would toggle it closed (#186, as #170 and #135): its rows are re-read
    // instead. Otherwise the department is opened again and its rows read once they replace the
    // last department's, so a stale row at the same path is never pressed.
    let target_el = if let Some(dd) = reopen_dd {
        let open_path = last_opened
            .filter(|(label, _)| matched_dept.as_deref() == Some(label.as_str()))
            .map(|(_, path)| path);
        let rows = match open_path {
            Some(path) => dropdown_rows_under(&path)?,
            None => open_job_advert_department(&dd, true)?.1,
        };
        rows.into_iter()
            .find(|(label, _, _)| label == &matched_role)
            .map(|(_, el, _)| el)
            .ok_or_else(|| {
                not_confirmed(
                    JOB_CENTRE_CARD,
                    format!(
                        "role {matched_role:?} is not in the {} submenu once reopened",
                        matched_dept.as_deref().unwrap_or("department")
                    ),
                )
            })?
    } else {
        matched_el
    };

    press(&target_el)?;
    let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;

    Ok(json!({
        "placed": true,
        "department": matched_dept,
        "role": matched_role,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

/// The label path to `ClubAllStaffTool`, behind the event: the Equipa Técnica tab on
/// `ClubScreen`.
fn open_all_staff_by_label() -> Result<(), ToolError> {
    let staff_tab = wait_for(
        CLUB_ALL_STAFF_TOOL,
        "Equipa Técnica tab on ClubScreen",
        || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &STAFF_TAB_LABELS))
                }))
        },
    )?;
    press(&staff_tab)?;
    wait_for_panel(CLUB_ALL_STAFF_TOOL, CLUB_ALL_STAFF_TOOL)?;
    pause();
    Ok(())
}

/// The `game_staff_dismiss` tool: open a club staff member's `NonPlayerReport` via
/// `ClubScreen` -> Equipa Técnica (`ClubAllStaffTool`) -> Todos os Funcionários, open their
/// Contrato menu, trigger "Terminar Contrato" (`mode: terminate`) or "Rescisão Amigável"
/// (`mode: mutual`), and confirm (`confirm: true`) or cancel (`confirm: false`, default) the
/// confirmation `GenericModalDialog`.
pub fn staff_dismiss(arguments: &Value) -> ToolResult {
    let staff = arguments
        .get("staff")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "staff is required",
                "Pass the staff member's name (for example from save_staff_list).",
            )
        })?;
    let mode = arguments
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(str::to_lowercase)
        .unwrap_or_else(|| "terminate".to_string());
    if mode != "terminate" && mode != "mutual" {
        return Err(ToolError::invalid(
            format!("unknown mode {mode:?}"),
            "Pass mode as \"terminate\" or \"mutual\".",
        ));
    }
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    // Always bring ClubScreen to front, then open Equipa Técnica -> Todos os Funcionários.
    bridge::open_tab(Some(CLUB_SCREEN))?;
    wait_for_panel(CLUB_ALL_STAFF_TOOL, CLUB_SCREEN)?;
    pause();
    if !open_by_event(CLUB_SCREEN, CLUB_ALL_STAFF_TOOL)? {
        open_all_staff_by_label()?;
    }

    let all_staff_root = find(json!({ "name": CLUB_ALL_STAFF_TOOL, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(CLUB_ALL_STAFF_TOOL, "ClubAllStaffTool not found"))?;
    let all_tab = wait_for(CLUB_ALL_STAFF_TOOL, "Todos os Funcionários tab", || {
        Ok(shown(json!({
            "name": "navigation-tab-title-text",
            "under": all_staff_root,
            "limit": 20,
        }))?
        .into_iter()
        .find(|el| {
            plain(el)
                .as_deref()
                .is_some_and(|s| matches_any_label(s, &ALL_STAFF_TAB_LABELS))
        }))
    })?;
    press(&all_tab)?;
    pause();

    let staff_link = wait_for(
        CLUB_ALL_STAFF_TOOL,
        "staff link in StaffContractsTable",
        || {
            // Only link texts: the whole tool holds more texts than ui_find returns (200), which
            // hid the table's later rows.
            let texts = shown(json!({
                "type": "SIText",
                "under": all_staff_root,
                "text": "link=\"0\"",
                "limit": 200,
            }))?;
            let mut best: Option<(u8, String, Element)> = None;
            for el in texts {
                if !el.under("StaffContractsTable") {
                    continue;
                }
                if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
                    continue;
                }
                let Some(name) = plain(&el) else {
                    continue;
                };
                if let Some(score) = match_label_score(&name, staff) {
                    if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best = Some((score, name, el));
                    }
                }
            }
            Ok(best.map(|(_, name, el)| (name, el)))
        },
    )?;
    let (matched_name, link_el) = staff_link;

    bridge::ui_follow_link(&link_el.path, None, 0)?;
    wait_for_panel(NON_PLAYER_REPORT, NON_PLAYER_REPORT)?;
    pause();

    // Open Contrato dropdown on NonPlayerReport.
    let contract_tab = wait_for(NON_PLAYER_REPORT, "Contrato tab on NonPlayerReport", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &CONTRACT_TAB_LABELS))
            }))
    })?;
    press(&contract_tab)?;
    let menu = wait_for(NON_PLAYER_REPORT, "Contrato dropdown opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;
    let rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
    // Prefer the bound `FMSubtabActionEntry` action id via `ui_bindings(subtabs: true)` so the
    // entry is located independently of client language (#93), falling back to label matching on
    // older bridges.
    let action_id = if mode == "mutual" {
        "PersonMutualTerminationContract"
    } else {
        "PersonReleaseClubFreeTransfer"
    };
    let bound_label = crate::game::ui::subtab_action_label(action_id)?;
    let target_labels: &[&str] = if mode == "mutual" {
        &MUTUAL_LABELS
    } else {
        &TERMINATE_LABELS
    };
    let Some((matched_entry, entry_el, _)) = rows.into_iter().find(|(label, _, _)| {
        bound_label
            .as_deref()
            .is_some_and(|want| label.eq_ignore_ascii_case(want))
            || (bound_label.is_none() && matches_any_label(label, target_labels))
    }) else {
        return Err(not_confirmed(
            NON_PLAYER_REPORT,
            format!("Contrato menu for {matched_name} has no {mode} entry"),
        ));
    };

    press(&entry_el)?;
    let (dialog_title, dialog_message, dialog_closed) = wait_for_modal_and_handle(confirm)?;

    Ok(json!({
        "staff": matched_name,
        "mode": mode,
        "entry": matched_entry,
        "confirmed": confirm,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_closed": dialog_closed,
    }))
}

const PLAYER_REPORT: &str = "PlayerReport";
const QUICK_CHAT_CARD: &str = "QuickChatDynamicCard";
const PERSONAL_DETAILS_LABELS: [&str; 1] = ["dados pessoais"];
const INTERACTION_LABELS: [&str; 2] = ["interacção", "interaction"];
/// The container that holds a quick chat's exit button once the player has answered.
const QUICK_CHAT_EXIT: &str = "ExitButtonsVisible";
/// The 1-on-1 meeting card, which a talk topic may open instead of a quick chat.
const TALK_MEETING_CARD: &str = "PlayerAndAgentMeetingDynamicCard";
/// The cards a talk topic opens.
const TALK_CARDS: [&str; 2] = [QUICK_CHAT_CARD, TALK_MEETING_CARD];

/// One row of a level of the report's dropdown: its label, the label's element and, when the row
/// is a folder, its `ChildDropdown`.
type TalkRow = (String, Element, Option<Element>);

/// The shown menu host that draws `label`. Tooltips are `FloatingElement`s too (live
/// 2026-12-04, `docs/game/README.md`), so the first shown one may not be the menu.
fn talk_menu_host(anchor_path: &str) -> Result<Option<Element>, ToolError> {
    Ok(find(json!({ "name": MENU, "limit": 5 }))?
        .into_iter()
        .find(|el| el.shown && anchor_path.starts_with(&format!("{}/", el.path))))
}

/// The deepest shown level of the player report's dropdown that draws `label` (the last child
/// of its menu host), with its rows.
fn deepest_talk_level(label: &Element) -> Result<Option<(String, Vec<TalkRow>)>, ToolError> {
    let Some(menu) = talk_menu_host(&label.path)? else {
        return Ok(None);
    };
    if menu.children == 0 {
        return Ok(None);
    }
    let path = format!("{}/{}", menu.path, menu.children - 1);
    let rows = dropdown_rows_under(&path)?;
    Ok(Some((path, rows)))
}

fn talk_labels(rows: &[TalkRow]) -> Vec<String> {
    rows.iter().map(|(label, _, _)| label.clone()).collect()
}

/// The `ChildDropdown` of the menu row that draws `label`, when that row is a folder: a topic
/// such as "Discutir Preocupações >" lists specific concerns instead of starting a chat (#198).
fn talk_row_folder(label: &Element) -> Result<Option<Element>, ToolError> {
    let Some(menu) = talk_menu_host(&label.path)? else {
        return Ok(None);
    };
    let row = find(json!({ "type": "DropdownRow", "under": menu.path, "limit": 100 }))?
        .into_iter()
        .filter(|row| row.shown && label.path.starts_with(&format!("{}/", row.path)))
        .max_by_key(|row| row.path.len());
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(
        find(json!({ "name": CHILD_DROPDOWN, "under": row.path, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown),
    )
}

/// Open the level a folder topic lists (`folder` is its row's `ChildDropdown`) and return its
/// path and rows, or `None` when no new level opened. The level counts as opened only when it is
/// the menu's deepest, is not the level the folder sits in, and lists rows other than the ones
/// deepest before. A hover opens a folder of the floating menu (`player_actions.rs`); pressing
/// the `ChildDropdown` is the fallback, twice in case the first press toggled a level the hover
/// had opened.
fn open_talk_folder(
    label: &Element,
    folder: &Element,
) -> Result<Option<(String, Vec<TalkRow>)>, ToolError> {
    let before = deepest_talk_level(label)?.map(|(_, rows)| talk_labels(&rows));
    let opened = || {
        poll_for(MENU_TRIES, || {
            Ok(deepest_talk_level(label)?.filter(|(path, rows)| {
                !rows.is_empty()
                    && !label.path.starts_with(&format!("{path}/"))
                    && Some(talk_labels(rows)) != before
            }))
        })
    };
    if bridge::ui_hover(&folder.path, None).is_ok()
        && let Some(level) = opened()?
    {
        return Ok(Some(level));
    }
    for _ in 0..2 {
        press(folder)?;
        if let Some(level) = opened()? {
            return Ok(Some(level));
        }
    }
    Ok(None)
}

/// Wait for the card a talk topic opens: a quick chat, or a 1-on-1 meeting.
fn wait_for_talk_card() -> Result<&'static str, ToolError> {
    let card = wait_for(QUICK_CHAT_CARD, "a conversation card opening", || {
        let open = crate::game::ui::open_panels()?;
        Ok(TALK_CARDS
            .into_iter()
            .find(|card| open.iter().any(|panel| panel == card)))
    })?;
    pause();
    crate::game::ui::dismiss_tutorials()?;
    Ok(card)
}

fn find_visible_squad_player_link(player: &str) -> Result<Option<(String, Element)>, ToolError> {
    let texts = shown(json!({ "name": "primary-text", "limit": 200 }))?;
    let mut best: Option<(u8, String, Element)> = None;
    for el in texts {
        if !el.under("player-name-button-template") {
            continue;
        }
        if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
            continue;
        }
        let Some(name) = plain(&el) else {
            continue;
        };
        if let Some(score) = match_label_score(&name, player)
            && best.as_ref().is_none_or(|(s, ..)| score > *s)
        {
            best = Some((score, name, el));
        }
    }
    Ok(best.map(|(_, name, el)| (name, el)))
}

fn open_squad_player_report(player: &str) -> Result<String, ToolError> {
    // Always open from SquadScreen first so we pick our own player rather than a namesake from
    // the global player database.
    bridge::open_tab(Some(SQUAD_SCREEN))?;
    wait_for_panel(PLAYER_REPORT, SQUAD_SCREEN)?;
    pause();

    // Fast path: check currently visible rows on SquadScreen (preserves mock-bridge tests).
    if let Some((matched_name, link_el)) = find_visible_squad_player_link(player)? {
        bridge::ui_follow_link(&link_el.path, None, 0)?;
        wait_for_panel(PLAYER_REPORT, PLAYER_REPORT)?;
        pause();
        return Ok(matched_name);
    }

    // Scroll SquadScreen's virtualised `playertable` (typically ~12 rows visible out of 24+).
    if let Some(scroll) = find(json!({ "type": "SIScrollView", "limit": 30 }))?
        .into_iter()
        .find(|sv| sv.shown && sv.under("playertable") && !sv.under("ScrollView_Headers"))
    {
        let mut offset = 0.0_f64;
        for step in 0..10 {
            if step > 0 {
                offset += 360.0;
                let _ = bridge::ui_set_value(&scroll.path, json!(offset));
                pause();
            }
            if let Some((matched_name, link_el)) = find_visible_squad_player_link(player)? {
                bridge::ui_follow_link(&link_el.path, None, 0)?;
                wait_for_panel(PLAYER_REPORT, PLAYER_REPORT)?;
                pause();
                return Ok(matched_name);
            }
        }
        let _ = bridge::ui_set_value(&scroll.path, json!(0.0));
    }

    // Fallback: handles overlay cards sitting on top of SquadScreen or Sub-23/Sub-19 players.
    if let Ok(matched_name) = crate::game::recruitment::open_own_player(player) {
        return Ok(matched_name);
    }

    let (matched_name, link_el) =
        wait_for(PLAYER_REPORT, "squad player link on SquadScreen", || {
            find_visible_squad_player_link(player)
        })?;
    bridge::ui_follow_link(&link_el.path, None, 0)?;
    wait_for_panel(PLAYER_REPORT, PLAYER_REPORT)?;
    pause();
    Ok(matched_name)
}

fn read_quick_chat_state(
    card_path: &str,
) -> Result<
    (
        Option<String>,
        Vec<String>,
        Vec<(String, Element)>,
        Option<Element>,
    ),
    ToolError,
> {
    let texts = shown(json!({ "type": "SIText", "under": card_path, "limit": 150 }))?;
    let mut body_language: Option<String> = None;
    let mut bubbles: Vec<String> = Vec::new();
    let mut choices: Vec<(String, Element)> = Vec::new();
    let mut exit_btn: Option<Element> = None;

    for el in texts {
        let Some(text) = plain(&el) else {
            continue;
        };
        if el.under("BodyLanguage") && el.name.as_deref() == Some("text") {
            body_language = Some(text);
        } else if el.under("SpeakToMeetingAnswerActionButton") && el.name.as_deref() == Some("text")
        {
            choices.push((text, el));
        } else if el.under(QUICK_CHAT_EXIT)
            && el.under("StandardButton")
            && el.name.as_deref() == Some("text")
        {
            exit_btn = Some(el);
        } else if (el.under("NPCBubbleFrame")
            || (el.under("unity-content-container")
                && !el.under("SubActions")
                && el.name.as_deref() == Some("text")
                && el.path.contains("/1/1/0/0/0/0/")))
            && !bubbles.contains(&text)
        {
            bubbles.push(text);
        }
    }
    Ok((body_language, bubbles, choices, exit_btn))
}

/// The deepest open level of the player report's dropdown when it is a topic level (the third
/// child of the menu host or later), with its row labels.
fn open_talk_topic_level(anchor_path: &str) -> Result<Option<(String, Vec<String>)>, ToolError> {
    // A hover may add a tooltip before the menu in the FloatingElement list.
    // Only the host containing this category can prove that its topic level is open.
    let Some(menu) = talk_menu_host(anchor_path)? else {
        return Ok(None);
    };
    if menu.children < 3 {
        return Ok(None);
    }
    let path = format!("{}/{}", menu.path, menu.children - 1);
    let labels = dropdown_rows_under(&path)?
        .into_iter()
        .map(|(label, _, _)| label)
        .collect();
    Ok(Some((path, labels)))
}

/// Open the topic level of an Interacção category (`label` is its row's text, `dd` its
/// `ChildDropdown`) and return the level's path, or `None` when it would not open. A folder of
/// the floating menu opens its level on hover, as the actions menu does (`player_actions.rs`,
/// `offer_terms.rs`); pressing the `ChildDropdown` only highlighted "Conselho" on Max Dowman's
/// report (live 2026-12-09). The plugin's hover walks up from its target and never down into its
/// children, so the `ChildDropdown` itself is hovered first, then its `DropdownRow`; a hover the
/// bridge refuses is not fatal. Pressing `dd` is the fallback, twice in case the first press
/// toggled a level the hover had opened. A level counts as opened only when its rows differ from
/// the ones open before.
fn open_talk_category(
    inter_menu: &str,
    label: &Element,
    dd: &Element,
) -> Result<Option<String>, ToolError> {
    let row = find(json!({ "type": "DropdownRow", "under": inter_menu, "limit": 50 }))?
        .into_iter()
        .find(|row| row.shown && label.path.starts_with(&format!("{}/", row.path)))
        .map(|row| row.path);
    let before = open_talk_topic_level(&label.path)?.map(|(_, labels)| labels);
    let opened = || {
        poll_for(MENU_TRIES, || {
            Ok(open_talk_topic_level(&label.path)?
                .filter(|(_, labels)| !labels.is_empty() && Some(labels) != before.as_ref())
                .map(|(path, _)| path))
        })
    };
    let mut targets = vec![dd.path.clone()];
    targets.extend(row.filter(|row| row != &dd.path));
    for target in &targets {
        if bridge::ui_hover(target, None).is_ok()
            && let Some(path) = opened()?
        {
            return Ok(Some(path));
        }
    }
    for _ in 0..2 {
        press(dd)?;
        if let Some(path) = opened()? {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// The `game_player_talk` tool: open a squad player's `PlayerReport` -> Dados Pessoais ->
/// Interacção, list available interaction categories/topics (when `topic` is omitted), or start a
/// `QuickChatDynamicCard` conversation for `topic` and optionally step through `choices` (1-based
/// indices or substrings) / `auto: true` until "Terminar conversa".
pub fn player_talk(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the squad player's name (for example from save_squad_list).",
            )
        })?;
    let want_category = arguments
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_topic = arguments
        .get("topic")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut want_subtopic = arguments
        .get("subtopic")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    // "Discutir Preocupações > Tempo de jogo" names a folder topic and one of its sub-topics.
    let want_topic = match want_topic.and_then(|topic| topic.split_once('>')) {
        Some((topic, sub)) if want_subtopic.is_none() && !topic.trim().is_empty() => {
            want_subtopic = Some(sub.trim()).filter(|s| !s.is_empty());
            Some(topic.trim())
        }
        _ => want_topic,
    };
    if want_subtopic.is_some() && want_topic.is_none() {
        return Err(ToolError::invalid(
            "subtopic needs topic",
            "Pass the folder topic that lists it as topic (game_player_talk with category lists both).",
        ));
    }
    let auto = arguments
        .get("auto")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let choices_arg: Vec<Value> = arguments
        .get("choices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut matched_player = player.to_string();
    let mut matched_cat_name: Option<String> = None;
    let mut matched_topic_name: Option<String> = None;
    let mut matched_subtopic_name: Option<String> = None;

    if !panel_open(QUICK_CHAT_CARD)? {
        matched_player = open_squad_player_report(player)?;
        let dp_tab = wait_for(PLAYER_REPORT, "Dados Pessoais tab on PlayerReport", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &PERSONAL_DETAILS_LABELS))
                }))
        })?;
        press(&dp_tab)?;
        let menu = wait_for(PLAYER_REPORT, "Dados Pessoais dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
        let Some((_, _, Some(inter_dd))) = top_rows
            .into_iter()
            .find(|(label, _, _)| matches_any_label(label, &INTERACTION_LABELS))
        else {
            return Err(not_confirmed(
                PLAYER_REPORT,
                format!("Dados Pessoais menu for {matched_player} has no Interacção submenu"),
            ));
        };
        press(&inter_dd)?;
        let inter_menu = wait_for(PLAYER_REPORT, "Interacção submenu opening", || {
            let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown)
            else {
                return Ok(None);
            };
            if m.children >= 2 {
                Ok(Some(format!("{}/{}", m.path, m.children - 1)))
            } else {
                Ok(None)
            }
        })?;
        let cat_rows = dropdown_rows_under(&inter_menu)?;
        let mut categories_out: Vec<Value> = Vec::new();
        let mut flat_topics: Vec<Value> = Vec::new();
        let mut best_match: Option<(u8, Option<String>, String, Option<Element>, Element)> = None;
        // A listing narrowed to one category opens its folder topics to list their sub-topics;
        // a wider listing only marks them, since a folder level left open would be taken for the
        // next category's topics.
        let read_folders = want_topic.is_none()
            && want_category.is_some_and(|cf| {
                cat_rows
                    .iter()
                    .filter(|(label, _, _)| match_label_score(label, cf).is_some())
                    .count()
                    == 1
            });
        let mut last_opened_cat: Option<(String, String)> = None;

        for (cat_label, cat_el, cat_dd) in cat_rows {
            if let Some(cf) = want_category {
                if match_label_score(&cat_label, cf).is_none() {
                    continue;
                }
            }
            if let Some(dd) = cat_dd {
                let Some(topic_menu) = open_talk_category(&inter_menu, &cat_el, &dd)? else {
                    // Its press fallback may have closed the level an earlier category opened,
                    // so that level can no longer be reused without reopening it.
                    last_opened_cat = None;
                    // One stubborn category must not hide the others' topics.
                    categories_out.push(json!({
                        "category": cat_label,
                        "topics": [],
                        "opened": false,
                    }));
                    continue;
                };
                last_opened_cat = Some((cat_label.clone(), topic_menu.clone()));
                let topic_rows = dropdown_rows_under(&topic_menu)?;
                let mut topic_names = Vec::new();
                let mut folders = Vec::new();
                for (topic_label, topic_el, topic_dd) in topic_rows {
                    topic_names.push(topic_label.clone());
                    match &topic_dd {
                        None => flat_topics.push(json!({
                            "category": cat_label,
                            "topic": topic_label,
                        })),
                        Some(folder) => {
                            let subtopics = if read_folders {
                                open_talk_folder(&topic_el, folder)?
                                    .map(|(_, rows)| talk_labels(&rows))
                            } else {
                                None
                            };
                            folders.push(json!({
                                "topic": topic_label,
                                "subtopics": subtopics,
                            }));
                            match subtopics {
                                Some(subtopics) => {
                                    flat_topics.extend(subtopics.into_iter().map(|subtopic| {
                                        json!({
                                            "category": cat_label,
                                            "topic": topic_label,
                                            "subtopic": subtopic,
                                        })
                                    }));
                                }
                                None => flat_topics.push(json!({
                                    "category": cat_label,
                                    "topic": topic_label,
                                    "folder": true,
                                })),
                            }
                        }
                    }
                    if let Some(q) = want_topic {
                        if let Some(score) = match_label_score(&topic_label, q) {
                            if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                                best_match = Some((
                                    score,
                                    Some(cat_label.clone()),
                                    topic_label,
                                    Some(dd.clone()),
                                    topic_el,
                                ));
                            }
                        }
                    }
                }
                let mut category = json!({
                    "category": cat_label,
                    "topics": topic_names,
                });
                if !folders.is_empty() {
                    category["folders"] = json!(folders);
                }
                categories_out.push(category);
            } else {
                flat_topics.push(json!({
                    "category": null,
                    "topic": cat_label,
                }));
                if let Some(q) = want_topic {
                    if let Some(score) = match_label_score(&cat_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((score, None, cat_label, None, cat_el));
                        }
                    }
                }
            }
        }

        let Some(want) = want_topic else {
            return Ok(json!({
                "started": false,
                "player": matched_player,
                "count": flat_topics.len(),
                "categories": categories_out,
                "topics": flat_topics,
                "note": "Pass `topic` (and optionally `choices` or `auto: true`) to start a conversation. A topic marked `folder` lists sub-topics: pass its `category` to read them, then `topic` and `subtopic`.",
            }));
        };

        let Some((_, m_cat, m_topic, reopen_dd, m_el)) = best_match else {
            return Err(ToolError::invalid(
                format!("no interaction topic matching \"{want}\""),
                format!(
                    "Available topics: {}",
                    flat_topics
                        .iter()
                        .filter_map(|v| v["topic"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        };
        matched_cat_name = m_cat;
        matched_topic_name = Some(m_topic.clone());

        let target_el = if let Some(dd) = reopen_dd {
            // If the matched category is already the last opened submenu (e.g. when `category`
            // filtered the loop to one item, or the match was in the final category), pressing
            // `dd` again would toggle it closed (#135). Reuse the already-open submenu directly.
            // The level is reused only while it is still the one on screen and lists the topic.
            let already_open = match last_opened_cat
                .as_ref()
                .filter(|(label, _)| matched_cat_name.as_deref() == Some(label.as_str()))
            {
                Some((_, path)) => open_talk_topic_level(&dd.path)?
                    .filter(|(open, labels)| open == path && labels.contains(&m_topic))
                    .map(|(open, _)| open),
                None => None,
            };
            if let Some(topic_menu) = already_open {
                dropdown_rows_under(&topic_menu)?
                    .into_iter()
                    .find(|(label, _, _)| label == &m_topic)
                    .map(|(_, el, _)| el)
                    .unwrap_or(m_el)
            } else {
                let cat_label_el = dropdown_rows_under(&inter_menu)?
                    .into_iter()
                    .find(|(label, _, _)| matched_cat_name.as_deref() == Some(label.as_str()))
                    .map(|(_, el, _)| el)
                    .unwrap_or_else(|| dd.clone());
                let topic_menu =
                    open_talk_category(&inter_menu, &cat_label_el, &dd)?.ok_or_else(|| {
                        not_confirmed(PLAYER_REPORT, "Interacção topic submenu reopening")
                    })?;
                dropdown_rows_under(&topic_menu)?
                    .into_iter()
                    .find(|(label, _, _)| label == &m_topic)
                    .map(|(_, el, _)| el)
                    .ok_or_else(|| {
                        not_confirmed(
                            PLAYER_REPORT,
                            format!("Interacção topic {m_topic:?} missing after reopening"),
                        )
                    })?
            }
        } else {
            m_el
        };

        let leaf = match talk_row_folder(&target_el)? {
            None if want_subtopic.is_some() => {
                return Err(ToolError::invalid(
                    format!("topic {m_topic:?} has no sub-topics"),
                    "Leave subtopic out: this topic starts the conversation itself.",
                ));
            }
            None => target_el,
            Some(folder) => {
                let (_, rows) = open_talk_folder(&target_el, &folder)?.ok_or_else(|| {
                    not_confirmed(
                        PLAYER_REPORT,
                        format!("the sub-topics of {m_topic:?} did not open"),
                    )
                })?;
                let subtopics = talk_labels(&rows);
                let Some(want_sub) = want_subtopic else {
                    return Ok(json!({
                        "started": false,
                        "player": matched_player,
                        "category": matched_cat_name,
                        "topic": m_topic,
                        "subtopics": subtopics,
                        "note": "This topic is a folder: call again with `subtopic` set to one of `subtopics` to start the conversation.",
                    }));
                };
                let best = rows
                    .into_iter()
                    .filter(|(_, _, dd)| dd.is_none())
                    .filter_map(|(label, el, _)| {
                        match_label_score(&label, want_sub).map(|score| (score, label, el))
                    })
                    .max_by_key(|(score, ..)| *score);
                let Some((_, sub_label, sub_el)) = best else {
                    let mut error = ToolError::invalid(
                        format!("{m_topic:?} lists no sub-topic matching {want_sub:?}"),
                        format!("Pass one of its sub-topics: {}", subtopics.join(", ")),
                    );
                    error.details = Some(Box::new(json!({ "subtopics": subtopics })));
                    return Err(error);
                };
                matched_subtopic_name = Some(sub_label);
                sub_el
            }
        };
        press(&leaf)?;
        if wait_for_talk_card()? == TALK_MEETING_CARD {
            return Ok(json!({
                "started": true,
                "finished": false,
                "card": TALK_MEETING_CARD,
                "player": matched_player,
                "category": matched_cat_name,
                "topic": matched_topic_name,
                "subtopic": matched_subtopic_name,
                "next_step": "The topic opened a player meeting, not a quick chat: hold it with game_meeting (list_only: true reads its options first).",
            }));
        }
    }

    let card_path = find(json!({ "name": QUICK_CHAT_CARD, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(QUICK_CHAT_CARD, "QuickChatDynamicCard not found"))?;

    let mut transcript: Vec<Value> = Vec::new();
    let mut choice_iter = choices_arg.into_iter();

    for _round in 0..QUICK_CHAT_ROUNDS {
        let (body_language, bubbles, choices, exit_btn) = read_quick_chat_state(&card_path)?;
        if choices.is_empty() {
            let mut closed = false;
            if let Some(exit_el) = exit_btn {
                press(&exit_el)?;
                for _ in 0..10 {
                    pause();
                    if !panel_open(QUICK_CHAT_CARD)? {
                        closed = true;
                        break;
                    }
                }
            }
            return Ok(json!({
                "started": true,
                "finished": closed,
                "player": matched_player,
                "category": matched_cat_name,
                "topic": matched_topic_name,
                "subtopic": matched_subtopic_name,
                "body_language": body_language,
                "bubbles": bubbles,
                "transcript": transcript,
            }));
        }

        let next_pick = choice_iter.next();
        let pick_idx = match next_pick {
            Some(ref v) => {
                if let Some(n) = v.as_u64() {
                    let idx = (n as usize).saturating_sub(1);
                    if idx >= choices.len() {
                        return Err(ToolError::invalid(
                            format!("choice {n} out of range (1..={})", choices.len()),
                            "Pass a 1-based index or substring of one of the available choices.",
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
                                format!("no choice matching {s:?}"),
                                "Call game_player_talk without choices to read the exact options.",
                            )
                        })
                        .map(Some)?
                } else {
                    return Err(ToolError::invalid(
                        "each choice must be a 1-based integer or string",
                        "Pass choices as [1] or [\"conduta\"].",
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
                "started": true,
                "finished": false,
                "player": matched_player,
                "category": matched_cat_name,
                "topic": matched_topic_name,
                "subtopic": matched_subtopic_name,
                "body_language": body_language,
                "bubbles": bubbles,
                "choices": option_list,
                "transcript": transcript,
                "note": "QuickChatDynamicCard is open; call game_player_talk again with `choices` (1-based index or substring) or `auto: true`.",
            }));
        };

        let (chosen_text, chosen_el) = choices[idx].clone();
        press(&chosen_el)?;
        pause();
        pause();
        transcript.push(json!({
            "index": idx + 1,
            "said": chosen_text,
        }));
        if !panel_open(QUICK_CHAT_CARD)? {
            return Ok(json!({
                "started": true,
                "finished": true,
                "player": matched_player,
                "category": matched_cat_name,
                "topic": matched_topic_name,
                "subtopic": matched_subtopic_name,
                "transcript": transcript,
            }));
        }
    }
    Err(not_confirmed(
        QUICK_CHAT_CARD,
        format!(
            "the conversation was still open after {QUICK_CHAT_ROUNDS} answers; \
             a press may not have advanced it"
        ),
    ))
}

/// How many answers one conversation may take before the tool gives up. A conversation ends in
/// a handful; this only stops `auto: true` pressing forever when a press does not advance it.
const QUICK_CHAT_ROUNDS: usize = 30;

const STAFF_SEARCH_REPORT: &str = "StaffSearchReport";
const STAFF_DB_LABELS: [&str; 1] = ["base de dados da equipa técnica"];
const APPROACH_SIGN_LABELS: [&str; 3] = [
    "abordar para assinar",
    "approach to sign",
    "oferecer contrato",
];

/// The `game_staff_hire` tool: open `StaffSearchReport` (`RecruitmentScreen` -> Mais ->
/// Recrutamento de Equipa Técnica -> Base de dados da equipa técnica), locate `staff` (using
/// `PlayerSearchConditionFiltersCard` if not already visible), open `NonPlayerReport` ->
/// Contrato -> "Abordar Para Assinar" to launch `ContractNegotiationTool`, and return the live
/// contract terms via `game_contract_negotiate` (optionally passing `action`/`wage` directly).
pub fn staff_hire(arguments: &Value) -> ToolResult {
    let staff = arguments
        .get("staff")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "staff is required",
                "Pass the staff member's name (for example from save_staff_search).",
            )
        })?;

    // Open StaffSearchReport if not already open.
    if !panel_open(STAFF_SEARCH_REPORT)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(STAFF_SEARCH_REPORT, RECRUITMENT_SCREEN)?;
        pause();
        // If an overlay like NonPlayerReport sits over RecruitmentScreen, step back once.
        if panel_open(NON_PLAYER_REPORT)? {
            if let Some(back) = shown(json!({ "name": "BackButton", "limit": 5 }))?
                .into_iter()
                .next()
            {
                press(&back)?;
                pause();
            }
        }
        if !panel_open(STAFF_SEARCH_REPORT)?
            && !open_by_event(RECRUITMENT_SCREEN, STAFF_SEARCH_REPORT)?
        {
            let sub_menu = staff_recruitment_menu(STAFF_SEARCH_REPORT)?;
            let db_entry = dropdown_rows_under(&sub_menu)?
                .into_iter()
                .find(|(label, _, _)| matches_any_label(label, &STAFF_DB_LABELS))
                .map(|(_, el, _)| el)
                .ok_or_else(|| {
                    not_confirmed(
                        STAFF_SEARCH_REPORT,
                        "Staff Database entry not found under Staff Recruitment submenu",
                    )
                })?;
            press(&db_entry)?;
            wait_for_panel(STAFF_SEARCH_REPORT, STAFF_SEARCH_REPORT)?;
            pause();
        }
    }

    let root = find(json!({ "name": STAFF_SEARCH_REPORT, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(STAFF_SEARCH_REPORT, "StaffSearchReport not found"))?;

    let find_link = |query: &str| -> Result<Option<(String, Element)>, ToolError> {
        let texts = shown(json!({ "name": "primary-text", "under": root, "limit": 150 }))?;
        let mut best: Option<(u8, String, Element)> = None;
        for el in texts {
            if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
                continue;
            }
            let Some(name) = plain(&el) else {
                continue;
            };
            if let Some(score) = match_label_score(&name, query) {
                if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                    best = Some((score, name, el));
                }
            }
        }
        Ok(best.map(|(_, n, el)| (n, el)))
    };

    let found = if let Some(hit) = find_link(staff)? {
        hit
    } else {
        crate::game::recruitment::apply_name_search(staff)?;
        pause();
        find_link(staff)?.ok_or_else(|| {
            ToolError::invalid(
                format!("no staff member matching {staff:?} found in StaffSearchReport"),
                "Check the spelling via save_staff_search (only staff within club scouting range appear).",
            )
        })?
    };

    let (matched_name, link_el) = found;
    bridge::ui_follow_link(&link_el.path, None, 0)?;
    wait_for_panel(NON_PLAYER_REPORT, NON_PLAYER_REPORT)?;
    pause();

    // Open Contrato dropdown and press "Abordar Para Assinar" / "Approach to Sign".
    let contract_tab = wait_for(NON_PLAYER_REPORT, "Contrato tab on NonPlayerReport", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &CONTRACT_TAB_LABELS))
            }))
    })?;
    press(&contract_tab)?;
    let menu = wait_for(NON_PLAYER_REPORT, "Contrato dropdown opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;
    let rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
    // Prefer the bound `FMSubtabActionEntry` action id via `ui_bindings(subtabs: true)` so
    // "Approach To Sign" / "Offer Contract" is located independently of client language (#93),
    // falling back to label matching on older bridges.
    let bound_label = match crate::game::ui::subtab_action_label("PersonApproachToSign")? {
        Some(label) => Some(label),
        None => crate::game::ui::subtab_action_label("PersonOfferContract")?,
    };
    let Some((matched_entry, entry_el, _)) = rows.into_iter().find(|(label, _, _)| {
        bound_label
            .as_deref()
            .is_some_and(|want| label.eq_ignore_ascii_case(want))
            || (bound_label.is_none() && matches_any_label(label, &APPROACH_SIGN_LABELS))
    }) else {
        return Err(not_confirmed(
            NON_PLAYER_REPORT,
            format!("Contrato menu for {matched_name} has no Approach to Sign entry"),
        ));
    };
    press(&entry_el)?;
    wait_for_panel("ContractNegotiationTool", "ContractNegotiationTool")?;
    pause();

    // Forward optional action/wage to game_contract_negotiate so the caller can read or sign in
    // one call.
    let mut neg_args = json!({});
    if let Some(a) = arguments.get("action") {
        neg_args["action"] = a.clone();
    }
    if let Some(w) = arguments.get("wage") {
        neg_args["wage"] = w.clone();
    }
    let mut reply = crate::game::recruitment::contract_negotiate(&neg_args)?;
    reply["staff"] = json!(matched_name);
    reply["opened_entry"] = json!(matched_entry);
    Ok(reply)
}

const CLUB_FACILITIES_CARD: &str = "ClubFacilitiesCard";
const CLUB_AFFILIATES_CARD: &str = "ClubAffiliatesCard";
const CLUB_PROFILE_LABELS: [&str; 2] = ["perfil do clube", "club info"];
const FACILITIES_LABELS: [&str; 2] = ["infra-estruturas", "facilities"];
const AFFILIATES_LABELS: [&str; 2] = ["clubes parceiros", "affiliates"];

fn open_club_profile_card(target_panel: &str, entry_labels: &[&str]) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(CLUB_SCREEN, target_panel)? {
        bridge::open_tab(Some(CLUB_SCREEN))?;
        wait_for_panel(target_panel, CLUB_SCREEN)?;
        pause();
        let profile_tab = wait_for(target_panel, "Perfil do clube tab on ClubScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &CLUB_PROFILE_LABELS))
                }))
        })?;
        press(&profile_tab)?;
        let entry = wait_for(target_panel, "Club profile menu entry showing", || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            Ok(shown(
                json!({ "type": "SIText", "under": format!("{}/0", menu.path), "limit": 30 }),
            )?
            .into_iter()
            .find(|el| {
                el.name.as_deref() == Some("NavEntry")
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, entry_labels))
            }))
        })?;
        press(&entry)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    find(json!({ "name": target_panel, "limit": 3 }))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| not_confirmed(target_panel, format!("{target_panel} not found")))
}

/// The `game_club_facilities_read` tool: open `ClubFacilitiesCard` (`Infra-estruturas`) and
/// `ClubAffiliatesCard` (`Clubes Parceiros`) from `ClubScreen` -> `Perfil do clube` and read
/// stadium, training, youth facilities and affiliated clubs live.
pub fn club_facilities_read(_arguments: &Value) -> ToolResult {
    let fac_root = open_club_profile_card(CLUB_FACILITIES_CARD, &FACILITIES_LABELS)?;
    let fac_texts = shown(json!({ "type": "SIText", "under": fac_root, "limit": 160 }))?;
    let mut facilities: Vec<Value> = Vec::new();
    let mut ratings: Vec<String> = Vec::new();
    let mut pending_key: Option<String> = None;

    for el in fac_texts {
        let Some(text) = plain(&el) else {
            continue;
        };
        if el.name.as_deref() == Some("description") {
            ratings.push(text.clone());
            if let Some(k) = pending_key.take() {
                facilities.push(json!({ "field": k, "value": text }));
            }
        } else if el.under("left-side") || el.under("let-side") {
            pending_key = Some(text);
        } else if el.under("right-side") {
            if let Some(k) = pending_key.take() {
                facilities.push(json!({ "field": k, "value": text }));
            }
        }
    }

    let aff_root = open_club_profile_card(CLUB_AFFILIATES_CARD, &AFFILIATES_LABELS)?;
    let aff_texts = shown(json!({ "type": "SIText", "under": aff_root, "limit": 120 }))?;
    let mut affiliates: Vec<Value> = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_nation: Option<String> = None;
    let mut cur_div: Option<String> = None;

    for el in aff_texts {
        if !el.under("button-affiliated-club") {
            continue;
        }
        let Some(text) = plain(&el) else {
            continue;
        };
        match el.name.as_deref() {
            Some("primary-text") => {
                if let Some(name) = cur_name.take() {
                    affiliates.push(json!({
                        "club": name,
                        "nation": cur_nation.take(),
                        "division": cur_div.take(),
                        "link": null,
                    }));
                }
                cur_name = Some(text);
            }
            Some("NationName") => cur_nation = Some(text),
            Some("DivisionName") => cur_div = Some(text),
            Some("text") => {
                if let Some(name) = cur_name.take() {
                    affiliates.push(json!({
                        "club": name,
                        "nation": cur_nation.take(),
                        "division": cur_div.take(),
                        "link": text,
                    }));
                }
            }
            _ => {}
        }
    }
    if let Some(name) = cur_name.take() {
        affiliates.push(json!({
            "club": name,
            "nation": cur_nation.take(),
            "division": cur_div.take(),
            "link": null,
        }));
    }

    Ok(json!({
        "ratings": ratings,
        "facilities_count": facilities.len(),
        "facilities": facilities,
        "affiliates_count": affiliates.len(),
        "affiliates": affiliates,
    }))
}

const DEVELOPMENT_LABELS: [&str; 2] = ["desenvolvimento", "development"];

/// The `game_squad_move_player` tool: open a player from the first team (`team` omitted) or a
/// youth/reserve squad tab (`team`, e.g. `"Houston 2"`, `"Dynamo Academy"`), open their
/// `Desenvolvimento` dropdown, expand squad/affiliate `ChildDropdown` submenus, and either list
/// available move/availability actions (when `action` is omitted) or execute `action`.
pub fn squad_move_player(arguments: &Value) -> ToolResult {
    let player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "player is required",
                "Pass the player's name (for example from save_squad_list or save_youth_and_loans_list).",
            )
        })?;
    let team = arguments
        .get("team")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let matched_player = if let Some(team_q) = team {
        bridge::open_tab(Some(SQUAD_SCREEN))?;
        wait_for_panel("TeamSquadReport", SQUAD_SCREEN)?;
        pause();
        let tab = wait_for(
            "TeamSquadReport",
            "youth/reserve team tab on SquadScreen",
            || {
                let q = team_q.to_lowercase();
                Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                    .into_iter()
                    .find(|el| {
                        el.under(SECONDARY_TABS)
                            && plain(el)
                                .as_deref()
                                .is_some_and(|s| s.to_lowercase().contains(&q))
                    }))
            },
        )?;
        press(&tab)?;
        let entry = wait_for("TeamSquadReport", "reserve squad menu opening", || {
            let Some(menu) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0)
            else {
                return Ok(None);
            };
            Ok(shown(
                json!({ "type": "SIText", "under": format!("{}/0", menu.path), "limit": 20 }),
            )?
            .into_iter()
            .find(|el| el.name.as_deref() == Some("NavEntry")))
        })?;
        press(&entry)?;
        wait_for_panel("TeamSquadReport", "TeamSquadReport")?;
        pause();
        let root = find(json!({ "name": "TeamSquadReport", "limit": 3 }))?
            .into_iter()
            .next()
            .map(|el| el.path)
            .ok_or_else(|| not_confirmed("TeamSquadReport", "TeamSquadReport not found"))?;
        let (name, link_el) = wait_for("TeamSquadReport", "player link in reserve squad", || {
            let texts = shown(json!({ "name": "primary-text", "under": root, "limit": 200 }))?;
            let mut best: Option<(u8, String, Element)> = None;
            for el in texts {
                if !el.text.as_deref().is_some_and(|t| t.contains("link=\"0\"")) {
                    continue;
                }
                let Some(n) = plain(&el) else {
                    continue;
                };
                if let Some(score) = match_label_score(&n, player) {
                    if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best = Some((score, n, el));
                    }
                }
            }
            Ok(best.map(|(_, n, el)| (n, el)))
        })?;
        bridge::ui_follow_link(&link_el.path, None, 0)?;
        wait_for_panel(PLAYER_REPORT, PLAYER_REPORT)?;
        pause();
        name
    } else {
        open_squad_player_report(player)?
    };

    let dev_tab = wait_for(PLAYER_REPORT, "Desenvolvimento tab on PlayerReport", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &DEVELOPMENT_LABELS))
            }))
    })?;
    let open_dev_menu = || -> Result<Element, ToolError> {
        press(&dev_tab)?;
        wait_for(PLAYER_REPORT, "Desenvolvimento dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })
    };

    let open_dev_submenu = |cat_label: &str| -> Result<String, ToolError> {
        // Ensure the top-level menu is open, then press the category's ChildDropdown.
        // If pressing it dismissed a previous submenu (closing FloatingElement to 0 children),
        // reopen Desenvolvimento once and press the category's ChildDropdown again.
        for _ in 0..2 {
            let cur_menu = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0);
            let active_menu = match cur_menu {
                Some(m) => m,
                None => open_dev_menu()?,
            };
            let fresh_dd = dropdown_rows_under(&format!("{}/0", active_menu.path))?
                .into_iter()
                .find(|(lbl, _, _)| lbl == cat_label)
                .and_then(|(_, _, dd)| dd)
                .ok_or_else(|| {
                    not_confirmed(PLAYER_REPORT, format!("submenu {cat_label} disappeared"))
                })?;
            press(&fresh_dd)?;
            if let Some(m) = poll_for(MENU_TRIES, || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children >= 2))
            })? {
                return Ok(format!("{}/{}", m.path, m.children - 1));
            }
        }
        Err(not_confirmed(
            PLAYER_REPORT,
            format!("Desenvolvimento submenu {cat_label} did not open"),
        ))
    };

    let menu = open_dev_menu()?;
    let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;

    let mut actions_out: Vec<Value> = Vec::new();
    let mut best_match: Option<(u8, Option<String>, String)> = None;

    for (top_label, top_el, child_dd) in top_rows {
        if child_dd.is_some() {
            let sub_menu = open_dev_submenu(&top_label)?;
            for (sub_label, _, _) in dropdown_rows_under(&sub_menu)? {
                actions_out.push(json!({
                    "category": top_label,
                    "action": sub_label,
                }));
                if let Some(q) = want_action {
                    if let Some(score) = match_label_score(&sub_label, q) {
                        if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best_match = Some((score, Some(top_label.clone()), sub_label));
                        }
                    }
                }
            }
        } else if top_el.name.as_deref() != Some("NavEntry") {
            actions_out.push(json!({
                "category": null,
                "action": top_label,
            }));
            if let Some(q) = want_action {
                if let Some(score) = match_label_score(&top_label, q) {
                    if best_match.as_ref().is_none_or(|(s, ..)| score > *s) {
                        best_match = Some((score, None, top_label));
                    }
                }
            }
        }
    }

    let Some(want) = want_action else {
        return Ok(json!({
            "executed": false,
            "player": matched_player,
            "team": team,
            "count": actions_out.len(),
            "actions": actions_out,
            "note": "Pass `action` to execute one of these squad/reserve/affiliate move actions.",
        }));
    };

    let Some((_, m_cat, m_act)) = best_match else {
        return Err(ToolError::invalid(
            format!("no squad move action matching {want:?} for {matched_player}"),
            format!(
                "Available actions: {}",
                actions_out
                    .iter()
                    .filter_map(|v| v["action"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    };

    let target_el = if let Some(ref cat) = m_cat {
        let sub_menu = open_dev_submenu(cat)?;
        dropdown_rows_under(&sub_menu)?
            .into_iter()
            .find(|(label, _, _)| label == &m_act)
            .map(|(_, el, _)| el)
            .ok_or_else(|| not_confirmed(PLAYER_REPORT, format!("action {m_act} disappeared")))?
    } else {
        let active_menu = match find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        {
            Some(m) => m,
            None => open_dev_menu()?,
        };
        dropdown_rows_under(&format!("{}/0", active_menu.path))?
            .into_iter()
            .find(|(label, _, _)| label == &m_act)
            .map(|(_, el, _)| el)
            .ok_or_else(|| not_confirmed(PLAYER_REPORT, format!("action {m_act} disappeared")))?
    };

    press(&target_el)?;
    let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;

    Ok(json!({
        "executed": true,
        "player": matched_player,
        "team": team,
        "category": m_cat,
        "action": m_act,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "dialog_confirmed": dialog_confirmed,
    }))
}

const CAPTAINS_CARD: &str = "SquadCaptainsCard";
const MEDICAL_REPORT: &str = "MedicalCentreCurrentInjuriesReport";
const COMPETITION_SITE: &str = "CompetitionSite";
const PORTAL_SCREEN: &str = "PortalScreen";
const FIRST_TEAM_TAB_LABELS: [&str; 2] = ["Equipa Principal", "First Team"];
const CAPTAINS_LABELS: [&str; 2] = ["Capitães", "Captains"];
const MEDICAL_LABELS: [&str; 2] = ["Departamento Médico", "Medical Centre"];
const COMPETITIONS_TAB_LABELS: [&str; 2] = ["Competições", "Competitions"];

pub(crate) fn open_squad_first_team_entry(
    entry_labels: &[&str],
    target_panel: &str,
) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(SQUAD_SCREEN, target_panel)? {
        bridge::open_tab(Some(SQUAD_SCREEN))?;
        wait_for_panel(SQUAD_SCREEN, SQUAD_SCREEN)?;
        let tab = wait_for(SQUAD_SCREEN, "Equipa Principal tab on SquadScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &FIRST_TEAM_TAB_LABELS))
                }))
        })?;
        press(&tab)?;
        let menu = wait_for(SQUAD_SCREEN, "Equipa Principal dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 30 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, entry_labels))
            })
            .ok_or_else(|| {
                not_confirmed(
                    SQUAD_SCREEN,
                    format!("entry {entry_labels:?} not found in Equipa Principal dropdown"),
                )
            })?;
        press(&item)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    let root = wait_for(target_panel, &format!("{target_panel} showing"), || {
        Ok(find(json!({ "name": target_panel, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(target_panel)))
    })?;
    Ok(root.path)
}

fn read_captains_rhs(card_path: &str) -> Result<(Option<String>, Option<String>), ToolError> {
    let rhs = find(json!({ "name": "RHSPanel", "under": card_path, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown);
    let under = rhs.as_ref().map(|e| e.path.as_str()).unwrap_or(card_path);
    let texts = shown(json!({ "type": "SIText", "under": under, "limit": 40 }))?;
    let mut captain = None;
    let mut vice = None;
    for (i, el) in texts.iter().enumerate() {
        match el.name.as_deref() {
            Some("CaptainText") => {
                captain = texts[i + 1..]
                    .iter()
                    .find(|t| t.name.as_deref() == Some("primary-text"))
                    .and_then(plain);
            }
            Some("ViceCaptainText") => {
                vice = texts[i + 1..]
                    .iter()
                    .find(|t| t.name.as_deref() == Some("primary-text"))
                    .and_then(plain);
            }
            _ => {}
        }
    }
    Ok((captain, vice))
}

/// The `game_captains_manage` tool: open `SquadCaptainsCard` (`SquadScreen` -> `Equipa Principal`
/// -> `Capitães`), read current captain, vice-captain and top leadership candidates, and
/// optionally change `captain`, `vice_captain`, or quick-pick stand-in captains.
pub fn captains_manage(arguments: &Value) -> ToolResult {
    let want_captain = arguments
        .get("captain")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_vice = arguments
        .get("vice_captain")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let quick_pick = arguments
        .get("quick_pick_standins")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let card_path = open_squad_first_team_entry(&CAPTAINS_LABELS, CAPTAINS_CARD)?;
    let (before_captain, before_vice) = read_captains_rhs(&card_path)?;

    let mut changed = false;
    let mut changes: Vec<Value> = Vec::new();

    for (role_name, want_player, trigger_button) in [
        ("captain", want_captain, "ChangeCaptain"),
        ("vice_captain", want_vice, "ChangeViceCaptain"),
    ] {
        let Some(target_name) = want_player else {
            continue;
        };
        let rhs = find(json!({ "name": "RHSPanel", "under": card_path, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown);
        let under = rhs.as_ref().map(|e| e.path.as_str()).unwrap_or(&card_path);
        let trigger = shown(json!({ "type": "SIText", "under": under, "limit": 40 }))?
            .into_iter()
            .find(|el| el.under(trigger_button) && plain(el).is_some())
            .ok_or_else(|| {
                not_confirmed(
                    CAPTAINS_CARD,
                    format!("no dropdown trigger for {role_name}"),
                )
            })?;
        press(&trigger)?;
        let menu = wait_for(CAPTAINS_CARD, "captain picker dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let options = shown(json!({ "type": "SIText", "under": menu.path, "limit": 80 }))?;
        let mut best: Option<(u8, String, Element)> = None;
        for el in options {
            let Some(label) = plain(&el) else {
                continue;
            };
            if let Some(score) = match_label_score(&label, target_name) {
                if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                    best = Some((score, label, el));
                }
            }
        }
        let Some((_, matched, el)) = best else {
            return Err(ToolError::invalid(
                format!("no player matching {target_name:?} in {role_name} dropdown"),
                "Pass a player name from the first-team squad.",
            ));
        };
        press(&el)?;
        let _ = wait_for_modal_and_handle(true)?;
        pause();
        changed = true;
        changes.push(json!({ "role": role_name, "selected": matched }));
    }

    if quick_pick {
        if let Some(qp) =
            find(json!({ "name": "QuickPickButton", "under": card_path, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.enabled)
        {
            press(&qp)?;
            pause();
            changed = true;
            changes.push(json!({ "role": "stand_ins", "action": "quick_pick" }));
        }
    }

    let (captain, vice_captain) = read_captains_rhs(&card_path)?;

    // Read top candidates (player, age, leadership, teamwork) from the left table.
    let texts = shown(json!({ "type": "SIText", "under": card_path, "limit": 120 }))?;
    let mut candidates: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        if texts[i].name.as_deref() == Some("primary-text") && texts[i].under("PlayerNameFrame") {
            let name = plain(&texts[i]).unwrap_or_default();
            let mut age = None;
            let mut badges: Vec<String> = Vec::new();
            let mut j = i + 1;
            while j < texts.len() && j <= i + 6 {
                if texts[j].name.as_deref() == Some("primary-text")
                    && texts[j].under("PlayerNameFrame")
                {
                    break;
                }
                match texts[j].name.as_deref() {
                    Some("Value") if age.is_none() => age = plain(&texts[j]),
                    Some("badge-text") => {
                        if let Some(b) = plain(&texts[j]) {
                            badges.push(b);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            candidates.push(json!({
                "player": name,
                "age": age,
                "leadership": badges.first(),
                "teamwork": badges.get(1),
            }));
        }
        i += 1;
    }

    Ok(json!({
        "captain": captain,
        "vice_captain": vice_captain,
        "before": {
            "captain": before_captain,
            "vice_captain": before_vice,
        },
        "changed": changed,
        "changes": changes,
        "candidates_count": candidates.len(),
        "candidates": candidates,
    }))
}

/// The `game_medical_read` tool: open `MedicalCentreCurrentInjuriesReport` (`SquadScreen` ->
/// `Equipa Principal` -> `Departamento Médico`) and read current injuries, injury risk list,
/// players under monitoring, and season injury summary.
pub fn medical_read(_arguments: &Value) -> ToolResult {
    let report_path = open_squad_first_team_entry(&MEDICAL_LABELS, MEDICAL_REPORT)?;
    let texts = super::secondary_tabs::squad_report_texts(MEDICAL_REPORT, &report_path, 160)?;

    let mut injuries: Vec<Value> = Vec::new();
    let mut risk_summary: Option<String> = None;
    let mut risk_detail: Option<String> = None;
    let mut at_risk: Vec<String> = Vec::new();
    let mut monitoring_summary: Option<String> = None;
    let mut monitoring: Vec<String> = Vec::new();
    let mut season_injuries: Option<String> = None;
    let mut expected_diff: Option<String> = None;

    let mut section = "injuries";
    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        let Some(txt) = plain(el) else {
            i += 1;
            continue;
        };
        if contains_label(&txt, &["em risco", "at risk"]) {
            risk_summary = Some(txt);
            section = "risk";
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("monitoring-text")
            || contains_label(&txt, &["monitorização", "monitoring"])
        {
            monitoring_summary = Some(txt);
            section = "monitoring";
            i += 1;
            continue;
        }
        if contains_label(&txt, &["lesões desde", "injuries since"]) {
            season_injuries = Some(txt);
            section = "season";
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("SeasonInjurySummaryDataText") {
            expected_diff = Some(txt);
            i += 1;
            continue;
        }

        match section {
            "injuries" => {
                if el.name.as_deref() == Some("primary-text")
                    && el.under("player-name-button-template")
                {
                    let mut fields: Vec<String> = Vec::new();
                    let mut j = i + 1;
                    while j < texts.len() && j <= i + 7 {
                        let next = &texts[j];
                        let Some(nt) = plain(next) else {
                            j += 1;
                            continue;
                        };
                        if (next.name.as_deref() == Some("primary-text")
                            && next.under("player-name-button-template"))
                            || contains_label(&nt, &["em risco", "at risk"])
                        {
                            break;
                        }
                        fields.push(nt);
                        j += 1;
                    }
                    injuries.push(json!({
                        "player": txt,
                        "playing_time": fields.first(),
                        "injury": fields.get(1),
                        "duration": fields.get(2),
                        "severity": fields.get(3),
                        "treatment": fields.get(4),
                        "returns_in": fields.get(5),
                    }));
                    i = j;
                    continue;
                }
            }
            "risk" => {
                if el.name.as_deref() == Some("title-text") {
                    section = "post_risk";
                } else if el.name.as_deref() == Some("primary-text") {
                    at_risk.push(txt);
                } else if contains_label(&txt, &["exausto", "jaded", "recorrente", "recurring"]) {
                    risk_detail = Some(txt);
                }
            }
            "monitoring" => {
                if el.name.as_deref() == Some("title-text") {
                    section = "post_monitoring";
                } else if el.text.as_deref().is_some_and(|raw| raw.contains("<link=")) {
                    monitoring.push(txt);
                }
            }
            _ => {}
        }
        i += 1;
    }

    Ok(json!({
        "injuries_count": injuries.len(),
        "injuries": injuries,
        "risk": {
            "summary": risk_summary,
            "detail": risk_detail,
            "players": at_risk,
        },
        "monitoring": {
            "summary": monitoring_summary,
            "players": monitoring,
        },
        "season_summary": {
            "injuries": season_injuries,
            "expected_diff": expected_diff,
        },
    }))
}

fn is_standings_header(el: &Element) -> bool {
    el.under("column-headers") || el.classes.iter().any(|c| c == "table-header-xs")
}

fn path_segment_usize(path: &str, depth: usize) -> Option<usize> {
    path.split('/').nth(depth)?.parse::<usize>().ok()
}

fn is_signed_int(text: &str) -> bool {
    let s = text.trim();
    let digits = s
        .strip_prefix('+')
        .or_else(|| s.strip_prefix('-'))
        .or_else(|| s.strip_prefix('−'))
        .unwrap_or(s);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// The column slots in headers and rows belong to different UI containers. Anchor both
/// at Team and use Pos to establish their directions: neither traversal order nor
/// an offset of zero is guaranteed by the English or Portuguese layout.
fn standings_header_for_slot(
    headers: &[(usize, String)],
    row_position: usize,
    row_team: usize,
    cell: usize,
) -> Option<&str> {
    let slot_for = |names: &[&str]| {
        let mut matching = headers.iter().filter(|(_, s)| {
            names.contains(&s.trim().trim_end_matches('.').to_lowercase().as_str())
        });
        let (slot, _) = matching.next()?;
        matching.next().is_none().then_some(*slot)
    };
    let team = slot_for(&[
        "team",
        "equipa",
        "club",
        "clube",
        "nation",
        "nação",
        "seleção",
        "selecção",
    ])?;
    let position = slot_for(&["pos", "position", "posição"])?;
    if position == team || row_position == row_team {
        return None;
    }
    let distance = cell.abs_diff(row_team);
    let forwards = (cell > row_team) == (row_team > row_position);
    let target = if forwards == (team > position) {
        team.checked_add(distance)?
    } else {
        team.checked_sub(distance)?
    };
    let mut matching = headers.iter().filter(|(slot, _)| *slot == target);
    let (_, label) = matching.next()?;
    matching.next().is_none().then_some(label.as_str())
}

fn build_standings_row(
    pos: String,
    team: String,
    cells: &[(Option<&str>, String)],
    headers: &[(usize, String)],
) -> Value {
    let mut row =
        json!({"position":pos, "team":team, "played":null, "goal_difference":null, "points":null});
    let numeric: Vec<_> = cells.iter().filter(|(_, v)| is_signed_int(v)).collect();
    if headers.is_empty() {
        // Preserve the two known headerless layouts. Never guess a field by position
        // when FM supplied headers (including unrecognised or non-numeric columns).
        let keys: &[&str] = match numeric.len() {
            8 => &[
                "played",
                "won",
                "drawn",
                "lost",
                "goals_for",
                "goals_against",
                "goal_difference",
                "points",
            ],
            3 => &["played", "goal_difference", "points"],
            _ => &[],
        };
        for (key, (_, value)) in keys.iter().zip(numeric) {
            row[*key] = json!(value);
        }
        return row;
    }
    let normalize = |s: &str| s.trim().trim_end_matches('.').to_lowercase();
    let has_header = |want: &[&str]| {
        headers
            .iter()
            .any(|(_, label)| want.contains(&normalize(label).as_str()))
    };
    let english = has_header(&["pld", "w", "l", "played"]);
    let portuguese = has_header(&["j", "pj", "v", "e", "jogos"]);
    for (header, value) in numeric {
        let Some(header) = header else { continue };
        let key = match normalize(header).as_str() {
            "pld" | "pl" | "j" | "pj" | "sp" | "jogos" | "played" => "played",
            "w" | "v" | "won" => "won",
            "d" if english && !portuguese => "drawn",
            "e" | "u" | "drawn" => "drawn",
            "d" if portuguese && !english => "lost",
            "l" | "lost" => "lost",
            "for" | "f" | "gf" | "gm" | "bp" => "goals_for",
            "ag" | "a" | "ga" | "gs" | "bc" | "against" => "goals_against",
            "gd" | "dg" | "dif" | "diff" | "+/-" => "goal_difference",
            "pts" | "pt" | "pkt" | "points" | "pontos" => "points",
            _ => continue,
        };
        row[key] = json!(value);
    }
    row
}

/// A NationLink can be a nationality column, not the entrant. Require one
/// physical streamed row for both anchors, and check its entire contents:
/// another link can precede Position or be beyond the badge lookahead.
fn owns_national_entrant(
    texts: &[Element],
    rows: &[Element],
    position: &Element,
    team: &Element,
) -> bool {
    let mut owners = rows
        .iter()
        .filter(|r| r.contains(position) || r.contains(team));
    let Some(row) = owners.next() else {
        return false;
    };
    if owners.next().is_some()
        || !row.contains(position)
        || !row.contains(team)
        || shared_segments(&position.path, &team.path) != row.path.split('/').count()
        || plain(team).is_none()
    {
        return false;
    }
    let club = team.under("ClubLink");
    let mut positions = 0;
    let mut entrants = 0;
    for cell in texts.iter().filter(|t| row.contains(t)) {
        if cell.name.as_deref() == Some("Position") {
            positions += 1;
        }
        if cell.name.as_deref() == Some("primary-text")
            && (cell.under("ClubLink") || (!club && cell.under("NationLink")))
        {
            entrants += 1;
        }
    }
    positions == 1 && entrants == 1
}

/// Parse one viewport snapshot of `SIText` elements under `LeagueTable` into `(group, columns,
/// rows)` sections. Cells within each row are grouped by their shared row container (common path
/// prefix of `Position` and `ClubLink`) and aligned to `column-headers` by column slot index.
pub(crate) fn parse_standings_tables(
    texts: &[Element],
    national_rows: &[Element],
) -> Vec<(Option<String>, Vec<String>, Vec<Value>)> {
    let mut sections: Vec<(Option<String>, Vec<String>, Vec<Value>)> = Vec::new();
    let mut current_group: Option<String> = None;
    let mut current_headers: Vec<(usize, String)> = Vec::new();
    let mut header_els: Vec<&Element> = Vec::new();
    let mut saw_group = false;
    let mut group_specific_headers = false;
    let mut current_rows: Vec<Value> = Vec::new();

    let finalize_headers = |els: &[&Element]| -> Vec<(usize, String)> {
        if els.len() >= 2 {
            let depth = els[1..]
                .iter()
                .map(|el| shared_segments(&els[0].path, &el.path))
                .min()
                .unwrap_or(0);
            let mut mapped: Vec<(usize, String)> = Vec::new();
            for (fallback_idx, el) in els.iter().enumerate() {
                let Some(label) = plain(el) else {
                    continue;
                };
                let col_idx = path_segment_usize(&el.path, depth).unwrap_or(fallback_idx);
                mapped.push((col_idx, label));
            }
            mapped
        } else {
            els.iter()
                .enumerate()
                .filter_map(|(i, el)| Some((i, plain(el)?)))
                .collect()
        }
    };

    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        if el.name.as_deref() == Some("GroupNameLabel") {
            if !current_rows.is_empty() {
                let cols: Vec<String> = current_headers.iter().map(|(_, s)| s.clone()).collect();
                sections.push((
                    current_group.take(),
                    cols,
                    std::mem::take(&mut current_rows),
                ));
            }
            // A header before the first group can be shared. Once groups
            // supply their own headers, never carry them into a sibling.
            saw_group = true;
            header_els.clear();
            if group_specific_headers {
                current_headers.clear();
            }
            current_group = plain(el);
            i += 1;
            continue;
        }
        if is_standings_header(el) {
            group_specific_headers |= saw_group;
            header_els.push(el);
            current_headers = finalize_headers(&header_els);
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("Position") {
            header_els.clear();
            let pos = plain(el).unwrap_or_default();
            // Look ahead past optional `Inf` qualification/relegation badges
            // (`LeagueFateShortText` like "C"/"PI"/"D", or `LeagueFateCompetitionShortText`
            // like "UCL"/"UEL"/"UECL") sitting between `Position` and `ClubLink/primary-text`.
            let mut team_idx: Option<usize> = None;
            let mut saw_nation = false;
            let mut qualification: Option<String> = None;
            for k in (i + 1)..texts.len().min(i + 5) {
                let cand = &texts[k];
                if cand.name.as_deref() == Some("Position")
                    || cand.name.as_deref() == Some("GroupNameLabel")
                    || is_standings_header(cand)
                {
                    break;
                }
                if cand.name.as_deref() == Some("primary-text") {
                    if cand.under("ClubLink") {
                        team_idx = Some(k);
                        break;
                    }
                    // International group tables render the entrant as a nation, not a club.
                    // Ordinary tables also include nation links (e.g. nationality columns):
                    // only accept one in a labelled group and prefer the club link if present.
                    if cand.under("NationLink") && current_group.is_some() && team_idx.is_none() {
                        saw_nation = true;
                        team_idx = Some(k);
                    }
                }
                if matches!(
                    cand.name.as_deref(),
                    Some("LeagueFateShortText" | "LeagueFateCompetitionShortText")
                ) && qualification.is_none()
                {
                    qualification = plain(cand);
                }
            }
            if let Some(k) = team_idx {
                let team_el = &texts[k];
                if saw_nation && !owns_national_entrant(texts, national_rows, el, team_el) {
                    i += 1;
                    continue;
                }
                let team = plain(team_el).unwrap_or_default();
                let row_depth = shared_segments(&el.path, &team_el.path);
                let pos_slot = path_segment_usize(&el.path, row_depth);
                let team_slot = path_segment_usize(&team_el.path, row_depth);
                let mut raw_cells: Vec<(Option<usize>, String)> = Vec::new();
                let mut j = k + 1;
                while j < texts.len() {
                    let cell = &texts[j];
                    if cell.name.as_deref() == Some("Position")
                        || cell.name.as_deref() == Some("GroupNameLabel")
                        || is_standings_header(cell)
                    {
                        break;
                    }
                    // Stop once we leave this row container (when paths carry a shared row prefix).
                    if row_depth > 0 && shared_segments(&el.path, &cell.path) < row_depth {
                        break;
                    }
                    let slot = path_segment_usize(&cell.path, row_depth);
                    if let (Some(ps), Some(ts), Some(cs)) = (pos_slot, team_slot, slot)
                        && ((ps < ts && cs <= ts) || (ps > ts && cs >= ts))
                    {
                        j += 1;
                        continue;
                    }
                    if let Some(val) = plain(cell) {
                        // Keep the first text per column slot so nested sub-labels don't duplicate.
                        if slot.is_none() || !raw_cells.iter().any(|(s, _)| *s == slot) {
                            raw_cells.push((slot, val));
                        }
                    }
                    j += 1;
                }

                // A missing group header is not a known headerless layout.
                // Keep position and entrant, but do not guess numeric fields.
                if group_specific_headers && current_headers.is_empty() {
                    raw_cells.clear();
                }
                let aligned: Vec<(Option<&str>, String)> = raw_cells
                    .into_iter()
                    .map(|(slot, val)| {
                        let hdr = match (pos_slot, team_slot, slot) {
                            (Some(ps), Some(ts), Some(cs)) => {
                                standings_header_for_slot(&current_headers, ps, ts, cs)
                            }
                            _ => None,
                        };
                        (hdr, val)
                    })
                    .collect();

                let mut row_val = build_standings_row(pos, team, &aligned, &current_headers);
                if let Some(qual) = qualification
                    && let Some(obj) = row_val.as_object_mut()
                {
                    obj.insert("qualification".into(), json!(qual));
                }
                current_rows.push(row_val);
                i = j;
                continue;
            }
        }
        i += 1;
    }
    if !current_rows.is_empty() {
        let cols: Vec<String> = current_headers.iter().map(|(_, s)| s.clone()).collect();
        sections.push((current_group, cols, current_rows));
    }
    sections
}

/// The `game_standings_read` tool: open `CompetitionSite` (`PortalScreen` -> `Competições` ->
/// matching `competition` or the first league competition) and read all league tables (`LeagueTable`)
/// and recent round results.
pub fn standings_read(arguments: &Value) -> ToolResult {
    let want_comp = arguments
        .get("competition")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    bridge::open_tab(Some(PORTAL_SCREEN))?;
    wait_for_panel(PORTAL_SCREEN, PORTAL_SCREEN)?;

    let comp_tab = wait_for(PORTAL_SCREEN, "Competições tab on PortalScreen", || {
        Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
            .into_iter()
            .find(|el| {
                el.under(SECONDARY_TABS)
                    && plain(el)
                        .as_deref()
                        .is_some_and(|s| matches_any_label(s, &COMPETITIONS_TAB_LABELS))
            }))
    })?;
    press(&comp_tab)?;
    let menu = wait_for(PORTAL_SCREEN, "Competições dropdown opening", || {
        Ok(find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0))
    })?;

    let comp_entries: Vec<(String, Element)> =
        shown(json!({ "type": "SIText", "under": menu.path, "limit": 25 }))?
            .into_iter()
            .filter_map(|el| {
                let s = plain(&el)?;
                if is_label(&s, &["Visão Geral", "Overview"]) {
                    return None;
                }
                Some((s, el))
            })
            .collect();

    let (comp_name, comp_el) = if let Some(q) = want_comp {
        let mut best: Option<(u8, String, Element)> = None;
        for (name, el) in &comp_entries {
            if let Some(score) = match_label_score(name, q) {
                if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                    best = Some((score, name.clone(), el.clone()));
                }
            }
        }
        best.map(|(_, n, e)| (n, e)).ok_or_else(|| {
            ToolError::invalid(
                format!("no competition matching {q:?}"),
                format!(
                    "Available competitions: {}",
                    comp_entries
                        .iter()
                        .map(|(n, _)| n.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        })?
    } else {
        comp_entries.into_iter().next().ok_or_else(|| {
            not_confirmed(PORTAL_SCREEN, "no competitions listed under Competições")
        })?
    };

    press(&comp_el)?;
    wait_for_panel(COMPETITION_SITE, COMPETITION_SITE)?;
    pause();

    let site = wait_for(COMPETITION_SITE, "CompetitionSite showing", || {
        Ok(find(json!({ "name": COMPETITION_SITE, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(COMPETITION_SITE)))
    })?;

    let mut tables = visible_standings_tables(&site.path)?;
    let mut stage_type = "league";
    let mut stage_label = None;
    let mut note = None;
    if tables.is_empty() {
        let texts = shown(json!({"type": "SIText", "under": site.path, "limit": 500}))?;
        let evidence = knockout_stage_label(&texts);
        if evidence.is_some() {
            stage_type = "knockout";
            stage_label = evidence;
            note = Some("The current knockout stage does not have league standings.");
        } else if let Some(tab) = league_phase_tab(&texts) {
            press(tab)?;
            tables = read_until(
                READ_BACK_TRIES,
                || visible_standings_tables(&site.path),
                |t| !t.is_empty(),
            )?
            .1;
            if tables.is_empty() {
                stage_type = "unknown";
                note = Some(
                    "The League Phase tab was selected, but no standings rows could be verified.",
                );
            } else {
                stage_label = plain(tab);
            }
        } else {
            stage_type = "unknown";
            note = Some(
                "No league standings are visible; there is no verified knockout stage or unique League Phase tab on this screen.",
            );
        }
    }
    if tables
        .iter()
        .any(|t| t["group"].as_str().is_some_and(|s| !s.trim().is_empty()))
    {
        stage_type = "group";
    }
    let mut response = json!({
        "competition": comp_name, "tables_count": tables.len(), "tables": tables, "stage_type": stage_type,
    });
    if let Some(label) = stage_label {
        response["stage_label"] = json!(label);
    }
    if let Some(note) = note {
        response["note"] = json!(note);
    }
    Ok(response)
}

/// Keep the same 500-result window for both snapshots and the intervening
/// row query. The general visible-actions helper has a smaller, 200-item cap.
fn standings_snapshot(table: &Element, kind: &str) -> Result<Vec<Element>, ToolError> {
    use super::visible_actions::unavailable;
    let reply = bridge::ui_find(serde_json::Map::from_iter([
        ("under".into(), json!(table.path)),
        ("type".into(), json!(kind)),
        ("limit".into(), json!(500)),
    ]))?;
    let matches = reply["matches"]
        .as_array()
        .filter(|_| reply["complete"].as_bool() == Some(true))
        .ok_or_else(|| unavailable("incomplete standings snapshot"))?;
    let shown: Vec<_> = matches
        .iter()
        .map(Element::parse)
        .filter(|e| e.shown)
        .collect();
    if shown.iter().any(|e| !table.contains(e)) {
        return Err(unavailable("standings element outside the selected table"));
    }
    Ok(shown)
}

fn visible_standings_tables(site_path: &str) -> Result<Vec<Value>, ToolError> {
    let tables = shown(json!({ "name": "LeagueTable", "under": site_path, "limit": 100 }))?;
    let mut all = Vec::new();
    for tbl in tables.iter().filter(|t| {
        t.name.as_deref() == Some("LeagueTable")
            && !tables
                .iter()
                .any(|other| other.name.as_deref() == Some("LeagueTable") && t.contains(other))
    }) {
        // A group can have its own unnamed table root. Do not mix it with another
        // group just because the two virtualised tables have identical headings.
        let mut merged: Vec<(Option<String>, Vec<String>, Vec<Value>)> = Vec::new();
        let mut collect_viewport = || -> Result<(), ToolError> {
            let texts = standings_snapshot(tbl, "SIText")?;
            let mut national_rows = Vec::new();
            if texts
                .iter()
                .any(|e| e.name.as_deref() == Some("GroupNameLabel"))
                && texts.iter().any(|e| e.under("NationLink"))
            {
                national_rows = standings_snapshot(tbl, "BindingRoot")?;
                national_rows.retain(|r| r.classes.iter().any(|c| c == TABLE_ROW_CLASS));
                if standings_snapshot(tbl, "SIText")? != texts {
                    return Err(super::visible_actions::unavailable(
                        "group standings changed while checking row ownership",
                    ));
                }
            }
            for (group, cols, rows) in parse_standings_tables(&texts, &national_rows) {
                let entry = if let Some(existing) = merged.iter_mut().find(|(g, _, _)| *g == group)
                {
                    if existing.1.is_empty() && !cols.is_empty() {
                        existing.1 = cols;
                    }
                    existing
                } else {
                    merged.push((group, cols, Vec::new()));
                    merged.last_mut().unwrap()
                };
                for row in rows {
                    let team = row["team"].as_str();
                    if !entry.2.iter().any(|r| r["team"].as_str() == team) {
                        entry.2.push(row);
                    }
                }
            }
            Ok(())
        };

        let scroll = find(json!({ "type": "SIScrollView", "under": tbl.path, "limit": 6 }))?
            .into_iter()
            .find(|el| {
                el.shown
                    && el
                        .classes
                        .iter()
                        .any(|c| c == "virtualised-list__scroll-view")
            });
        if let Some(scroll) = scroll {
            scan_list(&scroll.path, LIST_STEP, LIST_VIEWS, || {
                collect_viewport()?;
                Ok(None::<()>)
            })?;
        } else {
            collect_viewport()?;
        }
        all.extend(merged);
    }

    let tables: Vec<Value> = all
        .into_iter()
        .map(|(group, cols, rows)| {
            let mut obj = serde_json::Map::new();
            obj.insert("group".into(), json!(group));
            if !cols.is_empty() {
                obj.insert("columns".into(), json!(cols));
            }
            obj.insert("rows".into(), json!(rows));
            Value::Object(obj)
        })
        .collect();

    Ok(tables)
}

/// Read stage data from the active heading/bracket, not a future fixture or an
/// unselected menu item called "Final". No standings by itself is not evidence of a knockout.
fn knockout_stage_label(texts: &[Element]) -> Option<String> {
    for el in texts.iter().filter(|el| el.shown && !el.under(MENU)) {
        if el.under("KnockoutBracket") || el.under("KnockoutTree") {
            return Some("Knockout bracket".into());
        }
        let current_stage = matches!(
            el.name.as_deref(),
            Some("CurrentStage" | "CurrentStageName" | "CurrentRoundName" | "SelectedStageName")
        ) || (matches!(
            el.name.as_deref(),
            Some("StageName" | "RoundName" | "StageLabel" | "primary-text" | "text")
        ) && [
            "CurrentStage",
            "CurrentRound",
            "SelectedStage",
            "SelectedStageName",
        ]
        .iter()
        .any(|id| el.under(id)));
        if !current_stage {
            continue;
        }
        let Some(label) = plain(el) else { continue };
        if is_label(
            &label,
            &[
                "Knockout Phase",
                "Knockout Stage",
                "Knockout Playoff",
                "Knockout Play-off",
                "Knockout Phase Play-offs",
                "Round of 16",
                "Quarter Final",
                "Quarter Finals",
                "Quarter-final",
                "Quarter-finals",
                "Semi Final",
                "Semi Finals",
                "Semi-final",
                "Semi-finals",
                "Final",
                "Fase a Eliminar",
                "Fase Eliminatória",
                "Eliminatórias",
                "Play-off da fase a eliminar",
                "Oitavos de final",
                "Quartos de final",
                "Meias-finais",
            ],
        ) {
            return Some(label);
        }
    }
    None
}

fn league_phase_tab(texts: &[Element]) -> Option<&Element> {
    let mut found = texts.iter().filter(|el| {
        el.shown
            && el.enabled
            && !el.under(MENU)
            && (el.under(SECONDARY_TABS)
                || el.under("StageTabs")
                || el.under("CompetitionStageTabs"))
            && plain(el).is_some_and(|s| {
                is_label(
                    &s,
                    &[
                        "Fase de Liga",
                        "Fase da Liga",
                        "League Phase",
                        "League Stage",
                        "Group Stage",
                        "Group Phase",
                        "Fase de Grupos",
                    ],
                )
            })
    });
    let tab = found.next()?;
    found.next().is_none().then_some(tab)
}

const SUPPORTERS_CARD: &str = "ClubSupportersCard";
const PROMISES_CARD: &str = "SquadPromisesCard";
const DISCIPLINE_TOOL: &str = "DisciplineTool";
const HOLIDAY_CARD: &str = "GoOnHolidayCard";

const SUPPORTERS_LABELS: [&str; 2] = ["Adeptos", "Supporters"];
const DYNAMICS_TAB_LABELS: [&str; 2] = ["Dinâmica", "Dynamics"];
const PROMISES_LABELS: [&str; 2] = ["Promessas", "Promises"];
const DISCIPLINE_LABELS: [&str; 2] = ["Disciplina", "Discipline"];
const CALENDAR_TAB_LABELS: [&str; 2] = ["Calendário", "Calendar"];
const HOLIDAY_LABELS: [&str; 2] = ["Ir de Férias", "Go on Holiday"];

/// The `game_supporters_read` tool: open `ClubSupportersCard` (`ClubScreen` -> `Adeptos`) and
/// read supporter profile breakdown, influence, season tickets, social media followers, average
/// attendance, performance feedback and supporter expectations.
pub fn supporters_read(_arguments: &Value) -> ToolResult {
    if !open_by_event(CLUB_SCREEN, SUPPORTERS_CARD)? {
        bridge::open_tab(Some(CLUB_SCREEN))?;
        wait_for_panel(CLUB_SCREEN, CLUB_SCREEN)?;
        let tab = wait_for(CLUB_SCREEN, "Adeptos tab on ClubScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &SUPPORTERS_LABELS))
                }))
        })?;
        press(&tab)?;
        wait_for_panel(SUPPORTERS_CARD, SUPPORTERS_CARD)?;
        pause();
    }
    let root = wait_for(SUPPORTERS_CARD, "ClubSupportersCard showing", || {
        Ok(find(json!({ "name": SUPPORTERS_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(SUPPORTERS_CARD)))
    })?;
    let texts = shown(json!({ "type": "SIText", "under": root.path, "limit": 120 }))?;

    let mut profile: Vec<Value> = Vec::new();
    let mut metrics: Vec<Value> = Vec::new();
    let mut summary: Option<String> = None;
    let mut expectations: Vec<Value> = Vec::new();

    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        let Some(txt) = plain(el) else {
            i += 1;
            continue;
        };
        match el.name.as_deref() {
            Some(n) if n.starts_with("FanPercentage") => {
                let label = texts.get(i + 1).and_then(plain);
                profile.push(json!({ "group": label, "percentage": txt }));
                i += 2;
                continue;
            }
            Some("Influence" | "TicketHolders" | "Followers" | "AvgAttendance" | "WaitingList") => {
                let val = texts.get(i + 1).and_then(plain);
                metrics.push(json!({ "field": txt, "value": val }));
                i += 2;
                continue;
            }
            Some("ColoredText") => summary = Some(txt),
            Some("name") if el.under("root") => {
                let mut importance = None;
                let mut kind = None;
                let mut reaction = None;
                let mut j = i + 1;
                while j < texts.len() && j <= i + 4 {
                    if texts[j].name.as_deref() == Some("name") && texts[j].under("root") {
                        break;
                    }
                    match texts[j].name.as_deref() {
                        Some("ImportanceText") => importance = plain(&texts[j]),
                        Some("date") => kind = plain(&texts[j]),
                        Some("text") => reaction = plain(&texts[j]),
                        _ => {}
                    }
                    j += 1;
                }
                expectations.push(json!({
                    "expectation": txt,
                    "importance": importance,
                    "type": kind,
                    "reaction": reaction,
                }));
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }

    Ok(json!({
        "summary": summary,
        "profile": profile,
        "metrics": metrics,
        "expectations_count": expectations.len(),
        "expectations": expectations,
    }))
}

/// The `game_promises_read` tool: open `SquadPromisesCard` (`SquadScreen` -> `Dinâmica` ->
/// `Promessas`) and read all active manager promises.
pub fn promises_read(_arguments: &Value) -> ToolResult {
    if !panel_open(PROMISES_CARD)? && !open_by_event(SQUAD_SCREEN, PROMISES_CARD)? {
        bridge::open_tab(Some(SQUAD_SCREEN))?;
        wait_for_panel(SQUAD_SCREEN, SQUAD_SCREEN)?;
        let tab = wait_for(SQUAD_SCREEN, "Dinâmica tab on SquadScreen", || {
            Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, &DYNAMICS_TAB_LABELS))
                }))
        })?;
        press(&tab)?;
        let menu = wait_for(SQUAD_SCREEN, "Dinâmica dropdown opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 20 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, &PROMISES_LABELS))
            })
            .ok_or_else(|| not_confirmed(SQUAD_SCREEN, "Promessas entry not found in Dinâmica"))?;
        press(&item)?;
        wait_for_panel(PROMISES_CARD, PROMISES_CARD)?;
        pause();
    }
    let root = wait_for(PROMISES_CARD, "SquadPromisesCard showing", || {
        Ok(find(json!({ "name": PROMISES_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(PROMISES_CARD)))
    })?;
    let texts: Vec<String> =
        super::secondary_tabs::squad_report_texts(PROMISES_CARD, &root.path, 120)?
            .into_iter()
            .filter_map(|el| plain(&el))
            .collect();
    // This English build uses a standalone notice, not "no active promises".
    // A real promise alongside that text must not be hidden by this new match.
    let english_notice = matches!(texts.as_slice(), [only] if is_label(only, &["You have no outstanding promises at this time."]));
    let empty = english_notice
        || texts.iter().any(|t| {
            contains_label(
                t,
                &["não tem promessas", "no active promises", "no promises"],
            )
        });
    Ok(json!({
        "empty": empty,
        "lines_count": texts.len(),
        "lines": texts,
    }))
}

/// The `game_discipline_read` tool: open `DisciplineTool` (`SquadScreen` -> `Equipa Principal`
/// -> `Disciplina`), optionally switch to `tab` (`bans`, `code_of_conduct`, or `history`), and
/// read active/potential bans or code of conduct lines.
pub fn discipline_read(arguments: &Value) -> ToolResult {
    let tab_want = arguments
        .get("tab")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("bans");

    let tab_ancestor = match tab_want.to_lowercase().as_str() {
        "bans" | "suspensões" | "suspensoes" => "BansTab",
        "code_of_conduct" | "code" | "código de conduta" | "codigo de conduta" => {
            "CodeOfConductTab"
        }
        "history" | "historial" => "HistoryTab",
        other => {
            return Err(ToolError::invalid(
                format!("unknown discipline tab {other:?}"),
                "Pass one of: bans, code_of_conduct, history.",
            ));
        }
    };

    let root_path = open_squad_first_team_entry(&DISCIPLINE_LABELS, DISCIPLINE_TOOL)?;
    let button = shown(json!({"type": "SIButton", "under": root_path, "limit": 40}))?
        .into_iter()
        .find(|element| element.under(tab_ancestor))
        .ok_or_else(|| {
            not_confirmed(DISCIPLINE_TOOL, format!("{tab_ancestor} is not available"))
        })?;
    press(&button)?;
    pause();

    let texts: Vec<String> = shown(json!({ "type": "SIText", "under": root_path, "limit": 140 }))?
        .into_iter()
        .filter(|el| {
            !el.under("BansTab") && !el.under("CodeOfConductTab") && !el.under("HistoryTab")
        })
        .filter_map(|el| plain(&el))
        .collect();

    Ok(json!({
        "tab": tab_want,
        "lines_count": texts.len(),
        "lines": texts,
    }))
}

/// The `game_holiday_go` tool: open `GoOnHolidayCard` (`PortalScreen` -> `Calendário` ->
/// `Ir de Férias`), configure `days` (1..=365), optional `use_current_tactics`,
/// `use_current_selection`, and `transfers` (`reject`/`accept_asking`/`accept_all`), and confirm
/// `Confirmar férias` (or return the dialog options without starting when `confirm: false`).
pub fn holiday_go(arguments: &Value) -> ToolResult {
    let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(1);
    let use_tactics = arguments
        .get("use_current_tactics")
        .and_then(Value::as_bool);
    let use_selection = arguments
        .get("use_current_selection")
        .and_then(Value::as_bool);
    let transfers = arguments
        .get("transfers")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let root_path =
        open_portal_secondary_entry(HOLIDAY_CARD, &CALENDAR_TAB_LABELS, &HOLIDAY_LABELS)?;

    // Select "Voltar de férias depois de: N dia(s)" (radio index 1 under ReturnRadioGroup).
    let return_radios: Vec<Element> =
        shown(json!({ "type": "SIRadioButton", "under": root_path, "limit": 10 }))?
            .into_iter()
            .filter(|el| el.under("ReturnRadioGroup"))
            .collect();
    if let Some(after_days_radio) = return_radios.get(1) {
        if after_days_radio.value.as_deref() != Some("true") {
            press(after_days_radio)?;
            pause();
        }
    }
    if let Some(int_field) =
        shown(json!({ "type": "IntegerField", "under": root_path, "limit": 5 }))?
            .into_iter()
            .find(|el| el.under("AfterDaysEnabled"))
    {
        bridge::ui_set_value(&int_field.path, json!(days))?;
        pause();
    }

    if let Some(mode) = transfers {
        let idx = match mode.to_lowercase().as_str() {
            "accept_all" => 0,
            "accept_asking" => 1,
            "reject" => 2,
            other => {
                return Err(ToolError::invalid(
                    format!("unknown transfers mode {other:?}"),
                    "Pass one of: reject, accept_asking, accept_all.",
                ));
            }
        };
        let t_radios: Vec<Element> =
            shown(json!({ "type": "SIRadioButton", "under": root_path, "limit": 10 }))?
                .into_iter()
                .filter(|el| el.under("TransfersScope"))
                .collect();
        if let Some(r) = t_radios.get(idx) {
            if r.value.as_deref() != Some("true") {
                press(r)?;
                pause();
            }
        }
    }

    let tactic_boxes: Vec<Element> =
        shown(json!({ "type": "SICheckBox", "under": root_path, "limit": 10 }))?
            .into_iter()
            .filter(|el| el.under("Tactics"))
            .collect();
    if let (Some(want), Some(cb)) = (use_tactics, tactic_boxes.first()) {
        let cur = cb.value.as_deref() == Some("true");
        if cur != want {
            press(cb)?;
            pause();
        }
    }
    if let (Some(want), Some(cb)) = (use_selection, tactic_boxes.get(1)) {
        let cur = cb.value.as_deref() == Some("true");
        if cur != want {
            press(cb)?;
            pause();
        }
    }

    if !confirm {
        return Ok(json!({
            "started": false,
            "days": days,
            "use_current_tactics": use_tactics,
            "use_current_selection": use_selection,
            "transfers": transfers,
            "note": "Dry-run: GoOnHolidayCard is configured. Pass apply: true to start the holiday.",
        }));
    }

    let confirm_btn = shown(json!({ "type": "SIText", "under": root_path, "limit": 40 }))?
        .into_iter()
        .find(|el| el.under("GoOnHolidayButton"))
        .ok_or_else(|| not_confirmed(HOLIDAY_CARD, "GoOnHolidayButton not found"))?;
    press(&confirm_btn)?;

    // Wait for the holiday card to close and the game to finish processing (up to ~20s).
    let mut finished = false;
    for _ in 0..50 {
        pause();
        let state = bridge::game_state()?;
        let card_open = state["open_panels"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|p| p.as_str() == Some(HOLIDAY_CARD)));
        let processing = state["is_processing"].as_bool().unwrap_or(false);
        if !card_open && !processing {
            finished = true;
            break;
        }
    }

    Ok(json!({
        "started": true,
        "finished": finished,
        "days": days,
        "use_current_tactics": use_tactics,
        "use_current_selection": use_selection,
        "transfers": transfers,
    }))
}

const JOB_MARKET_REPORT: &str = "JobMarketReport";
const MY_CONTRACT_CARD: &str = "MyCareerMyContractCard";
const CAREER_TAB_LABELS: [&str; 2] = ["Carreira", "Career"];
const JOB_MARKET_LABELS: [&str; 2] = ["Vagas para Treinador", "Job Security"];
const MY_CONTRACT_LABELS: [&str; 2] = ["Contrato", "Contract"];
/// The job market's apply-for-all button sits in this named container.
const APPLY_ALL_JOBS: &str = "apply-for-all-jobs";
/// The contract card's buttons. Its children are unnamed `GenericActionButtonDataWidget`s whose
/// texts have no label id and whose events carry no action id, so the slot tells them apart
/// (ADR 0012 item 2): slot 0 is hidden, 1 is Resign, 2 is Retire, as recorded in English on
/// 2026-12-04, where each press opened its own confirmation.
const CONTRACT_ACTIONS: &str = "action-buttons";
const CONTRACT_RESIGN_SLOT: usize = 1;
const CONTRACT_RETIRE_SLOT: usize = 2;

/// Whether `element` sits under child `slot` of the container at `container`.
fn in_slot(element: &Element, container: &str, slot: usize) -> bool {
    element.path.starts_with(&format!("{container}/{slot}/"))
}

fn open_portal_secondary_entry(
    target_panel: &str,
    tab_labels: &[&str],
    entry_labels: &[&str],
) -> Result<String, ToolError> {
    let market = target_panel == JOB_MARKET_REPORT;
    // Keep the established waits on the unrelated contract, holiday and calendar routes.
    let budget = |market_tries| {
        if market {
            market_tries
        } else {
            crate::game::ui::WAIT_TRIES
        }
    };
    let already_open = panel_open(target_panel)?;
    let opened = if already_open {
        true
    } else if market {
        // The job market is a manager-bound *portal* report, not the club staff
        // JobCentreCard. Give its recorded event a short budget before the UI route.
        bridge::open_tab(Some(PORTAL_SCREEN))?;
        crate::game::ui::wait_for_panel_tries(PORTAL_SCREEN, PORTAL_SCREEN, READ_BACK_TRIES)?;
        crate::game::secondary_tabs::open_current_within(target_panel, MENU_TRIES)?
    } else {
        open_by_event(PORTAL_SCREEN, target_panel)?
    };
    if !opened {
        if !market {
            bridge::open_tab(Some(PORTAL_SCREEN))?;
            wait_for_panel(PORTAL_SCREEN, PORTAL_SCREEN)?;
        }
        let tab = crate::game::ui::wait_tries(
            PORTAL_SCREEN,
            "the secondary tab on PortalScreen",
            budget(READ_BACK_TRIES),
            || {
                // Search the tab's own list, not the first 80 labels of a populated portal.
                let candidates = if market {
                    let mut tabs = Vec::new();
                    for bar in shown(json!({"name": SECONDARY_TABS, "limit": 8}))? {
                        tabs.extend(shown(
                            json!({ "type": "SIText", "under": bar.path, "limit": 40 }),
                        )?);
                    }
                    tabs
                } else {
                    shown(json!({ "type": "SIText", "limit": 80 }))?
                };
                Ok(candidates.into_iter().find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|s| matches_any_label(s, tab_labels))
                }))
            },
        )?;
        press(&tab)?;
        let menu = crate::game::ui::wait_tries(
            PORTAL_SCREEN,
            "the PortalScreen dropdown opening",
            budget(MENU_TRIES),
            || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0))
            },
        )?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 20 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, entry_labels))
            })
            .ok_or_else(|| {
                not_confirmed(
                    PORTAL_SCREEN,
                    format!("{target_panel} is absent from the PortalScreen dropdown"),
                )
            })?;
        press(&item)?;
        crate::game::ui::wait_for_panel_tries(target_panel, target_panel, budget(READ_BACK_TRIES))?;
        pause();
    }
    let root = crate::game::ui::wait_tries(
        target_panel,
        &format!("{target_panel} showing"),
        budget(READ_BACK_TRIES),
        || {
            Ok(find(json!({ "name": target_panel, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.name.as_deref() == Some(target_panel)))
        },
    )?;
    Ok(root.path)
}

/// One row of the job market table, read inside its own row container so a long table cannot
/// cut the last row (live 2026-12-04: a 160-text read lost Chile, the fifteenth row).
#[derive(Clone, Debug, Default, PartialEq)]
struct JobRow {
    /// The row's `SelectionCell`: pressing it selects the row (`StreamedListView.SetListSelection`);
    /// pressing a text in the row does not.
    cell: String,
    /// Whether the row's radio toggle reads "true", the row whose advert the screen shows.
    selected: bool,
    club: String,
    competition: Option<String>,
    manager: Option<String>,
    reputation: Option<String>,
    nation: Option<String>,
    position: Option<String>,
    /// "Available", "Applied", or the manager's job security.
    security: Option<String>,
    finances: Option<String>,
}

impl JobRow {
    fn available(&self) -> bool {
        self.manager.as_deref() == Some("-")
            || self
                .security
                .as_deref()
                .is_some_and(|s| contains_label(s, &["disponível", "available"]))
    }

    fn to_json(&self) -> Value {
        json!({
            "club": self.club,
            "competition": self.competition,
            "manager": self.manager,
            "available": self.available(),
            "reputation": self.reputation,
            "nation": self.nation,
            "position": self.position,
            "security": self.security,
            "finances": self.finances,
        })
    }
}

/// Parse one row from the texts under its container, in tree order: the manager ("-" when
/// vacant) and the reputation sit under `container`, club and competition are the two
/// `primary-text`s under `content-container`, the nation under `NationLink`, the league position
/// is named `Position`, and the last two texts under none of these are the status and the
/// finances. A national team's row draws a "-" with no anchor where it has no competition or no
/// league position; those come first, so only the last two unanchored texts are read.
fn parse_job_row(cell: &str, selected: bool, texts: &[Element]) -> Option<JobRow> {
    let mut row = JobRow {
        cell: cell.to_string(),
        selected,
        ..JobRow::default()
    };
    let mut names: Vec<String> = Vec::new();
    let mut unanchored: Vec<String> = Vec::new();
    for el in texts.iter().filter(|el| el.shown) {
        let Some(text) = plain(el) else { continue };
        if el.name.as_deref() == Some("primary-text") && el.under("content-container") {
            names.push(text);
        } else if el.under("NationLink") {
            row.nation = Some(text);
        } else if el.name.as_deref() == Some("Position") {
            row.position = Some(text);
        } else if el.under("container") {
            if names.is_empty() && row.manager.is_none() {
                row.manager = Some(text);
            } else if row.reputation.is_none() {
                row.reputation = Some(text);
            }
        } else {
            unanchored.push(text);
        }
    }
    let mut tail = unanchored.into_iter().rev();
    row.finances = tail.next();
    row.security = tail.next();
    if row.security.is_none() {
        // One text alone is the status: a row's finances cell is the one the game leaves out.
        row.security = row.finances.take();
    }
    let mut names = names.into_iter();
    row.club = names.next()?;
    row.competition = names.next();
    Some(row)
}

/// The rows the job market table shows. The table is virtualised: about fifteen rows are built
/// at a time, so a club further down the list is not among them until the list scrolls.
fn job_rows(root: &str) -> Result<Vec<JobRow>, ToolError> {
    let cells = shown(json!({ "type": "SelectionCell", "under": root, "limit": 60 }))?;
    let toggles = shown(json!({ "type": "Toggle", "under": root, "limit": 60 }))?;
    let mut rows = Vec::new();
    for cell in cells {
        let Some((row_path, _)) = cell.path.rsplit_once('/') else {
            continue;
        };
        let selected = toggles
            .iter()
            .any(|toggle| cell.contains(toggle) && toggle.value.as_deref() == Some("true"));
        let texts = find(json!({ "type": "SIText", "under": row_path, "limit": 40 }))?;
        if let Some(row) = parse_job_row(&cell.path, selected, &texts) {
            rows.push(row);
        }
    }
    Ok(rows)
}

/// A virtualized page needs one batched text read, not one bridge call per
/// row. Only a row truncated by the plugin's 200-match cap (or a row beyond
/// that cap) needs the narrower query. UI traversal is depth-first: if it
/// visited one text in a row and finished in a different subtree, the row is complete.
fn read_job_page(root: &str) -> Result<Vec<JobRow>, ToolError> {
    let cells = shown(json!({"type":"SelectionCell","under":root,"limit":60}))?;
    if cells.is_empty() {
        return Ok(Vec::new());
    }
    let table = common_prefix(cells.iter().map(|cell| parent(&cell.path)));
    let fields = serde_json::Map::from_iter([
        ("under".into(), json!(table)),
        ("type".into(), json!("SIText")),
        ("limit".into(), json!(crate::game::ui::FIND_LIMIT)),
    ]);
    let reply = bridge::ui_find(fields)?;
    let texts: Vec<Element> = reply["matches"]
        .as_array()
        .into_iter()
        .flatten()
        .map(Element::parse)
        .collect();
    let complete = reply["complete"].as_bool() == Some(true);
    let mut rows = Vec::new();
    for cell in &cells {
        let row_path = parent(&cell.path);
        let prefix = format!("{row_path}/");
        let slice: Vec<_> = texts
            .iter()
            .filter(|el| el.path.starts_with(&prefix))
            .cloned()
            .collect();
        let fallback = !complete
            && (slice.is_empty()
                || texts
                    .last()
                    .is_some_and(|last| last.path.starts_with(&prefix)));
        let row = if fallback {
            let full = find(json!({"type":"SIText","under":row_path,"limit":40}))?;
            parse_job_row(&cell.path, false, &full)
        } else {
            parse_job_row(&cell.path, false, &slice)
        };
        rows.extend(row);
    }
    Ok(rows)
}

/// The table header's "26 Available Jobs".
fn job_market_summary(root: &str) -> Result<Option<String>, ToolError> {
    Ok(
        shown(json!({ "type": "SIText", "under": root, "name": "text", "limit": 40 }))?
            .iter()
            .find(|el| el.under("header") && el.under(JOB_TABLE_BLOCK))
            .and_then(plain),
    )
}

/// The leading number of the header summary, the count of jobs still open to an application.
fn leading_count(summary: Option<&str>) -> Option<u32> {
    let digits: String = summary?
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Which jobs `game_job_market_read` asks the table for: the `Tipo de Cargo` section of the
/// `Filtrar` popover.
#[derive(Clone, Copy, Debug, PartialEq)]
enum JobType {
    All,
    Club,
    International,
    InternationalYouth,
}

impl JobType {
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
            "all" => Some(Self::All),
            "club" => Some(Self::Club),
            "international" => Some(Self::International),
            "international_youth" => Some(Self::InternationalYouth),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Club => "club",
            Self::International => "international",
            Self::InternationalYouth => "international_youth",
        }
    }

    /// The wanted state of the section's club, international and international-youth boxes.
    fn boxes(self) -> [bool; 3] {
        match self {
            Self::All => [true, true, true],
            Self::Club => [true, false, false],
            Self::International => [false, true, false],
            Self::InternationalYouth => [false, false, true],
        }
    }
}

/// The job market's `Filtrar` popover. Its entries are `SIText`s with no label id and no name,
/// and its checkboxes are all `CheckboxDefault`, so a box is found by its place (ADR 0012 item
/// 2): the popover's `filterobjectlist` holds one section per filter, and each section one box per
/// entry, in the order the game draws them (pt, live 2026-12-09): section 0 is `Tipo de Cargo`
/// with `Emprego`, `Clube`, `Internacional`, `Internacional (Camadas Jovens)`; section 1 is
/// `Segurança do Emprego` with `Livre`, `Incerto`, `Seguro`; then the nations and divisions.
const JOB_FILTER_POPOVER: &str = "FloatingElement";
const JOB_FILTER_LIST: &str = "filterobjectlist";
/// The `Filtrar` button sits alone in the table header's actions.
const JOB_TABLE_ACTIONS: &str = "header-actions";
/// The job table, which holds the header the `Filtrar` button is in.
const JOB_TABLE_BLOCK: &str = "JobMarketTableBlock";
const JOB_TYPE_SECTION: usize = 0;
/// `Clube`, `Internacional`, `Internacional (Camadas Jovens)`. Box 0 (`Emprego`) is left as the
/// player set it: clearing `Clube` alone took every club off the table with it still ticked.
const JOB_TYPE_BOXES: [usize; 3] = [1, 2, 3];
/// How far one view of the job table scrolls, and how many views a read takes at most. A row is
/// about 60 units tall and a view shows about 21, so 520 overlaps two views by several rows.
const JOB_TABLE_STEP: f64 = 520.0;
const JOB_TABLE_VIEWS: u32 = 80;

/// The scroll content containers the popover's list nests: the outermost holds one child per
/// section, and each section's own holds one child per entry (live 2026-12-09).
const JOB_FILTER_CONTENT: &str = "unity-content-container";

/// The open `Filtrar` popover's list: its content containers' paths and its shown checkboxes.
struct FilterList {
    containers: Vec<String>,
    boxes: Vec<Element>,
}

/// The popover's checkboxes by section and by place in it, both read from the box's path
/// against its own content containers: the section is the segment after the outermost one and
/// the place the segment after the innermost one. A section scrolled off or a lone box on show
/// keeps its keys, since neither depends on which other boxes are shown.
fn filter_sections(list: &FilterList) -> BTreeMap<usize, BTreeMap<usize, Element>> {
    fn segment_after(path: &str, prefix: &str) -> Option<usize> {
        path.strip_prefix(prefix)?
            .strip_prefix('/')?
            .split('/')
            .next()?
            .parse()
            .ok()
    }
    // On FM27 build 27314995, a ScrollView's `unity-content-container` lives under its shadow
    // hierarchy branch (`<scrollview>/h0/0/0`) while its rendered items sit directly under
    // `<scrollview>/0/<index>` (#424). Accept either the direct container path or its logical
    // `<scrollview>/0` sibling prefix.
    let container_prefixes: Vec<String> = list
        .containers
        .iter()
        .map(|container| {
            container
                .strip_suffix("/h0/0/0")
                .map(|base| format!("{base}/0"))
                .unwrap_or_else(|| container.clone())
        })
        .collect();
    let mut sections: BTreeMap<usize, BTreeMap<usize, Element>> = BTreeMap::new();
    for el in &list.boxes {
        let holding: Vec<&String> = container_prefixes
            .iter()
            .filter(|container| el.path.starts_with(&format!("{container}/")))
            .collect();
        let (Some(outer), Some(inner)) = (
            holding.iter().min_by_key(|path| path.len()),
            holding.iter().max_by_key(|path| path.len()),
        ) else {
            continue;
        };
        if outer == inner {
            continue;
        }
        if let (Some(section), Some(slot)) = (
            segment_after(&el.path, outer),
            segment_after(&el.path, inner),
        ) {
            sections
                .entry(section)
                .or_default()
                .insert(slot, el.clone());
        }
    }
    sections
}

/// The `filterobjectlist` of the shown `FloatingElement` that holds one: a tooltip or another
/// overlay is a `FloatingElement` too, and may come first.
fn filter_list() -> Result<Option<FilterList>, ToolError> {
    for host in find(json!({ "name": JOB_FILTER_POPOVER, "limit": 10 }))? {
        if !host.shown || host.children == 0 {
            continue;
        }
        for list in shown(json!({ "name": JOB_FILTER_LIST, "under": host.path, "limit": 3 }))? {
            let boxes = shown(json!({ "type": "SICheckBox", "under": list.path, "limit": 60 }))?;
            if boxes.is_empty() {
                continue;
            }
            let containers =
                find(json!({ "name": JOB_FILTER_CONTENT, "under": list.path, "limit": 80 }))?
                    .into_iter()
                    .map(|el| el.path)
                    .collect();
            return Ok(Some(FilterList { containers, boxes }));
        }
    }
    Ok(None)
}

fn filter_open() -> Result<bool, ToolError> {
    Ok(filter_list()?.is_some())
}

/// The `Filtrar` / `Filter` button inside `header-actions` under `JobMarketTableBlock` (#424).
/// FM27 build 27314995 renders `"Apply for all jobs"` inside ancestor `apply-for-all-jobs` before
/// `"Filter"` in the same `header-actions` container, so skip `apply-for-all-jobs` descendants and
/// prefer an exact localized Filter label when multiple texts remain.
fn filter_button(root: &str) -> Result<Element, ToolError> {
    let actions = find(json!({ "name": JOB_TABLE_ACTIONS, "under": root, "limit": 5 }))?;
    for container in actions
        .into_iter()
        .filter(|container| container.under(JOB_TABLE_BLOCK))
    {
        let candidates: Vec<Element> =
            shown(json!({ "type": "SIText", "under": container.path, "limit": 20 }))?
                .into_iter()
                .filter(|el| !el.under("apply-for-all-jobs"))
                .collect();
        if let Some(labeled) = candidates.iter().find(|el| {
            plain(el).is_some_and(|t| crate::game::labels::is_label(&t, &["Filtrar", "Filter"]))
        }) {
            return Ok(labeled.clone());
        }
        if let Some(button) = candidates.into_iter().next() {
            return Ok(button);
        }
    }
    Err(not_confirmed(
        JOB_MARKET_REPORT,
        "the job market's filter button is not on screen",
    ))
}

/// The `Tipo de Cargo` boxes [`JOB_TYPE_BOXES`] with the popover open.
fn job_type_boxes() -> Result<Option<[Element; 3]>, ToolError> {
    let Some(list) = filter_list()? else {
        return Ok(None);
    };
    let sections = filter_sections(&list);
    let Some(section) = sections.get(&JOB_TYPE_SECTION) else {
        return Ok(None);
    };
    let pick = |slot: usize| section.get(&slot).cloned();
    Ok(match JOB_TYPE_BOXES.map(pick) {
        [Some(club), Some(international), Some(youth)] => Some([club, international, youth]),
        _ => None,
    })
}

fn ticked(el: &Element) -> bool {
    el.value.as_deref() == Some("true")
}

fn ticks(boxes: &[Element; 3]) -> [bool; 3] {
    [ticked(&boxes[0]), ticked(&boxes[1]), ticked(&boxes[2])]
}

/// Press the boxes whose state differs from `wanted`, ticking before unticking so the table is
/// never asked for no job type at all, and read the result back.
fn tick_job_type_boxes(boxes: &[Element; 3], wanted: [bool; 3]) -> Result<(), ToolError> {
    let now = ticks(boxes);
    for tick in [true, false] {
        for (index, el) in boxes.iter().enumerate() {
            if now[index] != wanted[index] && wanted[index] == tick {
                press(el)?;
            }
        }
    }
    let (landed, _) = read_until(READ_BACK_TRIES, job_type_boxes, |boxes| {
        boxes.as_ref().is_some_and(|boxes| ticks(boxes) == wanted)
    })?;
    if landed {
        Ok(())
    } else {
        Err(not_confirmed(
            JOB_MARKET_REPORT,
            "the job market's job type boxes did not take the asked state",
        ))
    }
}

/// Close the popover if it is open.
fn close_filter(button: &Element) -> Result<(), ToolError> {
    if filter_open()? {
        press(button)?;
        pause();
    }
    Ok(())
}

/// Tick the `Tipo de Cargo` boxes to `wanted` and close the popover again, returning how they
/// were before. Each press is read back. `game_job_market_read` is a read: when a step fails
/// the boxes are put back as they were, as far as the game lets them, and the popover closed.
fn set_job_type_boxes(root: &str, wanted: [bool; 3]) -> Result<[bool; 3], ToolError> {
    let button = filter_button(root)?;
    if !filter_open()? {
        press(&button)?;
    }
    let set = (|| {
        let (opened, boxes) = read_until(MENU_TRIES, job_type_boxes, Option::is_some)?;
        let boxes = match (opened, boxes) {
            (true, Some(boxes)) => boxes,
            _ => {
                return Err(not_confirmed(
                    JOB_MARKET_REPORT,
                    "the job market's filter did not show its job type boxes",
                ));
            }
        };
        let before = ticks(&boxes);
        if let Err(error) = tick_job_type_boxes(&boxes, wanted) {
            if let Ok(Some(now)) = job_type_boxes() {
                let _ = tick_job_type_boxes(&now, before);
            }
            return Err(error);
        }
        Ok(before)
    })();
    let closed = close_filter(&button);
    let before = set?;
    closed?;
    Ok(before)
}

/// The table's scroll view: the innermost `SIScrollView` holding the first row.
fn job_table_scroll(root: &str, cell: &str) -> Result<Option<String>, ToolError> {
    Ok(
        find(json!({ "type": "SIScrollView", "under": root, "limit": 20 }))?
            .into_iter()
            .filter(|scroll| cell.starts_with(&format!("{}/", scroll.path)))
            .max_by_key(|scroll| scroll.path.len())
            .map(|scroll| scroll.path),
    )
}

fn job_key(row: &JobRow) -> (String, Option<String>, Option<String>, Option<String>) {
    (
        row.club.clone(),
        row.competition.clone(),
        row.nation.clone(),
        row.manager.clone(),
    )
}

/// Every row of the job table: the table builds only the rows on show (about 21), so the read
/// scrolls it top to bottom and puts it back at the top. Returns the rows and whether the read
/// reached the bottom.
fn all_job_rows(root: &str) -> Result<(Vec<JobRow>, bool), ToolError> {
    let started = std::time::Instant::now();
    let first = read_job_page(root)?;
    let Some(scroll) = first
        .first()
        .map(|row| job_table_scroll(root, &row.cell))
        .transpose()?
        .flatten()
    else {
        // Without the scroll view the rows on show are all this read has: complete only when
        // there are none.
        let complete = first.is_empty();
        return Ok((first, complete));
    };
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
    let max = bridge::ui_set_value(&scroll, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    let mut offset = 0.0_f64;
    let mut complete = false;
    let scan = (|| -> Result<(), ToolError> {
        for page in 0..JOB_TABLE_VIEWS {
            // Leave time in a standard 30-second tool call to restore the scroll
            // position and any transient job-type filter. Never report a partial scan as complete.
            if page != 0 && started.elapsed() >= std::time::Duration::from_secs(18) {
                break;
            }
            pause();
            for row in read_job_page(root)? {
                if seen.insert(job_key(&row)) {
                    rows.push(row);
                }
            }
            if offset >= max {
                complete = true;
                break;
            }
            offset = (offset + JOB_TABLE_STEP).min(max);
            bridge::ui_set_value(&scroll, json!(offset))?;
        }
        Ok(())
    })();
    let restore = bridge::ui_set_value(&scroll, json!(0));
    scan?;
    restore?;
    Ok((rows, complete))
}

/// The `game_job_market_read` tool: open `JobMarketReport` (`PortalScreen` -> `Carreira` ->
/// `Vagas para Treinador`) and read the job security / available manager positions table, all of
/// it: the table is scrolled so a vacancy below the rows on show is not missed. `job_type` ticks
/// the filter's job type boxes for the read and puts them back afterwards.
pub fn job_market_read(arguments: &Value) -> ToolResult {
    let available_only = arguments
        .get("available_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let job_type = match arguments.get("job_type").and_then(Value::as_str) {
        None => None,
        Some(text) => Some(JobType::parse(text).ok_or_else(|| {
            ToolError::invalid(
                format!("unknown job_type {text:?}"),
                "Pass job_type as all, club, international or international_youth, or omit it to \
                 read the table as its filter stands.",
            )
        })?),
    };

    let root_path =
        open_portal_secondary_entry(JOB_MARKET_REPORT, &CAREER_TAB_LABELS, &JOB_MARKET_LABELS)?;
    let restore = match job_type {
        Some(job_type) => Some(set_job_type_boxes(&root_path, job_type.boxes())?),
        None => None,
    };
    let read = (|| {
        let summary = job_market_summary(&root_path)?;
        let (rows, complete) = all_job_rows(&root_path)?;
        // The card can bind its heading before its virtual rows. A positive
        // vacancy count is incompatible with a verified empty market.
        let complete = complete
            && !(rows.is_empty() && leading_count(summary.as_deref()).is_some_and(|n| n > 0));
        Ok::<_, ToolError>((summary, rows, complete))
    })();
    if let Some(before) = restore
        && Some(before) != job_type.map(JobType::boxes)
    {
        set_job_type_boxes(&root_path, before)?;
    }
    let (summary, rows, complete) = read?;
    let rows_read = rows.len();
    let jobs: Vec<Value> = rows
        .iter()
        .filter(|row| !available_only || row.available())
        .map(JobRow::to_json)
        .collect();

    Ok(json!({
        "summary": summary,
        "available_only": available_only,
        "job_type": job_type.map(JobType::key),
        "rows_read": rows_read,
        "complete": complete,
        "count": jobs.len(),
        "jobs": jobs,
    }))
}

/// What `game_job_apply` does to a vacancy: the advert's two buttons. Both act at once, with no
/// question and no withdraw seen (live 2026-12-04).
#[derive(Clone, Copy, Debug, PartialEq)]
enum JobAction {
    Apply,
    DeclareInterest,
}

impl JobAction {
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
            "apply" => Some(Self::Apply),
            "declare_interest" | "interest" => Some(Self::DeclareInterest),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Apply => "apply",
            Self::DeclareInterest => "declare_interest",
        }
    }

    /// The advert button's ancestor, the same in every language.
    fn anchor(self) -> &'static str {
        match self {
            Self::Apply => "CanApplyForJob",
            Self::DeclareInterest => "CanDeclareInterest",
        }
    }
}

/// The advert beside the table: whose job it shows and whether each button is enabled.
#[derive(Clone, Debug, Default, PartialEq)]
struct JobAdvert {
    /// "Fulham Managerial Position".
    title: Option<String>,
    apply: Option<Element>,
    declare_interest: Option<Element>,
}

impl JobAdvert {
    fn button(&self, action: JobAction) -> Option<&Element> {
        match action {
            JobAction::Apply => self.apply.as_ref(),
            JobAction::DeclareInterest => self.declare_interest.as_ref(),
        }
    }

    /// Whether the advert names `club`: its title starts with the club's name.
    fn names(&self, club: &str) -> bool {
        self.title
            .as_deref()
            .is_some_and(|title| title.to_lowercase().starts_with(&club.to_lowercase()))
    }
}

fn job_advert(root: &str) -> Result<JobAdvert, ToolError> {
    let title = shown(json!({ "type": "SIText", "under": root, "name": "TeamName", "limit": 40 }))?
        .iter()
        .find(|el| el.under("job-advert-container"))
        .and_then(plain);
    let buttons = shown(json!({ "type": "SIButton", "under": root, "limit": 120 }))?;
    let button = |action: JobAction| {
        buttons
            .iter()
            .find(|el| el.under(action.anchor()) && el.under("job-advert-container"))
            .cloned()
    };
    Ok(JobAdvert {
        title,
        apply: button(JobAction::Apply),
        declare_interest: button(JobAction::DeclareInterest),
    })
}

/// Whether two names the game shows are the same, ignoring case and surrounding space.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Select the row of `club` and wait until its toggle and the advert both name it. Rows move
/// (an application lifts its row to the top), so the row is always found again by name.
fn select_job(root: &str, club: &str) -> Result<(JobRow, JobAdvert), ToolError> {
    let rows = job_rows(root)?;
    let Some(row) = rows.iter().find(|row| same_name(&row.club, club)).cloned() else {
        let shown: Vec<&str> = rows.iter().map(|row| row.club.as_str()).collect();
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the job market table shows no row for {club:?}"),
            "Pass the club exactly as game_job_market_read names it. The table builds only the rows it shows (about fifteen), so a club further down is not reachable; nothing was pressed.",
        )
        .with_details(json!({ "shown": shown })));
    };
    if !row.selected {
        bridge::ui_press(&row.cell, None, false)?;
    }
    let (held, (row, advert)) = read_until(
        READ_BACK_TRIES,
        || {
            let row = job_rows(root)?
                .into_iter()
                .find(|row| same_name(&row.club, club))
                .unwrap_or_default();
            Ok((row, job_advert(root)?))
        },
        |(row, advert): &(JobRow, JobAdvert)| row.selected && advert.names(club),
    )?;
    if !held {
        return Err(not_confirmed(
            JOB_MARKET_REPORT,
            format!(
                "selecting {club:?} did not show its advert; the advert reads {:?}",
                advert.title
            ),
        ));
    }
    Ok((row, advert))
}

/// The `game_job_apply` tool: apply for a vacancy on the job market, or declare interest in it.
/// Without `confirm` it selects the row and reports which of the two buttons is enabled.
pub fn job_apply(arguments: &Value) -> ToolResult {
    let club = arguments
        .get("club")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "club is required",
                "Pass the club as game_job_market_read names it.",
            )
        })?;
    let action_text = arguments
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("apply");
    let action = JobAction::parse(action_text).ok_or_else(|| {
        ToolError::invalid(
            format!("unknown job action {action_text:?}"),
            "Pass action: apply or declare_interest.",
        )
    })?;
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let root =
        open_portal_secondary_entry(JOB_MARKET_REPORT, &CAREER_TAB_LABELS, &JOB_MARKET_LABELS)?;
    let summary = job_market_summary(&root)?;
    let (row, advert) = select_job(&root, club)?;
    let enabled =
        |advert: &JobAdvert, action: JobAction| advert.button(action).map(|button| button.enabled);
    let state = |row: &JobRow, advert: &JobAdvert| {
        json!({
            "club": row.club,
            "status": row.security,
            "advert": advert.title,
            "apply_enabled": enabled(advert, JobAction::Apply),
            "declare_interest_enabled": enabled(advert, JobAction::DeclareInterest),
        })
    };
    let before = state(&row, &advert);
    let Some(button) = advert.button(action).cloned() else {
        return Err(not_confirmed(
            JOB_MARKET_REPORT,
            format!(
                "the advert of {} shows no {} button",
                row.club,
                action.key()
            ),
        ));
    };
    if !button.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {} button is disabled for {}", action.key(), row.club),
            "The manager has already done this, or the board does not take applications from him; nothing was pressed.",
        )
        .with_details(before));
    }
    if !confirm {
        return Ok(json!({
            "action": action.key(),
            "confirmed": false,
            "changed": false,
            "summary": summary,
            "before": before,
        }));
    }

    press(&button)?;
    // The button turns disabled at once; an application also takes the job off the header's
    // count and lifts the row to the top (live 2026-12-04, "26 Available Jobs" -> "25").
    let count_before = leading_count(summary.as_deref());
    let (held, (after_summary, after)) = read_until(
        READ_BACK_TRIES,
        || {
            let (row, advert) = select_job(&root, &row.club)?;
            Ok((job_market_summary(&root)?, Some((row, advert))))
        },
        |(after_summary, after): &(Option<String>, Option<(JobRow, JobAdvert)>)| {
            let disabled = after
                .as_ref()
                .is_some_and(|(_, advert)| enabled(advert, action) == Some(false));
            let counted = action != JobAction::Apply
                || match (count_before, leading_count(after_summary.as_deref())) {
                    (Some(before), Some(after)) => after < before,
                    _ => true,
                };
            disabled && counted
        },
    )?;
    let after = after.map(|(row, advert)| state(&row, &advert));
    if !held {
        return Err(not_confirmed(
            JOB_MARKET_REPORT,
            format!(
                "after pressing {} for {} the button is still enabled or the job count did not drop",
                action.key(),
                row.club
            ),
        )
        .with_details(json!({ "before": before, "after": after, "summary": after_summary })));
    }
    Ok(json!({
        "action": action.key(),
        "confirmed": true,
        "changed": true,
        "summary": after_summary,
        "before": before,
        "after": after,
    }))
}

/// The `game_career_manage` tool: read the manager's current contract and job status on
/// `MyCareerMyContractCard` (`PortalScreen` -> `Carreira` -> `Contrato`), and optionally perform
/// `apply_all` (on `JobMarketReport`), `resign`, or `retire` (with `confirm: false` dry-run by
/// default).
pub fn career_manage(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if let Some("apply_all") = action {
        let root_path =
            open_portal_secondary_entry(JOB_MARKET_REPORT, &CAREER_TAB_LABELS, &JOB_MARKET_LABELS)?;
        let summary = job_market_summary(&root_path)?;
        let available_jobs = leading_count(summary.as_deref());
        let btn = shown(json!({ "type": "SIText", "under": root_path, "limit": 30 }))?
            .into_iter()
            .find(|el| el.under(APPLY_ALL_JOBS) && plain(el).is_some())
            .ok_or_else(|| {
                not_confirmed(JOB_MARKET_REPORT, "Apply for all jobs button not found")
            })?;
        if !confirm {
            return Ok(json!({
                "applied": false,
                "dry_run": true,
                "action": "apply_all",
                "confirmed": false,
                "summary": summary,
                "planned_count": available_jobs,
                "next_step": match available_jobs {
                    Some(n) => format!(
                        "Dry run: nothing was submitted. Call game_career_manage with action \"apply_all\", apply: true and expect: {n} to apply for all jobs."
                    ),
                    None => "Dry run: nothing was submitted. Call game_career_manage with action \"apply_all\" and apply: true to apply for all jobs.".to_string(),
                },
            }));
        }
        if arguments.get("expect").is_some() {
            let actual = available_jobs.ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "cannot verify expect count: available jobs header could not be parsed",
                    "Call game_job_market_read to check the job market summary, then retry.",
                )
            })?;
            crate::write_guard::check_expect(arguments, actual as usize, "available jobs")?;
        }
        press(&btn)?;
        let (title, message, handled) = wait_for_modal_and_handle(confirm)?;
        let after_summary = job_market_summary(&root_path)?;
        return Ok(json!({
            "applied": confirm && handled,
            "action": "apply_all",
            "confirmed": confirm && handled,
            "planned_count": available_jobs,
            "summary": after_summary,
            "dialog_handled": handled,
            "dialog_title": title,
            "dialog_message": message,
        }));
    }

    let root_path =
        open_portal_secondary_entry(MY_CONTRACT_CARD, &CAREER_TAB_LABELS, &MY_CONTRACT_LABELS)?;
    let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 80 }))?;

    let find_named = |name: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some(name))
            .and_then(plain)
    };
    let find_value_under = |ancestor: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some("value") && el.under(ancestor))
            .and_then(plain)
    };

    let contract = json!({
        "wage": find_named("wage"),
        "after_tax": find_named("ValueAfterTax"),
        "start_date": find_value_under("StartDate"),
        "expiry_date": find_value_under("ExpiryDate"),
        "time_left": find_value_under("TimeLeftOnContract"),
        "type": find_value_under("Type"),
        "available_jobs": find_named("available-jobs"),
        "board_grade": find_named("grade-value"),
    });

    let Some(act) = action else {
        return Ok(json!({
            "action": null,
            "confirmed": false,
            "contract": contract,
        }));
    };

    let slot = match act.to_lowercase().as_str() {
        "resign" | "demitir-se" => CONTRACT_RESIGN_SLOT,
        "retire" | "reformar-se" => CONTRACT_RETIRE_SLOT,
        other => {
            return Err(ToolError::invalid(
                format!("unknown career action {other:?}"),
                "Pass one of: apply_all, resign, retire (or omit action to read contract).",
            ));
        }
    };

    let buttons = shown(json!({ "name": CONTRACT_ACTIONS, "under": root_path, "limit": 3 }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(MY_CONTRACT_CARD, "the contract card has no action-buttons")
        })?;
    let btn = texts
        .into_iter()
        .find(|el| in_slot(el, &buttons.path, slot) && plain(el).is_some())
        .ok_or_else(|| not_confirmed(MY_CONTRACT_CARD, format!("button for {act} not found")))?;

    press(&btn)?;
    let (title, message, handled) = wait_for_modal_and_handle(confirm)?;

    Ok(json!({
        "action": act,
        "confirmed": confirm && handled,
        "dialog_handled": handled,
        "dialog_title": title,
        "dialog_message": message,
        "contract": contract,
    }))
}

const TRANSFER_ACTIVITY_TOOL: &str = "RecruitmentTransferActivityTool";
const TRANSFER_CLAUSES_CARD: &str = "RecruitmentClausesCard";
const TRANSFER_HISTORY_REPORT: &str = "RecruitmentTransferHistoryReport";
const TRANSFERS_TAB_LABELS: [&str; 2] = ["Transferências", "Transfers"];
const TRANSFER_ACTIVITY_LABELS: [&str; 2] = ["Actividade de Transferências", "Transfer Activity"];
const TRANSFER_CLAUSES_LABELS: [&str; 2] = ["Cláusulas", "Clauses"];
const TRANSFER_HISTORY_LABELS: [&str; 2] = ["Histórico de transferências", "Transfer History"];

fn open_recruitment_transfers_entry(
    entry_labels: &[&str],
    target_panel: &str,
) -> Result<String, ToolError> {
    if !panel_open(target_panel)? && !open_by_event(RECRUITMENT_SCREEN, target_panel)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(RECRUITMENT_SCREEN, RECRUITMENT_SCREEN)?;
        let tab = wait_for(
            RECRUITMENT_SCREEN,
            "Transferências tab on RecruitmentScreen",
            || {
                Ok(shown(json!({ "type": "SIText", "limit": 80 }))?
                    .into_iter()
                    .find(|el| {
                        el.under(SECONDARY_TABS)
                            && plain(el)
                                .as_deref()
                                .is_some_and(|s| matches_any_label(s, &TRANSFERS_TAB_LABELS))
                    }))
            },
        )?;
        press(&tab)?;
        let menu = wait_for(
            RECRUITMENT_SCREEN,
            "Transferências dropdown opening",
            || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0))
            },
        )?;
        let item = shown(json!({ "type": "SIText", "under": menu.path, "limit": 30 }))?
            .into_iter()
            .find(|el| {
                plain(el)
                    .as_deref()
                    .is_some_and(|s| matches_any_label(s, entry_labels))
            })
            .ok_or_else(|| {
                not_confirmed(
                    RECRUITMENT_SCREEN,
                    format!("entry {entry_labels:?} not found in Transferências dropdown"),
                )
            })?;
        press(&item)?;
        wait_for_panel(target_panel, target_panel)?;
        pause();
    }
    let root = wait_for(target_panel, &format!("{target_panel} showing"), || {
        Ok(find(json!({ "name": target_panel, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(target_panel)))
    })?;
    Ok(root.path)
}

/// The `game_transfer_activity_read` tool: open `RecruitmentTransferActivityTool`
/// (`RecruitmentScreen` -> `Transferências` -> `Actividade de Transferências`) and read active
/// transfer counts, budget/wage impact and active transfer rows, and the selected player's
/// offers with the fees and clauses each carries.
pub fn transfer_activity_read(_arguments: &Value) -> ToolResult {
    let root_path =
        open_recruitment_transfers_entry(&TRANSFER_ACTIVITY_LABELS, TRANSFER_ACTIVITY_TOOL)?;
    let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 120 }))?;

    let find_named = |name: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some(name))
            .and_then(plain)
    };

    let players: Vec<String> = texts
        .iter()
        .filter(|el| el.name.as_deref() == Some("primary-text"))
        .filter_map(plain)
        .collect();

    Ok(json!({
        "activity_tab": find_named("activity-button-text"),
        "dof_offers_tab": find_named("dof-button-text"),
        "transfer_budget": find_named("transfer-budget-value-text"),
        "wage_budget": find_named("wage-budget-value-text"),
        "potential_transfer_impact": find_named("transfer-value-text"),
        "potential_wage_impact": find_named("wage-value-text"),
        "current_spending": find_named("currrent-spending-text"),
        "empty": players.is_empty(),
        "entries": players,
        "selected_player": selected_player(&root_path)?,
        "offers": activity_offers(&root_path)?,
    }))
}

/// The table of the selected player's offers on the activity tool, one row per offer.
const TRANSFERS_TABLE: &str = "transfers-table";
/// A row of a streamed table.
const TABLE_ROW_CLASS: &str = "streamed-table__row";
/// The frame that holds the selected player's name on the activity tool's banner.
const PLAYER_NAME_FRAME: &str = "PlayerNameFrame";

/// The player whose offers the activity tool shows, from its banner.
fn selected_player(root: &str) -> Result<Option<String>, ToolError> {
    let Some(frame) = shown(json!({ "name": PLAYER_NAME_FRAME, "under": root, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    Ok(
        shown(json!({ "type": "SIText", "under": frame.path, "limit": 10 }))?
            .iter()
            .find_map(plain),
    )
}

/// Each offer row of the selected player's table: club, kind, the fees and clauses it carries,
/// its status and its amount.
fn activity_offers(root: &str) -> Result<Vec<Value>, ToolError> {
    let Some(table) = shown(json!({ "name": TRANSFERS_TABLE, "under": root, "limit": 3 }))?
        .into_iter()
        .next()
    else {
        return Ok(Vec::new());
    };
    let rows = shown(json!({ "type": "BindingRoot", "under": table.path, "limit": 60 }))?;
    rows.iter()
        .filter(|row| row.classes.iter().any(|class| class == TABLE_ROW_CLASS))
        .map(|row| {
            let texts = shown(json!({ "type": "SIText", "under": row.path, "limit": 60 }))?;
            let texts: Vec<(Option<String>, String)> = texts
                .iter()
                .filter_map(|text| plain(text).map(|plain| (text.name.clone(), plain)))
                .collect();
            Ok(offer_row(&texts))
        })
        .collect()
}

/// Read one offer row from its texts in tree order, each with its element name: the club is
/// the first `primary-text`, the kind the `text` beside it, the terms every `MainText`, the
/// status `offer-status-text` and the amount the nameless text after the status
/// (`fee (total)`).
pub(crate) fn offer_row(texts: &[(Option<String>, String)]) -> Value {
    let named = |name: &str| {
        texts
            .iter()
            .find(|(n, _)| n.as_deref() == Some(name))
            .map(|(_, text)| text.clone())
    };
    let terms: Vec<&String> = texts
        .iter()
        .filter(|(n, _)| n.as_deref() == Some("MainText"))
        .map(|(_, text)| text)
        .collect();
    let amount = texts
        .iter()
        .skip_while(|(n, _)| n.as_deref() != Some("offer-status-text"))
        .skip(1)
        .find(|(n, _)| n.is_none())
        .map(|(_, text)| text.clone());
    json!({
        "club": named("primary-text"),
        "kind": named("text"),
        "terms": terms,
        "status": named("offer-status-text"),
        "amount": amount,
    })
}

/// Open the transfer clauses card (`RecruitmentScreen` -> Transferências -> Cláusulas) and return
/// its path. A player's report opened from here lists the buy-back entry of a player the club sold
/// with a buy-back clause; opened elsewhere it often does not (live 2026-12-04).
pub(crate) fn open_transfer_clauses_card() -> Result<String, ToolError> {
    open_recruitment_transfers_entry(&TRANSFER_CLAUSES_LABELS, TRANSFER_CLAUSES_CARD)
}

const CLAUSES_SCROLL_STEP: f64 = 400.0;

fn is_toggle_selected(toggle: &Element) -> bool {
    toggle
        .value
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || toggle
            .classes
            .iter()
            .any(|c| c.contains("checked") || c.contains("selected") || c.contains("active"))
}

/// Extract `(player, clause_summary, primary_text_element)` rows from the left-hand list of
/// `RecruitmentClausesCard`.
pub(crate) fn parse_clause_rows(texts: &[Element]) -> Vec<(String, Option<String>, &Element)> {
    let mut rows = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        if texts[i].name.as_deref() == Some("primary-text") && texts[i].under("FrameLeft") {
            let player = plain(&texts[i]).unwrap_or_default();
            let clause_type = texts
                .get(i + 1)
                .filter(|el| el.under("FrameLeft") && el.name.as_deref() != Some("primary-text"))
                .and_then(plain);
            let step = if clause_type.is_some() { 2 } else { 1 };
            rows.push((player, clause_type, &texts[i]));
            i += step;
            continue;
        }
        i += 1;
    }
    rows
}

/// Match a clause row's `primary-text` element to its sibling `ExpandedToggle` (`radio-toggle`)
/// inside the same virtualised list row container.
pub(crate) fn row_toggle<'a>(row_text: &Element, toggles: &'a [Element]) -> Option<&'a Element> {
    toggles
        .iter()
        .filter(|t| t.shown && t.enabled)
        .filter_map(|t| {
            let shared = shared_segments(&row_text.path, &t.path);
            (shared > 0).then_some((shared, t))
        })
        .max_by_key(|(shared, _)| *shared)
        .map(|(_, t)| t)
}

/// Parse the right-hand selected-player clause detail pane of `RecruitmentClausesCard`.
pub(crate) fn parse_selected_clauses(texts: &[Element]) -> Value {
    let right: Vec<&Element> = texts.iter().filter(|el| !el.under("FrameLeft")).collect();
    let club = right
        .iter()
        .find(|el| el.under("ClubLink"))
        .and_then(|el| plain(el));
    let mut items: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < right.len() {
        if right[i].name.as_deref() == Some("clause-title-text") {
            let title = plain(right[i]);
            let mut amount = None;
            let mut description = None;
            let mut j = i + 1;
            while j < right.len() && right[j].name.as_deref() != Some("clause-title-text") {
                match right[j].name.as_deref() {
                    Some("amount-text") if amount.is_none() => amount = plain(right[j]),
                    Some("cluase-description-text") | Some("clause-description-text")
                        if description.is_none() =>
                    {
                        description = plain(right[j]);
                    }
                    _ => {}
                }
                j += 1;
            }
            items.push(json!({
                "title": title,
                "amount": amount,
                "description": description,
            }));
            i = j;
            continue;
        }
        i += 1;
    }
    let first = items.first();
    json!({
        "club": club,
        "title": first.and_then(|item| item["title"].as_str()),
        "amount": first.and_then(|item| item["amount"].as_str()),
        "description": first.and_then(|item| item["description"].as_str()),
        "items": items,
    })
}

fn clause_player_matches(row_player: &str, query: &str) -> bool {
    let ql = query.to_lowercase();
    crate::game::recruitment::same_player(row_player, query)
        || row_player.to_lowercase().contains(&ql)
}

fn find_clauses_list_scroll(root_path: &str) -> Result<Option<Element>, ToolError> {
    let toggles = shown(json!({ "type": "ExpandedToggle", "under": root_path, "limit": 30 }))?;
    let scrolls: Vec<Element> =
        find(json!({ "type": "SIScrollView", "under": root_path, "limit": 10 }))?
            .into_iter()
            .filter(|el| {
                el.shown
                    && el
                        .classes
                        .iter()
                        .any(|c| c == "virtualised-list__scroll-view")
            })
            .collect();
    if let Some(first_toggle) = toggles.first()
        && let Some(owner) = scrolls
            .iter()
            .find(|sv| first_toggle.path.starts_with(&format!("{}/", sv.path)))
    {
        return Ok(Some(owner.clone()));
    }
    Ok(scrolls
        .into_iter()
        .find(|sv| !sv.under("StreamedObjectList")))
}

/// The `game_transfer_clauses_read` tool: open `RecruitmentClausesCard` (`RecruitmentScreen` ->
/// `Transferências` -> `Cláusulas`), optionally switch `tab` (`all`, `in`, `out`,
/// `international_slots`) and/or select `player` to inspect the detailed clause terms.
pub fn transfer_clauses_read(arguments: &Value) -> ToolResult {
    let tab_want = arguments
        .get("tab")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");
    let want_player = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let root_path =
        open_recruitment_transfers_entry(&TRANSFER_CLAUSES_LABELS, TRANSFER_CLAUSES_CARD)?;

    let tab_ancestor = match tab_want.to_lowercase().as_str() {
        "all" | "todos" => "AllTabButton",
        "in" | "entrada" => "InTabButton",
        "out" | "saída" | "saida" => "OutTabButton",
        "international_slots" | "vagas internacionais" => "InternationalSlotsTabButton",
        other => {
            return Err(ToolError::invalid(
                format!("unknown clauses tab {other:?}"),
                "Pass one of: all, in, out, international_slots.",
            ));
        }
    };
    let tab_button = find(json!({ "name": tab_ancestor, "under": root_path, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.enabled)
        .or_else(|| {
            shown(json!({"type": "SIText", "under": root_path, "limit": 40}))
                .ok()
                .and_then(|els| els.into_iter().find(|element| element.under(tab_ancestor)))
        });
    if let Some(button) = tab_button {
        press(&button)?;
        pause();
    } else if tab_ancestor != "AllTabButton" {
        return Err(not_confirmed(
            TRANSFER_CLAUSES_CARD,
            format!("{tab_ancestor} is not available"),
        ));
    }

    let initial_texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
    let find_named = |texts: &[Element], name: &str| -> Option<String> {
        texts
            .iter()
            .find(|el| el.name.as_deref() == Some(name))
            .and_then(plain)
    };
    let balance = find_named(&initial_texts, "OveralValue");
    let available_budget = find_named(&initial_texts, "AvailableValueText");
    let spent_this_season = find_named(&initial_texts, "SpendingValueText");

    let mut clauses: Vec<Value> = Vec::new();
    let mut collect_viewport = || -> Result<(), ToolError> {
        let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
        for (player, clause_type, _) in parse_clause_rows(&texts) {
            if !player.is_empty()
                && !clauses.iter().any(|existing| {
                    existing["player"].as_str() == Some(player.as_str())
                        && existing["clause"].as_str() == clause_type.as_deref()
                })
            {
                clauses.push(json!({
                    "player": player,
                    "clause": clause_type,
                }));
            }
        }
        Ok(())
    };

    let list_scroll = find_clauses_list_scroll(&root_path)?;
    if let Some(ref scroll) = list_scroll {
        scan_list(&scroll.path, CLAUSES_SCROLL_STEP, LIST_VIEWS, || {
            collect_viewport()?;
            Ok(None::<()>)
        })?;
    } else {
        collect_viewport()?;
    }

    let selected = if let Some(q) = want_player {
        let matched_name = clauses
            .iter()
            .filter_map(|c| c["player"].as_str())
            .find(|p| clause_player_matches(p, q))
            .map(str::to_string)
            .ok_or_else(|| {
                ToolError::new(
                    Code::NotFound,
                    Backend::GameBridge,
                    format!("no transfer clause row matches {q:?} on tab {tab_want:?}"),
                    "Call game_transfer_clauses_read without player to list all players on this tab.",
                )
            })?;

        let select_visible = || -> Result<Option<Value>, ToolError> {
            let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
            let toggles =
                shown(json!({ "type": "ExpandedToggle", "under": root_path, "limit": 30 }))?;
            let rows = parse_clause_rows(&texts);
            let Some((row_player, _, row_el)) = rows
                .iter()
                .find(|(p, _, _)| p.eq_ignore_ascii_case(&matched_name))
            else {
                return Ok(None);
            };
            let Some(toggle) = row_toggle(row_el, &toggles) else {
                return Err(not_confirmed(
                    TRANSFER_CLAUSES_CARD,
                    format!("clause row for {row_player:?} has no ExpandedToggle to select"),
                ));
            };
            let before_selected = parse_selected_clauses(&texts);
            let was_selected = is_toggle_selected(toggle);
            if !was_selected {
                press(toggle)?;
            }
            let toggle_path = toggle.path.clone();
            let chosen = poll_for(READ_BACK_TRIES, || {
                let now_texts =
                    shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;
                let now_selected = parse_selected_clauses(&now_texts);
                let now_toggles =
                    shown(json!({ "type": "ExpandedToggle", "under": root_path, "limit": 30 }))?;
                let checked = now_toggles
                    .iter()
                    .find(|t| t.path == toggle_path)
                    .is_some_and(is_toggle_selected);
                let changed = now_selected != before_selected;
                if was_selected || checked || changed {
                    let mut out = now_selected;
                    out["player"] = json!(row_player);
                    return Ok(Some(out));
                }
                Ok(None)
            })?;
            // Confirm that selection actually belongs to the requested row when it wasn't already
            // the active row.
            let Some(chosen) = chosen else {
                let first_player = clauses.first().and_then(|c| c["player"].as_str());
                if first_player == Some(row_player.as_str()) {
                    let mut out = before_selected;
                    out["player"] = json!(row_player);
                    return Ok(Some(out));
                }
                return Err(not_confirmed(
                    TRANSFER_CLAUSES_CARD,
                    format!(
                        "pressed toggle for {row_player:?} but the clause detail pane did not confirm selection"
                    ),
                ));
            };
            Ok(Some(chosen))
        };

        let found = if let Some(ref scroll) = list_scroll {
            scan_list(
                &scroll.path,
                CLAUSES_SCROLL_STEP,
                LIST_VIEWS,
                select_visible,
            )?
        } else {
            select_visible()?
        };
        found.ok_or_else(|| {
            not_confirmed(
                TRANSFER_CLAUSES_CARD,
                format!("could not bring {matched_name:?} into view to select it"),
            )
        })?
    } else {
        let mut sel = parse_selected_clauses(&initial_texts);
        let initial_rows = parse_clause_rows(&initial_texts);
        if let Some((first_player, _, _)) = initial_rows.first() {
            sel["player"] = json!(first_player);
        }
        sel
    };

    Ok(json!({
        "tab": tab_want,
        "balance": balance,
        "available_budget": available_budget,
        "spent_this_season": spent_this_season,
        "count": clauses.len(),
        "clauses": clauses,
        "selected": selected,
    }))
}

/// The `game_transfer_history_read` tool: open `RecruitmentTransferHistoryReport`
/// (`RecruitmentScreen` -> `Transferências` -> `Histórico de transferências`) and read completed
/// incoming and outgoing transfers for the season.
pub fn transfer_history_read(_arguments: &Value) -> ToolResult {
    let root_path =
        open_recruitment_transfers_entry(&TRANSFER_HISTORY_LABELS, TRANSFER_HISTORY_REPORT)?;
    let texts = shown(json!({ "type": "SIText", "under": root_path, "limit": 160 }))?;

    let season = texts
        .iter()
        .find(|el| el.name.as_deref() == Some("label") && el.under("dropdown-with-arrows"))
        .and_then(plain);

    let mut transfers_in: Vec<Value> = Vec::new();
    let mut transfers_out: Vec<Value> = Vec::new();
    let mut direction = "in";
    let out_heads = localized(&["saídas (", "out ("]);
    let starts_out = |text: &str| {
        let lower = text.to_lowercase();
        out_heads
            .iter()
            .any(|head| lower.starts_with(head.as_str()))
    };
    let mut i = 0;
    while i < texts.len() {
        let el = &texts[i];
        let Some(txt) = plain(el) else {
            i += 1;
            continue;
        };
        if starts_out(&txt) {
            direction = "out";
            i += 1;
            continue;
        }
        if el.name.as_deref() == Some("primary-text") && el.under("IsPlayer") {
            let date = i.checked_sub(1).and_then(|p| texts.get(p)).and_then(plain);
            let club = texts
                .get(i + 1)
                .filter(|n| n.under("ClubLink"))
                .and_then(plain);
            // Fee is the last non-numeric or currency/loan text before the next row/section.
            let mut fee = None;
            let mut j = i + 2;
            while j < texts.len() && j <= i + 10 {
                let cur = &texts[j];
                if cur.name.as_deref() == Some("primary-text") && cur.under("IsPlayer") {
                    break;
                }
                if let Some(ft) = plain(cur) {
                    if starts_out(&ft) {
                        break;
                    }
                    if cur.under("Loaned")
                        || ft.contains('€')
                        || ft.contains('£')
                        || ft.contains('$')
                        || contains_label(&ft, &["emprest", "livre", "free", "loan"])
                    {
                        fee = Some(ft);
                        j += 1;
                        break;
                    }
                }
                j += 1;
            }
            let row = json!({
                "date": date,
                "player": txt,
                "club": club,
                "fee": fee,
            });
            if direction == "in" {
                transfers_in.push(row);
            } else {
                transfers_out.push(row);
            }
            i = j;
            continue;
        }
        i += 1;
    }

    Ok(json!({
        "season": season,
        "in_count": transfers_in.len(),
        "in": transfers_in,
        "out_count": transfers_out.len(),
        "out": transfers_out,
    }))
}

const ARRANGE_FRIENDLY_CARD: &str = "ArrangeFriendlyCard";
const CALENDAR_FIXTURES_TAB: &str = "CalendarToolFixturesTab";
const AGENDA_LABELS: [&str; 3] = ["Agenda", "Fixture Schedule", "Fixtures"];

/// Strip a trailing fee suffix such as `" (€31.95K)"` or `" (31,95m €)"` from an opponent row in
/// `ArrangeFriendlyCard`, while keeping non-fee parentheticals intact.
pub(crate) fn friendly_club_name(label: &str) -> &str {
    let trimmed = label.trim();
    if let Some((head, tail)) = trimmed.rsplit_once(" (")
        && let Some(inner) = tail.strip_suffix(')')
        && (inner.contains('€')
            || inner.contains('£')
            || inner.contains('$')
            || inner.chars().any(|c| c.is_ascii_digit()))
    {
        return head.trim();
    }
    trimmed
}

/// Check whether `opponent` appears as a scheduled fixture on `CalendarToolFixturesTab` (scanning
/// any virtualised fixture list so dates further down the month are not missed, #88).
fn fixture_in_schedule(opponent: &str) -> Result<bool, ToolError> {
    let club = friendly_club_name(opponent).to_lowercase();
    if club.is_empty() {
        return Ok(false);
    }
    let Some(tab) = find(json!({ "name": CALENDAR_FIXTURES_TAB, "limit": 3 }))?
        .into_iter()
        .find(|el| el.shown && el.name.as_deref() == Some(CALENDAR_FIXTURES_TAB))
    else {
        return Ok(false);
    };
    let check_view = || -> Result<Option<()>, ToolError> {
        let texts = shown(json!({ "type": "SIText", "under": tab.path, "limit": 240 }))?;
        let found = texts.iter().any(|el| {
            plain(el).is_some_and(|text| {
                let lower = text.to_lowercase();
                lower == club || (el.under("ClubLink") && lower.contains(&club))
            })
        });
        Ok(found.then_some(()))
    };
    let scroll = find(json!({ "type": "SIScrollView", "under": tab.path, "limit": 6 }))?
        .into_iter()
        .find(|el| {
            el.shown
                && el
                    .classes
                    .iter()
                    .any(|c| c == "virtualised-list__scroll-view")
        });
    if let Some(scroll) = scroll {
        Ok(scan_list(&scroll.path, LIST_STEP, 10, check_view)?.is_some())
    } else {
        Ok(check_view()?.is_some())
    }
}

/// The `game_friendly_arrange` tool: open `ArrangeFriendlyCard` (`PortalScreen` -> `Calendário`
/// -> `Agenda` -> `ArrangeFriendly`), optionally set `venue` (`home`/`away`), list available
/// opponent categories/clubs (when `opponent` is omitted), or pick `opponent` (optionally
/// narrowed by `category`) and confirm the friendly.
pub fn friendly_arrange(arguments: &Value) -> ToolResult {
    let requested_date = arguments["date"]
        .as_str()
        .map(|value| {
            super::profile::parse_date(value).ok_or_else(|| {
                ToolError::invalid(
                    format!("{value:?} is not a valid date"),
                    "Pass date as YYYY-MM-DD.",
                )
            })
        })
        .transpose()?;
    let want_venue = arguments
        .get("venue")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_category = arguments
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_opponent = arguments
        .get("opponent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm = arguments
        .get("confirm")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    if !panel_open(ARRANGE_FRIENDLY_CARD)? {
        open_portal_secondary_entry(CALENDAR_FIXTURES_TAB, &CALENDAR_TAB_LABELS, &AGENDA_LABELS)?;
        let btn = wait_for(
            CALENDAR_FIXTURES_TAB,
            "ArrangeFriendly button showing",
            || {
                Ok(find(json!({ "name": "ArrangeFriendly", "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.enabled))
            },
        )?;
        press(&btn)?;
        wait_for_panel(ARRANGE_FRIENDLY_CARD, ARRANGE_FRIENDLY_CARD)?;
        pause();
    }

    let root = wait_for(ARRANGE_FRIENDLY_CARD, "ArrangeFriendlyCard showing", || {
        Ok(find(json!({ "name": ARRANGE_FRIENDLY_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.name.as_deref() == Some(ARRANGE_FRIENDLY_CARD)))
    })?;

    if let Some(date) = requested_date {
        let widget = shown(json!({"name": "DateSelectorWidget", "under": root.path, "limit": 5}))?
            .into_iter()
            .find(|widget| widget.enabled)
            .ok_or_else(|| not_confirmed(ARRANGE_FRIENDLY_CARD, "date selector is unavailable"))?;
        super::profile::select_calendar_date(ARRANGE_FRIENDLY_CARD, &widget, date)?;
    }

    let date = shown(json!({ "name": "dateSelectedText", "under": root.path, "limit": 3 }))?
        .into_iter()
        .next()
        .and_then(|el| plain(&el));

    if let Some(v) = want_venue {
        let ancestor = match v.to_lowercase().as_str() {
            "home" | "casa" => "Home",
            "away" | "fora" => "Away",
            other => {
                return Err(ToolError::invalid(
                    format!("unknown venue {other:?}"),
                    "Pass home or away.",
                ));
            }
        };
        if let Some(btn) = shown(json!({ "type": "SIButton", "under": root.path, "limit": 15 }))?
            .into_iter()
            .find(|el| el.under(ancestor))
        {
            press(&btn)?;
            pause();
        }
    }

    let opp_dd = wait_for(
        ARRANGE_FRIENDLY_CARD,
        "opponent dropdown on ArrangeFriendlyCard",
        || {
            Ok(find(json!({
                "name": "dropdown-secondary-club-name-icon",
                "under": root.path,
                "limit": 3,
            }))?
            .into_iter()
            .find(|el| el.shown))
        },
    )?;

    let open_opp_menu = || -> Result<Element, ToolError> {
        if let Some(m) = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children > 0)
        {
            return Ok(m);
        }
        press(&opp_dd)?;
        wait_for(ARRANGE_FRIENDLY_CARD, "opponent categories opening", || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })
    };

    let open_cat_submenu = |cat_label: &str| -> Result<String, ToolError> {
        for _ in 0..2 {
            let active_menu = open_opp_menu()?;
            let fresh_dd = dropdown_rows_under(&format!("{}/0", active_menu.path))?
                .into_iter()
                .find(|(lbl, _, _)| lbl == cat_label)
                .and_then(|(_, _, dd)| dd)
                .ok_or_else(|| {
                    not_confirmed(
                        ARRANGE_FRIENDLY_CARD,
                        format!("category {cat_label} disappeared"),
                    )
                })?;
            press(&fresh_dd)?;
            if let Some(m) = poll_for(MENU_TRIES, || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children >= 2))
            })? {
                return Ok(format!("{}/{}", m.path, m.children - 1));
            }
        }
        Err(not_confirmed(
            ARRANGE_FRIENDLY_CARD,
            format!("opponent category submenu {cat_label} did not open"),
        ))
    };

    let menu = open_opp_menu()?;
    let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
    let categories: Vec<String> = top_rows.iter().map(|(lbl, _, _)| lbl.clone()).collect();

    if want_opponent.is_none() {
        let mut clubs_in_cat: Vec<String> = Vec::new();
        if let Some(cat_q) = want_category {
            if let Some(cat_name) = categories
                .iter()
                .find(|c| match_label_score(c, cat_q).is_some())
            {
                let sub = open_cat_submenu(cat_name)?;
                clubs_in_cat = dropdown_rows_under(&sub)?
                    .into_iter()
                    .map(|(lbl, _, _)| lbl)
                    .collect();
            }
        }
        return Ok(json!({
            "arranged": false,
            "date": date,
            "venue": want_venue,
            "categories": categories,
            "opponents": clubs_in_cat,
            "note": "Pass `opponent` (and optionally `category`) to select a club and arrange the friendly.",
        }));
    }

    let opp_q = want_opponent.unwrap();
    let cats_to_search: Vec<String> = if let Some(cat_q) = want_category {
        categories
            .iter()
            .filter(|c| match_label_score(c, cat_q).is_some())
            .cloned()
            .collect()
    } else {
        categories.clone()
    };

    let mut chosen: Option<(String, String, Element)> = None;
    for cat_name in &cats_to_search {
        let Ok(sub) = open_cat_submenu(cat_name) else {
            continue;
        };
        let rows = dropdown_rows_under(&sub)?;
        if let Some((lbl, el, _)) = rows
            .into_iter()
            .find(|(lbl, _, _)| match_label_score(lbl, opp_q).is_some())
        {
            chosen = Some((cat_name.clone(), lbl, el));
            break;
        }
    }

    let Some((matched_cat, matched_opp, opp_el)) = chosen else {
        return Err(ToolError::invalid(
            format!("no friendly opponent matching {opp_q:?}"),
            format!("Searched categories: {}", cats_to_search.join(", ")),
        ));
    };

    press(&opp_el)?;
    pause();

    if !confirm {
        return Ok(json!({
            "arranged": false,
            "date": date,
            "venue": want_venue,
            "category": matched_cat,
            "opponent": matched_opp,
            "note": "Dry-run: opponent selected. Pass apply: true to confirm the friendly.",
        }));
    }

    let confirm_btn = wait_for(ARRANGE_FRIENDLY_CARD, "Confirm button enabled", || {
        Ok(
            find(json!({ "name": "Confirm", "under": root.path, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.enabled),
        )
    })?;
    press(&confirm_btn)?;
    let (dialog_title, dialog_message, dialog_handled) = wait_for_modal_and_handle(true)?;

    let closed = panel_closes(ARRANGE_FRIENDLY_CARD, 15)?;
    if !closed && !dialog_handled {
        return Err(not_confirmed(
            ARRANGE_FRIENDLY_CARD,
            "Confirm was pressed but ArrangeFriendlyCard did not close",
        ));
    }

    // Read back from CalendarToolFixturesTab instead of reporting arranged purely from the card
    // closing (#88): internal friendlies appear immediately, while external clubs answer a
    // proposal via inbox over the next 1-2 days.
    let fixture_found =
        poll_for(6, || Ok(fixture_in_schedule(&matched_opp)?.then_some(())))?.is_some();
    let status = if fixture_found {
        "confirmed"
    } else {
        "pending"
    };
    let next_step = if fixture_found {
        "The friendly appears in the Fixture Schedule."
    } else {
        "The friendly proposal was sent and the card closed, but the fixture does not appear in the Fixture Schedule yet. External clubs answer friendly proposals via inbox over the next 1-2 days (call game_advance, then game_inbox_list)."
    };

    Ok(json!({
        "arranged": fixture_found,
        "proposed": true,
        "status": status,
        "fixture_found": fixture_found,
        "date": date,
        "venue": want_venue,
        "category": matched_cat,
        "opponent": matched_opp,
        "dialog_title": dialog_title,
        "dialog_message": dialog_message,
        "next_step": next_step,
    }))
}

// Handlers ready to be wired into `tools/mod.rs` by the central integration pass.
#[allow(dead_code)]
mod pending_actions {
    use super::*;

    /// Local `ui_bindings` event lookup helper (independent of `ui::buttons_by_event`): returns
    /// buttons whose bound `events` carry an `event_name` matching any entry in `want_events`, plus a
    /// second list of buttons tagged `EventToPluginContext` without an `event_name` (older plugin
    /// builds) so callers can prefer them during structural fallback.
    fn club_buttons_by_event_from(
        reply: &Value,
        buttons: &[Element],
        want_events: &[&str],
    ) -> (Vec<Element>, Vec<Element>) {
        let mut exact = Vec::new();
        let mut plugin_ctx = Vec::new();
        let Some(items) = reply.get("items").and_then(Value::as_array) else {
            return (exact, plugin_ctx);
        };
        for item in items {
            let Some(path) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            let Some(events) = item.get("events").and_then(Value::as_array) else {
                continue;
            };
            let Some(btn) = buttons.iter().find(|b| b.path == path) else {
                continue;
            };
            let has_exact = events.iter().any(|ev| {
                ev.get("event_name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| want_events.iter().any(|w| name.eq_ignore_ascii_case(w)))
            });
            if has_exact {
                if !exact.iter().any(|b: &Element| b.path == btn.path) {
                    exact.push(btn.clone());
                }
                continue;
            }
            let has_untyped_plugin_ctx = events.iter().any(|ev| {
                ev.get("type").and_then(Value::as_str) == Some("EventToPluginContext")
                    && ev.get("event_name").and_then(Value::as_str).is_none()
            });
            if has_untyped_plugin_ctx && !plugin_ctx.iter().any(|b: &Element| b.path == btn.path) {
                plugin_ctx.push(btn.clone());
            }
        }
        (exact, plugin_ctx)
    }

    fn club_buttons_by_event(
        buttons: &[Element],
        want_events: &[&str],
    ) -> Result<(Vec<Element>, Vec<Element>), ToolError> {
        if buttons.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut exact = Vec::new();
        let mut plugin_ctx = Vec::new();
        for chunk in buttons.chunks(64) {
            let paths: Vec<String> = chunk.iter().map(|b| b.path.clone()).collect();
            let Some(reply) = bridge::ui_bindings(&paths, false)? else {
                return Ok((Vec::new(), Vec::new()));
            };
            let (chunk_exact, chunk_ctx) = club_buttons_by_event_from(&reply, chunk, want_events);
            exact.extend(chunk_exact);
            plugin_ctx.extend(chunk_ctx);
        }
        Ok((exact, plugin_ctx))
    }

    /// Whether `want_date` (either `YYYY-MM-DD` or any free-text substring such as `"15/07"`)
    /// matches one of `row_texts`.
    pub(super) fn fixture_date_matches(row_texts: &[String], want_date: &str) -> bool {
        let q = want_date.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        if row_texts.iter().any(|t| t.to_lowercase().contains(&q)) {
            return true;
        }
        if let Some((year, month, day)) = crate::game::profile::parse_date(want_date) {
            let variants = [
                format!("{year:04}-{month:02}-{day:02}"),
                format!("{day:02}/{month:02}/{year:04}"),
                format!("{day}/{month}/{year:04}"),
                format!("{day:02}/{month:02}"),
                format!("{day}/{month}"),
            ];
            return row_texts.iter().any(|t| {
                let lower = t.to_lowercase();
                variants.iter().any(|v| lower.contains(v))
            });
        }
        false
    }

    fn is_cancel_friendly_button(button: &Element) -> bool {
        let matches_hint = |s: &str| {
            let lower = s.to_lowercase();
            lower.contains("cancelfriendly")
                || lower.contains("cancel-friendly")
                || lower.contains("cancel_friendly")
        };
        button.name.as_deref().is_some_and(matches_hint)
            || button.classes.iter().any(|c| matches_hint(c))
            || button.ancestors.iter().take(3).any(|a| matches_hint(a))
    }

    fn pick_cancel_friendly_button(buttons: &[Element]) -> Result<Option<Element>, ToolError> {
        let (exact, plugin_ctx) = club_buttons_by_event(buttons, &["EventFmxCancelFriendly"])?;
        if let Some(btn) = exact.into_iter().next() {
            return Ok(Some(btn));
        }
        let structural: Vec<Element> = buttons
            .iter()
            .filter(|b| is_cancel_friendly_button(b))
            .cloned()
            .collect();
        if let Some(preferred) = structural
            .iter()
            .find(|b| plugin_ctx.iter().any(|ctx| ctx.path == b.path))
        {
            return Ok(Some(preferred.clone()));
        }
        Ok(structural.into_iter().next())
    }

    struct FixtureRowMatch {
        row_path: String,
        /// The row's own `SelectionCell`, the control that selects it: pressing a text of the
        /// row does not (live 2026-12-09: the opponent's name was pressed, the row selected
        /// before stayed selected, and Cancel Friendly cancelled that one).
        selection_cell: Option<Element>,
        /// Whether the row's radio reads selected: `None` when the row shows no radio.
        selected: Option<bool>,
        /// Whether `row_path` holds this fixture alone (its own selection cell, or a single
        /// club name), so a button found under it acts on this fixture.
        own_row: bool,
        opponent: String,
        date: Option<String>,
    }

    /// The row of the fixture list that holds `opp`: the container of the one `SelectionCell`
    /// that is, or sits beside, the opponent's text. A container holding two cells is the list,
    /// not a row.
    pub(super) fn fixture_row_cell<'a>(
        cells: &'a [Element],
        opp: &Element,
    ) -> Option<(&'a Element, String)> {
        let cells_under = |row: &str| {
            let slash = format!("{row}/");
            cells
                .iter()
                .filter(|c| c.path == row || c.path.starts_with(&slash))
                .count()
        };
        cells
            .iter()
            .filter_map(|cell| {
                let row = if cell.contains(opp) {
                    cell.path.clone()
                } else {
                    let row = parent(&cell.path);
                    if !opp.path.starts_with(&format!("{row}/")) {
                        return None;
                    }
                    row.to_owned()
                };
                (cells_under(&row) == 1).then_some((cell, row))
            })
            .max_by_key(|(_, row)| row.len())
    }

    /// Whether a row's radio reads selected: the value of a `Toggle` or `SIRadioButton` in its
    /// selection cell (or the cell's own value). `None` when there is none to read.
    pub(super) fn fixture_row_selected(cell: &Element, radios: &[Element]) -> Option<bool> {
        let values: Vec<&str> = std::iter::once(cell)
            .chain(
                radios
                    .iter()
                    .filter(|r| r.path == cell.path || cell.contains(r)),
            )
            .filter_map(|el| el.value.as_deref())
            .filter(|v| *v == "true" || *v == "false")
            .collect();
        (!values.is_empty()).then(|| values.contains(&"true"))
    }

    fn find_fixture_row_in_view(
        tab_path: &str,
        club_lower: &str,
        want_date: Option<&str>,
    ) -> Result<Option<FixtureRowMatch>, ToolError> {
        let texts = shown(json!({ "type": "SIText", "under": tab_path, "limit": 240 }))?;
        // `SelectionCell` is a C# type whose GameObject has no name in FM 27's `StreamedTable`;
        // `UiControl.Find` matches exact type names, so `ExpandedToggle` is a separate query
        // from `Toggle`. A name match is merged in for older layouts, deduplicated by path.
        let mut cells = shown(json!({ "type": "SelectionCell", "under": tab_path, "limit": 120 }))?;
        for cell in shown(json!({ "name": "SelectionCell", "under": tab_path, "limit": 120 }))? {
            if !cells.iter().any(|c| c.path == cell.path) {
                cells.push(cell);
            }
        }
        let mut radios = Vec::new();
        for kind in ["Toggle", "ExpandedToggle", "SIRadioButton"] {
            radios.extend(shown(
                json!({ "type": kind, "under": tab_path, "limit": 120 }),
            )?);
        }

        // Collect candidate opponent elements (exact match first, then ClubLink substring, then substring).
        let mut candidates: Vec<(u8, &Element, String)> = Vec::new();
        for el in &texts {
            let Some(text) = plain(el) else {
                continue;
            };
            let lower = text.to_lowercase();
            let score = if lower == club_lower {
                3
            } else if el.under("ClubLink") && lower.contains(club_lower) {
                2
            } else if lower.contains(club_lower) {
                1
            } else {
                0
            };
            if score > 0 {
                candidates.push((score, el, text));
            }
        }
        candidates.sort_by_key(|a| std::cmp::Reverse(a.0));

        // Sibling ClubLink paths help compute the row prefix when SelectionCell is absent.
        let club_paths: Vec<&str> = texts
            .iter()
            .filter(|el| el.under("ClubLink") || el.name.as_deref() == Some("primary-text"))
            .map(|el| el.path.as_str())
            .collect();
        let club_prefix = if club_paths.len() >= 2 {
            Some(common_prefix(club_paths.iter().copied()))
        } else {
            None
        };

        for (_, opp_el, opp_text) in candidates {
            let row_cell = fixture_row_cell(&cells, opp_el);
            let row_path = if let Some((_, ref row)) = row_cell {
                row.clone()
            } else if let Some(ref prefix) = club_prefix
                && let Some(rest) = opp_el.path.strip_prefix(&format!("{prefix}/"))
                && let Some((seg, _)) = rest.split_once('/')
            {
                format!("{prefix}/{seg}")
            } else {
                let p = parent(&opp_el.path);
                if p.len() > tab_path.len() {
                    p.to_string()
                } else {
                    opp_el.path.clone()
                }
            };
            let row_prefix = format!("{row_path}/");
            let own_row = row_cell.is_some()
                || club_paths
                    .iter()
                    .filter(|p| p.starts_with(&row_prefix))
                    .count()
                    == 1;
            let row_texts: Vec<String> = texts
                .iter()
                .filter(|t| t.path == row_path || t.path.starts_with(&row_prefix))
                .filter_map(plain)
                .collect();
            if let Some(d) = want_date
                && !fixture_date_matches(&row_texts, d)
            {
                continue;
            }
            let detected_date = if let Some(d) = want_date {
                row_texts
                    .iter()
                    .find(|t| fixture_date_matches(&[(*t).clone()], d))
                    .cloned()
                    .or_else(|| Some(d.to_string()))
            } else {
                row_texts
                    .iter()
                    .find(|t| {
                        t.chars().any(|c| c.is_ascii_digit())
                            && (t.contains('/') || t.contains('-') || t.contains(' '))
                            && t.as_str() != opp_text
                    })
                    .cloned()
            };
            let selected = row_cell
                .as_ref()
                .and_then(|(cell, _)| fixture_row_selected(cell, &radios));
            return Ok(Some(FixtureRowMatch {
                row_path,
                selection_cell: row_cell.map(|(cell, _)| cell.clone()),
                selected,
                own_row,
                opponent: opp_text,
                date: detected_date,
            }));
        }
        Ok(None)
    }

    /// Whether the fixture list shows `row`'s fixture selected, read again from the list.
    fn fixture_row_confirmed_selected(
        tab_path: &str,
        club_lower: &str,
        want_date: Option<&str>,
        row: &FixtureRowMatch,
    ) -> Result<bool, ToolError> {
        Ok(
            find_fixture_row_in_view(tab_path, club_lower, want_date)?.is_some_and(|now| {
                now.row_path == row.row_path
                    && now.opponent == row.opponent
                    && now.selected == Some(true)
            }),
        )
    }

    fn scan_fixture_row(
        tab_path: &str,
        club_lower: &str,
        want_date: Option<&str>,
    ) -> Result<Option<FixtureRowMatch>, ToolError> {
        let scroll = find(json!({ "type": "SIScrollView", "under": tab_path, "limit": 6 }))?
            .into_iter()
            .find(|el| {
                el.shown
                    && el
                        .classes
                        .iter()
                        .any(|c| c == "virtualised-list__scroll-view")
            });
        if let Some(scroll) = scroll {
            scan_list(&scroll.path, LIST_STEP, 10, || {
                find_fixture_row_in_view(tab_path, club_lower, want_date)
            })
        } else {
            find_fixture_row_in_view(tab_path, club_lower, want_date)
        }
    }

    /// The `game_friendly_cancel` tool: open `CalendarToolFixturesTab`, locate a scheduled friendly
    /// matching `opponent` (and optional `date`), verify an enabled `EventFmxCancelFriendly` button
    /// exists, preview on dry-run (`confirm: false`), or cancel with modal confirmation and read-back
    /// (`confirm: true`).
    pub fn friendly_cancel(arguments: &Value) -> ToolResult {
        let opponent = arguments
            .get("opponent")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ToolError::invalid(
                    "opponent is required",
                    "Pass the opponent club name of the scheduled friendly to cancel.",
                )
            })?;
        let want_date = arguments
            .get("date")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let confirm = arguments
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let tab_path = open_portal_secondary_entry(
            CALENDAR_FIXTURES_TAB,
            &CALENDAR_TAB_LABELS,
            &AGENDA_LABELS,
        )?;
        let club_lower = friendly_club_name(opponent).to_lowercase();
        let Some(row) = scan_fixture_row(&tab_path, &club_lower, want_date)? else {
            return Err(ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!(
                    "no scheduled fixture matching {opponent:?} found on {CALENDAR_FIXTURES_TAB}"
                ),
                "Check the Fixture Schedule or pass a matching opponent (and optional date).",
            ));
        };

        // A Cancel Friendly button inside the fixture's own row acts on that fixture alone.
        let row_buttons = if row.own_row {
            shown(json!({ "type": "SIButton", "under": row.row_path, "limit": 20 }))?
        } else {
            Vec::new()
        };
        let mut cancel_btn = pick_cancel_friendly_button(&row_buttons)?;
        // The toolbar's Cancel Friendly acts on whichever fixture is selected: select this one
        // through its row's selection cell and read the selection back, or press nothing.
        let toolbar = cancel_btn.is_none();
        if toolbar {
            let Some(cell) = row.selection_cell.as_ref() else {
                return Err(not_confirmed(
                    CALENDAR_FIXTURES_TAB,
                    format!(
                        "the row of {:?} shows no selection control; Cancel Friendly acts on the selected fixture, so nothing was pressed",
                        row.opponent
                    ),
                ));
            };
            if row.selected != Some(true) {
                press(cell)?;
            }
            let (selected, _) = read_until(
                READ_BACK_TRIES,
                || fixture_row_confirmed_selected(&tab_path, &club_lower, want_date, &row),
                |selected| *selected,
            )?;
            if !selected {
                return Err(not_confirmed(
                    CALENDAR_FIXTURES_TAB,
                    format!(
                        "pressed the selection cell of {:?} but the fixture list does not show it selected; Cancel Friendly was not pressed",
                        row.opponent
                    ),
                ));
            }
            let tab_buttons =
                shown(json!({ "type": "SIButton", "under": tab_path, "limit": 120 }))?;
            cancel_btn = pick_cancel_friendly_button(&tab_buttons)?;
        }

        let Some(cancel_btn) = cancel_btn.filter(|b| b.enabled) else {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "fixture against {:?} cannot be cancelled (no enabled Cancel Friendly button)",
                    row.opponent
                ),
                "Only scheduled friendlies can be cancelled; competitive fixtures cannot be cancelled. To change a friendly's date, venue, or opponent in FM 27, cancel it and call game_friendly_arrange.",
            ));
        };

        if !confirm {
            return Ok(json!({
                "cancelled": false,
                "confirmed": false,
                "opponent": row.opponent,
                "date": row.date,
                "cancel_enabled": true,
                "note": "Dry run: pass apply: true to cancel this friendly.",
            }));
        }

        // Last check before the press: the selection has not moved since it was read.
        if toolbar && !fixture_row_confirmed_selected(&tab_path, &club_lower, want_date, &row)? {
            return Err(not_confirmed(
                CALENDAR_FIXTURES_TAB,
                format!(
                    "the fixture list no longer shows {:?} selected; Cancel Friendly was not pressed",
                    row.opponent
                ),
            ));
        }
        press(&cancel_btn)?;
        let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;

        let matched_opp = row.opponent.clone();
        let (gone, _) = read_until(
            READ_BACK_TRIES,
            || {
                if want_date.is_some() {
                    Ok(scan_fixture_row(&tab_path, &club_lower, want_date)?.is_some())
                } else {
                    fixture_in_schedule(&matched_opp)
                }
            },
            |still_present| !*still_present,
        )?;
        if !gone {
            return Err(not_confirmed(
                CALENDAR_FIXTURES_TAB,
                format!(
                    "pressed Cancel Friendly for {matched_opp:?} but the fixture still appears in the schedule"
                ),
            ));
        }

        Ok(json!({
            "cancelled": true,
            "confirmed": true,
            "opponent": matched_opp,
            "date": row.date,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_confirmed,
        }))
    }

    fn resolve_choice_index(labels: &[String], choice: &Value) -> Option<usize> {
        if let Some(idx) = choice.as_u64() {
            let idx = idx as usize;
            return (idx < labels.len()).then_some(idx);
        }
        let raw = choice.as_str()?.trim();
        if raw.is_empty() {
            return None;
        }
        let lower = raw.to_lowercase();
        if let Some(exact) = labels.iter().position(|l| l.trim().to_lowercase() == lower) {
            return Some(exact);
        }
        if let Some(sub) = labels
            .iter()
            .position(|l| l.trim().to_lowercase().contains(&lower))
        {
            return Some(sub);
        }
        raw.parse::<usize>().ok().filter(|&idx| idx < labels.len())
    }

    fn close_floating_menu(tab_to_toggle: Option<&Element>) -> Result<(), ToolError> {
        let is_open = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .any(|el| el.shown && el.children > 0);
        if is_open && let Some(tab) = tab_to_toggle {
            let _ = press(tab);
            pause();
        }
        Ok(())
    }

    fn subtab_parent_hint(action_id: &str) -> Result<Option<String>, ToolError> {
        let Some(reply) = bridge::ui_bindings(&[], true)? else {
            return Ok(None);
        };
        Ok(reply
            .get("subtabs")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter().find_map(|entry| {
                    if entry.get("is_valid").and_then(Value::as_bool) == Some(true)
                        && entry
                            .get("action")
                            .and_then(Value::as_str)
                            .is_some_and(|a| a.eq_ignore_ascii_case(action_id))
                    {
                        entry
                            .get("parent")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                    } else {
                        None
                    }
                })
            }))
    }

    fn entry_matches_bound_or_fallback(
        label: &str,
        bound_label: Option<&str>,
        fallback_labels: &[&str],
    ) -> bool {
        if let Some(want) = bound_label {
            return label.trim().eq_ignore_ascii_case(want.trim());
        }
        let lower = label.trim().to_lowercase();
        matches_any_label(label, fallback_labels)
            || fallback_labels.iter().any(|f| {
                let fl = f.to_lowercase();
                lower == fl || lower.contains(&fl)
            })
    }

    fn ordered_player_report_tabs(
        preferred_parents: &[String],
        priority_labels: &[&str],
    ) -> Result<Vec<(String, Element)>, ToolError> {
        let tabs_root = shown(json!({ "name": SECONDARY_TABS, "limit": 5 }))?
            .into_iter()
            .next();
        let tabs: Vec<(String, Element)> = if let Some(root) = tabs_root {
            shown(json!({ "type": "SIText", "under": root.path, "limit": 80 }))?
                .into_iter()
                .filter_map(|el| plain(&el).map(|t| (t, el)))
                .collect()
        } else {
            shown(json!({ "type": "SIText", "limit": 200 }))?
                .into_iter()
                .filter(|el| el.under(SECONDARY_TABS))
                .filter_map(|el| plain(&el).map(|t| (t, el)))
                .collect()
        };
        let mut ranked: Vec<(u8, String, Element)> = tabs
            .into_iter()
            .map(|(label, el)| {
                let rank = if preferred_parents
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(label.trim()))
                {
                    0
                } else if priority_labels
                    .iter()
                    .any(|p| label.trim().eq_ignore_ascii_case(p))
                    || matches_any_label(&label, priority_labels)
                {
                    1
                } else {
                    2
                };
                (rank, label, el)
            })
            .collect();
        ranked.sort_by_key(|(rank, _, _)| *rank);
        Ok(ranked.into_iter().map(|(_, lbl, el)| (lbl, el)).collect())
    }

    fn open_player_tab_menu(tab: &Element) -> Result<Option<Element>, ToolError> {
        // Close any previously open menu first so pressing the next tab opens a fresh menu.
        let was_open = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .any(|el| el.shown && el.children > 0);
        if was_open {
            press(tab)?;
            if let Some(m) = poll_for(2, || {
                Ok(find(json!({ "name": MENU, "limit": 3 }))?
                    .into_iter()
                    .find(|el| el.shown && el.children > 0))
            })? {
                return Ok(Some(m));
            }
        }
        press(tab)?;
        poll_for(MENU_TRIES, || {
            Ok(find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children > 0))
        })
    }

    fn open_child_submenu(
        child_dd: &Element,
        min_children: usize,
    ) -> Result<Option<String>, ToolError> {
        let before: Option<Vec<String>> = find(json!({ "name": MENU, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown && el.children >= min_children)
            .map(|m| format!("{}/{}", m.path, m.children - 1))
            .map(|p| {
                dropdown_rows_under(&p).map(|rows| rows.into_iter().map(|(l, _, _)| l).collect())
            })
            .transpose()?;
        match bridge::ui_hover(&child_dd.path, None) {
            Ok(_) => {}
            Err(err)
                if err.code == Code::BackendError
                    && err.message.contains("unknown op 'ui_hover'") =>
            {
                press(child_dd)?;
            }
            Err(_) => return Ok(None),
        }
        poll_for(MENU_TRIES, || {
            let Some(sub_path) = find(json!({ "name": MENU, "limit": 3 }))?
                .into_iter()
                .find(|el| el.shown && el.children >= min_children)
                .map(|m| format!("{}/{}", m.path, m.children - 1))
            else {
                return Ok(None);
            };
            if let Some(ref prev) = before {
                let now: Vec<String> = dropdown_rows_under(&sub_path)?
                    .into_iter()
                    .map(|(l, _, _)| l)
                    .collect();
                if now.is_empty() || now == *prev {
                    return Ok(None);
                }
            }
            Ok(Some(sub_path))
        })
    }

    const COC_INCREMENT_EVENT: &str = "EventFmxCodeOfConductIncrementFine";
    const COC_DECREMENT_EVENT: &str = "EventFmxCodeOfConductDecrementFine";
    const COC_CHANGE_EVENT: &str = "EventFmxCodeOfConductChangeFine";

    struct SanctionSpec {
        key: &'static str,
        action_id: &'static str,
        fallback_labels: &'static [&'static str],
    }

    const SANCTION_SPECS: [SanctionSpec; 4] = [
        SanctionSpec {
            key: "discipline",
            action_id: "PersonDisciplinePlayer",
            fallback_labels: &["Disciplinar Jogador", "Discipline Player"],
        },
        SanctionSpec {
            key: "warn_conduct",
            action_id: "WarnPlayerConduct",
            fallback_labels: &["Avisar sobre comportamento", "Warn Player About Conduct"],
        },
        SanctionSpec {
            key: "warn_performance",
            action_id: "WarnPlayerPerformance",
            fallback_labels: &["Avisar sobre exibições", "Warn Player About Performance"],
        },
        SanctionSpec {
            key: "warn_training",
            action_id: "WarnPlayerTrainingDevelopment",
            fallback_labels: &["Avisar sobre treino", "Warn Player About Training"],
        },
    ];

    #[derive(Clone, Debug)]
    struct CodeOfConductRow {
        index: usize,
        row_key: String,
        offence: String,
        texts: Vec<String>,
        increment_btn: Option<Element>,
        decrement_btn: Option<Element>,
        change_ctrl: Option<Element>,
    }

    fn read_discipline_lines(root_path: &str) -> Result<Vec<String>, ToolError> {
        Ok(
            shown(json!({ "type": "SIText", "under": root_path, "limit": 140 }))?
                .into_iter()
                .filter(|el| {
                    !el.under("BansTab") && !el.under("CodeOfConductTab") && !el.under("HistoryTab")
                })
                .filter_map(|el| plain(&el))
                .collect(),
        )
    }

    fn is_coc_increment_structural(el: &Element) -> bool {
        let hint = |s: &str| {
            let lower = s.to_lowercase();
            lower.contains("increment")
                || lower.contains("plus")
                || lower.contains("increase")
                || lower.contains("fine-up")
        };
        el.name.as_deref().is_some_and(hint)
            || el.classes.iter().any(|c| hint(c))
            || el.ancestors.iter().take(2).any(|a| hint(a))
            || plain(el).as_deref() == Some("+")
    }

    fn is_coc_decrement_structural(el: &Element) -> bool {
        let hint = |s: &str| {
            let lower = s.to_lowercase();
            lower.contains("decrement")
                || lower.contains("minus")
                || lower.contains("decrease")
                || lower.contains("fine-down")
        };
        el.name.as_deref().is_some_and(hint)
            || el.classes.iter().any(|c| hint(c))
            || el.ancestors.iter().take(2).any(|a| hint(a))
            || plain(el).as_deref() == Some("-")
    }

    fn is_coc_change_structural(el: &Element) -> bool {
        let hint = |s: &str| {
            let lower = s.to_lowercase();
            lower.contains("changefine")
                || lower.contains("change-fine")
                || lower.contains("fine-dropdown")
                || lower.contains("dropdown")
        };
        el.name.as_deref().is_some_and(hint)
            || el.classes.iter().any(|c| hint(c))
            || el.ancestors.iter().take(2).any(|a| hint(a))
    }

    fn row_key_for_control(ctrl: &Element, content_texts: &[Element], root_depth: usize) -> String {
        let best_text = content_texts
            .iter()
            .filter(|t| !ctrl.contains(t))
            .map(|t| (t, shared_segments(&ctrl.path, &t.path)))
            .filter(|(_, shared)| *shared > root_depth)
            .max_by_key(|(_, shared)| *shared);
        if let Some((text_el, _)) = best_text {
            common_prefix([ctrl.path.as_str(), text_el.path.as_str()].into_iter())
        } else {
            parent(&ctrl.path).to_string()
        }
    }

    fn read_code_of_conduct_rows(
        root_path: &str,
        tab_btn_path: &str,
    ) -> Result<(Vec<String>, Vec<CodeOfConductRow>), ToolError> {
        let root_depth = root_path.split('/').count();
        let content_texts: Vec<Element> =
            shown(json!({ "type": "SIText", "under": root_path, "limit": 140 }))?
                .into_iter()
                .filter(|el| {
                    !el.under("BansTab")
                        && !el.under("HistoryTab")
                        && !el.path.starts_with(tab_btn_path)
                        && !(el.under("CodeOfConductTab")
                            && el.path.split('/').count() <= root_depth + 3)
                })
                .collect();
        let lines: Vec<String> = content_texts.iter().filter_map(plain).collect();

        let all_buttons: Vec<Element> =
            shown(json!({ "type": "SIButton", "under": root_path, "limit": 120 }))?
                .into_iter()
                .filter(|b| b.path != tab_btn_path && !b.under("BansTab") && !b.under("HistoryTab"))
                .collect();
        let dropdowns = shown(json!({ "type": "SIDropdown", "under": root_path, "limit": 60 }))?;
        let mut all_controls = all_buttons.clone();
        for dd in &dropdowns {
            if !all_controls.iter().any(|c| c.path == dd.path) {
                all_controls.push(dd.clone());
            }
        }

        let (mut inc_btns, inc_ctx) = club_buttons_by_event(&all_buttons, &[COC_INCREMENT_EVENT])?;
        let (mut dec_btns, dec_ctx) = club_buttons_by_event(&all_buttons, &[COC_DECREMENT_EVENT])?;
        let (mut change_ctrls, change_ctx) =
            club_buttons_by_event(&all_controls, &[COC_CHANGE_EVENT])?;

        if inc_btns.is_empty() {
            let structural: Vec<Element> = all_buttons
                .iter()
                .filter(|b| is_coc_increment_structural(b))
                .cloned()
                .collect();
            let preferred: Vec<Element> = structural
                .iter()
                .filter(|b| inc_ctx.iter().any(|c| c.path == b.path))
                .cloned()
                .collect();
            inc_btns = if !preferred.is_empty() {
                preferred
            } else {
                structural
            };
        }
        if dec_btns.is_empty() {
            let structural: Vec<Element> = all_buttons
                .iter()
                .filter(|b| is_coc_decrement_structural(b))
                .cloned()
                .collect();
            let preferred: Vec<Element> = structural
                .iter()
                .filter(|b| dec_ctx.iter().any(|c| c.path == b.path))
                .cloned()
                .collect();
            dec_btns = if !preferred.is_empty() {
                preferred
            } else {
                structural
            };
        }
        if change_ctrls.is_empty() {
            let mut structural: Vec<Element> = dropdowns;
            for b in &all_buttons {
                if is_coc_change_structural(b) && !structural.iter().any(|d| d.path == b.path) {
                    structural.push(b.clone());
                }
            }
            let preferred: Vec<Element> = structural
                .iter()
                .filter(|b| change_ctx.iter().any(|c| c.path == b.path))
                .cloned()
                .collect();
            change_ctrls = if !preferred.is_empty() {
                preferred
            } else {
                structural
            };
        }

        let mut rows: Vec<CodeOfConductRow> = Vec::new();
        let mut upsert = |ctrl: Element, kind: &str| {
            let key = row_key_for_control(&ctrl, &content_texts, root_depth);
            let pos = rows
                .iter()
                .position(|r| r.row_key == key)
                .unwrap_or_else(|| {
                    let prefix = format!("{key}/");
                    let row_texts: Vec<String> = content_texts
                        .iter()
                        .filter(|t| t.path == key || t.path.starts_with(&prefix))
                        .filter_map(plain)
                        .filter(|t| t != "+" && t != "-")
                        .collect();
                    let offence = row_texts
                        .first()
                        .cloned()
                        .unwrap_or_else(|| format!("row {}", rows.len()));
                    rows.push(CodeOfConductRow {
                        index: rows.len(),
                        row_key: key.clone(),
                        offence,
                        texts: row_texts,
                        increment_btn: None,
                        decrement_btn: None,
                        change_ctrl: None,
                    });
                    rows.len() - 1
                });
            match kind {
                "inc" => rows[pos].increment_btn = Some(ctrl),
                "dec" => rows[pos].decrement_btn = Some(ctrl),
                "chg" => rows[pos].change_ctrl = Some(ctrl),
                _ => {}
            }
        };
        for b in inc_btns {
            upsert(b, "inc");
        }
        for b in dec_btns {
            upsert(b, "dec");
        }
        for c in change_ctrls {
            upsert(c, "chg");
        }
        rows.sort_by(|a, b| a.row_key.cmp(&b.row_key));
        for (idx, row) in rows.iter_mut().enumerate() {
            row.index = idx;
        }

        Ok((lines, rows))
    }

    fn match_coc_row<'a>(
        rows: &'a [CodeOfConductRow],
        offence: Option<&str>,
        row_index: Option<usize>,
    ) -> Option<&'a CodeOfConductRow> {
        if let Some(idx) = row_index {
            return rows.get(idx);
        }
        if let Some(q) = offence {
            let ql = q.to_lowercase();
            if let Some(exact) = rows.iter().find(|r| {
                r.offence.to_lowercase() == ql || r.texts.iter().any(|t| t.to_lowercase() == ql)
            }) {
                return Some(exact);
            }
            return rows.iter().find(|r| {
                r.offence.to_lowercase().contains(&ql)
                    || r.texts.iter().any(|t| t.to_lowercase().contains(&ql))
            });
        }
        if rows.len() == 1 {
            return rows.first();
        }
        None
    }

    fn coc_row_json(row: &CodeOfConductRow) -> Value {
        json!({
            "row_index": row.index,
            "offence": row.offence,
            "texts": row.texts,
            "can_increment": row.increment_btn.as_ref().is_some_and(|b| b.enabled),
            "can_decrement": row.decrement_btn.as_ref().is_some_and(|b| b.enabled),
            "can_set": row.change_ctrl.as_ref().is_some_and(|b| b.enabled),
        })
    }

    fn discipline_code_of_conduct(arguments: &Value) -> ToolResult {
        let offence = arguments
            .get("offence")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let row_index = arguments
            .get("row_index")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let action = arguments
            .get("action")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        if let Some(ref act) = action
            && !matches!(act.as_str(), "increment" | "decrement" | "set")
        {
            return Err(ToolError::invalid(
                format!("unknown code_of_conduct action {act:?}"),
                "Pass action as \"increment\", \"decrement\", or \"set\".",
            ));
        }
        let want_value = match arguments.get("value") {
            None | Some(Value::Null) => None,
            Some(Value::Number(n)) if n.as_u64().is_some() => Some(Value::Number(n.clone())),
            Some(Value::String(s)) if !s.trim().is_empty() => {
                Some(Value::String(s.trim().to_string()))
            }
            Some(_) => {
                return Err(ToolError::invalid(
                    "value must be a non-empty string or 0-based integer index",
                    "Pass value when action is \"set\".",
                ));
            }
        };
        if action.as_deref() == Some("set") && want_value.is_none() {
            return Err(ToolError::invalid(
                "value is required for action=set",
                "Pass value (fine option label or 0-based index) when action is \"set\".",
            ));
        }
        let confirm = arguments
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let root_path = open_squad_first_team_entry(&DISCIPLINE_LABELS, DISCIPLINE_TOOL)?;
        let tab_button = shown(json!({"type": "SIButton", "under": root_path, "limit": 40}))?
            .into_iter()
            .find(|element| element.under("CodeOfConductTab"))
            .ok_or_else(|| not_confirmed(DISCIPLINE_TOOL, "CodeOfConductTab is not available"))?;
        press(&tab_button)?;
        pause();

        let (before_lines, rows) = read_code_of_conduct_rows(&root_path, &tab_button.path)?;
        let controls_json: Vec<Value> = rows.iter().map(coc_row_json).collect();

        if action.is_none() || !confirm {
            let selected_row = if offence.is_some() || row_index.is_some() {
                let Some(r) = match_coc_row(&rows, offence, row_index) else {
                    return Err(ToolError::new(
                        Code::NotFound,
                        Backend::GameBridge,
                        "no matching code of conduct row found",
                        "Inspect the returned controls to pick a valid offence or row_index.",
                    )
                    .with_details(json!({ "controls": controls_json })));
                };
                Some(coc_row_json(r))
            } else {
                None
            };
            return Ok(json!({
                "mode": "code_of_conduct",
                "changed": false,
                "confirmed": false,
                "lines": before_lines,
                "controls_count": controls_json.len(),
                "controls": controls_json,
                "selected_row": selected_row,
                "note": "Dry run: pass action (increment, decrement, or set), offence or row_index, and apply: true to update the code of conduct.",
            }));
        }

        let act = action.unwrap();
        if offence.is_none() && row_index.is_none() && rows.len() != 1 {
            return Err(ToolError::invalid(
                "offence or row_index is required to select a code of conduct row",
                "Call with apply: false first to inspect available offences and row_index values.",
            )
            .with_details(json!({ "controls": controls_json })));
        }
        let Some(target) = match_coc_row(&rows, offence, row_index) else {
            return Err(ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                "no matching code of conduct row found",
                "Inspect the code of conduct controls to pick a valid offence or row_index.",
            )
            .with_details(json!({ "controls": controls_json })));
        };

        let mut chosen_value: Option<String> = None;
        match act.as_str() {
            "increment" => {
                let Some(btn) = target.increment_btn.as_ref().filter(|b| b.enabled) else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "increment fine button is unavailable or disabled for {:?}",
                            target.offence
                        ),
                        "The fine may already be at its maximum or locked for this season.",
                    ));
                };
                press(btn)?;
            }
            "decrement" => {
                let Some(btn) = target.decrement_btn.as_ref().filter(|b| b.enabled) else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "decrement fine button is unavailable or disabled for {:?}",
                            target.offence
                        ),
                        "The fine may already be at its minimum or locked for this season.",
                    ));
                };
                press(btn)?;
            }
            "set" => {
                let Some(ctrl) = target.change_ctrl.as_ref().filter(|b| b.enabled) else {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "fine dropdown is unavailable or disabled for {:?}",
                            target.offence
                        ),
                        "Use increment/decrement if this row uses stepper buttons instead of a dropdown.",
                    ));
                };
                press(ctrl)?;
                let menu = wait_for(
                    DISCIPLINE_TOOL,
                    "code of conduct fine dropdown opening",
                    || {
                        Ok(find(json!({ "name": MENU, "limit": 3 }))?
                            .into_iter()
                            .find(|el| el.shown && el.children > 0))
                    },
                )?;
                let opt_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
                let labels: Vec<String> = opt_rows.iter().map(|(l, _, _)| l.clone()).collect();
                let val = want_value.as_ref().unwrap();
                let Some(idx) = resolve_choice_index(&labels, val) else {
                    close_floating_menu(Some(ctrl))?;
                    return Err(ToolError::invalid(
                        format!("no fine option matching {val}"),
                        format!("Available options: {}", labels.join(", ")),
                    )
                    .with_details(json!({ "options": labels })));
                };
                let (lbl, opt_el, _) = &opt_rows[idx];
                chosen_value = Some(lbl.clone());
                press(opt_el)?;
            }
            _ => unreachable!(),
        }

        let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;
        let (changed, after_lines) = read_until(
            READ_BACK_TRIES,
            || read_discipline_lines(&root_path),
            |after| *after != before_lines,
        )?;
        if !changed {
            return Err(not_confirmed(
                DISCIPLINE_TOOL,
                format!(
                    "applied {act} on {:?} but CodeOfConductTab lines did not change",
                    target.offence
                ),
            )
            .with_details(json!({ "before": before_lines, "after": after_lines })));
        }

        Ok(json!({
            "mode": "code_of_conduct",
            "changed": true,
            "confirmed": true,
            "action": act,
            "offence": target.offence,
            "row_index": target.index,
            "value": chosen_value,
            "before": before_lines,
            "after": after_lines,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_confirmed,
        }))
    }

    #[derive(Clone)]
    struct DiscoveredSanction {
        key: &'static str,
        action_id: &'static str,
        label: String,
        enabled: bool,
        owner_tab: Element,
        parent_dd: Option<Element>,
        entry_el: Element,
        child_dd: Option<Element>,
        submenu_depth: usize,
        submenu_options: Vec<String>,
    }

    fn handle_sanction_quick_chat() -> Result<Option<Value>, ToolError> {
        if !panel_opens(QUICK_CHAT_CARD, 4)? {
            return Ok(None);
        }
        let Some(card_path) = find(json!({ "name": QUICK_CHAT_CARD, "limit": 3 }))?
            .into_iter()
            .next()
            .map(|el| el.path)
        else {
            return Ok(None);
        };
        let mut transcript: Vec<Value> = Vec::new();
        let mut closed = false;
        for _ in 0..QUICK_CHAT_ROUNDS {
            let (body_language, bubbles, choices, exit_btn) = read_quick_chat_state(&card_path)?;
            if choices.is_empty() {
                if let Some(exit_el) = exit_btn {
                    press(&exit_el)?;
                    closed = panel_closes(QUICK_CHAT_CARD, MODAL_TRIES)?;
                } else {
                    closed = !panel_open(QUICK_CHAT_CARD)?;
                }
                transcript.push(json!({
                    "body_language": body_language,
                    "bubbles": bubbles,
                    "ended": true,
                }));
                break;
            }
            let (choice_text, choice_el) = &choices[0];
            transcript.push(json!({
                "body_language": body_language,
                "bubbles": bubbles,
                "spoke": choice_text,
            }));
            press(choice_el)?;
            pause();
            if !panel_open(QUICK_CHAT_CARD)? {
                closed = true;
                break;
            }
        }
        Ok(Some(json!({
            "closed": closed,
            "transcript": transcript,
        })))
    }

    fn discipline_sanction(arguments: &Value) -> ToolResult {
        let player = arguments
            .get("player")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ToolError::invalid(
                    "player is required for mode=sanction",
                    "Pass the squad player's name (for example from save_squad_list).",
                )
            })?;
        let want_sanction = arguments
            .get("sanction")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let confirm = arguments
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let matched_player = open_squad_player_report(player)?;

        // Resolve each verified ActionID via ui::subtab_action_label first.
        let mut bound_labels: Vec<Option<String>> = Vec::with_capacity(SANCTION_SPECS.len());
        let mut preferred_parents: Vec<String> = Vec::new();
        for spec in &SANCTION_SPECS {
            bound_labels.push(crate::game::ui::subtab_action_label(spec.action_id)?);
            if let Some(parent) = subtab_parent_hint(spec.action_id)?
                && !preferred_parents
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&parent))
            {
                preferred_parents.push(parent);
            }
        }

        let tabs = ordered_player_report_tabs(
            &preferred_parents,
            &[
                "Dados Pessoais",
                "Personal Details",
                "Disciplina",
                "Discipline",
                "Interacção",
                "Interaction",
                "Desenvolvimento",
                "Development",
            ],
        )?;

        let mut discovered: Vec<DiscoveredSanction> = Vec::new();
        for (_, tab_el) in &tabs {
            let Some(menu) = open_player_tab_menu(tab_el)? else {
                continue;
            };
            let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
            for (lbl, el, child_dd) in &top_rows {
                for (i, spec) in SANCTION_SPECS.iter().enumerate() {
                    if discovered.iter().any(|d| d.key == spec.key) {
                        continue;
                    }
                    if entry_matches_bound_or_fallback(
                        lbl,
                        bound_labels[i].as_deref(),
                        spec.fallback_labels,
                    ) {
                        let submenu_options = if let Some(dd) = child_dd {
                            if let Some(sub) = open_child_submenu(dd, 2)? {
                                dropdown_rows_under(&sub)?
                                    .into_iter()
                                    .map(|(o, _, _)| o)
                                    .collect()
                            } else {
                                Vec::new()
                            }
                        } else {
                            Vec::new()
                        };
                        discovered.push(DiscoveredSanction {
                            key: spec.key,
                            action_id: spec.action_id,
                            label: lbl.clone(),
                            enabled: el.enabled,
                            owner_tab: tab_el.clone(),
                            parent_dd: None,
                            entry_el: el.clone(),
                            child_dd: child_dd.clone(),
                            submenu_depth: 2,
                            submenu_options,
                        });
                    }
                }
            }
            // Also scan 1-level ChildDropdown submenus (e.g. Interacção -> Warn/Discipline).
            for (_, _, maybe_dd) in &top_rows {
                let Some(dd) = maybe_dd else {
                    continue;
                };
                // Skip child dropdowns that were already matched as a sanction entry's own submenu.
                if discovered
                    .iter()
                    .any(|d| d.child_dd.as_ref().is_some_and(|c| c.path == dd.path))
                {
                    continue;
                }
                let Some(sub_path) = open_child_submenu(dd, 2)? else {
                    continue;
                };
                let sub_rows = dropdown_rows_under(&sub_path)?;
                for (lbl, el, child_dd) in sub_rows {
                    for (i, spec) in SANCTION_SPECS.iter().enumerate() {
                        if discovered.iter().any(|d| d.key == spec.key) {
                            continue;
                        }
                        if entry_matches_bound_or_fallback(
                            &lbl,
                            bound_labels[i].as_deref(),
                            spec.fallback_labels,
                        ) {
                            let submenu_options = if let Some(ref nested_dd) = child_dd {
                                if let Some(nested) = open_child_submenu(nested_dd, 3)? {
                                    dropdown_rows_under(&nested)?
                                        .into_iter()
                                        .map(|(o, _, _)| o)
                                        .collect()
                                } else {
                                    Vec::new()
                                }
                            } else {
                                Vec::new()
                            };
                            discovered.push(DiscoveredSanction {
                                key: spec.key,
                                action_id: spec.action_id,
                                label: lbl.clone(),
                                enabled: el.enabled,
                                owner_tab: tab_el.clone(),
                                parent_dd: Some(dd.clone()),
                                entry_el: el.clone(),
                                child_dd: child_dd.clone(),
                                submenu_depth: 3,
                                submenu_options,
                            });
                        }
                    }
                }
            }
            close_floating_menu(Some(tab_el))?;
            if discovered.len() == SANCTION_SPECS.len() {
                break;
            }
        }

        let available_json: Vec<Value> = discovered
            .iter()
            .map(|d| {
                json!({
                    "key": d.key,
                    "action_id": d.action_id,
                    "label": d.label,
                    "enabled": d.enabled,
                    "submenu_options": d.submenu_options,
                })
            })
            .collect();

        if want_sanction.is_none() || !confirm {
            return Ok(json!({
                "mode": "sanction",
                "applied": false,
                "changed": false,
                "confirmed": false,
                "player": matched_player,
                "available_actions": available_json,
                "note": "Dry run: pass sanction and apply: true to apply a discipline or warning action.",
            }));
        }

        let want = want_sanction.unwrap();
        let ql = want.to_lowercase();
        let mut matched: Option<(&DiscoveredSanction, Option<String>)> = None;
        for d in &discovered {
            if d.key.eq_ignore_ascii_case(want)
                || d.action_id.eq_ignore_ascii_case(want)
                || d.label.to_lowercase() == ql
            {
                matched = Some((d, None));
                break;
            }
        }
        if matched.is_none() {
            for d in &discovered {
                if let Some(opt) = d
                    .submenu_options
                    .iter()
                    .find(|o| o.to_lowercase() == ql || o.to_lowercase().contains(&ql))
                {
                    matched = Some((d, Some(opt.clone())));
                    break;
                }
            }
        }
        if matched.is_none() {
            for d in &discovered {
                if d.label.to_lowercase().contains(&ql) {
                    matched = Some((d, None));
                    break;
                }
            }
        }

        let Some((target, sub_option)) = matched else {
            return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("no available discipline/warning sanction matching {want:?} for {matched_player}"),
            "Check available_actions; FM 27 only enables discipline/warning actions when the player has a recent incident, poor performance, or poor training.",
        )
        .with_details(json!({ "available_actions": available_json })));
        };
        if !target.enabled {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "{:?} ({}) is currently disabled for {matched_player}",
                    target.label, target.action_id
                ),
                "The player is not currently eligible for this sanction.",
            )
            .with_details(json!({ "available_actions": available_json })));
        }

        // Reopen the owner tab menu fresh so element paths are current before pressing.
        let menu = open_player_tab_menu(&target.owner_tab)?.ok_or_else(|| {
            not_confirmed(
                PLAYER_REPORT,
                format!("menu did not reopen for {}", target.label),
            )
        })?;
        let entry_rows = if let Some(ref p_dd) = target.parent_dd {
            let sub = open_child_submenu(p_dd, 2)?
                .ok_or_else(|| not_confirmed(PLAYER_REPORT, "parent submenu did not reopen"))?;
            dropdown_rows_under(&sub)?
        } else {
            dropdown_rows_under(&format!("{}/0", menu.path))?
        };
        let (_, fresh_entry, fresh_child_dd) = entry_rows
            .into_iter()
            .find(|(lbl, _, _)| lbl.eq_ignore_ascii_case(&target.label))
            .unwrap_or_else(|| {
                (
                    target.label.clone(),
                    target.entry_el.clone(),
                    target.child_dd.clone(),
                )
            });

        let executed_label = if let Some(ref opt_want) = sub_option {
            let dd = fresh_child_dd.ok_or_else(|| {
                not_confirmed(
                    PLAYER_REPORT,
                    format!("{} has no submenu to select {opt_want:?}", target.label),
                )
            })?;
            let sub = open_child_submenu(&dd, target.submenu_depth)?.ok_or_else(|| {
                not_confirmed(
                    PLAYER_REPORT,
                    format!("submenu for {} did not open", target.label),
                )
            })?;
            let sub_rows = dropdown_rows_under(&sub)?;
            let (lbl, opt_el, _) = sub_rows
                .into_iter()
                .find(|(l, _, _)| l.eq_ignore_ascii_case(opt_want))
                .ok_or_else(|| {
                    not_confirmed(
                        PLAYER_REPORT,
                        format!("submenu option {opt_want:?} disappeared"),
                    )
                })?;
            press(&opt_el)?;
            lbl
        } else if fresh_child_dd.is_some() && !target.submenu_options.is_empty() {
            close_floating_menu(Some(&target.owner_tab))?;
            return Err(ToolError::invalid(
                format!(
                    "{:?} requires choosing one of its submenu options",
                    target.label
                ),
                format!(
                    "Pass sanction as one of: {}",
                    target.submenu_options.join(", ")
                ),
            )
            .with_details(json!({ "submenu_options": target.submenu_options })));
        } else {
            press(&fresh_entry)?;
            target.label.clone()
        };

        let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;
        let quick_chat = handle_sanction_quick_chat()?;

        Ok(json!({
            "mode": "sanction",
            "applied": true,
            "changed": true,
            "confirmed": true,
            "player": matched_player,
            "sanction": target.key,
            "action_id": target.action_id,
            "entry": executed_label,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_confirmed,
            "quick_chat": quick_chat,
        }))
    }

    /// The `game_discipline_manage` tool:
    /// - `mode: "code_of_conduct"` opens `DisciplineTool` -> `CodeOfConductTab`, inspects adjustable
    ///   fine rows (`EventFmxCodeOfConductIncrementFine`, `EventFmxCodeOfConductDecrementFine`,
    ///   `EventFmxCodeOfConductChangeFine`), previews on dry-run, or applies increment/decrement/set
    ///   with read-back confirmation.
    /// - `mode: "sanction"` opens `player`'s `PlayerReport`, checks verified discipline/warning
    ///   `ActionID`s (`PersonDisciplinePlayer`, `WarnPlayerConduct`, `WarnPlayerPerformance`,
    ///   `WarnPlayerTrainingDevelopment`), lists available actions on dry-run, or executes the chosen
    ///   sanction and handles modal/quick-chat confirmation.
    pub fn discipline_manage(arguments: &Value) -> ToolResult {
        let explicit_mode = arguments
            .get("mode")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let mode = match explicit_mode.as_deref() {
            Some("code_of_conduct" | "code") => "code_of_conduct",
            Some("sanction" | "player" | "warn") => "sanction",
            Some(other) => {
                return Err(ToolError::invalid(
                    format!("unknown discipline mode {other:?}"),
                    "Pass mode as \"code_of_conduct\" or \"sanction\".",
                ));
            }
            None => {
                let has_player = arguments
                    .get("player")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                let has_sanction = arguments
                    .get("sanction")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if has_player || has_sanction {
                    "sanction"
                } else {
                    "code_of_conduct"
                }
            }
        };

        if mode == "sanction" {
            discipline_sanction(arguments)
        } else {
            discipline_code_of_conduct(arguments)
        }
    }

    struct MedicalActionSpec {
        key: &'static str,
        action_id: &'static str,
        fallback_labels: &'static [&'static str],
    }

    const MEDICAL_ACTION_SPECS: [MedicalActionSpec; 6] = [
        MedicalActionSpec {
            key: "injury_risk_update",
            action_id: "PersonRequestInjuryRiskUpdate",
            fallback_labels: &[
                "Pedir atualização do risco de lesão",
                "Request Injury Risk Update",
            ],
        },
        MedicalActionSpec {
            key: "talk_injury",
            action_id: "TalkToPlayerAboutInjury",
            fallback_labels: &["Falar sobre lesão", "Talk About Injury"],
        },
        MedicalActionSpec {
            key: "rest_conversation",
            action_id: "RestPlayerConversation",
            fallback_labels: &["Falar sobre descanso", "Discuss Rest", "Rest Player"],
        },
        MedicalActionSpec {
            key: "rest_training",
            action_id: "PersonRestTrainingSchedule",
            fallback_labels: &["Descansar", "Rest"],
        },
        MedicalActionSpec {
            key: "cancel_rest",
            action_id: "PersonCancelRestTrainingSchedule",
            fallback_labels: &["Cancelar Descanso", "Cancel Rest"],
        },
        MedicalActionSpec {
            key: "mls_injury_list",
            action_id: "PersonPlaceMlsPlayerOnInjuryList",
            fallback_labels: &["Colocar na lista de lesionados", "Place on Injury List"],
        },
    ];

    const MEDICAL_INBOX_NOTE: &str = "Injury treatment decisions on a fresh injury (such as sending a player to a specialist or using pain-killing injections) arrive as inbox decisions handled via game_inbox_respond.";

    const MEDICAL_TAB_PRIORITY_LABELS: [&str; 16] = [
        "Desenvolvimento",
        "Development",
        "Treino",
        "Training",
        "Relatórios",
        "Reports",
        "Médico",
        "Medical",
        "Dados Pessoais",
        "Personal Details",
        "Interacção",
        "Interaction",
        "Discutir",
        "Discuss",
        "Plantel",
        "Squad",
    ];

    #[derive(Clone, Copy)]
    enum MedicalActionRequest {
        Read,
        Spec(&'static MedicalActionSpec),
    }

    fn parse_medical_action(arguments: &Value) -> Result<MedicalActionRequest, ToolError> {
        let raw = match arguments.get("action") {
            None | Some(Value::Null) => return Ok(MedicalActionRequest::Read),
            Some(Value::String(s)) => s.trim().to_lowercase(),
            Some(_) => {
                return Err(ToolError::invalid(
                    "action must be a string",
                    "Pass action as \"read\", \"injury_risk_update\", \"talk_injury\", \"rest_conversation\", \"rest_training\", \"cancel_rest\", or \"mls_injury_list\".",
                ));
            }
        };
        if raw.is_empty() || raw == "read" {
            return Ok(MedicalActionRequest::Read);
        }
        if let Some(spec) = MEDICAL_ACTION_SPECS.iter().find(|s| s.key == raw) {
            return Ok(MedicalActionRequest::Spec(spec));
        }
        Err(ToolError::invalid(
            format!("unknown medical action {raw:?}"),
            "Pass action as \"read\", \"injury_risk_update\", \"talk_injury\", \"rest_conversation\", \"rest_training\", \"cancel_rest\", or \"mls_injury_list\".",
        ))
    }

    /// Match a medical/rest menu entry against the live `ActionID` label first (when resolved via
    /// `ui::subtab_action_label`), falling back to exact normalized matching against bilingual
    /// fallbacks so short labels like `"Rest"` never collide with `"Cancel Rest"` or `"Rest Player"`.
    pub(super) fn medical_entry_matches(
        label: &str,
        bound_label: Option<&str>,
        fallback_labels: &[&str],
    ) -> bool {
        if let Some(want) = bound_label {
            return crate::game::labels::norm(label) == crate::game::labels::norm(want);
        }
        is_label(label, fallback_labels)
    }

    #[derive(Clone)]
    struct DiscoveredMedicalAction {
        key: &'static str,
        action_id: &'static str,
        label: String,
        enabled: bool,
        owner_tab: Element,
        parent_label: Option<String>,
        parent_dd: Option<Element>,
        entry_el: Element,
        child_dd: Option<Element>,
        submenu_depth: usize,
        submenu_options: Vec<String>,
    }

    fn handle_medical_quick_chat(first_choice: Option<&Value>) -> Result<Option<Value>, ToolError> {
        if !panel_opens(QUICK_CHAT_CARD, 4)? {
            return Ok(None);
        }
        let Some(card_path) = find(json!({ "name": QUICK_CHAT_CARD, "limit": 3 }))?
            .into_iter()
            .next()
            .map(|el| el.path)
        else {
            return Ok(None);
        };
        let mut transcript: Vec<Value> = Vec::new();
        let mut closed = false;
        for round in 0..QUICK_CHAT_ROUNDS {
            let (body_language, bubbles, choices, exit_btn) = read_quick_chat_state(&card_path)?;
            if choices.is_empty() {
                if let Some(exit_el) = exit_btn {
                    press(&exit_el)?;
                    closed = panel_closes(QUICK_CHAT_CARD, MODAL_TRIES)?;
                } else {
                    closed = !panel_open(QUICK_CHAT_CARD)?;
                }
                transcript.push(json!({
                    "body_language": body_language,
                    "bubbles": bubbles,
                    "ended": true,
                }));
                break;
            }
            let choice_labels: Vec<String> = choices.iter().map(|(l, _)| l.clone()).collect();
            let idx = if round == 0 {
                first_choice
                    .and_then(|c| resolve_choice_index(&choice_labels, c))
                    .unwrap_or(0)
            } else {
                0
            };
            let (choice_text, choice_el) = &choices[idx];
            transcript.push(json!({
                "body_language": body_language,
                "bubbles": bubbles,
                "spoke": choice_text,
            }));
            press(choice_el)?;
            pause();
            if !panel_open(QUICK_CHAT_CARD)? {
                closed = true;
                break;
            }
        }
        Ok(Some(json!({
            "closed": closed,
            "transcript": transcript,
        })))
    }

    /// The `game_medical_manage` tool: open a squad player's `PlayerReport`, inspect available
    /// medical and rest actions (`PersonRequestInjuryRiskUpdate`, `TalkToPlayerAboutInjury`,
    /// `RestPlayerConversation`, `PersonRestTrainingSchedule`, `PersonCancelRestTrainingSchedule`,
    /// `PersonPlaceMlsPlayerOnInjuryList`), preview submenu options without mutating on `"read"`
    /// or `confirm: false`, or trigger the chosen action (selecting `choice` when a submenu opens)
    /// and handle any confirmation modal or quick chat on `confirm: true`.
    pub fn medical_manage(arguments: &Value) -> ToolResult {
        let player = arguments
            .get("player")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ToolError::invalid(
                    "player is required",
                    "Pass the squad player's name (for example from save_squad_list or game_medical_read).",
                )
            })?;
        let request = parse_medical_action(arguments)?;
        let want_choice = match arguments.get("choice") {
            None | Some(Value::Null) => None,
            Some(Value::Number(n)) if n.as_u64().is_some() => Some(Value::Number(n.clone())),
            Some(Value::String(s)) if !s.trim().is_empty() => {
                Some(Value::String(s.trim().to_string()))
            }
            Some(_) => {
                return Err(ToolError::invalid(
                    "choice must be a non-empty string or 0-based integer index",
                    "Pass choice as a submenu option label/substring (for example \"1 Week\" or \"1 Semana\") or a 0-based integer index.",
                ));
            }
        };
        let confirm = arguments
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let matched_player = open_squad_player_report(player)?;

        // Resolve each ActionID via ui::subtab_action_label first, ahead of bilingual fallbacks.
        let mut bound_labels: Vec<Option<String>> = Vec::with_capacity(MEDICAL_ACTION_SPECS.len());
        let mut preferred_parents: Vec<String> = Vec::new();
        for spec in &MEDICAL_ACTION_SPECS {
            let bound = crate::game::ui::subtab_action_label(spec.action_id)?;
            if bound.is_some()
                && let Some(parent) = subtab_parent_hint(spec.action_id)?
                && !preferred_parents
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&parent))
            {
                preferred_parents.push(parent);
            }
            bound_labels.push(bound);
        }

        let tabs = ordered_player_report_tabs(&preferred_parents, &MEDICAL_TAB_PRIORITY_LABELS)?;

        let mut discovered: Vec<DiscoveredMedicalAction> = Vec::new();
        for (_, tab_el) in &tabs {
            let Some(menu) = open_player_tab_menu(tab_el)? else {
                continue;
            };
            let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
            for (lbl, el, child_dd) in &top_rows {
                for (i, spec) in MEDICAL_ACTION_SPECS.iter().enumerate() {
                    if discovered.iter().any(|d| d.key == spec.key) {
                        continue;
                    }
                    if medical_entry_matches(lbl, bound_labels[i].as_deref(), spec.fallback_labels)
                    {
                        let submenu_options = if let Some(dd) = child_dd {
                            if let Some(sub) = open_child_submenu(dd, 2)? {
                                dropdown_rows_under(&sub)?
                                    .into_iter()
                                    .map(|(o, _, _)| o)
                                    .collect()
                            } else {
                                Vec::new()
                            }
                        } else {
                            Vec::new()
                        };
                        discovered.push(DiscoveredMedicalAction {
                            key: spec.key,
                            action_id: spec.action_id,
                            label: lbl.clone(),
                            enabled: el.enabled,
                            owner_tab: tab_el.clone(),
                            parent_label: None,
                            parent_dd: None,
                            entry_el: el.clone(),
                            child_dd: child_dd.clone(),
                            submenu_depth: 2,
                            submenu_options,
                        });
                    }
                }
            }
            // Also scan 1-level ChildDropdown submenus (e.g. Desenvolvimento -> Treino -> Descansar,
            // or Dados Pessoais -> Interacção -> Falar sobre lesão).
            for (parent_lbl, _, maybe_dd) in &top_rows {
                let Some(dd) = maybe_dd else {
                    continue;
                };
                if discovered
                    .iter()
                    .any(|d| d.child_dd.as_ref().is_some_and(|c| c.path == dd.path))
                {
                    continue;
                }
                let Some(sub_path) = open_child_submenu(dd, 2)? else {
                    continue;
                };
                let sub_rows = dropdown_rows_under(&sub_path)?;
                for (lbl, el, child_dd) in sub_rows {
                    for (i, spec) in MEDICAL_ACTION_SPECS.iter().enumerate() {
                        if discovered.iter().any(|d| d.key == spec.key) {
                            continue;
                        }
                        if medical_entry_matches(
                            &lbl,
                            bound_labels[i].as_deref(),
                            spec.fallback_labels,
                        ) {
                            let submenu_options = if let Some(ref nested_dd) = child_dd {
                                if let Some(nested) = open_child_submenu(nested_dd, 3)? {
                                    dropdown_rows_under(&nested)?
                                        .into_iter()
                                        .map(|(o, _, _)| o)
                                        .collect()
                                } else {
                                    Vec::new()
                                }
                            } else {
                                Vec::new()
                            };
                            discovered.push(DiscoveredMedicalAction {
                                key: spec.key,
                                action_id: spec.action_id,
                                label: lbl.clone(),
                                enabled: el.enabled,
                                owner_tab: tab_el.clone(),
                                parent_label: Some(parent_lbl.clone()),
                                parent_dd: Some(dd.clone()),
                                entry_el: el.clone(),
                                child_dd: child_dd.clone(),
                                submenu_depth: 3,
                                submenu_options,
                            });
                        }
                    }
                }
            }
            close_floating_menu(Some(tab_el))?;
            if discovered.len() == MEDICAL_ACTION_SPECS.len() {
                break;
            }
            if confirm
                && let MedicalActionRequest::Spec(want_spec) = request
                && discovered.iter().any(|d| d.key == want_spec.key)
            {
                break;
            }
        }

        let available_json: Vec<Value> = discovered
            .iter()
            .map(|d| {
                json!({
                    "action": d.key,
                    "action_id": d.action_id,
                    "label": d.label,
                    "enabled": d.enabled,
                    "submenu_options": d.submenu_options,
                })
            })
            .collect();

        let MedicalActionRequest::Spec(want_spec) = request else {
            let note = if discovered.is_empty() {
                format!(
                    "No medical or rest actions are currently listed on PlayerReport for {matched_player}. {MEDICAL_INBOX_NOTE}"
                )
            } else {
                format!(
                    "Pass action (and choice when submenu_options is non-empty) with apply: true to run an available action. {MEDICAL_INBOX_NOTE}"
                )
            };
            return Ok(json!({
                "action": "read",
                "player": matched_player,
                "changed": false,
                "confirmed": false,
                "available_count": available_json.len(),
                "available_actions": available_json,
                "note": note,
            }));
        };

        let Some(target) = discovered.iter().find(|d| d.key == want_spec.key) else {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "medical action {:?} ({}) is currently unavailable for {matched_player}",
                    want_spec.key, want_spec.action_id
                ),
                format!(
                    "Check available_actions; FM 27 only lists medical/rest actions when applicable (for example injured, tired, currently rested, or in MLS). {MEDICAL_INBOX_NOTE}"
                ),
            )
            .with_details(json!({
                "action": want_spec.key,
                "action_id": want_spec.action_id,
                "player": matched_player,
                "available_actions": available_json,
            })));
        };

        if !target.enabled {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "{:?} ({}) is listed for {matched_player} but currently disabled",
                    target.label, target.action_id
                ),
                format!(
                    "The game does not allow this action for {matched_player} right now. {MEDICAL_INBOX_NOTE}"
                ),
            )
            .with_details(json!({
                "action": target.key,
                "action_id": target.action_id,
                "available_actions": available_json,
            })));
        }

        if !confirm {
            let selected_preview = if let Some(ref choice) = want_choice {
                if !target.submenu_options.is_empty() {
                    let Some(idx) = resolve_choice_index(&target.submenu_options, choice) else {
                        return Err(ToolError::invalid(
                            format!("no option matching {choice} for {:?}", target.label),
                            format!("Available options: {}", target.submenu_options.join(", ")),
                        )
                        .with_details(json!({ "options": target.submenu_options })));
                    };
                    Some(target.submenu_options[idx].clone())
                } else {
                    None
                }
            } else {
                None
            };
            return Ok(json!({
                "action": target.key,
                "action_id": target.action_id,
                "player": matched_player,
                "changed": false,
                "confirmed": false,
                "entry": target.label,
                "enabled": target.enabled,
                "submenu_options": target.submenu_options,
                "selected_preview": selected_preview,
                "available_actions": available_json,
                "note": format!(
                    "Dry run: no changes made. Pass apply: true{} to run {:?}. {MEDICAL_INBOX_NOTE}",
                    if target.submenu_options.is_empty() {
                        ""
                    } else {
                        " and choice"
                    },
                    target.label
                ),
            }));
        }

        // Reopen the owner tab menu fresh so element paths are current before pressing.
        let menu = open_player_tab_menu(&target.owner_tab)?.ok_or_else(|| {
            not_confirmed(
                PLAYER_REPORT,
                format!("menu did not reopen for {}", target.label),
            )
        })?;
        let top_rows = dropdown_rows_under(&format!("{}/0", menu.path))?;
        let entry_rows = if let Some(ref p_dd) = target.parent_dd {
            let fresh_parent_dd = target
                .parent_label
                .as_deref()
                .and_then(|want_parent| {
                    top_rows
                        .iter()
                        .find(|(lbl, _, dd)| dd.is_some() && lbl.eq_ignore_ascii_case(want_parent))
                        .and_then(|(_, _, dd)| dd.clone())
                })
                .unwrap_or_else(|| p_dd.clone());
            let sub = open_child_submenu(&fresh_parent_dd, 2)?.ok_or_else(|| {
                let _ = close_floating_menu(Some(&target.owner_tab));
                not_confirmed(PLAYER_REPORT, "parent submenu did not reopen")
            })?;
            dropdown_rows_under(&sub)?
        } else {
            top_rows
        };

        let (_, fresh_entry, fresh_child_dd) = entry_rows
            .into_iter()
            .find(|(lbl, _, _)| lbl.eq_ignore_ascii_case(&target.label))
            .unwrap_or_else(|| {
                (
                    target.label.clone(),
                    target.entry_el.clone(),
                    target.child_dd.clone(),
                )
            });

        let (executed_label, selected_choice) = if let Some(dd) = fresh_child_dd
            && !target.submenu_options.is_empty()
        {
            let Some(sub) = open_child_submenu(&dd, target.submenu_depth)? else {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(not_confirmed(
                    PLAYER_REPORT,
                    format!("submenu for {} did not open", target.label),
                ));
            };
            let sub_rows = dropdown_rows_under(&sub)?;
            let option_labels: Vec<String> = sub_rows.iter().map(|(l, _, _)| l.clone()).collect();
            let Some(ref choice) = want_choice else {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(ToolError::invalid(
                    format!(
                        "{:?} requires choosing one of its submenu options",
                        target.label
                    ),
                    format!(
                        "Pass choice (label/substring or 0-based index) from: {}",
                        option_labels.join(", ")
                    ),
                )
                .with_details(json!({ "options": option_labels })));
            };
            let Some(idx) = resolve_choice_index(&option_labels, choice) else {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(ToolError::invalid(
                    format!("no option matching {choice} for {:?}", target.label),
                    format!("Available options: {}", option_labels.join(", ")),
                )
                .with_details(json!({ "options": option_labels })));
            };
            let (opt_lbl, opt_el, _) = &sub_rows[idx];
            if !opt_el.enabled {
                close_floating_menu(Some(&target.owner_tab))?;
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!(
                        "option {opt_lbl:?} under {:?} is disabled for {matched_player}",
                        target.label
                    ),
                    "Choose an enabled submenu option.",
                ));
            }
            press(opt_el)?;
            (opt_lbl.clone(), Some(opt_lbl.clone()))
        } else {
            press(&fresh_entry)?;
            (target.label.clone(), None)
        };

        let (dialog_title, dialog_message, dialog_confirmed) = wait_for_modal_and_handle(true)?;
        let quick_chat_choice = if selected_choice.is_none() {
            want_choice.as_ref()
        } else {
            None
        };
        let quick_chat = handle_medical_quick_chat(quick_chat_choice)?;
        close_floating_menu(Some(&target.owner_tab))?;

        Ok(json!({
            "action": target.key,
            "action_id": target.action_id,
            "player": matched_player,
            "changed": true,
            "confirmed": true,
            "entry": target.label,
            "executed": executed_label,
            "choice": selected_choice,
            "dialog_title": dialog_title,
            "dialog_message": dialog_message,
            "dialog_confirmed": dialog_confirmed,
            "quick_chat": quick_chat,
        }))
    }
}

/// Dismiss FM 27's first-visit `TutorialDialog` ("Entendi" / "Got it") when it covers a newly
/// opened club card.
fn dismiss_tutorial_dialog() -> Result<(), ToolError> {
    if !panel_open("TutorialDialog")? {
        return Ok(());
    }
    if let Some(btn) = shown(json!({ "name": "EndTutorialButton", "limit": 5 }))?
        .into_iter()
        .find(|b| b.enabled)
    {
        press(&btn)?;
        let _ = poll_for(MENU_TRIES, || {
            Ok((!panel_open("TutorialDialog")?).then_some(()))
        });
    }
    Ok(())
}

/// Parse `ClubFinancesCard` `SIText` elements into structured balances, budgets, projections,
/// and monthly income/expenditure tables.
fn parse_finances_card(texts: &[Element]) -> Value {
    let by_name = |name: &str| -> Option<String> {
        texts
            .iter()
            .find(|t| t.name.as_deref() == Some(name))
            .and_then(plain)
    };
    let overall_balance = by_name("OveralValue");
    let season_projection = by_name("ProjectionsValue");
    let monthly_income_total = by_name("IncomeValue");
    let monthly_expenditure_total = by_name("ExpenditureValue");

    // Extract the three budget tiles (Transfer, Wage, Scouting) by their structural tile-state
    // ancestors (`tile-states-{transfer,wage,scouting}-budget-{small,medium,large}`), falling back
    // to inner frame names when a fixture omits tile-state ancestors.
    let mut transfer_budget: Option<String> = None;
    let mut wage_budget: Option<String> = None;
    let mut scouting_budget: Option<String> = None;
    for el in texts
        .iter()
        .filter(|t| t.name.as_deref() == Some("AvailableValueText"))
    {
        let Some(val) = plain(el) else { continue };
        let has_ancestor = |needle: &str| el.ancestors.iter().any(|a| a.contains(needle));
        if has_ancestor("tile-states-wage-budget") {
            wage_budget = Some(val);
        } else if has_ancestor("tile-states-transfer-budget") {
            transfer_budget = Some(val);
        } else if has_ancestor("tile-states-scouting-budget") {
            scouting_budget = Some(val);
        } else if el.under("Frame1000003019") && transfer_budget.is_none() {
            transfer_budget = Some(val);
        } else if el.under("AvailableValueFrame") && transfer_budget.is_some() {
            scouting_budget = Some(val);
        } else if transfer_budget.is_none() {
            transfer_budget = Some(val);
        } else if wage_budget.is_none() {
            wage_budget = Some(val);
        } else if scouting_budget.is_none() {
            scouting_budget = Some(val);
        }
    }

    // Parse 4-column breakdown tables (`Detail`, `Total`, `% of Total`, `Last Month`) for
    // Income (between `IncomeValue` and `ExpenditureText`) and Expenditure (after `ExpenditureValue`).
    let income_start = texts
        .iter()
        .position(|t| t.name.as_deref() == Some("IncomeValue"));
    let exp_start = texts
        .iter()
        .position(|t| t.name.as_deref() == Some("ExpenditureText"));
    let exp_val_start = texts
        .iter()
        .position(|t| t.name.as_deref() == Some("ExpenditureValue"));

    let parse_table_rows = |slice: &[Element]| -> Vec<Value> {
        let cells: Vec<String> = slice
            .iter()
            .filter(|t| t.name.as_deref() == Some("Text"))
            .filter_map(plain)
            .collect();
        cells
            .chunks_exact(4)
            .map(|row| {
                json!({
                    "detail": row[0],
                    "total": row[1],
                    "percent_of_total": row[2],
                    "last_month_change": row[3],
                })
            })
            .collect()
    };

    let income_breakdown = match (income_start, exp_start) {
        (Some(s), Some(e)) if s < e => parse_table_rows(&texts[s + 1..e]),
        (Some(s), None) => parse_table_rows(&texts[s + 1..]),
        _ => Vec::new(),
    };
    let expenditure_breakdown = match exp_val_start {
        Some(s) => parse_table_rows(&texts[s + 1..]),
        None => Vec::new(),
    };

    json!({
        "overall_balance": overall_balance,
        "season_projection": season_projection,
        "transfer_budget": transfer_budget,
        "wage_budget": wage_budget,
        "scouting_budget": scouting_budget,
        "monthly_income_total": monthly_income_total,
        "monthly_expenditure_total": monthly_expenditure_total,
        "income_breakdown": income_breakdown,
        "expenditure_breakdown": expenditure_breakdown,
    })
}

/// The `game_finances_read` tool: open `ClubFinancesCard` on `ClubScreen` (via `SelectSubtabEvent`,
/// dismissing any first-visit tutorial dialog) and return live club finances (overall balance,
/// season projection, transfer/wage/scouting budgets, and monthly income/expenditure tables).
pub fn finances_read(_arguments: &Value) -> ToolResult {
    const FINANCES_CARD: &str = "ClubFinancesCard";
    if !crate::game::secondary_tabs::open_by_event(CLUB_SCREEN, FINANCES_CARD)? {
        bridge::open_tab(Some(CLUB_SCREEN))?;
        wait_for_panel(FINANCES_CARD, CLUB_SCREEN)?;
        pause();
        if !panel_open(FINANCES_CARD)? {
            let link = crate::game::ui::shown_labelled(
                json!({ "type": "SIText", "limit": 60 }),
                &["Finanças", "Finances"],
            )?
            .into_iter()
            .next()
            .ok_or_else(|| {
                not_confirmed(FINANCES_CARD, "Finances entry not found on ClubScreen")
            })?;
            press(&link)?;
            wait_for_panel(FINANCES_CARD, FINANCES_CARD)?;
        }
    }
    dismiss_tutorial_dialog()?;
    let card = wait_for(FINANCES_CARD, "ClubFinancesCard showing", || {
        Ok(find(json!({ "name": FINANCES_CARD, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown))
    })?;
    let texts = wait_for(FINANCES_CARD, "finance values loaded", || {
        let ts = shown(json!({ "type": "SIText", "under": card.path, "limit": 200 }))?;
        let ready = ts
            .iter()
            .any(|t| matches!(t.name.as_deref(), Some("OveralValue" | "IncomeValue")));
        Ok(ready.then_some(ts))
    })?;
    Ok(parse_finances_card(&texts))
}

#[allow(unused_imports)]
pub use pending_actions::{discipline_manage, friendly_cancel, medical_manage};

#[cfg(test)]
mod talk_tests;

#[cfg(test)]
pub(crate) mod tests {
    mod bug_history;

    use serde_json::json;

    use super::{Element, in_slot, tile_with_icon};

    fn element(path: &str, name: &str, classes: &[&str]) -> Element {
        Element::parse(&json!({"path": path, "name": name, "shown": true, "classes": classes}))
    }

    #[test]
    fn wave8_promises_empty_notices_in_english_and_portuguese_are_not_active_promises() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake;

        const EN: &str = "You have no outstanding promises at this time.";
        const PT: &str = "De momento, não tem promessas pendentes.";
        const ACTIVE: &str = "Give the player more first-team football.";
        for (lines, empty) in [
            (&[EN][..], true),
            (&[PT][..], true),
            (&[ACTIVE][..], false),
            (&[EN, ACTIVE][..], false),
            (&[][..], false), // No bound row is not an explicit empty notice.
        ] {
            let server = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let result = match req["op"].as_str().unwrap() {
                    "game_state" => json!({"open_panels":[PROMISES_CARD]}),
                    "ui_find" => {
                        let mut ui =
                            vec![fake::element("0/p", Some(PROMISES_CARD), "View", None, &[])];
                        for (i, t) in lines.iter().enumerate() {
                            ui.push(fake::element(
                                &format!("0/p/{i}"),
                                Some("text"),
                                "SIText",
                                Some(t),
                                &[PROMISES_CARD],
                            ));
                        }
                        fake::find(&ui, &req)
                    }
                    op => panic!("a visible promises card should only be read, not {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let reply = promises_read(&json!({})).unwrap();
            assert_eq!(reply["empty"], empty, "{lines:?}");
            assert_eq!(reply["lines"], json!(lines));
            assert_eq!(reply["lines_count"], lines.len());
        }
    }

    #[test]
    fn tile_with_icon_picks_the_tile_holding_that_icon_class() {
        let tiles = [
            element("p/0/0/3/0", "item-binding-setter", &[]),
            element("p/3/0/3/0", "item-binding-setter", &[]),
        ];
        let icons = [
            element(
                "p/0/0/3/0/0/0/0",
                "action-icon",
                &["badge", "game-concepts-advice-dugout_large"],
            ),
            element(
                "p/3/0/3/0/0/0/0",
                "action-icon",
                &["badge", "game-concepts-transfer_large"],
            ),
        ];
        let tile = tile_with_icon(&icons, &tiles, "game-concepts-transfer_large").unwrap();
        assert_eq!(tile.path, "p/3/0/3/0");
        assert!(tile_with_icon(&icons, &tiles, "game-concepts-jobs_large").is_none());
    }

    #[test]
    fn in_slot_matches_only_that_child_of_the_container() {
        let text = element("c/1/0/0/2", "text", &[]);
        assert!(in_slot(&text, "c", 1));
        assert!(!in_slot(&text, "c", 2));
        assert!(!in_slot(&element("c/10/0", "text", &[]), "c", 1));
    }

    #[test]
    fn offer_row_reads_club_terms_status_and_amount() {
        let n = |name: &str| Some(name.to_owned());
        let texts = vec![
            (n("primary-text"), "Moreirense".to_owned()),
            (n("text"), "Transferência".to_owned()),
            (n("MainText"), "100 000 € em 2 prestações".to_owned()),
            (n("MainText"), "10% da próxima venda".to_owned()),
            (n("offer-status-text"), "Proposta feita".to_owned()),
            (None, "500m € (600m €)".to_owned()),
        ];
        assert_eq!(
            super::offer_row(&texts),
            serde_json::json!({
                "club": "Moreirense",
                "kind": "Transferência",
                "terms": ["100 000 € em 2 prestações", "10% da próxima venda"],
                "status": "Proposta feita",
                "amount": "500m € (600m €)",
            })
        );
        let bare = super::offer_row(&[(n("offer-status-text"), "Proposta feita".to_owned())]);
        assert_eq!(bare["terms"], serde_json::json!([]));
        assert_eq!(bare["amount"], serde_json::Value::Null);
    }

    use super::*;

    #[test]
    fn parses_board_grade_culture_objectives_and_highlights() {
        let rows = vec![
            (Some("grade-value".into()), "17".into()),
            (Some("grade-text".into()), "Deliciados".into()),
            (Some("grade-text".into()), "Radiantes".into()),
            (
                Some("ClubVisionName".into()),
                "Fazer progressos dentro e fora do campo".into(),
            ),
            (None, "Maiores destaques e críticas".into()),
            (None, "Contentes com a Taça MLS.".into()),
            (Some("text".into()), "Plano para 5 anos".into()),
            (
                Some("ClubVisionName".into()),
                "Terminar a MLS nos lugares de meio da tabela".into(),
            ),
            (Some("ImportanceText".into()), "Exigido".into()),
            (Some("ObjectiveProgressText".into()), "Agradados".into()),
        ];
        let parsed = parse_club_vision(&rows);
        assert_eq!(parsed["board_grade"], json!("17"));
        assert_eq!(parsed["board_mood"], json!("Deliciados"));
        assert_eq!(parsed["supporters_mood"], json!("Radiantes"));
        assert_eq!(
            parsed["culture"],
            json!(["Fazer progressos dentro e fora do campo"])
        );
        assert_eq!(parsed["highlights"], json!(["Contentes com a Taça MLS."]));
        assert_eq!(
            parsed["objectives"],
            json!([{
                "objective": "Terminar a MLS nos lugares de meio da tabela",
                "importance": "Exigido",
                "progress": "Agradados",
            }])
        );
    }

    fn el(name: Option<&str>, text: &str, ancestors: &[&str]) -> super::Element {
        super::Element {
            path: String::new(),
            name: name.map(str::to_owned),
            text: Some(text.to_owned()),
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: ancestors.iter().map(|a| (*a).to_owned()).collect(),
            classes: Vec::new(),
        }
    }

    /// The texts of the Fulham row as the live table showed them (2026-12-04), in tree order.
    fn fulham_row() -> Vec<super::Element> {
        let mut tooltip = el(
            Some("TeamName"),
            "",
            &["HeaderFrame", "TeamExpect", "tooltip"],
        );
        tooltip.shown = false;
        vec![
            el(None, "-", &["container", "View"]),
            el(
                Some("primary-text"),
                "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">Fulham</style></link></color>",
                &["content-container", "root", "View"],
            ),
            el(
                Some("primary-text"),
                "<link=\"0\">Premier League</link>",
                &["content-container", "root", "View"],
            ),
            el(None, "National", &["container", "View"]),
            el(
                Some("primary-text"),
                "ENG",
                &["NationLink", "not-null", "View"],
            ),
            el(Some("Position"), "19th", &["PositionValid-Switch", "View"]),
            tooltip,
            el(None, "Available", &["View", "unity-content-container"]),
            el(None, "Okay", &["View", "unity-content-container"]),
        ]
    }

    #[test]
    fn a_job_row_reads_its_own_texts_only() {
        let row = super::parse_job_row("cell", true, &fulham_row()).unwrap();
        assert_eq!(row.club, "Fulham");
        assert_eq!(row.competition.as_deref(), Some("Premier League"));
        assert_eq!(row.manager.as_deref(), Some("-"));
        assert_eq!(row.reputation.as_deref(), Some("National"));
        assert_eq!(row.nation.as_deref(), Some("ENG"));
        assert_eq!(row.position.as_deref(), Some("19th"));
        assert_eq!(row.security.as_deref(), Some("Available"));
        assert_eq!(row.finances.as_deref(), Some("Okay"));
        assert!(row.selected && row.available());

        let mut managed = fulham_row();
        managed[0] = el(None, "Marco Silva", &["container", "View"]);
        managed[7] = el(None, "Secure", &["View", "unity-content-container"]);
        let row = super::parse_job_row("cell", false, &managed).unwrap();
        assert_eq!(row.manager.as_deref(), Some("Marco Silva"));
        assert!(!row.available());

        assert_eq!(
            super::parse_job_row("cell", false, &fulham_row()[3..]),
            None
        );
    }

    /// A national team's row as the live table drew it (pt, 2026-12-09): "-" with no anchor where
    /// the team has no competition and no league position.
    fn national_row(club: &str, competition: Option<&str>) -> Vec<super::Element> {
        let mut texts = vec![
            el(None, "Jürgen Klopp", &["container", "View"]),
            el(
                Some("primary-text"),
                club,
                &["content-container", "root", "View"],
            ),
        ];
        match competition {
            Some(competition) => texts.push(el(
                Some("primary-text"),
                competition,
                &["content-container", "root", "View"],
            )),
            None => texts.push(el(None, "-", &["View"])),
        }
        texts.extend([
            el(None, "Global", &["container", "View"]),
            el(
                Some("primary-text"),
                "GER",
                &["NationLink", "not-null", "View"],
            ),
            el(None, "-", &["PositionInvalid", "View"]),
            el(None, "Estável", &["View", "unity-content-container"]),
            el(None, "-", &["View", "unity-content-container"]),
        ]);
        texts
    }

    #[test]
    fn a_national_teams_row_keeps_security_and_finances_in_their_columns() {
        // Espanha: a competition, no league position.
        let row = super::parse_job_row("cell", false, &national_row("Espanha", Some("World Cup")))
            .unwrap();
        assert_eq!(row.competition.as_deref(), Some("World Cup"));
        assert_eq!(row.position, None);
        assert_eq!(row.security.as_deref(), Some("Estável"));
        assert_eq!(row.finances.as_deref(), Some("-"));
        // Alemanha: neither a competition nor a league position.
        let row = super::parse_job_row("cell", false, &national_row("Alemanha", None)).unwrap();
        assert_eq!(row.club, "Alemanha");
        assert_eq!(row.competition, None);
        assert_eq!(row.reputation.as_deref(), Some("Global"));
        assert_eq!(row.nation.as_deref(), Some("GER"));
        assert_eq!(row.security.as_deref(), Some("Estável"));
        assert_eq!(row.finances.as_deref(), Some("-"));
        assert!(!row.available());
    }

    /// The live paths of the `Filtrar` popover (2026-12-09): the list's outer content container
    /// holds the sections, and each section's inner one its boxes.
    const FILTER_OUTER: &str = "0/19/0/0/1/0/0/0/0/0/0/0";

    fn filter_inner(section: usize) -> String {
        format!("{FILTER_OUTER}/{section}/0/0/1/0/0/0")
    }

    fn filter_box(section: usize, slot: usize) -> Element {
        let mut el = el(Some("CheckboxDefault"), "", &["filterobjectlist"]);
        el.path = format!("{}/{slot}/0/0/0/0/0/0", filter_inner(section));
        el
    }

    fn filter_list(shown: &[(usize, std::ops::Range<usize>)]) -> super::FilterList {
        let mut containers = vec![FILTER_OUTER.to_string()];
        let mut boxes = Vec::new();
        for (section, slots) in shown {
            containers.push(filter_inner(*section));
            for slot in slots.clone().rev() {
                boxes.push(filter_box(*section, slot));
            }
        }
        super::FilterList { containers, boxes }
    }

    #[test]
    fn the_filter_popover_groups_its_boxes_by_section_in_drawing_order() {
        // Handed over out of order.
        let list = filter_list(&[(1, 0..3), (0, 0..4), (3, 0..5), (2, 0..2)]);
        let sections = super::filter_sections(&list);
        assert_eq!(
            sections.values().map(|s| s.len()).collect::<Vec<_>>(),
            [4, 3, 2, 5]
        );
        assert_eq!(
            sections[&0][&2].path,
            filter_box(0, 2).path,
            "Internacional"
        );
        assert_eq!(sections[&1][&0].path, filter_box(1, 0).path, "Livre");
    }

    #[test]
    fn a_filter_section_keeps_its_place_when_others_are_off_screen() {
        // Tipo de Cargo scrolled off: the nations (section 2) are not taken for it.
        let list = filter_list(&[(2, 0..5), (3, 0..4)]);
        let sections = super::filter_sections(&list);
        assert!(!sections.contains_key(&super::JOB_TYPE_SECTION));
        assert_eq!(sections[&2].len(), 5);
        // Only Tipo de Cargo on show: its four boxes stay one section, in their places.
        let list = filter_list(&[(0, 0..4)]);
        let sections = super::filter_sections(&list);
        assert_eq!(sections.len(), 1);
        assert_eq!(
            sections[&0].keys().copied().collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        // A lone box keeps its place too.
        let list = filter_list(&[(0, 2..3)]);
        assert_eq!(
            super::filter_sections(&list)[&0]
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [2]
        );
    }

    #[test]
    fn a_job_type_names_the_boxes_it_ticks() {
        use super::JobType;
        assert_eq!(
            JobType::parse("International"),
            Some(JobType::International)
        );
        assert_eq!(
            JobType::parse("international-youth"),
            Some(JobType::InternationalYouth)
        );
        assert_eq!(JobType::parse("national"), None);
        assert_eq!(JobType::Club.boxes(), [true, false, false]);
        assert_eq!(JobType::International.boxes(), [false, true, false]);
        assert_eq!(JobType::All.boxes(), [true, true, true]);
    }

    /// A job market with 30 club rows and 6 national teams, of which only Portugal (the 33rd
    /// row) is vacant. The table builds 21 rows at a time, 60 units each; the filter's boxes
    /// decide which rows the table lists.
    mod job_market_bridge {
        use std::sync::{Arc, Mutex};

        use serde_json::{Value, json};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        const ROOT: &str = "0/jm";
        const SCROLL: &str = "0/jm/table/scroll";
        const BUTTON: &str = "0/jm/header/actions/filter";
        const POPOVER: &str = "0/19";
        const TOOLTIP: &str = "0/18";
        const ROW_HEIGHT: f64 = 60.0;
        const ON_SHOW: usize = 21;

        struct Market {
            popover: bool,
            english: bool,
            panel_open: bool,
            page_text_limit: usize,
            page_reads: usize,
            row_reads: usize,
            /// Emprego, Clube, Internacional, Internacional (Camadas Jovens).
            job_type: [bool; 4],
            /// A box the game does not toggle when pressed.
            stuck: Option<usize>,
            /// Whether the table was ever asked for no club or international job.
            emptied: bool,
            offset: f64,
            presses: Vec<String>,
            offsets: Vec<f64>,
        }

        struct Job {
            club: String,
            manager: &'static str,
            international: bool,
        }

        fn jobs(state: &Market) -> Vec<Job> {
            let mut all: Vec<Job> = (0..30)
                .map(|n| Job {
                    club: format!("Clube {n:02}"),
                    manager: "Treinador",
                    international: false,
                })
                .collect();
            for (name, manager) in [
                ("Alemanha", "Jürgen Klopp"),
                ("Espanha", "Luis De la Fuente"),
                ("Portugal", "-"),
                ("Brasil", "Carlo Ancelotti"),
                ("Argentina", "Lionel Scaloni"),
                ("Bélgica", "Mark van Bommel"),
            ] {
                all.push(Job {
                    club: name.to_string(),
                    manager,
                    international: true,
                });
            }
            all.into_iter()
                .filter(|job| {
                    if job.international {
                        state.job_type[2]
                    } else {
                        state.job_type[1]
                    }
                })
                .collect()
        }

        fn element(
            path: String,
            kind: &str,
            name: Option<&str>,
            text: &str,
            ancestors: &[&str],
        ) -> Value {
            json!({
                "path": path, "type": kind, "name": name, "text": text,
                "shown": true, "enabled": true, "ancestors": ancestors,
            })
        }

        fn elements(state: &Market) -> Vec<Value> {
            let mut out = vec![
                element(
                    ROOT.into(),
                    "VisualElement",
                    Some("JobMarketReport"),
                    "",
                    &[],
                ),
                // The advert pane's own actions, outside the table: not the filter's.
                element(
                    "0/jm/advert/actions".into(),
                    "VisualElement",
                    Some("header-actions"),
                    "",
                    &["header", "JobAdvertBlock"],
                ),
                element(
                    "0/jm/advert/actions/share".into(),
                    "SIText",
                    None,
                    "Partilhar",
                    &["header-actions", "header", "JobAdvertBlock"],
                ),
                element(
                    "0/jm/header/actions".into(),
                    "VisualElement",
                    Some("header-actions"),
                    "",
                    &["header", "JobMarketTableBlock"],
                ),
                element(
                    BUTTON.into(),
                    "SIText",
                    None,
                    "Filtrar",
                    &["header-actions", "header", "JobMarketTableBlock"],
                ),
                element(
                    SCROLL.into(),
                    "SIScrollView",
                    None,
                    "",
                    &["JobMarketTableBlock"],
                ),
                // A tooltip is a FloatingElement too, and comes first.
                element(
                    TOOLTIP.into(),
                    "VisualElement",
                    Some("FloatingElement"),
                    "",
                    &[],
                ),
                element(
                    format!("{TOOLTIP}/0"),
                    "SIText",
                    None,
                    "Filtrar a lista",
                    &["FloatingElement"],
                ),
                element(
                    POPOVER.into(),
                    "VisualElement",
                    Some("FloatingElement"),
                    "",
                    &[],
                ),
            ];
            for el in &mut out {
                if el["path"] == TOOLTIP || el["path"] == POPOVER {
                    el["children"] = json!(1);
                }
            }
            let jobs = jobs(state);
            let vacant = jobs.iter().filter(|job| job.manager == "-").count();
            out.push(element(
                "0/jm/header/title".into(),
                "SIText",
                Some("text"),
                &if state.english {
                    format!("{vacant} Available Jobs")
                } else {
                    format!("{vacant} Cargos Disponíveis")
                },
                &["header", "JobMarketTableBlock"],
            ));
            let first = (state.offset / ROW_HEIGHT).floor() as usize;
            for (slot, job) in jobs.iter().skip(first).take(ON_SHOW).enumerate() {
                let row = format!("{SCROLL}/{slot}");
                out.push(element(
                    format!("{row}/cell"),
                    "SelectionCell",
                    None,
                    "",
                    &["View"],
                ));
                out.push(element(
                    format!("{row}/0"),
                    "SIText",
                    None,
                    job.manager,
                    &["container", "View"],
                ));
                out.push(element(
                    format!("{row}/1"),
                    "SIText",
                    Some("primary-text"),
                    &job.club,
                    &["content-container", "View"],
                ));
                if job.international {
                    out.push(element(format!("{row}/2"), "SIText", None, "-", &["View"]));
                } else {
                    out.push(element(
                        format!("{row}/2"),
                        "SIText",
                        Some("primary-text"),
                        "Premier League",
                        &["content-container", "View"],
                    ));
                }
                out.push(element(
                    format!("{row}/3"),
                    "SIText",
                    None,
                    "Global",
                    &["container", "View"],
                ));
                out.push(element(format!("{row}/4"), "SIText", None, "-", &["View"]));
                let security = if job.manager == "-" {
                    if state.english {
                        "Available"
                    } else {
                        "Disponível"
                    }
                } else if state.english {
                    "Stable"
                } else {
                    "Estável"
                };
                out.push(element(
                    format!("{row}/5"),
                    "SIText",
                    None,
                    security,
                    &["View", "unity-content-container"],
                ));
                out.push(element(
                    format!("{row}/6"),
                    "SIText",
                    None,
                    "-",
                    &["View", "unity-content-container"],
                ));
            }
            if state.popover {
                let list = format!("{POPOVER}/0/0/1/0/0/0/0");
                let base = format!("{list}/0/0/0");
                out.push(element(
                    list.clone(),
                    "VisualElement",
                    Some("filterobjectlist"),
                    "",
                    &["floating-element-root", "FloatingElement"],
                ));
                out.push(element(
                    base.clone(),
                    "VisualElement",
                    Some("unity-content-container"),
                    "",
                    &["filterobjectlist", "FloatingElement"],
                ));
                for (section, count) in [(0, 4), (1, 3), (2, 2)] {
                    out.push(element(
                        format!("{base}/{section}/0/0/1/0/0/0"),
                        "VisualElement",
                        Some("unity-content-container"),
                        "",
                        &["filterobjectlist", "FloatingElement"],
                    ));
                    for slot in 0..count {
                        let ticked = if section == 0 {
                            state.job_type[slot]
                        } else {
                            true
                        };
                        let mut el = element(
                            format!("{base}/{section}/0/0/1/0/0/0/{slot}/0/0/0/0/0/0"),
                            "SICheckBox",
                            Some("CheckboxDefault"),
                            "",
                            &[
                                "inputs-switch-checkbox-default",
                                "filterobjectlist",
                                "FloatingElement",
                            ],
                        );
                        el["value"] = json!(if ticked { "true" } else { "false" });
                        out.push(el);
                    }
                }
            }
            out
        }

        fn server(state: Arc<Mutex<Market>>) -> ScriptedServer {
            ScriptedServer::start(move |line| {
                let request: Value = serde_json::from_str(line).unwrap();
                let mut st = state.lock().unwrap();
                let result = match request["op"].as_str().unwrap() {
                    "game_state" => {
                        json!({ "open_panels": if st.panel_open {json!(["PortalScreen","JobMarketReport"])} else {json!(["OverviewTitleBar","PortalScreen"])} })
                    }
                    "open_tab" => {
                        assert_eq!(request["panel"], "PortalScreen");
                        json!({"dispatched":true})
                    }
                    "open_bound_secondary_tab" => {
                        assert_eq!(request["panel"], "JobMarketReport");
                        st.panel_open = true;
                        json!({"dispatched":true})
                    }
                    "ui_find" => {
                        let kind = request["type"].as_str();
                        let name = request["name"].as_str();
                        let under = request["under"].as_str().map(|u| format!("{u}/"));
                        let matches: Vec<Value> = elements(&st)
                            .into_iter()
                            .filter(|el| kind.is_none_or(|kind| el["type"] == kind))
                            .filter(|el| name.is_none_or(|name| el["name"] == name))
                            .filter(|el| {
                                under.as_deref().is_none_or(|under| {
                                    el["path"].as_str().unwrap().starts_with(under)
                                })
                            })
                            .collect();
                        let page_texts = kind == Some("SIText") && request["under"] == SCROLL;
                        let mut limit = request["limit"].as_u64().unwrap_or(200) as usize;
                        if page_texts {
                            st.page_reads += 1;
                            limit = limit.min(st.page_text_limit);
                        }
                        if kind == Some("SIText")
                            && under.as_ref().is_some_and(|p| {
                                p.starts_with(&format!("{SCROLL}/")) && p != &format!("{SCROLL}/")
                            })
                        {
                            st.row_reads += 1;
                        }
                        let complete = matches.len() < limit;
                        json!({ "matches": matches.into_iter().take(limit).collect::<Vec<_>>(), "complete": complete })
                    }
                    "ui_set_value" => {
                        assert_eq!(request["path"], SCROLL);
                        let rows = jobs(&st).len();
                        let max = (rows.saturating_sub(ON_SHOW) as f64) * ROW_HEIGHT;
                        st.offset = request["value"].as_f64().unwrap().min(max);
                        let offset = st.offset;
                        st.offsets.push(offset);
                        json!({ "value": offset, "max": max })
                    }
                    "ui_press" => {
                        let path = request["path"].as_str().unwrap().to_string();
                        if path == BUTTON {
                            st.popover = !st.popover;
                        } else {
                            assert!(st.popover, "a box is pressed with the popover open");
                            let slot: usize = path.split('/').nth(19).unwrap().parse().unwrap();
                            let section: usize = path.split('/').nth(12).unwrap().parse().unwrap();
                            assert_eq!(section, 0, "only the job type boxes are pressed");
                            if st.stuck != Some(slot) {
                                st.job_type[slot] = !st.job_type[slot];
                            }
                            if !st.job_type[1..].contains(&true) {
                                st.emptied = true;
                            }
                        }
                        st.presses.push(path);
                        json!({ "pressed": true })
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
            })
        }

        fn market() -> Arc<Mutex<Market>> {
            market_with([true, true, true, true], None)
        }

        fn market_with(job_type: [bool; 4], stuck: Option<usize>) -> Arc<Mutex<Market>> {
            Arc::new(Mutex::new(Market {
                popover: false,
                english: false,
                panel_open: true,
                page_text_limit: 200,
                page_reads: 0,
                row_reads: 0,
                job_type,
                stuck,
                emptied: false,
                offset: 0.0,
                presses: Vec::new(),
                offsets: Vec::new(),
            }))
        }

        #[test]
        fn manager_bound_market_opens_from_the_portal_and_batches_virtual_rows_in_pt_and_en() {
            for english in [false, true] {
                let state = market();
                {
                    let mut st = state.lock().unwrap();
                    st.english = english;
                    st.panel_open = false;
                }
                let server = server(state.clone());
                let _env = BridgeEnv::set(server.addr());
                let result = super::super::job_market_read(&json!({})).unwrap();
                assert_eq!(result["rows_read"], 36);
                assert_eq!(result["complete"], true);
                assert_eq!(
                    result["summary"],
                    if english {
                        "1 Available Jobs"
                    } else {
                        "1 Cargos Disponíveis"
                    }
                );
                let st = state.lock().unwrap();
                assert!(st.page_reads > 0 && st.page_reads < 10);
                assert_eq!(st.row_reads, 0);
                assert!(st.presses.is_empty(), "no application or filter changes");
            }
        }

        #[test]
        fn capped_job_text_query_recovers_partial_and_missing_rows_without_cross_row_fields() {
            let state = market();
            state.lock().unwrap().page_text_limit = 9;
            let server = server(state.clone());
            let _env = BridgeEnv::set(server.addr());
            let result = super::super::job_market_read(&json!({"available_only":true})).unwrap();
            assert_eq!(result["rows_read"], 36);
            assert_eq!(result["jobs"][0]["club"], "Portugal");
            assert_eq!(result["jobs"][0]["security"], "Disponível");
            assert!(state.lock().unwrap().row_reads > 0);
        }

        #[test]
        fn available_only_finds_a_vacancy_below_the_rows_on_show() {
            let state = market();
            let server = server(state.clone());
            let _env = BridgeEnv::set(server.addr());
            let read = super::super::job_market_read(&json!({ "available_only": true })).unwrap();
            assert_eq!(
                read["rows_read"], 36,
                "every row of the table, not the 21 on show"
            );
            assert_eq!(read["complete"], true);
            assert_eq!(read["count"], 1);
            assert_eq!(read["jobs"][0]["club"], "Portugal");
            assert_eq!(read["jobs"][0]["security"], "Disponível");
            assert_eq!(read["job_type"], Value::Null);
            let st = state.lock().unwrap();
            assert!(
                st.presses.is_empty(),
                "no job_type: the filter is not touched"
            );
            assert_eq!(st.offset, 0.0, "the table is scrolled back to the top");
        }

        #[test]
        fn job_type_reads_through_the_filter_and_puts_it_back() {
            let state = market();
            let server = server(state.clone());
            let _env = BridgeEnv::set(server.addr());
            let read =
                super::super::job_market_read(&json!({ "job_type": "international" })).unwrap();
            assert_eq!(read["job_type"], "international");
            assert_eq!(read["rows_read"], 6);
            let clubs: Vec<&str> = read["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|job| job["club"].as_str().unwrap())
                .collect();
            assert_eq!(clubs[0], "Alemanha");
            assert!(clubs.iter().all(|club| !club.starts_with("Clube")));
            assert_eq!(read["jobs"][1]["security"], "Estável");
            assert_eq!(read["jobs"][1]["finances"], "-");
            let st = state.lock().unwrap();
            assert_eq!(
                st.job_type,
                [true, true, true, true],
                "the filter is put back"
            );
            assert!(!st.popover, "the popover is closed");
        }

        #[test]
        fn switching_job_type_ticks_before_it_unticks() {
            // Only Clube ticked, then international: Internacional is ticked before Clube is
            // cleared, so the table is never asked for no job type.
            let state = market_with([true, true, false, false], None);
            let server = server(state.clone());
            let _env = BridgeEnv::set(server.addr());
            let read =
                super::super::job_market_read(&json!({ "job_type": "international" })).unwrap();
            assert_eq!(read["rows_read"], 6);
            let st = state.lock().unwrap();
            assert!(!st.emptied, "the table was asked for no job type");
            assert_eq!(
                st.job_type,
                [true, true, false, false],
                "the filter is put back"
            );
            assert!(!st.popover);
        }

        #[test]
        fn a_box_that_does_not_take_is_rolled_back_and_the_popover_closed() {
            // Clube and Internacional ticked; Internacional (Camadas Jovens) ignores the press.
            let state = market_with([true, true, true, false], Some(3));
            let server = server(state.clone());
            let _env = BridgeEnv::set(server.addr());
            let error =
                super::super::job_market_read(&json!({ "job_type": "international_youth" }))
                    .unwrap_err();
            assert_eq!(error.code, crate::reply::Code::NotConfirmed);
            let st = state.lock().unwrap();
            assert_eq!(
                st.job_type,
                [true, true, true, false],
                "the boxes pressed before the failure are put back"
            );
            assert!(!st.popover, "the popover is closed");
        }

        #[test]
        fn an_unknown_job_type_is_refused_before_the_game_is_touched() {
            let error =
                super::super::job_market_read(&json!({ "job_type": "national" })).unwrap_err();
            assert_eq!(error.code, crate::reply::Code::InvalidArgument);
        }
    }

    #[test]
    fn a_job_action_and_the_job_count_parse() {
        use super::JobAction;
        assert_eq!(JobAction::parse("apply"), Some(JobAction::Apply));
        assert_eq!(
            JobAction::parse("Declare Interest"),
            Some(JobAction::DeclareInterest)
        );
        assert_eq!(
            JobAction::parse("declare-interest"),
            Some(JobAction::DeclareInterest)
        );
        assert_eq!(JobAction::parse("withdraw"), None);
        assert_eq!(super::leading_count(Some("26 Available Jobs")), Some(26));
        assert_eq!(super::leading_count(Some("Jobs")), None);
        assert_eq!(super::leading_count(None), None);
    }

    #[test]
    fn the_advert_names_a_club_by_its_title() {
        let advert = super::JobAdvert {
            title: Some("Fulham Managerial Position".to_owned()),
            ..super::JobAdvert::default()
        };
        assert!(advert.names("fulham"));
        assert!(!advert.names("Ipswich"));
        assert!(!super::JobAdvert::default().names("Fulham"));
    }

    #[test]
    fn job_apply_checks_its_arguments_before_the_game() {
        let code = |args: serde_json::Value| super::job_apply(&args).unwrap_err().code;
        assert_eq!(
            code(serde_json::json!({})),
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            code(serde_json::json!({ "club": "Fulham", "action": "withdraw" })),
            crate::reply::Code::InvalidArgument
        );
    }

    #[test]
    fn a_responsibility_finds_its_own_dropdown_and_an_exact_name_first() {
        let at = |path: &str, text: &str| super::Element {
            path: path.to_owned(),
            ..el(Some("RespNameText"), text, &[])
        };
        let base = "0/19/0/0/1/0/0/1/0/0/0/0/0/0/0/1/0/0/0";
        let names = vec![
            at(
                &format!("{base}/0/0/0/0/0"),
                "Handles Team Selection (Benfica)",
            ),
            at(
                &format!("{base}/1/0/0/0/0"),
                "Handles Team Selection (Benfica B)",
            ),
        ];
        let dropdowns: Vec<super::Element> = (0..2)
            .map(|row| at(&format!("{base}/{row}/0/0/1/0/0/0/0/0/0"), ""))
            .collect();
        let found = super::responsibility_matches(&names, "handles team selection (benfica b)");
        assert_eq!(found.len(), 1);
        assert_eq!(
            super::row_dropdown(found[0], &dropdowns).map(|d| d.path.clone()),
            Some(dropdowns[1].path.clone())
        );
        assert_eq!(
            super::responsibility_matches(&names, "Handles Team Selection (Benfica)").len(),
            1
        );
        assert_eq!(
            super::responsibility_matches(&names, "team selection").len(),
            2
        );
        assert!(super::responsibility_matches(&names, "scouting").is_empty());
    }

    #[test]
    fn a_responsibility_assignment_checks_its_arguments_before_the_game() {
        let code =
            |args: serde_json::Value| super::staff_responsibility_assign(&args).unwrap_err().code;
        assert_eq!(
            code(serde_json::json!({ "person": "Rui Costa" })),
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            code(serde_json::json!({ "responsibility": "Director of Football" })),
            crate::reply::Code::InvalidArgument
        );
    }

    #[test]
    fn standings_parser_reads_full_10_column_table_in_pt_and_en() {
        let hdr = |col: usize, text: &str| super::Element {
            path: format!("0/tbl/0/0/{col}/0/0"),
            classes: vec!["table-header-xs".into()],
            ..el(Some("text"), text, &["column-headers"])
        };
        let row = |r: usize, pos: &str, team: &str, stats: &[&str]| -> Vec<super::Element> {
            let mut out = vec![
                super::Element {
                    path: format!("0/tbl/2/0/0/{r}/1/0/1"),
                    ..el(Some("Position"), pos, &[])
                },
                super::Element {
                    path: format!("0/tbl/2/0/0/{r}/2/0/0/1"),
                    ..el(Some("primary-text"), team, &["ClubLink"])
                },
            ];
            for (idx, val) in stats.iter().enumerate() {
                out.push(super::Element {
                    path: format!("0/tbl/2/0/0/{r}/{}/0/0", 3 + idx),
                    ..el(None, val, &[])
                });
            }
            out
        };

        for headers in [
            ["Pos", "Equipa", "J", "V", "E", "D", "GM", "GS", "DG", "Pts"],
            [
                "Pos", "Team", "Pld", "W", "D", "L", "For", "Ag", "GD", "Pts",
            ],
        ] {
            let mut texts: Vec<super::Element> =
                headers.iter().enumerate().map(|(i, h)| hdr(i, h)).collect();
            texts.extend(row(
                0,
                "1",
                "Benfica",
                &["11", "11", "0", "0", "28", "6", "22", "33"],
            ));
            texts.extend(row(
                1,
                "2",
                "Sporting CP",
                &["13", "9", "2", "2", "28", "8", "20", "29"],
            ));

            let tables = super::parse_standings_tables(&texts, &[]);
            assert_eq!(tables.len(), 1);
            assert_eq!(tables[0].1.len(), 10);
            let rows = &tables[0].2;
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["team"], serde_json::json!("Benfica"));
            assert_eq!(rows[0]["played"], serde_json::json!("11"));
            assert_eq!(rows[0]["won"], serde_json::json!("11"));
            assert_eq!(rows[0]["drawn"], serde_json::json!("0"));
            assert_eq!(rows[0]["lost"], serde_json::json!("0"));
            assert_eq!(rows[0]["goals_for"], serde_json::json!("28"));
            assert_eq!(rows[0]["goals_against"], serde_json::json!("6"));
            assert_eq!(rows[0]["goal_difference"], serde_json::json!("22"));
            assert_eq!(rows[0]["points"], serde_json::json!("33"));
            assert_eq!(rows[1]["goal_difference"], serde_json::json!("20"));
            assert_eq!(rows[1]["points"], serde_json::json!("29"));
        }
    }

    #[test]
    fn nation_links_are_entrants_in_named_groups_not_unrelated_nationalities() {
        for (name, header) in [("Group A", "Nation"), ("Grupo A", "Seleção")] {
            let make = |path: &str, n: Option<&str>, v: &str, a: &[&str]| super::Element {
                path: path.to_string(),
                ..el(n, v, a)
            };
            let row = vec![
                make("1/0", Some("GroupNameLabel"), name, &[]),
                make("1/1/0", Some("text"), "Pos", &["column-headers"]),
                make("1/1/1", Some("text"), header, &["column-headers"]),
                make("1/1/2", Some("text"), "Pts", &["column-headers"]),
                make("1/2/0", Some("Position"), "1", &[]),
                make("1/2/1/0", Some("primary-text"), "Portugal", &["NationLink"]),
                make("1/2/2", None, "6", &[]),
            ];
            let roots = [national_group_cell("1/2", "row", "", &[])];
            let result = super::parse_standings_tables(&row, &roots);
            assert_eq!(result[0].0.as_deref(), Some(name));
            assert_eq!(result[0].2[0]["team"], "Portugal");
            assert_eq!(result[0].2[0]["points"], "6");
            assert!(super::parse_standings_tables(&row[1..], &roots).is_empty());
            let mut mixed = row.clone();
            mixed.insert(
                6,
                make("1/2/1/1", Some("primary-text"), "Benfica", &["ClubLink"]),
            );
            assert_eq!(
                super::parse_standings_tables(&mixed, &roots)[0].2[0]["team"],
                "Benfica"
            );
        }
    }

    fn national_group_cell(
        path: &str,
        name: &str,
        text: &str,
        ancestors: &[&str],
    ) -> super::Element {
        super::Element {
            path: path.into(),
            ..el(Some(name), text, ancestors)
        }
    }

    #[test]
    fn standings_do_not_pick_the_first_of_two_nation_links() {
        let cell = national_group_cell;
        for group in ["Group A", "Grupo A"] {
            for extra_slot in [2, 5] {
                let mut row = vec![
                    cell("1/0", "GroupNameLabel", group, &[]),
                    cell("1/1/0", "Position", "1", &[]),
                    cell("1/1/1", "primary-text", "Portugal", &["NationLink"]),
                ];
                for slot in 2..extra_slot {
                    row.push(cell(&format!("1/1/{slot}"), "text", "3", &[]));
                }
                row.extend([
                    cell(
                        &format!("1/1/{extra_slot}"),
                        "primary-text",
                        "Italy",
                        &["NationLink"],
                    ),
                    cell("1/2/0", "Position", "2", &[]),
                    cell("1/2/1", "primary-text", "France", &["NationLink"]),
                ]);
                let roots = [cell("1/1", "row", "", &[]), cell("1/2", "row", "", &[])];
                for before_position in [false, true] {
                    if before_position {
                        let duplicate = row.remove(row.len() - 3);
                        row.insert(1, duplicate);
                    }
                    let result = super::parse_standings_tables(&row, &roots);
                    assert_eq!(result[0].2.len(), 1);
                    assert_eq!(result[0].2[0]["team"], "France");
                }
            }
        }
    }

    #[test]
    fn standings_require_one_physical_row_for_a_national_entrant() {
        let cell = national_group_cell;
        for group in ["Group A", "Grupo A"] {
            let left = cell("1/1", "row", "", &[]);
            let right = cell("1/2", "row", "", &[]);
            let mut data = vec![
                cell("1/0", "GroupNameLabel", group, &[]),
                cell("1/1/0", "Position", "1", &[]),
                cell("1/2/1", "primary-text", "Portugal", &["NationLink"]),
            ];
            let roots = [left.clone(), right];
            assert!(super::parse_standings_tables(&data, &roots).is_empty());
            data[2].path = "1/1/1".into();
            assert!(super::parse_standings_tables(&data, &[]).is_empty());
            assert!(super::parse_standings_tables(&data, &[left.clone(), left]).is_empty());
            data.push(cell("1/2/1", "primary-text", "Benfica", &["ClubLink"]));
            assert!(super::parse_standings_tables(&data, &roots).is_empty());
        }
    }

    #[test]
    fn standings_recheck_the_full_scoped_national_snapshot_and_reject_drift() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        use serde_json::{Value, json};

        for scenario in ["stable", "drift", "partial"] {
            let mut nodes = vec![
                element("0/1", Some("LeagueTable"), "VisualElement", None, &[]),
                element(
                    "0/1/0",
                    Some("GroupNameLabel"),
                    "SIText",
                    Some("Grupo A"),
                    &[],
                ),
            ];
            // Make the last text and row lie beyond visible_actions' cap.
            for i in 1..=200 {
                let path = format!("0/1/{i}");
                nodes.push(element(&path, None, "BindingRoot", None, &[]));
                nodes.push(element(&format!("{path}/0"), None, "SIText", None, &[]));
            }
            let mut root = element("0/1/201", None, "BindingRoot", None, &[]);
            root["classes"] = json!(["streamed-table__row"]);
            nodes.extend([
                root,
                element("0/1/201/0", Some("Position"), "SIText", Some("1"), &[]),
                element(
                    "0/1/201/1",
                    Some("primary-text"),
                    "SIText",
                    Some("Portugal"),
                    &["NationLink"],
                ),
            ]);
            let mut reads = 0;
            let server = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                assert_eq!(req["op"], "ui_find");
                if matches!(req["type"].as_str(), Some("SIText" | "BindingRoot")) {
                    assert_eq!(req["under"], "0/1");
                    assert_eq!(req["limit"], 500);
                }
                if req["type"] == "SIText" {
                    reads += 1;
                    if scenario == "drift" && reads == 2 {
                        nodes.last_mut().unwrap()["text"] = json!("Italy");
                    }
                }
                let mut result = find(&nodes, &req);
                if scenario == "partial" && req["type"] == "BindingRoot" {
                    result["complete"] = json!(false);
                }
                json!({"id":id_of(line),"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let result = super::visible_standings_tables("0");
            if scenario == "stable" {
                assert_eq!(result.unwrap()[0]["rows"][0]["team"], "Portugal");
            } else {
                let error = result.unwrap_err();
                assert!(error.message.contains(if scenario == "drift" {
                    "changed"
                } else {
                    "incomplete"
                }));
            }
        }
    }

    #[test]
    fn standings_never_borrow_columns_from_a_previous_group() {
        let cell = national_group_cell;
        for (group, nation, points) in [
            ("Group", "Nation", "Points"),
            ("Grupo", "Seleção", "Pontos"),
        ] {
            let mut rows = vec![
                cell("1/0", "GroupNameLabel", &format!("{group} A"), &[]),
                cell("1/1/0", "text", "Pos", &["column-headers"]),
                cell("1/1/1", "text", nation, &["column-headers"]),
                cell("1/1/2", "text", points, &["column-headers"]),
                cell("1/2/0", "Position", "1", &[]),
                cell("1/2/1", "primary-text", "Portugal", &["NationLink"]),
                cell("1/2/2", "text", "9", &[]),
                cell("2/0", "GroupNameLabel", &format!("{group} B"), &[]),
                cell("2/1/0", "Position", "1", &[]),
                cell("2/1/1", "primary-text", "Italy", &["NationLink"]),
                cell("2/1/2", "text", "5", &[]),
                cell("2/1/3", "text", "2", &[]),
                cell("2/1/4", "text", "7", &[]),
            ];
            let roots = [cell("1/2", "row", "", &[]), cell("2/1", "row", "", &[])];
            let result = super::parse_standings_tables(&rows, &roots);
            assert_eq!(result.len(), 2);
            assert_eq!(result[0].2[0]["points"], "9");
            assert!(result[1].1.is_empty());
            assert!(result[1].2[0]["points"].is_null());
            assert!(result[1].2[0]["played"].is_null());

            // The first group can be empty, with its headers still visible.
            let mut empty_first = rows.clone();
            empty_first.drain(4..7);
            empty_first.splice(
                5..5,
                [
                    cell("2/0/0", "text", "Pos", &["column-headers"]),
                    cell("2/0/1", "text", nation, &["column-headers"]),
                    cell("2/0/2", "text", points, &["column-headers"]),
                ],
            );
            let next = super::parse_standings_tables(&empty_first, &roots);
            assert_eq!(next.len(), 1);
            assert_eq!(next[0].1.len(), 3);
            assert_eq!(next[0].2[0]["points"], "5");

            // Headers preceding both group labels are table-wide, not local to group A.
            rows[..4].rotate_left(1);
            let shared = super::parse_standings_tables(&rows, &roots);
            assert_eq!(shared[0].2[0]["points"], "9");
            assert_eq!(shared[1].2[0]["points"], "5");
        }
    }

    #[test]
    fn reversed_english_standings_match_named_columns_in_issue_205() {
        let headers = ["Pos", "Team", "Pld", "W", "D", "L", "For", "GD", "Pts"];
        for reverse_slots in [false, true] {
            // Header nodes arrive Pts..Pos. Their slot direction may also be
            // reversed; neither changes the meaning of the independently enumerated row.
            let mut viewport: Vec<_> = headers
                .iter()
                .enumerate()
                .rev()
                .map(|(i, label)| {
                    let slot = if reverse_slots { 8 - i } else { i };
                    super::Element {
                        path: format!("0/header/{slot}/0"),
                        ..el(None, label, &["column-headers"])
                    }
                })
                .collect();
            for (r, (name, pos, stats)) in [
                (
                    "Nottingham Forest",
                    "1",
                    ["7", "5", "1", "1", "11", "7", "16"],
                ),
                ("Arsenal", "19", ["7", "0", "3", "4", "11", "-5", "3"]),
            ]
            .into_iter()
            .enumerate()
            {
                viewport.push(super::Element {
                    path: format!("0/rows/{r}/1/0"),
                    ..el(Some("Position"), pos, &[])
                });
                viewport.push(super::Element {
                    path: format!("0/rows/{r}/2/0"),
                    ..el(Some("primary-text"), name, &["ClubLink"])
                });
                for i in [4, 3, 2, 1, 0, 5, 6] {
                    viewport.push(super::Element {
                        path: format!("0/rows/{r}/{}/0", 3 + i),
                        ..el(None, stats[i], &[])
                    });
                }
            }
            let tables = super::parse_standings_tables(&viewport, &[]);
            assert_eq!(
                tables[0].2,
                vec![
                    serde_json::json!({"position":"1","team":"Nottingham Forest","played":"7","won":"5","drawn":"1","lost":"1","goals_for":"11","goal_difference":"7","points":"16"}),
                    serde_json::json!({"position":"19","team":"Arsenal","played":"7","won":"0","drawn":"3","lost":"4","goals_for":"11","goal_difference":"-5","points":"3"}),
                ]
            );
        }
    }

    #[test]
    fn compact_standings_do_not_relabel_numeric_custom_columns_as_points() {
        let row = super::build_standings_row(
            "1".into(),
            "Arsenal".into(),
            &[
                (Some(" Pld. "), "7".into()),
                (Some("Fair play"), "14".into()),
                (Some("GD"), "+3".into()),
            ],
            &[
                (0, " Pld. ".into()),
                (1, "Fair play".into()),
                (2, "GD".into()),
            ],
        );
        assert_eq!(row["played"], "7");
        assert_eq!(row["goal_difference"], "+3");
        assert!(row["points"].is_null());
    }

    #[test]
    fn standings_empty_stage_requires_current_knockout_evidence() {
        for label in [
            "Knockout Phase Play-offs",
            "Play-off da fase a eliminar",
            "Oitavos de final",
        ] {
            let current = el(Some("CurrentStageName"), label, &[]);
            assert_eq!(
                super::knockout_stage_label(&[current]).as_deref(),
                Some(label)
            );
        }
        let texts = [
            el(Some("RoundName"), "Final", &["FutureFixture"]),
            el(
                Some("StageName"),
                "Quarter-finals",
                &["CompetitionStageTabs"],
            ),
            el(Some("CurrentStageName"), "Final", &["FloatingElement"]),
            el(Some("CurrentStageName"), "League Phase", &[]),
        ];
        assert!(super::knockout_stage_label(&texts).is_none());
        assert!(super::knockout_stage_label(&[]).is_none());
        assert!(super::knockout_stage_label(&[el(None, "2–0", &["KnockoutBracket"])]).is_some());
    }

    #[test]
    fn standings_tool_reports_knockout_instead_of_an_unexplained_empty_table() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        use serde_json::{Value, json};

        let mut menu = element(
            "0/menu",
            Some("FloatingElement"),
            "VisualElement",
            None,
            &[],
        );
        menu["children"] = json!(1);
        let nodes = [
            element(
                "0/portal/tab",
                None,
                "SIText",
                Some("Competições"),
                &["SecondaryTabsList"],
            ),
            menu,
            element(
                "0/menu/ucl",
                None,
                "SIText",
                Some("UEFA Champions League"),
                &["FloatingElement"],
            ),
            element(
                "0/site",
                Some("CompetitionSite"),
                "VisualElement",
                None,
                &[],
            ),
            element(
                "0/site/stage",
                Some("CurrentStageName"),
                "SIText",
                Some("Oitavos de final"),
                &[],
            ),
        ];
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let result = match req["op"].as_str().unwrap() {
                "open_tab" => json!({}),
                "game_state" => json!({"open_panels":["PortalScreen","CompetitionSite"]}),
                "ui_find" => find(&nodes, &req),
                "ui_press" => {
                    assert!(matches!(
                        req["path"].as_str(),
                        Some("0/portal/tab" | "0/menu/ucl")
                    ));
                    json!({"pressed":true})
                }
                op => panic!("unexpected bridge op {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = super::standings_read(&json!({"competition":"UEFA Champions League"})).unwrap();
        assert_eq!(reply["tables_count"], 0);
        assert_eq!(reply["tables"], json!([]));
        assert_eq!(reply["stage_type"], "knockout");
        assert_eq!(reply["stage_label"], "Oitavos de final");
        assert!(reply["note"].as_str().unwrap().contains("knockout"));
    }

    #[test]
    fn standings_league_phase_tab_must_be_unique_visible_and_enabled() {
        for label in ["Fase de Liga", "League Phase"] {
            let tab = el(Some("text"), label, &["StageTabs"]);
            let elsewhere = el(None, label, &["News"]);
            assert!(super::league_phase_tab(&[elsewhere]).is_none());
            assert!(super::league_phase_tab(std::slice::from_ref(&tab)).is_some());
            let second = el(Some("text"), label, &["StageTabs"]);
            assert!(super::league_phase_tab(&[tab, second]).is_none());
            let disabled = super::Element {
                enabled: false,
                ..el(None, label, &["StageTabs"])
            };
            let hidden = super::Element {
                shown: false,
                ..el(None, label, &["StageTabs"])
            };
            assert!(super::league_phase_tab(&[disabled, hidden]).is_none());
        }
    }

    #[test]
    fn standings_parser_supports_compact_3_stat_column_table_and_extra_non_numeric_columns() {
        let hdr = |col: usize, text: &str| super::Element {
            path: format!("0/tbl/0/0/{col}/0/0"),
            classes: vec!["table-header-xs".into()],
            ..el(Some("text"), text, &["column-headers"])
        };
        let mut texts = vec![
            hdr(0, "Pos"),
            hdr(1, "Team"),
            hdr(2, "Pld"),
            hdr(3, "Form"),
            hdr(4, "GD"),
            hdr(5, "Pts"),
            super::Element {
                path: "0/tbl/2/0/0/0/1/0/1".into(),
                ..el(Some("Position"), "1", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/2/0/0/1".into(),
                ..el(Some("primary-text"), "Benfica", &["ClubLink"])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/3/0/0".into(),
                ..el(None, "11", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/4/0/0".into(),
                ..el(None, "WWWWW", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/5/0/0".into(),
                ..el(None, "+22", &[])
            },
            super::Element {
                path: "0/tbl/2/0/0/0/6/0/0".into(),
                ..el(None, "33", &[])
            },
        ];
        let tables = super::parse_standings_tables(&texts, &[]);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].2[0]["played"], serde_json::json!("11"));
        assert_eq!(tables[0].2[0]["goal_difference"], serde_json::json!("+22"));
        assert_eq!(tables[0].2[0]["points"], serde_json::json!("33"));
        assert!(tables[0].2[0].get("won").is_none());

        // Drop Form header and cell -> plain 3-stat compact layout still works.
        texts.retain(|e| e.text.as_deref() != Some("Form") && e.text.as_deref() != Some("WWWWW"));
        let compact = super::parse_standings_tables(&texts, &[]);
        assert_eq!(compact[0].2[0]["played"], serde_json::json!("11"));
        assert_eq!(compact[0].2[0]["goal_difference"], serde_json::json!("+22"));
        assert_eq!(compact[0].2[0]["points"], serde_json::json!("33"));
    }

    #[test]
    fn standings_parser_keeps_rows_with_qualification_and_relegation_badges() {
        let el = |path: &str, name: Option<&str>, text: &str, anc: &[&str]| super::Element {
            path: path.into(),
            name: name.map(str::to_string),
            text: Some(text.into()),
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: anc.iter().map(|s| s.to_string()).collect(),
            classes: vec![],
        };
        let hdr = &["column-headers"];
        let texts = vec![
            el("0/tbl/1/0/0", Some("text"), "Pos", hdr),
            el("0/tbl/1/1/0", Some("text"), "Inf", hdr),
            el("0/tbl/1/2/0", Some("text"), "Equipa", hdr),
            el("0/tbl/1/3/0", Some("text"), "J", hdr),
            el("0/tbl/1/4/0", Some("text"), "V", hdr),
            el("0/tbl/1/5/0", Some("text"), "E", hdr),
            el("0/tbl/1/6/0", Some("text"), "D", hdr),
            el("0/tbl/1/7/0", Some("text"), "DG", hdr),
            el("0/tbl/1/8/0", Some("text"), "Pts", hdr),
            // Row 1: Champion badge ("C") between Position and ClubLink
            el("0/tbl/2/0/0/1/0", Some("Position"), "1", &[]),
            el("0/tbl/2/0/1/1/0", Some("LeagueFateShortText"), "C", &[]),
            el(
                "0/tbl/2/0/2/1/0",
                Some("primary-text"),
                "Sporting CP",
                &["ClubLink"],
            ),
            el("0/tbl/2/0/3/0/0", None, "34", &[]),
            el("0/tbl/2/0/4/0/0", None, "27", &[]),
            el("0/tbl/2/0/5/0/0", None, "5", &[]),
            el("0/tbl/2/0/6/0/0", None, "2", &[]),
            el("0/tbl/2/0/7/0/0", None, "55", &[]),
            el("0/tbl/2/0/8/0/0", None, "86", &[]),
            // Row 6: Conference League badge ("UECL")
            el("0/tbl/2/5/0/1/0", Some("Position"), "6", &[]),
            el(
                "0/tbl/2/5/1/1/0",
                Some("LeagueFateCompetitionShortText"),
                "UECL",
                &[],
            ),
            el(
                "0/tbl/2/5/2/1/0",
                Some("primary-text"),
                "Académico de Viseu",
                &["ClubLink"],
            ),
            el("0/tbl/2/5/3/0/0", None, "34", &[]),
            el("0/tbl/2/5/4/0/0", None, "17", &[]),
            el("0/tbl/2/5/5/0/0", None, "3", &[]),
            el("0/tbl/2/5/6/0/0", None, "14", &[]),
            el("0/tbl/2/5/7/0/0", None, "18", &[]),
            el("0/tbl/2/5/8/0/0", None, "54", &[]),
            // Row 7: No badge
            el("0/tbl/2/6/0/1/0", Some("Position"), "7", &[]),
            el(
                "0/tbl/2/6/2/1/0",
                Some("primary-text"),
                "Famalicão",
                &["ClubLink"],
            ),
            el("0/tbl/2/6/3/0/0", None, "34", &[]),
            el("0/tbl/2/6/4/0/0", None, "14", &[]),
            el("0/tbl/2/6/5/0/0", None, "11", &[]),
            el("0/tbl/2/6/6/0/0", None, "9", &[]),
            el("0/tbl/2/6/7/0/0", None, "10", &[]),
            el("0/tbl/2/6/8/0/0", None, "53", &[]),
        ];
        let tables = super::parse_standings_tables(&texts, &[]);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].2.len(), 3);
        assert_eq!(tables[0].2[0]["team"], serde_json::json!("Sporting CP"));
        assert_eq!(tables[0].2[0]["qualification"], serde_json::json!("C"));
        assert_eq!(tables[0].2[0]["points"], serde_json::json!("86"));
        assert_eq!(
            tables[0].2[1]["team"],
            serde_json::json!("Académico de Viseu")
        );
        assert_eq!(tables[0].2[1]["qualification"], serde_json::json!("UECL"));
        assert_eq!(tables[0].2[1]["goal_difference"], serde_json::json!("18"));
        assert_eq!(tables[0].2[1]["points"], serde_json::json!("54"));
        assert_eq!(tables[0].2[2]["team"], serde_json::json!("Famalicão"));
        assert!(tables[0].2[2].get("qualification").is_none());
    }

    #[test]
    fn clause_row_matches_its_own_expanded_toggle_and_parses_multiple_selected_clauses() {
        let base = "0/card/list/0/0";
        let texts = vec![
            super::Element {
                path: format!("{base}/0/1/0/0/1/0"),
                ..el(Some("primary-text"), "Alan Santos", &["FrameLeft"])
            },
            super::Element {
                path: format!("{base}/0/1/0/0/1/1"),
                ..el(None, "Sell On Clause", &["FrameLeft"])
            },
            super::Element {
                path: format!("{base}/2/1/0/0/1/0"),
                ..el(Some("primary-text"), "António Silva", &["FrameLeft"])
            },
            super::Element {
                path: format!("{base}/2/1/0/0/1/1"),
                ..el(None, "4 clauses", &["FrameLeft"])
            },
            super::Element {
                path: "0/card/right/club".into(),
                ..el(Some("primary-text"), "Bournemouth", &["ClubLink"])
            },
            super::Element {
                path: "0/card/right/0/title".into(),
                ..el(Some("clause-title-text"), "Appearance Money", &[])
            },
            super::Element {
                path: "0/card/right/0/amount".into(),
                ..el(Some("amount-text"), "€700K", &[])
            },
            super::Element {
                path: "0/card/right/0/desc".into(),
                ..el(
                    Some("cluase-description-text"),
                    "Benfica will be due €700K after another 3 league appearances.",
                    &[],
                )
            },
            super::Element {
                path: "0/card/right/1/title".into(),
                ..el(Some("clause-title-text"), "Instalments", &[])
            },
            super::Element {
                path: "0/card/right/1/amount".into(),
                ..el(Some("amount-text"), "€4.36M (12-Monthly)", &[])
            },
            super::Element {
                path: "0/card/right/1/desc".into(),
                ..el(
                    Some("cluase-description-text"),
                    "Bournemouth owe another €4.36M instalment",
                    &[],
                )
            },
        ];
        let toggles = vec![
            super::Element {
                path: format!("{base}/0/0/0/0"),
                classes: vec!["radio-toggle".into()],
                ..el(None, "", &[])
            },
            super::Element {
                path: format!("{base}/2/0/0/0"),
                classes: vec!["radio-toggle".into()],
                ..el(None, "", &[])
            },
        ];

        let rows = super::parse_clause_rows(&texts);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].0, "António Silva");
        assert_eq!(rows[1].1.as_deref(), Some("4 clauses"));
        assert_eq!(
            super::row_toggle(rows[1].2, &toggles).map(|t| t.path.as_str()),
            Some("0/card/list/0/0/2/0/0/0")
        );

        let selected = super::parse_selected_clauses(&texts);
        assert_eq!(selected["club"], serde_json::json!("Bournemouth"));
        assert_eq!(selected["title"], serde_json::json!("Appearance Money"));
        assert_eq!(selected["items"].as_array().unwrap().len(), 2);
        assert_eq!(
            selected["items"][1]["title"],
            serde_json::json!("Instalments")
        );
    }

    #[test]
    fn responsibilities_parser_carries_group_across_scrolled_viewports() {
        let texts = vec![
            (
                Some("RespNameText".into()),
                "Negociar a venda de jogadores do Benfica B".into(),
            ),
            (Some("PersonName".into()), "Mário Branco".into()),
            (Some("text".into()), "Assumir controlo".into()),
            (Some("ResponsibilityGroupName".into()), "Contratos".into()),
            (
                Some("RespNameText".into()),
                "Negociar os contratos dos jogadores do Benfica Sub-23s".into(),
            ),
            (Some("PersonName".into()), "Simão Sabrosa".into()),
        ];
        let (rows, last_group) = super::parse_responsibilities_with_group(
            &texts,
            Some("Gerir novas propostas (B)".into()),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0]["group"],
            serde_json::json!("Gerir novas propostas (B)")
        );
        assert_eq!(
            rows[0]["responsibility"],
            serde_json::json!("Negociar a venda de jogadores do Benfica B")
        );
        assert_eq!(rows[1]["group"], serde_json::json!("Contratos"));
        assert_eq!(last_group.as_deref(), Some("Contratos"));
    }

    #[test]
    fn friendly_club_name_strips_fee_suffix_and_agenda_includes_english_label() {
        assert_eq!(
            super::friendly_club_name("AD Almada 2015 (€31.95K)"),
            "AD Almada 2015"
        );
        assert_eq!(
            super::friendly_club_name("Atlético CP B (32,02m €)"),
            "Atlético CP B"
        );
        assert_eq!(
            super::friendly_club_name("Benfica Under 19s"),
            "Benfica Under 19s"
        );
        assert_eq!(
            super::friendly_club_name("FC Example (B)"),
            "FC Example (B)"
        );
        assert!(super::AGENDA_LABELS.contains(&"Fixture Schedule"));
    }

    #[test]
    fn new_club_handlers_validate_arguments_before_bridge() {
        assert_eq!(
            super::friendly_cancel(&json!({})).unwrap_err().code,
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            super::discipline_manage(&json!({ "mode": "bogus" }))
                .unwrap_err()
                .code,
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            super::discipline_manage(&json!({ "mode": "code_of_conduct", "action": "bogus" }))
                .unwrap_err()
                .code,
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            super::discipline_manage(&json!({ "mode": "code_of_conduct", "action": "set" }))
                .unwrap_err()
                .code,
            crate::reply::Code::InvalidArgument
        );
        assert_eq!(
            super::discipline_manage(&json!({ "mode": "sanction" }))
                .unwrap_err()
                .code,
            crate::reply::Code::InvalidArgument
        );
    }

    #[test]
    fn fixture_date_matches_iso_and_localized_variants() {
        let texts = vec!["15/07/2026".to_string(), "Almada".to_string()];
        assert!(super::pending_actions::fixture_date_matches(
            &texts,
            "2026-07-15"
        ));
        assert!(super::pending_actions::fixture_date_matches(
            &texts, "15/07"
        ));
        assert!(!super::pending_actions::fixture_date_matches(
            &texts,
            "2026-07-20"
        ));
    }

    #[test]
    fn friendly_cancel_dry_run_confirmed_and_non_friendly_refusal_via_mock_bridge() {
        use std::sync::{Arc, Mutex};

        use serde_json::Value;

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        #[derive(Default)]
        struct State {
            pressed: Vec<String>,
            modal_open: bool,
            friendly_cancelled: bool,
            selected: Option<String>,
        }

        let state = Arc::new(Mutex::new(State::default()));
        let srv_state = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap();
            let mut st = srv_state.lock().unwrap();
            let result = match op {
                "game_state" => {
                    let mut panels = vec![super::CALENDAR_FIXTURES_TAB];
                    if st.modal_open {
                        panels.push(super::MODAL_DIALOG);
                    }
                    json!({ "open_panels": panels })
                }
                "ui_set_value" => {
                    let v = req["value"].as_f64().unwrap_or(0.0);
                    json!({ "value": v, "max": 0.0 })
                }
                "ui_find" => {
                    let name = req.get("name").and_then(Value::as_str);
                    let kind = req.get("type").and_then(Value::as_str);
                    let under = req.get("under").and_then(Value::as_str).unwrap_or("");
                    let mut matches = Vec::new();
                    if name == Some(super::CALENDAR_FIXTURES_TAB) {
                        matches.push(json!({
                            "path": "0/cal",
                            "name": super::CALENDAR_FIXTURES_TAB,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some(super::MODAL_DIALOG) && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal",
                            "name": super::MODAL_DIALOG,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/modal" && kind == Some("SIText") && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal/title",
                            "name": "dialog-title",
                            "text": "Cancelar Amigável",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/modal/desc",
                            "name": "dialog-description",
                            "text": "Cancelar o amigável contra Almada?",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/modal/confirm",
                            "name": "label",
                            "text": "Confirmar",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/cal" && kind == Some("SIScrollView") {
                        matches.push(json!({
                            "path": "0/cal/scroll",
                            "name": "list",
                            "shown": true,
                            "enabled": true,
                            "classes": ["virtualised-list__scroll-view"],
                        }));
                    } else if under == "0/cal" && name == Some("SelectionCell") {
                        if !st.friendly_cancelled {
                            matches.push(json!({
                                "path": "0/cal/scroll/0/0",
                                "name": "SelectionCell",
                                "shown": true,
                                "enabled": true,
                            }));
                        }
                        matches.push(json!({
                            "path": "0/cal/scroll/0/1",
                            "name": "SelectionCell",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/cal" && kind == Some("Toggle") {
                        for row in ["0/cal/scroll/0/0", "0/cal/scroll/0/1"] {
                            if row == "0/cal/scroll/0/0" && st.friendly_cancelled {
                                continue;
                            }
                            let on = st.selected.as_deref() == Some(row);
                            matches.push(json!({
                                "path": format!("{row}/radio"),
                                "type": "Toggle",
                                "value": if on { "true" } else { "false" },
                                "shown": true,
                                "enabled": true,
                            }));
                        }
                    } else if under == "0/cal" && kind == Some("SIText") {
                        if !st.friendly_cancelled {
                            matches.push(json!({
                                "path": "0/cal/scroll/0/0/date",
                                "name": "text",
                                "text": "15/07/2026",
                                "shown": true,
                                "enabled": true,
                            }));
                            matches.push(json!({
                                "path": "0/cal/scroll/0/0/opp",
                                "name": "primary-text",
                                "text": "AD Almada",
                                "shown": true,
                                "enabled": true,
                                "ancestors": ["ClubLink"],
                            }));
                        }
                        matches.push(json!({
                            "path": "0/cal/scroll/0/1/date",
                            "name": "text",
                            "text": "10/08/2026",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/cal/scroll/0/1/opp",
                            "name": "primary-text",
                            "text": "FC Porto",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["ClubLink"],
                        }));
                    } else if kind == Some("SIButton")
                        && !st.friendly_cancelled
                        && (under == "0/cal/scroll/0/0" || under == "0/cal")
                    {
                        matches.push(json!({
                            "path": "0/cal/scroll/0/0/cancel",
                            "name": "icon-button",
                            "shown": true,
                            "enabled": true,
                        }));
                    }
                    json!({ "matches": matches })
                }
                "ui_bindings" => {
                    let items: Vec<Value> = req["paths"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|path| {
                            let events = if path == "0/cal/scroll/0/0/cancel" {
                                json!([{
                                    "type": "EventToPluginContext",
                                    "event_name": "EventFmxCancelFriendly"
                                }])
                            } else {
                                json!([])
                            };
                            json!({ "path": path, "events": events })
                        })
                        .collect();
                    json!({ "items": items })
                }
                "ui_press" => {
                    let path = req["path"].as_str().unwrap_or("").to_string();
                    st.pressed.push(path.clone());
                    if path.starts_with("0/cal/scroll/0/") && !path.ends_with("/cancel") {
                        st.selected = Some(path.clone());
                    }
                    if path == "0/cal/scroll/0/0/cancel" {
                        st.modal_open = true;
                    } else if path == "0/modal/confirm" {
                        st.modal_open = false;
                        st.friendly_cancelled = true;
                    }
                    json!({ "via": "SIButton.Invoke" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Dry-run on cancellable friendly: presses nothing.
        let preview = super::friendly_cancel(&json!({
            "opponent": "AD Almada",
            "date": "2026-07-15",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(preview["cancelled"], json!(false));
        assert_eq!(preview["confirmed"], json!(false));
        assert_eq!(preview["opponent"], json!("AD Almada"));
        assert_eq!(preview["date"], json!("15/07/2026"));
        assert_eq!(preview["cancel_enabled"], json!(true));
        assert!(state.lock().unwrap().pressed.is_empty());

        // 2. Confirmed cancel: presses EventFmxCancelFriendly, accepts modal, verifies removal.
        let done = super::friendly_cancel(&json!({
            "opponent": "AD Almada",
            "date": "2026-07-15",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(done["cancelled"], json!(true));
        assert_eq!(done["confirmed"], json!(true));
        assert_eq!(done["dialog_confirmed"], json!(true));
        assert_eq!(
            state.lock().unwrap().pressed,
            vec![
                "0/cal/scroll/0/0/cancel".to_string(),
                "0/modal/confirm".to_string(),
            ]
        );

        // 3. Competitive fixture (FC Porto): selected through its own cell, then no
        //    CancelFriendly button -> PreconditionFailed.
        let err = super::friendly_cancel(&json!({
            "opponent": "FC Porto",
            "confirm": true,
        }))
        .unwrap_err();
        assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
        assert_eq!(
            state.lock().unwrap().pressed.last().map(String::as_str),
            Some("0/cal/scroll/0/1")
        );
    }

    /// The Portuguese fixture list of live 2026-12-09: Aris Salonica (26 Jul, selected) and
    /// Tondela (29 Jul), each in its own row with a `SelectionCell` beside the texts, and one
    /// Cancel Friendly button in the toolbar that cancels whichever row is selected. A press on
    /// a text fails as the game does ("no game control"). `cell_works: false` makes the cell
    /// press leave the selection where it was; `with_cells: false` leaves the rows without one.
    mod friendly_cancel_toolbar {
        use std::sync::{Arc, Mutex};

        use serde_json::{Value, json};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        pub(super) const ROWS: [(&str, &str); 2] = [
            ("Aris Salonica", "Dom 26 Jul 2026"),
            ("Tondela", "Qua 29 Jul 2026"),
        ];
        pub(super) const CANCEL: &str = "0/cal/toolbar/cancel";

        #[derive(Default)]
        pub(super) struct State {
            pub(super) fixtures: Vec<&'static str>,
            pub(super) selected: Option<&'static str>,
            pub(super) modal_open: bool,
            pub(super) pressed: Vec<String>,
        }

        fn row_of(fixtures: &[&str], club: &str) -> Option<String> {
            fixtures
                .iter()
                .position(|f| *f == club)
                .map(|i| format!("0/cal/scroll/0/{i}"))
        }

        pub(super) fn start(
            cell_works: bool,
            with_cells: bool,
        ) -> (ScriptedServer, BridgeEnv, Arc<Mutex<State>>) {
            let state = Arc::new(Mutex::new(State {
                fixtures: ROWS.iter().map(|(club, _)| *club).collect(),
                selected: Some("Aris Salonica"),
                ..State::default()
            }));
            let srv = state.clone();
            let server = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let mut st = srv.lock().unwrap();
                let name = req.get("name").and_then(Value::as_str);
                let kind = req.get("type").and_then(Value::as_str);
                let under = req.get("under").and_then(Value::as_str).unwrap_or("");
                let reply =
                    |result: Value| json!({ "id": id_of(line), "ok": true, "result": result });
                let result = match req["op"].as_str().unwrap() {
                    "game_state" => {
                        let mut panels = vec![super::super::CALENDAR_FIXTURES_TAB];
                        if st.modal_open {
                            panels.push(super::super::MODAL_DIALOG);
                        }
                        json!({ "open_panels": panels })
                    }
                    "ui_set_value" => json!({ "value": 0.0, "max": 0.0 }),
                    "ui_find" => {
                        let mut m = Vec::new();
                        let rows: Vec<(String, &str)> = st
                            .fixtures
                            .iter()
                            .enumerate()
                            .map(|(i, club)| (format!("0/cal/scroll/0/{i}"), *club))
                            .collect();
                        if name == Some(super::super::CALENDAR_FIXTURES_TAB) {
                            m.push(json!({ "path": "0/cal", "name": super::super::CALENDAR_FIXTURES_TAB, "shown": true }));
                        } else if name == Some(super::super::MODAL_DIALOG) && st.modal_open {
                            m.push(json!({ "path": "0/modal", "name": super::super::MODAL_DIALOG, "shown": true }));
                        } else if under == "0/modal" && kind == Some("SIText") && st.modal_open {
                            m.push(json!({ "path": "0/modal/title", "name": "dialog-title", "text": "Cancelar Amigável", "shown": true }));
                            m.push(json!({ "path": "0/modal/confirm", "name": "label", "text": "Confirmar", "shown": true }));
                        } else if under == "0/cal" && kind == Some("SIScrollView") {
                            m.push(json!({ "path": "0/cal/scroll", "shown": true, "classes": ["virtualised-list__scroll-view"] }));
                        } else if under == "0/cal" && kind == Some("SelectionCell") && with_cells {
                            // As in FM 27's StreamedTable: a typed control with no name, so a
                            // `name` query finds nothing.
                            for (row, _) in &rows {
                                m.push(json!({ "path": format!("{row}/sel"), "type": "SelectionCell", "name": null, "shown": true }));
                            }
                        } else if under == "0/cal" && kind == Some("ExpandedToggle") && with_cells {
                            // `UiControl.Find` matches exact type names: a `Toggle` query
                            // does not return these.
                            for (row, club) in &rows {
                                let on = st.selected == Some(*club);
                                m.push(json!({ "path": format!("{row}/sel/radio"), "type": "ExpandedToggle", "value": if on { "true" } else { "false" }, "shown": true }));
                            }
                        } else if under == "0/cal" && kind == Some("SIText") {
                            m.push(json!({ "path": "0/cal/scroll/h", "text": "Julho de 2026", "shown": true }));
                            for (row, club) in &rows {
                                let date = ROWS.iter().find(|(c, _)| c == club).unwrap().1;
                                m.push(json!({ "path": format!("{row}/cells/date/t"), "name": "text", "text": date, "shown": true }));
                                m.push(json!({ "path": format!("{row}/cells/opp/l/t"), "name": "primary-text", "text": club, "shown": true, "ancestors": ["ClubLink"] }));
                            }
                        } else if under == "0/cal" && kind == Some("SIButton") {
                            m.push(json!({ "path": CANCEL, "name": "button", "shown": true, "enabled": st.selected.is_some() }));
                        }
                        json!({ "matches": m })
                    }
                    "ui_bindings" => {
                        let items: Vec<Value> = req["paths"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(|path| {
                                let events = if path == CANCEL {
                                    json!([{ "type": "EventToPluginContext", "event_name": "EventFmxCancelFriendly" }])
                                } else {
                                    json!([])
                                };
                                json!({ "path": path, "events": events })
                            })
                            .collect();
                        json!({ "items": items })
                    }
                    "ui_press" => {
                        let path = req["path"].as_str().unwrap_or("").to_string();
                        st.pressed.push(path.clone());
                        if path == CANCEL {
                            st.modal_open = true;
                        } else if path == "0/modal/confirm" {
                            st.modal_open = false;
                            // The game cancels the selected fixture, whichever it is.
                            if let Some(club) = st.selected.take() {
                                st.fixtures.retain(|f| *f != club);
                            }
                        } else if let Some(row) = path.strip_suffix("/sel") {
                            if cell_works {
                                let fixtures = st.fixtures.clone();
                                st.selected = fixtures
                                    .iter()
                                    .copied()
                                    .find(|f| row_of(&fixtures, f).as_deref() == Some(row));
                            }
                        } else {
                            return json!({
                                "id": id_of(line),
                                "ok": false,
                                "error": format!("InvalidOperationException: no game control (SIButton, SIRadioButton, submittable element) at, above or below {path}"),
                            })
                            .to_string();
                        }
                        json!({ "via": "StreamedListView.SetListSelection" })
                    }
                    other => panic!("unexpected op {other}"),
                };
                reply(result).to_string()
            });
            let env = BridgeEnv::set(server.addr());
            (server, env, state)
        }
    }

    #[test]
    fn friendly_cancel_selects_the_target_row_before_the_toolbar_cancel() {
        let (_server, _env, state) = friendly_cancel_toolbar::start(true, true);

        // Dry run: selects Tondela through its own cell and reads it back; no Cancel press.
        let preview =
            super::friendly_cancel(&json!({ "opponent": "Tondela", "confirm": false })).unwrap();
        assert_eq!(preview["cancelled"], json!(false));
        assert_eq!(preview["cancel_enabled"], json!(true));
        assert_eq!(preview["date"], json!("Qua 29 Jul 2026"));
        {
            let st = state.lock().unwrap();
            assert_eq!(st.pressed, vec!["0/cal/scroll/0/1/sel".to_string()]);
            assert_eq!(st.selected, Some("Tondela"));
            assert_eq!(st.fixtures, vec!["Aris Salonica", "Tondela"]);
        }

        // Apply: Tondela is already selected, so only Cancel and the dialog are pressed, and
        // Tondela, not Aris Salonica, is the fixture gone.
        let done =
            super::friendly_cancel(&json!({ "opponent": "Tondela", "confirm": true })).unwrap();
        assert_eq!(done["cancelled"], json!(true));
        assert_eq!(done["opponent"], json!("Tondela"));
        let st = state.lock().unwrap();
        assert_eq!(
            st.pressed[1..],
            [
                friendly_cancel_toolbar::CANCEL.to_string(),
                "0/modal/confirm".to_string()
            ]
        );
        assert_eq!(st.fixtures, vec!["Aris Salonica"]);
    }

    #[test]
    fn friendly_cancel_refuses_when_the_target_row_does_not_read_selected() {
        // Live 2026-12-09: the press left Aris Salonica selected and Cancel cancelled it. Now
        // the read-back of the selection fails first, and Cancel is never pressed.
        let (_server, _env, state) = friendly_cancel_toolbar::start(false, true);
        for confirm in [false, true] {
            let err = super::friendly_cancel(&json!({ "opponent": "Tondela", "confirm": confirm }))
                .unwrap_err();
            assert_eq!(err.code, crate::reply::Code::NotConfirmed);
            assert!(
                err.message.contains("Cancel Friendly was not pressed"),
                "{}",
                err.message
            );
        }
        let st = state.lock().unwrap();
        assert!(
            !st.pressed
                .iter()
                .any(|p| p == friendly_cancel_toolbar::CANCEL)
        );
        assert!(st.pressed.iter().all(|p| p == "0/cal/scroll/0/1/sel"));
        assert_eq!(st.selected, Some("Aris Salonica"));
        assert_eq!(st.fixtures, vec!["Aris Salonica", "Tondela"]);
    }

    #[test]
    fn friendly_cancel_refuses_a_row_without_a_selection_control() {
        // No SelectionCell: the opponent's text is never pressed (live: a raw "no game control"
        // error) and Cancel never acts on the row selected before.
        let (_server, _env, state) = friendly_cancel_toolbar::start(true, false);
        let err =
            super::friendly_cancel(&json!({ "opponent": "Tondela", "confirm": true })).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::NotConfirmed);
        let st = state.lock().unwrap();
        assert!(st.pressed.is_empty(), "{:?}", st.pressed);
        assert_eq!(st.fixtures, vec!["Aris Salonica", "Tondela"]);
    }

    #[test]
    fn fixture_rows_are_the_container_of_one_selection_cell() {
        use super::pending_actions::{fixture_row_cell, fixture_row_selected};
        use crate::game::ui::Element;

        let el = |path: &str, value: Option<&str>| {
            Element::parse(&json!({ "path": path, "value": value, "shown": true }))
        };
        let cells = vec![el("L/0/sel", None), el("L/1/sel", None)];
        let (cell, row) = fixture_row_cell(&cells, &el("L/1/cells/opp/t", None)).unwrap();
        assert_eq!((cell.path.as_str(), row.as_str()), ("L/1/sel", "L/1"));
        // Cells laid flat beside the texts: their container is the list, not a row.
        let flat = vec![el("L/sel0", None), el("L/sel1", None)];
        assert!(fixture_row_cell(&flat, &el("L/opp1", None)).is_none());
        let radios = vec![
            el("L/0/sel/r", Some("true")),
            el("L/1/sel/r", Some("false")),
        ];
        assert_eq!(fixture_row_selected(&cells[0], &radios), Some(true));
        assert_eq!(fixture_row_selected(&cells[1], &radios), Some(false));
        assert_eq!(fixture_row_selected(&cells[1], &[]), None);
    }

    #[test]
    fn discipline_manage_code_of_conduct_and_sanction_via_mock_bridge() {
        use std::sync::{Arc, Mutex};

        use serde_json::Value;

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        #[derive(Default)]
        struct State {
            fine_weeks: u32,
            on_report: bool,
            menu_depth: usize,
            modal_open: bool,
            sanction_pressed: Option<String>,
        }

        let state = Arc::new(Mutex::new(State {
            fine_weeks: 1,
            ..State::default()
        }));
        let srv_state = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap();
            let mut st = srv_state.lock().unwrap();
            let result = match op {
                "open_tab" => {
                    st.on_report = false;
                    st.menu_depth = 0;
                    json!({ "ok": true })
                }
                "ui_follow_link" => {
                    st.on_report = true;
                    st.menu_depth = 0;
                    json!({ "ok": true })
                }
                "game_state" => {
                    let mut panels = vec![super::DISCIPLINE_TOOL, super::SQUAD_SCREEN];
                    if st.on_report {
                        panels.push(super::PLAYER_REPORT);
                    }
                    if st.modal_open {
                        panels.push(super::MODAL_DIALOG);
                    }
                    json!({ "open_panels": panels })
                }
                "ui_bindings" => {
                    let subtabs = if req.get("subtabs").and_then(Value::as_bool) == Some(true) {
                        json!([
                            {
                                "parent": "Dados Pessoais",
                                "is_valid": true,
                                "action": "WarnPlayerConduct",
                                "items": [{ "Text": "Avisar sobre comportamento" }]
                            },
                            {
                                "parent": "Dados Pessoais",
                                "is_valid": true,
                                "action": "PersonDisciplinePlayer",
                                "items": [{ "Text": "Disciplinar Jogador" }]
                            }
                        ])
                    } else {
                        json!([])
                    };
                    let items: Vec<Value> = req
                        .get("paths")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|path| {
                            let events = match path {
                                "0/disc/rows/0/inc" => json!([{
                                    "type": "EventToPluginContext",
                                    "event_name": "EventFmxCodeOfConductIncrementFine"
                                }]),
                                "0/disc/rows/0/dec" => json!([{
                                    "type": "EventToPluginContext",
                                    "event_name": "EventFmxCodeOfConductDecrementFine"
                                }]),
                                _ => json!([]),
                            };
                            json!({ "path": path, "events": events })
                        })
                        .collect();
                    json!({ "items": items, "subtabs": subtabs })
                }
                "ui_find" => {
                    let name = req.get("name").and_then(Value::as_str);
                    let kind = req.get("type").and_then(Value::as_str);
                    let under = req.get("under").and_then(Value::as_str).unwrap_or("");
                    let mut matches = Vec::new();
                    if name == Some(super::DISCIPLINE_TOOL) {
                        matches.push(json!({
                            "path": "0/disc",
                            "name": super::DISCIPLINE_TOOL,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/disc" && kind == Some("SIButton") {
                        matches.push(json!({
                            "path": "0/disc/tabs/coc",
                            "name": "tab-btn",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["CodeOfConductTab"],
                        }));
                        matches.push(json!({
                            "path": "0/disc/rows/0/inc",
                            "name": "inc-btn",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/disc/rows/0/dec",
                            "name": "dec-btn",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/disc" && kind == Some("SIText") {
                        matches.push(json!({
                            "path": "0/disc/rows/0/offence",
                            "name": "text",
                            "text": "Cartão vermelho directo",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/disc/rows/0/fine",
                            "name": "text",
                            "text": format!("{} semana(s) de salário", st.fine_weeks),
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some("primary-text") && !st.on_report {
                        matches.push(json!({
                            "path": "0/squad/row0/name",
                            "name": "primary-text",
                            "text": "<link=\"0\">Nicolás Otamendi</link>",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["player-name-button-template"],
                        }));
                    } else if kind == Some("SIText") && under.is_empty() && st.on_report {
                        matches.push(json!({
                            "path": "0/pr/tabs/dp",
                            "name": "text",
                            "text": "Dados Pessoais",
                            "shown": true,
                            "enabled": true,
                            "ancestors": [super::SECONDARY_TABS],
                        }));
                    } else if name == Some(super::MENU) && st.menu_depth > 0 {
                        matches.push(json!({
                            "path": "0/menu",
                            "name": super::MENU,
                            "shown": true,
                            "enabled": true,
                            "children": st.menu_depth,
                        }));
                    } else if kind == Some("DropdownRow") && under == "0/menu/0" {
                        matches.push(json!({
                            "path": "0/menu/0/warn",
                            "name": "DropdownRow",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/menu/0/disc",
                            "name": "DropdownRow",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("SIText") && under == "0/menu/0/warn" {
                        matches.push(json!({
                            "path": "0/menu/0/warn/lbl",
                            "name": "text",
                            "text": "Avisar sobre comportamento",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("SIText") && under == "0/menu/0/disc" {
                        matches.push(json!({
                            "path": "0/menu/0/disc/lbl",
                            "name": "text",
                            "text": "Disciplinar Jogador",
                            "shown": true,
                            "enabled": false,
                        }));
                    } else if name == Some(super::MODAL_DIALOG) && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal",
                            "name": super::MODAL_DIALOG,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/modal" && kind == Some("SIText") && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal/title",
                            "name": "dialog-title",
                            "text": "Código de Conduta",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/modal/confirm",
                            "name": "label",
                            "text": "Confirmar",
                            "shown": true,
                            "enabled": true,
                        }));
                    }
                    json!({ "matches": matches })
                }
                "ui_press" | "ui_hover" => {
                    let path = req["path"].as_str().unwrap_or("");
                    match path {
                        "0/squad/row0/name" => {
                            st.on_report = true;
                            st.menu_depth = 0;
                        }
                        "0/disc/rows/0/inc" => {
                            st.fine_weeks += 1;
                            st.modal_open = true;
                        }
                        "0/pr/tabs/dp" => {
                            st.menu_depth = if st.menu_depth == 0 { 1 } else { 0 };
                        }
                        "0/menu/0/warn/lbl" => {
                            st.sanction_pressed = Some(path.to_string());
                            st.menu_depth = 0;
                            st.modal_open = true;
                        }
                        "0/modal/confirm" => {
                            st.modal_open = false;
                        }
                        _ => {}
                    }
                    json!({ "via": "SIButton.Invoke" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Code of Conduct dry-run lists lines & discovered controls without changing fine.
        let coc_preview = super::discipline_manage(&json!({
            "mode": "code_of_conduct",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(coc_preview["changed"], json!(false));
        assert_eq!(coc_preview["controls_count"], json!(1));
        assert_eq!(coc_preview["controls"][0]["can_increment"], json!(true));
        assert_eq!(state.lock().unwrap().fine_weeks, 1);

        // 2. Code of Conduct confirmed increment updates fine and verifies read-back.
        let coc_done = super::discipline_manage(&json!({
            "mode": "code_of_conduct",
            "offence": "Cartão vermelho",
            "action": "increment",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(coc_done["changed"], json!(true));
        assert_eq!(coc_done["confirmed"], json!(true));
        assert_eq!(coc_done["dialog_confirmed"], json!(true));
        assert_eq!(state.lock().unwrap().fine_weeks, 2);
        assert_ne!(coc_done["before"], coc_done["after"]);

        // 3. Sanction dry-run lists available/enabled actions without executing.
        let sanc_preview = super::discipline_manage(&json!({
            "mode": "sanction",
            "player": "Nicolás Otamendi",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(sanc_preview["applied"], json!(false));
        assert_eq!(sanc_preview["changed"], json!(false));
        assert_eq!(
            sanc_preview["available_actions"].as_array().unwrap().len(),
            2
        );
        assert!(state.lock().unwrap().sanction_pressed.is_none());

        // 4. Sanction confirmed executes WarnPlayerConduct and confirms modal.
        let sanc_done = super::discipline_manage(&json!({
            "mode": "sanction",
            "player": "Nicolás Otamendi",
            "sanction": "warn_conduct",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(sanc_done["applied"], json!(true));
        assert_eq!(sanc_done["changed"], json!(true));
        assert_eq!(sanc_done["action_id"], json!("WarnPlayerConduct"));
        assert_eq!(sanc_done["dialog_confirmed"], json!(true));
        assert_eq!(
            state.lock().unwrap().sanction_pressed.as_deref(),
            Some("0/menu/0/warn/lbl")
        );
    }

    #[test]
    fn medical_manage_validates_arguments() {
        let missing_player = super::medical_manage(&json!({})).unwrap_err();
        assert_eq!(missing_player.code, crate::reply::Code::InvalidArgument);

        let blank_player = super::medical_manage(&json!({ "player": "   " })).unwrap_err();
        assert_eq!(blank_player.code, crate::reply::Code::InvalidArgument);

        let bad_action = super::medical_manage(&json!({
            "player": "António Silva",
            "action": "send_to_specialist",
        }))
        .unwrap_err();
        assert_eq!(bad_action.code, crate::reply::Code::InvalidArgument);

        let non_str_action = super::medical_manage(&json!({
            "player": "António Silva",
            "action": 42,
        }))
        .unwrap_err();
        assert_eq!(non_str_action.code, crate::reply::Code::InvalidArgument);

        let bad_choice_empty = super::medical_manage(&json!({
            "player": "António Silva",
            "action": "rest_training",
            "choice": "   ",
        }))
        .unwrap_err();
        assert_eq!(bad_choice_empty.code, crate::reply::Code::InvalidArgument);

        let bad_choice_neg = super::medical_manage(&json!({
            "player": "António Silva",
            "action": "rest_training",
            "choice": -1,
        }))
        .unwrap_err();
        assert_eq!(bad_choice_neg.code, crate::reply::Code::InvalidArgument);
    }

    #[test]
    fn medical_action_id_resolution_prefers_binding_and_avoids_rest_collisions() {
        let bindings = json!({
            "subtabs": [
                {
                    "parent": "Entwicklung",
                    "is_valid": true,
                    "action": "PersonRestTrainingSchedule",
                    "items": [{ "Text": "Ruhe" }]
                },
                {
                    "parent": "Berichte",
                    "is_valid": true,
                    "action": "PersonRequestInjuryRiskUpdate",
                    "items": [{ "Text": "Verletzungsrisiko anfragen" }]
                },
                {
                    "parent": "Entwicklung",
                    "is_valid": false,
                    "action": "PersonCancelRestTrainingSchedule",
                    "items": [{ "Text": "Ruhe abbrechen" }]
                }
            ]
        });

        let rest_bound =
            crate::game::ui::subtab_action_label_from(&bindings, "PersonRestTrainingSchedule");
        assert_eq!(rest_bound.as_deref(), Some("Ruhe"));
        assert!(super::pending_actions::medical_entry_matches(
            "Ruhe",
            rest_bound.as_deref(),
            &["Descansar", "Rest"],
        ));
        assert!(!super::pending_actions::medical_entry_matches(
            "Rest",
            rest_bound.as_deref(),
            &["Descansar", "Rest"],
        ));

        let risk_bound =
            crate::game::ui::subtab_action_label_from(&bindings, "PersonRequestInjuryRiskUpdate");
        assert_eq!(risk_bound.as_deref(), Some("Verletzungsrisiko anfragen"));

        // Invalid subtab entries do not resolve, falling back cleanly to exact bilingual labels.
        let cancel_bound = crate::game::ui::subtab_action_label_from(
            &bindings,
            "PersonCancelRestTrainingSchedule",
        );
        assert!(cancel_bound.is_none());
        assert!(super::pending_actions::medical_entry_matches(
            "Cancel Rest",
            None,
            &["Cancelar Descanso", "Cancel Rest"],
        ));

        // Fallback matching for "Rest" must NOT falsely match "Cancel Rest", "Rest Player", or
        // "Declare Interest".
        assert!(super::pending_actions::medical_entry_matches(
            "Rest",
            None,
            &["Descansar", "Rest"],
        ));
        assert!(!super::pending_actions::medical_entry_matches(
            "Cancel Rest",
            None,
            &["Descansar", "Rest"],
        ));
        assert!(!super::pending_actions::medical_entry_matches(
            "Rest Player",
            None,
            &["Descansar", "Rest"],
        ));
        assert!(!super::pending_actions::medical_entry_matches(
            "Declare Interest",
            None,
            &["Descansar", "Rest"],
        ));
    }

    #[test]
    fn medical_manage_read_dry_run_and_confirmed_via_mock_bridge() {
        use std::sync::{Arc, Mutex};

        use serde_json::Value;

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

        #[derive(Default)]
        struct State {
            on_report: bool,
            active_tab: Option<String>,
            menu_depth: usize,
            modal_open: bool,
            quick_chat_round: usize,
            rest_pressed: Option<String>,
            risk_pressed: bool,
            talk_pressed: bool,
        }

        let state = Arc::new(Mutex::new(State::default()));
        let srv_state = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let op = req["op"].as_str().unwrap();
            let mut st = srv_state.lock().unwrap();
            let result = match op {
                "open_tab" => {
                    st.on_report = false;
                    st.active_tab = None;
                    st.menu_depth = 0;
                    json!({ "ok": true })
                }
                "ui_follow_link" => {
                    st.on_report = true;
                    st.active_tab = None;
                    st.menu_depth = 0;
                    json!({ "ok": true })
                }
                "game_state" => {
                    let mut panels = vec![super::SQUAD_SCREEN];
                    if st.on_report {
                        panels.push(super::PLAYER_REPORT);
                    }
                    if st.modal_open {
                        panels.push(super::MODAL_DIALOG);
                    }
                    if st.quick_chat_round > 0 {
                        panels.push(super::QUICK_CHAT_CARD);
                    }
                    json!({ "open_panels": panels })
                }
                "ui_bindings" => {
                    let subtabs = if req.get("subtabs").and_then(Value::as_bool) == Some(true) {
                        json!([
                            {
                                "parent": "Desenvolvimento",
                                "is_valid": true,
                                "action": "PersonRestTrainingSchedule",
                                "items": [{ "Text": "Descansar" }]
                            },
                            {
                                "parent": "Relatórios",
                                "is_valid": true,
                                "action": "PersonRequestInjuryRiskUpdate",
                                "items": [{ "Text": "Pedir atualização do risco de lesão" }]
                            },
                            {
                                "parent": "Dados Pessoais",
                                "is_valid": true,
                                "action": "TalkToPlayerAboutInjury",
                                "items": [{ "Text": "Falar sobre lesão" }]
                            }
                        ])
                    } else {
                        json!([])
                    };
                    json!({ "items": [], "subtabs": subtabs })
                }
                "ui_find" => {
                    let name = req.get("name").and_then(Value::as_str);
                    let kind = req.get("type").and_then(Value::as_str);
                    let under = req.get("under").and_then(Value::as_str).unwrap_or("");
                    let mut matches = Vec::new();
                    if name == Some("primary-text") && !st.on_report {
                        matches.push(json!({
                            "path": "0/squad/row0/name",
                            "name": "primary-text",
                            "text": "<link=\"0\">Fredrik Aursnes</link>",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["player-name-button-template"],
                        }));
                    } else if kind == Some("SIText") && under.is_empty() && st.on_report {
                        for (path, text) in [
                            ("0/pr/tabs/dev", "Desenvolvimento"),
                            ("0/pr/tabs/rep", "Relatórios"),
                            ("0/pr/tabs/dp", "Dados Pessoais"),
                        ] {
                            matches.push(json!({
                                "path": path,
                                "name": "text",
                                "text": text,
                                "shown": true,
                                "enabled": true,
                                "ancestors": [super::SECONDARY_TABS],
                            }));
                        }
                    } else if name == Some(super::MENU) && st.menu_depth > 0 {
                        matches.push(json!({
                            "path": "0/menu",
                            "name": super::MENU,
                            "shown": true,
                            "enabled": true,
                            "children": st.menu_depth,
                        }));
                    } else if kind == Some("DropdownRow") && under == "0/menu/0" {
                        match st.active_tab.as_deref() {
                            Some("dev") => {
                                matches.push(json!({
                                    "path": "0/menu/0/treino",
                                    "name": "DropdownRow",
                                    "shown": true,
                                    "enabled": true,
                                }));
                            }
                            Some("rep") => {
                                matches.push(json!({
                                    "path": "0/menu/0/risk",
                                    "name": "DropdownRow",
                                    "shown": true,
                                    "enabled": true,
                                }));
                            }
                            Some("dp") => {
                                matches.push(json!({
                                    "path": "0/menu/0/talk",
                                    "name": "DropdownRow",
                                    "shown": true,
                                    "enabled": true,
                                }));
                            }
                            _ => {}
                        }
                    } else if kind == Some("SIText") && under == "0/menu/0/treino" {
                        matches.push(json!({
                            "path": "0/menu/0/treino/lbl",
                            "name": "text",
                            "text": "Treino",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some(super::CHILD_DROPDOWN) && under == "0/menu/0/treino" {
                        matches.push(json!({
                            "path": "0/menu/0/treino/child",
                            "name": super::CHILD_DROPDOWN,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("DropdownRow")
                        && under == "0/menu/1"
                        && st.active_tab.as_deref() == Some("dev")
                        && st.menu_depth >= 2
                    {
                        matches.push(json!({
                            "path": "0/menu/1/rest",
                            "name": "DropdownRow",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("SIText") && under == "0/menu/1/rest" {
                        matches.push(json!({
                            "path": "0/menu/1/rest/lbl",
                            "name": "text",
                            "text": "Descansar",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some(super::CHILD_DROPDOWN) && under == "0/menu/1/rest" {
                        matches.push(json!({
                            "path": "0/menu/1/rest/child",
                            "name": super::CHILD_DROPDOWN,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("DropdownRow")
                        && under == "0/menu/2"
                        && st.active_tab.as_deref() == Some("dev")
                        && st.menu_depth >= 3
                    {
                        for (idx, _) in ["1 Dia", "1 Semana", "2 Semanas"].iter().enumerate() {
                            matches.push(json!({
                                "path": format!("0/menu/2/opt{idx}"),
                                "name": "DropdownRow",
                                "shown": true,
                                "enabled": true,
                            }));
                        }
                    } else if kind == Some("SIText") && under.starts_with("0/menu/2/opt") {
                        let text = match under {
                            "0/menu/2/opt0" => "1 Dia",
                            "0/menu/2/opt1" => "1 Semana",
                            _ => "2 Semanas",
                        };
                        matches.push(json!({
                            "path": format!("{under}/lbl"),
                            "name": "text",
                            "text": text,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("SIText") && under == "0/menu/0/risk" {
                        matches.push(json!({
                            "path": "0/menu/0/risk/lbl",
                            "name": "text",
                            "text": "Pedir atualização do risco de lesão",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if kind == Some("SIText") && under == "0/menu/0/talk" {
                        matches.push(json!({
                            "path": "0/menu/0/talk/lbl",
                            "name": "text",
                            "text": "Falar sobre lesão",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some(super::MODAL_DIALOG) && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal",
                            "name": super::MODAL_DIALOG,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/modal" && kind == Some("SIText") && st.modal_open {
                        matches.push(json!({
                            "path": "0/modal/title",
                            "name": "dialog-title",
                            "text": "Descansar jogador",
                            "shown": true,
                            "enabled": true,
                        }));
                        matches.push(json!({
                            "path": "0/modal/confirm",
                            "name": "label",
                            "text": "Confirmar",
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if name == Some(super::QUICK_CHAT_CARD) && st.quick_chat_round > 0 {
                        matches.push(json!({
                            "path": "0/qc",
                            "name": super::QUICK_CHAT_CARD,
                            "shown": true,
                            "enabled": true,
                        }));
                    } else if under == "0/qc" && kind == Some("SIText") && st.quick_chat_round == 1
                    {
                        matches.push(json!({
                            "path": "0/qc/body",
                            "name": "text",
                            "text": "Calmo",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["BodyLanguage"],
                        }));
                        matches.push(json!({
                            "path": "0/qc/bubble",
                            "name": "text",
                            "text": "Como te sentes com a recuperação?",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["NPCBubbleFrame"],
                        }));
                        matches.push(json!({
                            "path": "0/qc/ans0",
                            "name": "text",
                            "text": "Não te apresses a voltar.",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["SpeakToMeetingAnswerActionButton"],
                        }));
                    } else if under == "0/qc" && kind == Some("SIText") && st.quick_chat_round == 2
                    {
                        matches.push(json!({
                            "path": "0/qc/bubble2",
                            "name": "text",
                            "text": "Obrigado mister.",
                            "shown": true,
                            "enabled": true,
                            "ancestors": ["NPCBubbleFrame"],
                        }));
                        matches.push(json!({
                            "path": "0/qc/exit",
                            "name": "text",
                            "text": "Terminar conversa",
                            "shown": true,
                            "enabled": true,
                            "ancestors": [super::QUICK_CHAT_EXIT, "StandardButton"],
                        }));
                    }
                    json!({ "matches": matches })
                }
                "ui_press" | "ui_hover" => {
                    let path = req["path"].as_str().unwrap_or("");
                    match path {
                        "0/squad/row0/name" => {
                            st.on_report = true;
                            st.active_tab = None;
                            st.menu_depth = 0;
                        }
                        "0/pr/tabs/dev" => {
                            if st.active_tab.as_deref() == Some("dev") && st.menu_depth > 0 {
                                st.menu_depth = 0;
                                st.active_tab = None;
                            } else {
                                st.active_tab = Some("dev".into());
                                st.menu_depth = 1;
                            }
                        }
                        "0/pr/tabs/rep" => {
                            if st.active_tab.as_deref() == Some("rep") && st.menu_depth > 0 {
                                st.menu_depth = 0;
                                st.active_tab = None;
                            } else {
                                st.active_tab = Some("rep".into());
                                st.menu_depth = 1;
                            }
                        }
                        "0/pr/tabs/dp" => {
                            if st.active_tab.as_deref() == Some("dp") && st.menu_depth > 0 {
                                st.menu_depth = 0;
                                st.active_tab = None;
                            } else {
                                st.active_tab = Some("dp".into());
                                st.menu_depth = 1;
                            }
                        }
                        "0/menu/0/treino/child" => {
                            st.menu_depth = 2;
                        }
                        "0/menu/1/rest/child" => {
                            st.menu_depth = 3;
                        }
                        "0/menu/2/opt0/lbl" | "0/menu/2/opt1/lbl" | "0/menu/2/opt2/lbl" => {
                            st.rest_pressed = Some(path.to_string());
                            st.menu_depth = 0;
                            st.active_tab = None;
                            st.modal_open = true;
                        }
                        "0/menu/0/risk/lbl" => {
                            st.risk_pressed = true;
                            st.menu_depth = 0;
                            st.active_tab = None;
                            st.modal_open = true;
                        }
                        "0/menu/0/talk/lbl" => {
                            st.talk_pressed = true;
                            st.menu_depth = 0;
                            st.active_tab = None;
                            st.quick_chat_round = 1;
                        }
                        "0/modal/confirm" => {
                            st.modal_open = false;
                        }
                        "0/qc/ans0" => {
                            st.quick_chat_round = 2;
                        }
                        "0/qc/exit" => {
                            st.quick_chat_round = 0;
                        }
                        _ => {}
                    }
                    json!({ "via": "SIButton.Invoke" })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Default action="read" inspects all available medical/rest actions without mutating.
        let read = super::medical_manage(&json!({
            "player": "Fredrik Aursnes",
        }))
        .unwrap();
        assert_eq!(read["action"], json!("read"));
        assert_eq!(read["changed"], json!(false));
        assert_eq!(read["confirmed"], json!(false));
        assert_eq!(read["available_count"], json!(3));
        assert!(
            read["note"]
                .as_str()
                .unwrap()
                .contains("game_inbox_respond")
        );
        let rest_item = read["available_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["action"] == json!("rest_training"))
            .unwrap();
        assert_eq!(
            rest_item["submenu_options"],
            json!(["1 Dia", "1 Semana", "2 Semanas"])
        );
        assert_eq!(state.lock().unwrap().menu_depth, 0);
        assert!(state.lock().unwrap().rest_pressed.is_none());

        // 2. Dry-run preview for submenu action lists options and previews choice without mutating.
        let preview = super::medical_manage(&json!({
            "player": "Fredrik Aursnes",
            "action": "rest_training",
            "choice": "1 Semana",
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(preview["changed"], json!(false));
        assert_eq!(preview["confirmed"], json!(false));
        assert_eq!(
            preview["submenu_options"],
            json!(["1 Dia", "1 Semana", "2 Semanas"])
        );
        assert_eq!(preview["selected_preview"], json!("1 Semana"));
        assert_eq!(state.lock().unwrap().menu_depth, 0);
        assert!(state.lock().unwrap().rest_pressed.is_none());

        // 3. Confirmed rest_training without choice rejects cleanly and closes menu.
        let missing_choice = super::medical_manage(&json!({
            "player": "Fredrik Aursnes",
            "action": "rest_training",
            "confirm": true,
        }))
        .unwrap_err();
        assert_eq!(missing_choice.code, crate::reply::Code::InvalidArgument);
        assert_eq!(state.lock().unwrap().menu_depth, 0);

        // 4. Confirmed rest_training selects submenu choice and confirms GenericModalDialog.
        let rested = super::medical_manage(&json!({
            "player": "Fredrik Aursnes",
            "action": "rest_training",
            "choice": 1,
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(rested["changed"], json!(true));
        assert_eq!(rested["confirmed"], json!(true));
        assert_eq!(rested["action_id"], json!("PersonRestTrainingSchedule"));
        assert_eq!(rested["choice"], json!("1 Semana"));
        assert_eq!(rested["dialog_confirmed"], json!(true));
        assert_eq!(
            state.lock().unwrap().rest_pressed.as_deref(),
            Some("0/menu/2/opt1/lbl")
        );

        // 5. Confirmed talk_injury triggers QuickChatDynamicCard and concludes cleanly.
        let talked = super::medical_manage(&json!({
            "player": "Fredrik Aursnes",
            "action": "talk_injury",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(talked["changed"], json!(true));
        assert_eq!(talked["confirmed"], json!(true));
        assert_eq!(talked["action_id"], json!("TalkToPlayerAboutInjury"));
        assert_eq!(talked["quick_chat"]["closed"], json!(true));
        assert!(state.lock().unwrap().talk_pressed);

        // 6. Unavailable action returns PreconditionFailed with inbox note in hint.
        let unavail = super::medical_manage(&json!({
            "player": "Fredrik Aursnes",
            "action": "mls_injury_list",
            "confirm": false,
        }))
        .unwrap_err();
        assert_eq!(unavail.code, crate::reply::Code::PreconditionFailed);
        assert!(unavail.next_step.contains("game_inbox_respond"));
    }

    #[test]
    fn parse_finances_card_extracts_balances_budgets_and_tables() {
        let mk = |name: Option<&str>, text: &str, ancestors: &[&str]| -> Element {
            Element::parse(&json!({
                "path": "0/fin/x",
                "name": name,
                "type": "SIText",
                "text": text,
                "shown": true,
                "enabled": true,
                "ancestors": ancestors,
            }))
        };
        let texts = vec![
            mk(Some("OveralValue"), "1,53M €", &["OverallBalance"]),
            mk(Some("ProjectionsValue"), "-3,68M€", &["Projection"]),
            mk(Some("AvailableValueText"), "0 €", &["Frame1000003019"]),
            mk(
                Some("AvailableValueText"),
                "3,3m € p/s",
                &["tile-states-wage-budget-small"],
            ),
            mk(
                Some("AvailableValueText"),
                "112m €",
                &["AvailableValueFrame"],
            ),
            mk(Some("IncomeValue"), "145m €", &["Income"]),
            mk(Some("Text"), "Receitas de Bilheteira", &["Row"]),
            mk(Some("Text"), "61 318 €", &["Row"]),
            mk(Some("Text"), "42%", &["Row"]),
            mk(Some("Text"), "0%", &["Row"]),
            mk(Some("ExpenditureText"), "Despesa", &["ExpHeader"]),
            mk(Some("ExpenditureValue"), "222m €", &["ExpHeader"]),
            mk(Some("Text"), "Salários de Jogadores", &["Row"]),
            mk(Some("Text"), "81 800 €", &["Row"]),
            mk(Some("Text"), "36%", &["Row"]),
            mk(Some("Text"), "0%", &["Row"]),
        ];
        let parsed = super::parse_finances_card(&texts);
        assert_eq!(parsed["overall_balance"], json!("1,53M €"));
        assert_eq!(parsed["season_projection"], json!("-3,68M€"));
        assert_eq!(parsed["transfer_budget"], json!("0 €"));
        assert_eq!(parsed["wage_budget"], json!("3,3m € p/s"));
        assert_eq!(parsed["scouting_budget"], json!("112m €"));
        assert_eq!(parsed["monthly_income_total"], json!("145m €"));
        assert_eq!(parsed["monthly_expenditure_total"], json!("222m €"));
        assert_eq!(
            parsed["income_breakdown"],
            json!([{
                "detail": "Receitas de Bilheteira",
                "total": "61 318 €",
                "percent_of_total": "42%",
                "last_month_change": "0%",
            }])
        );
        assert_eq!(
            parsed["expenditure_breakdown"],
            json!([{
                "detail": "Salários de Jogadores",
                "total": "81 800 €",
                "percent_of_total": "36%",
                "last_month_change": "0%",
            }])
        );

        // 1920x1080 fullscreen uses `tile-states-*-budget-medium` and puts `Frame1000003019` on
        // both Transfer and Wage tiles; tile-state classes must disambiguate them.
        let medium = vec![
            mk(
                Some("AvailableValueText"),
                "10,93m €",
                &["Frame1000003019", "tile-states-transfer-budget-medium"],
            ),
            mk(
                Some("AvailableValueText"),
                "47,34m €",
                &["AvailableValueFrame", "tile-states-scouting-budget-medium"],
            ),
            mk(
                Some("AvailableValueText"),
                "975 € p/s",
                &["Frame1000003019", "tile-states-wage-budget-medium"],
            ),
        ];
        let parsed_medium = super::parse_finances_card(&medium);
        assert_eq!(parsed_medium["transfer_budget"], json!("10,93m €"));
        assert_eq!(parsed_medium["wage_budget"], json!("975 € p/s"));
        assert_eq!(parsed_medium["scouting_budget"], json!("47,34m €"));
    }

    #[test]
    fn open_squad_player_report_scrolls_playertable_for_offscreen_row() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        let scrolled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen_scroll = std::sync::Arc::clone(&scrolled);
        let opened_report = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen_report = std::sync::Arc::clone(&opened_report);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let result = match req["op"].as_str().unwrap() {
                "open_tab" => json!({"dispatched": true}),
                "game_state" => json!({
                    "phase": "in_game",
                    "open_panels": if seen_report.load(std::sync::atomic::Ordering::SeqCst) {
                        vec![PLAYER_REPORT]
                    } else {
                        vec![SQUAD_SCREEN]
                    }
                }),
                "ui_find" => match (req["name"].as_str(), req["type"].as_str()) {
                    (Some("primary-text"), _) => {
                        if seen_scroll.load(std::sync::atomic::Ordering::SeqCst) {
                            json!({"matches": [{
                                "path": "0/squad/row20/name",
                                "name": "primary-text",
                                "type": "SIText",
                                "text": "<link=\"0\">Paulinho</link>",
                                "shown": true,
                                "enabled": true,
                                "ancestors": ["player-name-button-template", "playertable"]
                            }]})
                        } else {
                            json!({"matches": [{
                                "path": "0/squad/row0/name",
                                "name": "primary-text",
                                "type": "SIText",
                                "text": "<link=\"0\">Luís Silva</link>",
                                "shown": true,
                                "enabled": true,
                                "ancestors": ["player-name-button-template", "playertable"]
                            }]})
                        }
                    }
                    (_, Some("SIScrollView")) => json!({"matches": [{
                        "path": "0/squad/playertable/scroll",
                        "name": "ScrollView",
                        "type": "SIScrollView",
                        "shown": true,
                        "enabled": true,
                        "ancestors": ["playertable"]
                    }]}),
                    _ => json!({"matches": []}),
                },
                "ui_set_value" => {
                    assert_eq!(req["path"], json!("0/squad/playertable/scroll"));
                    seen_scroll.store(true, std::sync::atomic::Ordering::SeqCst);
                    json!({"set": true})
                }
                "ui_press" | "ui_follow_link" => {
                    assert_eq!(req["path"], json!("0/squad/row20/name"));
                    seen_report.store(true, std::sync::atomic::Ordering::SeqCst);
                    json!({"followed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let matched = super::open_squad_player_report("Paulinho").unwrap();
        assert_eq!(matched, "Paulinho");
        assert!(scrolled.load(std::sync::atomic::Ordering::SeqCst));
        assert!(opened_report.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn budget_adjust_scouting_opens_finances_and_probes_clamped_slider() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        let dialog_open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen_open = std::sync::Arc::clone(&dialog_open);
        let slider_val = std::sync::Arc::new(std::sync::Mutex::new(0.0_f64));
        let seen_val = std::sync::Arc::clone(&slider_val);
        let confirmed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen_confirm = std::sync::Arc::clone(&confirmed);

        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let result = match req["op"].as_str().unwrap() {
                "open_tab" | "send_event" => json!({"dispatched": true}),
                "game_state" => json!({
                    "phase": "in_game",
                    "open_panels": if seen_open.load(std::sync::atomic::Ordering::SeqCst) {
                        vec![CLUB_SCREEN, "ClubFinancesCard", BUDGET_DIALOG]
                    } else {
                        vec![CLUB_SCREEN, "ClubFinancesCard"]
                    }
                }),
                "ui_bindings" => json!({
                    "subtabs": [{"action_id": "ClubFinancesCard", "text": "Finanças"}]
                }),
                "ui_find" => match (
                    req["name"].as_str(),
                    req["type"].as_str(),
                    req["under"].as_str(),
                ) {
                    (Some("ClubFinancesCard"), _, _) => json!({"matches": [{
                        "path": "0/club/finances",
                        "name": "ClubFinancesCard",
                        "type": "VisualElement",
                        "shown": true,
                        "enabled": true,
                        "ancestors": []
                    }]}),
                    (Some("ClubBudgetAdjustmentDialog"), _, _) => json!({"matches": [{
                        "path": "0/dlg",
                        "name": "ClubBudgetAdjustmentDialog",
                        "type": "VisualElement",
                        "shown": true,
                        "enabled": true,
                        "ancestors": []
                    }]}),
                    (_, Some("SIText"), Some("0/club/finances")) => json!({"matches": [{
                        "path": "0/club/finances/btn",
                        "name": "Text",
                        "type": "SIText",
                        "text": "Ajustar Orçamento para Observações",
                        "shown": true,
                        "enabled": true,
                        "ancestors": ["GenericActionButtonDataPopupWidget"]
                    }]}),
                    (_, Some("SIText"), Some("0/dlg")) => {
                        let v = *seen_val.lock().unwrap();
                        let (scout, transfer) = if v >= 15.0 {
                            ("0 €", "112m €")
                        } else {
                            ("112m €", "0 €")
                        };
                        json!({"matches": [
                            {"path": "0/dlg/t1", "name": "L1", "type": "SIText", "text": "Orçamento de Observação", "shown": true, "enabled": true, "ancestors": []},
                            {"path": "0/dlg/t2", "name": "V1", "type": "SIText", "text": scout, "shown": true, "enabled": true, "ancestors": []},
                            {"path": "0/dlg/t3", "name": "L2", "type": "SIText", "text": "Transferências", "shown": true, "enabled": true, "ancestors": []},
                            {"path": "0/dlg/t4", "name": "V2", "type": "SIText", "text": transfer, "shown": true, "enabled": true, "ancestors": []},
                        ]})
                    }
                    (_, Some("SISlider"), Some("0/dlg")) => json!({"matches": [{
                        "path": "0/dlg/slider",
                        "name": "Slider",
                        "type": "SISlider",
                        "shown": true,
                        "enabled": true,
                        "ancestors": []
                    }]}),
                    (Some("label"), _, Some("0/dlg")) => json!({"matches": [{
                        "path": "0/dlg/confirm/label",
                        "name": "label",
                        "type": "SIText",
                        "text": "Confirmar",
                        "shown": true,
                        "enabled": true,
                        "ancestors": ["ConfirmButton"]
                    }]}),
                    _ => json!({"matches": []}),
                },
                "ui_press" => {
                    let p = req["path"].as_str().unwrap_or("");
                    if p == "0/club/finances/btn" {
                        seen_open.store(true, std::sync::atomic::Ordering::SeqCst);
                    } else if p == "0/dlg/confirm/label" {
                        seen_confirm.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    json!({"pressed": true})
                }
                "ui_set_value" => {
                    let raw = req["value"].as_f64().unwrap_or(0.0);
                    let clamped = raw.clamp(0.0, 15.0);
                    *seen_val.lock().unwrap() = clamped;
                    // Bridge omits `max` on Unity Slider; tool probes 1_000_000.0 to discover 15.0.
                    json!({"set": true, "value": clamped})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let out = super::budget_adjust(&json!({
            "kind": "scouting",
            "ratio": 1.0,
            "confirm": true
        }))
        .unwrap();
        assert_eq!(out["kind"], json!("scouting"));
        assert_eq!(out["before"]["scouting_budget"], json!("112m €"));
        assert_eq!(out["after"]["scouting_budget"], json!("0 €"));
        assert_eq!(out["after"]["transfer_budget"], json!("112m €"));
        assert_eq!(out["slider"]["value"], json!(15.0));
        assert!(confirmed.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn club_vision_negotiation_parses_both_stages() {
        let mk_txt = |path: &str, name: Option<&str>, text: &str, anc: &[&str]| super::Element {
            path: path.into(),
            name: name.map(str::to_string),
            text: Some(text.into()),
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: anc.iter().map(|s| s.to_string()).collect(),
            classes: vec![],
        };
        let mk_btn = |path: &str, name: Option<&str>, enabled: bool, anc: &[&str]| super::Element {
            path: path.into(),
            name: name.map(str::to_string),
            text: None,
            value: None,
            enabled,
            shown: true,
            children: 0,
            ancestors: anc.iter().map(|s| s.to_string()).collect(),
            classes: vec![],
        };

        // Stage 1: Vision objectives + remove button + Confirm enabled
        let texts = vec![
            mk_txt(
                "0/5/0/m/0",
                Some("text"),
                "Veja a estratégia.",
                &["BubbleBackground"],
            ),
            mk_txt(
                "0/5/0/list/0/0/0/3",
                Some("ClubVisionName"),
                "Trabalhar no orçamento",
                &["View"],
            ),
            mk_txt(
                "0/5/0/list/0/0/0/4/0",
                Some("ImportanceText"),
                "Exigido",
                &["ImportanceWidget"],
            ),
            mk_txt(
                "0/5/0/list/1/0/0/3",
                Some("ClubVisionName"),
                "Contratar Sub-20",
                &["View"],
            ),
            mk_txt(
                "0/5/0/list/1/0/0/4/0",
                Some("ImportanceText"),
                "Pretendido",
                &["ImportanceWidget"],
            ),
            mk_txt(
                "0/5/0/hdr/next/0",
                Some("text"),
                "Seguinte",
                &["GoToSeasonExpectationsButton"],
            ),
        ];
        let buttons = vec![
            mk_btn(
                "0/5/0/list/1/0/1/0",
                None,
                true,
                &["RemoveVisible", "FrameRemove"],
            ),
            mk_btn(
                "0/5/0/btns/confirm",
                Some("buttons-button-primary-default"),
                true,
                &["SIEnabledConfirmButton"],
            ),
            mk_btn(
                "0/5/0/btns/suggest",
                Some("buttons-button-primary-default"),
                false,
                &["SIEnabledSuggestButton"],
            ),
            mk_btn(
                "0/5/0/hdr/next",
                Some("GoToSeasonExpectationsButton"),
                false,
                &["NextEnabled"],
            ),
        ];
        let (msgs, rows, _, btn_state) = super::parse_club_vision_negotiation(&texts, &buttons);
        assert_eq!(msgs, vec!["Veja a estratégia."]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "Trabalhar no orçamento");
        assert_eq!(rows[0].importance.as_deref(), Some("Exigido"));
        assert!(rows[0].remove_path.is_none());
        assert_eq!(rows[1].name, "Contratar Sub-20");
        assert!(rows[1].remove_path.is_some());
        assert_eq!(btn_state["confirm_enabled"], json!(true));
        assert_eq!(btn_state["suggest_enabled"], json!(false));

        // Stage 2: Season expectations + budgets + EndExpectationsMeetingButton
        let s2_texts = vec![
            mk_txt(
                "0/5/0/exp/0/2/0/1",
                None,
                "<link=\"0\">Liga Portugal</link>",
                &["Values", "View"],
            ),
            mk_txt(
                "0/5/0/exp/0/2/1/0",
                Some("ImportanceText"),
                "Exigido",
                &["RightAlignedValues"],
            ),
            mk_txt(
                "0/5/0/exp/0/3/0/0/0",
                None,
                "Evitar luta pela manutenção",
                &["View"],
            ),
            mk_txt(
                "0/5/0/exp/0/3/0/1/0",
                None,
                "Terminar no meio da tabela",
                &["View"],
            ),
            mk_txt(
                "0/5/0/b/0/0",
                Some("AvailableValueText"),
                "257m €",
                &["tile-states-transfer-budget-medium"],
            ),
            mk_txt(
                "0/5/0/b/1/0",
                Some("AvailableValueText"),
                "38,5m € p/s",
                &["tile-states-wage-budget-medium"],
            ),
        ];
        let s2_btns = vec![
            mk_btn("0/5/0/exp/0/3/0/0", None, true, &["View"]),
            mk_btn("0/5/0/exp/0/3/0/1", None, true, &["View"]),
            mk_btn(
                "0/5/0/hdr/end",
                Some("EndExpectationsMeetingButton"),
                true,
                &["MeetingStepSwitch"],
            ),
        ];
        let (exps, budgets) = super::parse_vision_expectations(&s2_texts, &s2_btns);
        assert_eq!(exps.len(), 1);
        assert_eq!(exps[0].competition, "Liga Portugal");
        assert_eq!(exps[0].options.len(), 2);
        assert_eq!(exps[0].options[1].0, "Terminar no meio da tabela");
        assert_eq!(budgets["transfer_budget"], json!("257m €"));
        assert_eq!(budgets["wage_budget"], json!("38,5m € p/s"));

        // Inbox MessageAttachments layout uses lowercase `"values"` container (#126).
        let inbox_texts = vec![
            mk_txt(
                "0/att/1/0/0/2/0/1",
                None,
                "<link=\"0\">UEFA Conference League</link>",
                &["values", "View"],
            ),
            mk_txt(
                "0/att/1/0/0/2/1/0",
                Some("ImportanceText"),
                "Exigido",
                &["values"],
            ),
            mk_txt(
                "0/att/1/0/0/3/0/0/0",
                None,
                "Alcançar Play-off (Mínimo)",
                &["View"],
            ),
            mk_txt(
                "0/att/1/0/0/3/0/1/0",
                None,
                "Alcançar Fase de Liga (Mínimo)",
                &["View"],
            ),
            mk_txt(
                "0/att/1/1/0",
                Some("AvailableValueText"),
                "371m €",
                &["AvailableValueFrame"],
            ),
            mk_txt(
                "0/att/1/4/0",
                Some("AvailableValueText"),
                "44m € p/s",
                &["tile-states-wage-budget-small"],
            ),
        ];
        let inbox_btns = vec![
            mk_btn("0/att/1/0/0/3/0/0", None, true, &["View"]),
            mk_btn("0/att/1/0/0/3/0/1", None, true, &["View"]),
        ];
        let (in_exps, in_budgets) = super::parse_vision_expectations(&inbox_texts, &inbox_btns);
        assert_eq!(in_exps.len(), 1);
        assert_eq!(in_exps[0].competition, "UEFA Conference League");
        assert_eq!(in_exps[0].options.len(), 2);
        assert_eq!(in_exps[0].options[1].0, "Alcançar Fase de Liga (Mínimo)");
        assert_eq!(in_budgets["transfer_budget"], json!("371m €"));
        assert_eq!(in_budgets["wage_budget"], json!("44m € p/s"));
    }

    #[test]
    fn squad_bonuses_parser_reads_league_cups_and_continental_tiers() {
        let mk_txt = |path: &str, text: &str, anc: &[&str]| super::Element {
            path: path.into(),
            name: Some("text".into()),
            text: Some(text.into()),
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: anc.iter().map(|s| s.to_string()).collect(),
            classes: vec![],
        };
        let mk_btn = |path: &str, name: &str, anc: &[&str]| super::Element {
            path: path.into(),
            name: Some(name.into()),
            text: None,
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: anc.iter().map(|s| s.to_string()).collect(),
            classes: vec![],
        };
        let texts = vec![
            mk_txt(
                "0/a/0/title",
                "Liga Portugal Betclic",
                &["TitleContent", "LeagueData"],
            ),
            mk_txt(
                "0/a/0/lo/0",
                "Fraco (14,5m €)",
                &["low-button", "LeagueData"],
            ),
            mk_txt(
                "0/a/0/mid/0",
                "Normal (24m €)",
                &["middle-button", "LeagueData"],
            ),
            mk_txt(
                "0/a/0/hi/0",
                "Alto (33,5m €)",
                &["trailing-button", "LeagueData"],
            ),
            mk_txt(
                "0/a/1/title",
                "Taças Nacionais",
                &["cups-title", "CupsData"],
            ),
            mk_txt("0/a/1/lo/0", "Fraco (120m €)", &["low-button", "CupsData"]),
            mk_txt(
                "0/a/1/mid/0",
                "Normal (200m €)",
                &["middle-button", "CupsData"],
            ),
            mk_txt(
                "0/a/2/title",
                "Competição Internacional",
                &["ContinentalData"],
            ),
            mk_txt(
                "0/a/2/hi/0",
                "Alto (1M €)",
                &["trailing-button", "ContinentalData"],
            ),
        ];
        let buttons = vec![
            mk_btn("0/a/0/lo", "low-button", &["can-edit", "LeagueData"]),
            mk_btn("0/a/0/mid", "middle-button", &["can-edit", "LeagueData"]),
            mk_btn("0/a/0/hi", "trailing-button", &["can-edit", "LeagueData"]),
            mk_btn("0/a/1/lo", "low-button", &["can-edit", "CupsData"]),
            mk_btn("0/a/1/mid", "middle-button", &["can-edit", "CupsData"]),
            mk_btn(
                "0/a/2/hi",
                "trailing-button",
                &["can-edit", "ContinentalData"],
            ),
        ];
        let secs = super::parse_squad_bonuses(&texts, &buttons);
        assert_eq!(secs.len(), 3);
        assert_eq!(secs[0].key, "league");
        assert_eq!(secs[0].title.as_deref(), Some("Liga Portugal Betclic"));
        assert_eq!(secs[0].high.as_ref().unwrap().0, "Alto (33,5m €)");
        assert_eq!(secs[1].key, "cups");
        assert!(secs[1].high.is_none());
        assert_eq!(secs[2].key, "continental");
        assert_eq!(secs[2].high.as_ref().unwrap().0, "Alto (1M €)");
    }

    /// The board request menu on `ClubVisionCard`: `MakeBoardRequestButton`'s label toggles the
    /// `FloatingElement` menu; its first level lists two categories (each a row with a
    /// `ChildDropdown`) and one leaf; a category's `ChildDropdown` opens its submenu as the
    /// menu's second level, replaces another category's, and toggles its own closed. Starts with
    /// the menu closed, or open with `open_on` as the open submenu when given.
    mod board_request {
        use std::sync::{Arc, Mutex};

        use serde_json::{Value, json};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::reply::Code;

        const CATEGORIES: [(&str, &[&str]); 2] = [
            (
                "Instalações",
                &["Melhorar Instalações de Treino", "Melhorar Estádio"],
            ),
            (
                "Rede",
                &[
                    "Melhorar Recrutamento para Camadas Jovens",
                    "Contratar Olheiros",
                ],
            ),
        ];
        const LEAF: &str = "Aumentar Orçamento";

        #[derive(Default)]
        struct Menu {
            open: bool,
            sub: Option<usize>,
            presses: Vec<String>,
            submitted: Option<String>,
            /// A shown tooltip, also a `FloatingElement` with children, ahead of the menu.
            tooltip: bool,
            /// Presses on a category's `ChildDropdown` the game drops: (category, nth press on
            /// it, from 0).
            dropped: Vec<(usize, usize)>,
            category_presses: [usize; 2],
        }

        fn el(path: &str, kind: &str, name: Option<&str>, text: Option<&str>) -> Value {
            json!({
                "path": path, "type": kind, "name": name, "text": text,
                "shown": true, "enabled": true,
            })
        }

        fn elements(menu: &Menu) -> Vec<Value> {
            let mut out = vec![
                el("0/cv", "VisualElement", Some("ClubVisionCard"), None),
                el("0/cv/btn", "SIButton", Some("MakeBoardRequestButton"), None),
                el(
                    "0/cv/btn/t",
                    "SIText",
                    None,
                    Some("Fazer Pedido à Direcção"),
                ),
            ];
            if menu.tooltip {
                let mut tip = el("0/tip", "VisualElement", Some("FloatingElement"), None);
                tip["children"] = json!(1);
                out.push(tip);
                out.push(el(
                    "0/tip/0/t",
                    "SIText",
                    Some("TooltipLabel"),
                    Some("Dica"),
                ));
            }
            if !menu.open {
                return out;
            }
            let mut root = el("0/menu", "VisualElement", Some("FloatingElement"), None);
            root["children"] = json!(1 + usize::from(menu.sub.is_some()));
            out.push(root);
            for (i, (label, _)) in CATEGORIES.iter().enumerate() {
                let row = format!("0/menu/0/{i}");
                out.push(el(&row, "DropdownRow", None, None));
                out.push(el(&format!("{row}/t"), "SIText", None, Some(label)));
                out.push(el(
                    &format!("{row}/dd"),
                    "SIDropdown",
                    Some("ChildDropdown"),
                    None,
                ));
            }
            out.push(el("0/menu/0/2", "DropdownRow", None, None));
            out.push(el("0/menu/0/2/t", "SIText", None, Some(LEAF)));
            if let Some(cat) = menu.sub {
                for (j, label) in CATEGORIES[cat].1.iter().enumerate() {
                    let row = format!("0/menu/1/{j}");
                    out.push(el(&row, "DropdownRow", None, None));
                    out.push(el(&format!("{row}/t"), "SIText", None, Some(label)));
                }
            }
            out
        }

        fn find_in(elements: &[Value], query: &Value) -> Value {
            let matches: Vec<&Value> = elements
                .iter()
                .filter(|element| {
                    let same = |key: &str| query.get(key).is_none_or(|want| &element[key] == want);
                    let under_ok = query["under"].as_str().is_none_or(|under| {
                        element["path"]
                            .as_str()
                            .is_some_and(|path| path.starts_with(&format!("{under}/")))
                    });
                    same("type") && same("name") && under_ok
                })
                .take(query["limit"].as_u64().unwrap_or(50) as usize)
                .collect();
            json!({ "matches": matches, "complete": true })
        }

        fn server(open_on: Option<Option<usize>>) -> (ScriptedServer, Arc<Mutex<Menu>>) {
            server_with(open_on, |_| {})
        }

        fn server_with(
            open_on: Option<Option<usize>>,
            setup: impl FnOnce(&mut Menu),
        ) -> (ScriptedServer, Arc<Mutex<Menu>>) {
            let mut menu = Menu {
                open: open_on.is_some(),
                sub: open_on.flatten(),
                ..Menu::default()
            };
            setup(&mut menu);
            let state = Arc::new(Mutex::new(menu));
            let shared = state.clone();
            let server = ScriptedServer::start(move |line| {
                let request: Value = serde_json::from_str(line).unwrap();
                let mut menu = shared.lock().unwrap();
                let result = match request["op"].as_str().unwrap() {
                    "game_state" => json!({"open_panels": ["ClubScreen", "ClubVisionCard"]}),
                    "ui_find" => find_in(&elements(&menu), &request),
                    "ui_press" => {
                        let path = request["path"].as_str().unwrap().to_string();
                        menu.presses.push(path.clone());
                        if path == "0/cv/btn/t" {
                            menu.open = !menu.open;
                            menu.sub = None;
                        } else if let Some(cat) = path
                            .strip_prefix("0/menu/0/")
                            .and_then(|rest| rest.strip_suffix("/dd"))
                        {
                            let cat: usize = cat.parse().unwrap();
                            let nth = menu.category_presses[cat];
                            menu.category_presses[cat] += 1;
                            if !menu.dropped.contains(&(cat, nth)) {
                                menu.sub = (menu.sub != Some(cat)).then_some(cat);
                            }
                        } else if let Some(row) = path
                            .strip_prefix("0/menu/1/")
                            .and_then(|rest| rest.strip_suffix("/t"))
                        {
                            let row: usize = row.parse().unwrap();
                            let cat = menu.sub.expect("a request pressed in a closed submenu");
                            menu.submitted = Some(CATEGORIES[cat].1[row].to_string());
                            menu.open = false;
                            menu.sub = None;
                        } else if path == "0/menu/0/2/t" {
                            menu.submitted = Some(LEAF.to_string());
                            menu.open = false;
                        }
                        json!({"pressed": true})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            (server, state)
        }

        #[test]
        fn a_listing_reads_every_category_and_closes_the_menu() {
            let (server, state) = server(None);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::board_request_make(&json!({})).unwrap();
            assert_eq!(reply["submitted"], json!(false));
            assert_eq!(reply["count"], json!(5));
            assert_eq!(
                reply["categories"][1]["requests"],
                json!([
                    "Melhorar Recrutamento para Camadas Jovens",
                    "Contratar Olheiros"
                ]),
                "the second category's own rows, not the first's still on screen"
            );
            let menu = state.lock().unwrap();
            assert!(!menu.open, "the listing left the menu open");
            assert_eq!(menu.presses.first().map(String::as_str), Some("0/cv/btn/t"));
        }

        #[test]
        fn a_menu_left_open_is_taken_as_it_is_not_toggled_closed() {
            // Live (2026-12-09): a listing left the menu open, and the next call's press on the
            // button closed it ("board request menu opening did not happen").
            let (server, state) = server(Some(None));
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::board_request_make(&json!({
                "category": "Rede", "request": "Melhorar Recrutamento para Camadas Jovens",
            }))
            .unwrap();
            assert_eq!(reply["submitted"], json!(true));
            let menu = state.lock().unwrap();
            assert_eq!(
                menu.submitted.as_deref(),
                Some("Melhorar Recrutamento para Camadas Jovens")
            );
            assert_eq!(menu.presses, ["0/menu/0/1/dd", "0/menu/1/0/t"]);
        }

        #[test]
        fn a_request_in_the_only_scanned_category_is_pressed_in_its_open_submenu() {
            // Live (2026-12-09): with `category`, only that submenu was opened, and pressing its
            // ChildDropdown again to "reopen" it closed it.
            let (server, state) = server(None);
            let _env = BridgeEnv::set(server.addr());
            super::super::board_request_make(&json!({
                "category": "Rede", "request": "Contratar Olheiros",
            }))
            .unwrap();
            let menu = state.lock().unwrap();
            assert_eq!(menu.submitted.as_deref(), Some("Contratar Olheiros"));
            assert_eq!(
                menu.presses,
                ["0/cv/btn/t", "0/menu/0/1/dd", "0/menu/1/1/t"]
            );
        }

        #[test]
        fn a_request_in_an_earlier_category_reopens_that_category_before_pressing() {
            let (server, state) = server(None);
            let _env = BridgeEnv::set(server.addr());
            super::super::board_request_make(&json!({"request": "Melhorar Estádio"})).unwrap();
            let menu = state.lock().unwrap();
            assert_eq!(menu.submitted.as_deref(), Some("Melhorar Estádio"));
            assert_eq!(
                menu.presses,
                [
                    "0/cv/btn/t",
                    "0/menu/0/0/dd",
                    "0/menu/0/1/dd",
                    "0/menu/0/0/dd", // back to Instalações
                    "0/menu/1/1/t",
                ]
            );
        }

        #[test]
        fn a_submenu_left_open_for_the_wanted_category_is_reopened_after_its_toggle() {
            // The menu was left open on Rede's submenu: pressing Rede's ChildDropdown closes it,
            // so it is pressed once more.
            let (server, state) = server(Some(Some(1)));
            let _env = BridgeEnv::set(server.addr());
            super::super::board_request_make(&json!({
                "category": "Rede", "request": "Contratar Olheiros",
            }))
            .unwrap();
            let menu = state.lock().unwrap();
            assert_eq!(menu.submitted.as_deref(), Some("Contratar Olheiros"));
            assert_eq!(
                menu.presses,
                ["0/menu/0/1/dd", "0/menu/0/1/dd", "0/menu/1/1/t"]
            );
        }

        #[test]
        fn a_tooltip_floating_ahead_of_the_menu_is_skipped() {
            // A tooltip is a shown FloatingElement with children too; taking it for the menu
            // read the menu as closed and pressed the button, closing the open menu.
            let (server, state) = server_with(Some(None), |menu| menu.tooltip = true);
            let _env = BridgeEnv::set(server.addr());
            super::super::board_request_make(&json!({
                "category": "Rede", "request": "Contratar Olheiros",
            }))
            .unwrap();
            let menu = state.lock().unwrap();
            assert_eq!(menu.submitted.as_deref(), Some("Contratar Olheiros"));
            assert_eq!(menu.presses, ["0/menu/0/1/dd", "0/menu/1/1/t"]);
        }

        #[test]
        fn a_dropped_category_press_is_retried_not_read_as_the_last_categorys_rows() {
            // Instalações opens; the first press on Rede is dropped, so Instalações' rows stay
            // on screen. They are never listed as Rede's: Rede is pressed again.
            let (server, state) = server_with(None, |menu| menu.dropped = vec![(1, 0)]);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::board_request_make(&json!({})).unwrap();
            assert_eq!(
                reply["categories"][1]["requests"],
                json!([
                    "Melhorar Recrutamento para Camadas Jovens",
                    "Contratar Olheiros"
                ])
            );
            let menu = state.lock().unwrap();
            assert_eq!(
                &menu.presses[..4],
                [
                    "0/cv/btn/t",
                    "0/menu/0/0/dd",
                    "0/menu/0/1/dd",
                    "0/menu/0/1/dd"
                ]
            );
        }

        #[test]
        fn a_category_whose_submenu_never_replaces_the_last_one_fails() {
            // Rede's presses are all dropped: the scan fails rather than give Rede the rows of
            // Instalações.
            let (server, state) = server_with(None, |menu| {
                menu.dropped = (0..10).map(|nth| (1, nth)).collect();
            });
            let _env = BridgeEnv::set(server.addr());
            let error = super::super::board_request_make(&json!({})).unwrap_err();
            assert_eq!(error.code, Code::NotConfirmed);
            let menu = state.lock().unwrap();
            assert_eq!(
                menu.presses,
                [
                    "0/cv/btn/t",
                    "0/menu/0/0/dd",
                    "0/menu/0/1/dd",
                    "0/menu/0/1/dd"
                ],
                "pressed twice, never more"
            );
        }

        #[test]
        fn reopening_an_earlier_category_retries_a_dropped_press() {
            // Instalações, then Rede; the first press going back to Instalações is dropped, so
            // Rede's rows stay on screen and must not be searched for Instalações' request.
            let (server, state) = server_with(None, |menu| menu.dropped = vec![(0, 1)]);
            let _env = BridgeEnv::set(server.addr());
            let reply =
                super::super::board_request_make(&json!({"request": "Melhorar Estádio"})).unwrap();
            assert_eq!(reply["submitted"], json!(true));
            let menu = state.lock().unwrap();
            assert_eq!(menu.submitted.as_deref(), Some("Melhorar Estádio"));
            assert_eq!(
                menu.presses,
                [
                    "0/cv/btn/t",
                    "0/menu/0/0/dd",
                    "0/menu/0/1/dd",
                    "0/menu/0/0/dd", // dropped
                    "0/menu/0/0/dd",
                    "0/menu/1/1/t",
                ]
            );
        }

        #[test]
        fn an_unknown_request_is_refused_and_the_menu_closed() {
            let (server, state) = server(None);
            let _env = BridgeEnv::set(server.addr());
            let error = super::super::board_request_make(&json!({"request": "Novo Estádio Lunar"}))
                .unwrap_err();
            assert_eq!(error.code, Code::InvalidArgument);
            let menu = state.lock().unwrap();
            assert!(!menu.open);
            assert!(menu.submitted.is_none());
        }
    }

    /// A Yes/No question the game replaces at once with an informational notice (live 2026-12-09,
    /// "Oferecer período de experiência a Luuk de Jong?" then "Teste Proposto … [Ok]"): the panel
    /// name `GenericModalDialog` never leaves `open_panels` in between. With `followup_asks` the
    /// second dialog is itself a Yes/No question, which must be left open for the caller.
    pub(crate) fn question_then_notice_server(
        followup_asks: bool,
    ) -> (
        crate::game::bridge::tests::ScriptedServer,
        std::sync::Arc<std::sync::Mutex<u8>>,
    ) {
        use crate::game::bridge::tests::{ScriptedServer, id_of};
        let stage = std::sync::Arc::new(std::sync::Mutex::new(0u8));
        let st = stage.clone();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let mut stage = st.lock().unwrap();
            let text = |path: &str, name: &str, text: &str, ancestors: &[&str]| {
                json!({"path": path, "type": "SIText", "name": name, "text": text,
                       "shown": true, "enabled": true, "ancestors": ancestors})
            };
            let texts: Vec<Value> = match *stage {
                0 => vec![
                    text("0/m/0", "dialog-title", "Período de Experiência", &[]),
                    text(
                        "0/m/1",
                        "dialog-description",
                        "Oferecer período de experiência a Luuk de Jong?",
                        &[],
                    ),
                    text("0/m/2/0", "text", "Sim", &["si-visible-primary"]),
                    text("0/m/3/0", "text", "Não", &["si-visible-secondary"]),
                ],
                1 if followup_asks => vec![
                    text("0/m/0", "dialog-title", "Período de Experiência", &[]),
                    text(
                        "0/m/1",
                        "dialog-description",
                        "Luuk de Jong pede alojamento pago pelo clube. Aceitar?",
                        &[],
                    ),
                    text("0/m/2/0", "text", "Sim", &["si-visible-primary"]),
                    text("0/m/3/0", "text", "Não", &["si-visible-secondary"]),
                ],
                1 => vec![
                    text("0/m/0", "dialog-title", "Teste Proposto", &[]),
                    text(
                        "0/m/1",
                        "dialog-description",
                        "Foi oferecido um período à experiência a Luuk de Jong e uma resposta será recebida em breve.",
                        &[],
                    ),
                    text("0/m/2/0", "text", "Ok", &["si-visible-primary"]),
                ],
                _ => Vec::new(),
            };
            let result = match request["op"].as_str().unwrap() {
                "game_state" => json!({
                    "phase": "in_game", "flow_state": "CanContinue", "is_processing": false,
                    "open_panels": if *stage < 2 { json!(["PlayerReport", "GenericModalDialog"]) } else { json!(["PlayerReport"]) },
                }),
                "ui_find" => {
                    let matches: Vec<Value> = if *stage >= 2 {
                        Vec::new()
                    } else if request["name"] == json!("GenericModalDialog") {
                        vec![
                            json!({"path": "0/m", "type": "SIElement", "name": "GenericModalDialog", "shown": true}),
                        ]
                    } else if request["under"] == json!("0/m") {
                        texts
                    } else {
                        Vec::new()
                    };
                    json!({"matches": matches, "complete": true})
                }
                "ui_press" => {
                    let path = request["path"].as_str().unwrap();
                    assert_eq!(path, "0/m/2/0", "only the primary button is pressed");
                    assert!(
                        !(followup_asks && *stage == 1),
                        "a follow-up question is never answered for the caller"
                    );
                    *stage += 1;
                    json!({"via": "SIButton.Invoke"})
                }
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        (server, stage)
    }

    #[test]
    fn an_informational_notice_replacing_the_answered_question_is_acknowledged_too() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, stage) = question_then_notice_server(false);
        let _env = BridgeEnv::set(server.addr());
        let modal = super::wait_for_modal().unwrap().unwrap();
        assert_eq!(modal.title.as_deref(), Some("Período de Experiência"));
        let (closed, followup) = super::answer_modal_chain(&modal, true).unwrap();
        assert!(closed, "both dialogs closed");
        let followup = followup.expect("the notice is reported");
        assert_eq!(followup.title.as_deref(), Some("Teste Proposto"));
        assert_eq!(*stage.lock().unwrap(), 2, "the notice's Ok was pressed");
    }

    #[test]
    fn answering_only_the_question_leaves_the_notice_stranded() {
        // What game_player_action did before this fix: the notice keeps the panel open.
        use crate::game::bridge::tests::BridgeEnv;
        let (server, stage) = question_then_notice_server(false);
        let _env = BridgeEnv::set(server.addr());
        let modal = super::wait_for_modal().unwrap().unwrap();
        assert!(!super::answer_modal(&modal, true).unwrap());
        assert_eq!(*stage.lock().unwrap(), 1);
    }

    /// The talk menu mock's state: (on the report, menu depth, open category, quick chat open).
    type TalkMenuState =
        std::sync::Arc<std::sync::Mutex<(bool, usize, Option<&'static str>, bool)>>;

    /// How a category that ignores the hover answers a press of its `ChildDropdown`.
    #[derive(Clone, Copy)]
    enum Stubborn {
        /// The press opens its topic level.
        OpensOnPress,
        /// The press closes the topic level that was open and opens nothing.
        ClosesOnPress,
    }

    /// The player report's Dados Pessoais -> Interacção menu as on Max Dowman (live 2026-12-09):
    /// each category (Conselho, Elogiar, Avisar) opens its topic level when its `ChildDropdown`
    /// is hovered (the plugin's hover walks up from its target, never down, so hovering the
    /// `DropdownRow` reaches nothing), while pressing the `ChildDropdown` only highlights the row.
    /// A `stubborn` category refuses the hover with a bridge error and answers presses its own way.
    fn talk_menu_server(
        stubborn: Option<(&'static str, Stubborn)>,
    ) -> (crate::game::bridge::tests::ScriptedServer, TalkMenuState) {
        use crate::game::bridge::tests::{ScriptedServer, id_of};
        const CATS: [(&str, &str, [&str; 2]); 3] = [
            (
                "cons",
                "Conselho",
                ["Aconselhar sobre a forma", "Aconselhar sobre treinos"],
            ),
            (
                "elog",
                "Elogiar",
                ["Elogiar conduta", "Elogiar treinos/evolução"],
            ),
            (
                "avis",
                "Avisar",
                ["Avisar sobre conduta", "Avisar sobre treinos"],
            ),
        ];
        // (on_report, menu_depth, open category, quick chat open)
        let state = std::sync::Arc::new(std::sync::Mutex::new((false, 0usize, None, false)));
        let st = state.clone();
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut st = st.lock().unwrap();
            let text = |path: String, text: &str, ancestors: &[&str]| {
                json!({"path": path, "type": "SIText", "name": "text", "text": text,
                       "shown": true, "enabled": true, "ancestors": ancestors})
            };
            let node = |path: String, name: &str, children: usize| {
                json!({"path": path, "name": name, "shown": true, "enabled": true,
                       "children": children})
            };
            let result = match req["op"].as_str().unwrap() {
                "open_tab" => {
                    *st = (false, 0, None, false);
                    json!({"dispatched": true})
                }
                "ui_follow_link" => {
                    st.0 = true;
                    json!({"ok": true})
                }
                "game_state" => {
                    let mut panels = vec![super::SQUAD_SCREEN];
                    if st.0 {
                        panels.push(super::PLAYER_REPORT);
                    }
                    if st.3 {
                        panels.push(super::QUICK_CHAT_CARD);
                    }
                    json!({"phase": "in_game", "open_panels": panels})
                }
                "ui_find" => {
                    let name = req["name"].as_str();
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str().unwrap_or("");
                    let mut m = Vec::new();
                    if name == Some("primary-text") && !st.0 {
                        m.push(json!({"path": "0/squad/row0/name", "name": "primary-text",
                            "text": "<link=\"0\">Max Dowman</link>", "shown": true,
                            "ancestors": ["player-name-button-template"]}));
                    } else if name == Some(super::MENU) && st.1 > 0 {
                        m.push(node("0/menu".into(), super::MENU, st.1));
                    } else if name == Some(super::QUICK_CHAT_CARD) && st.3 {
                        m.push(node("0/qc".into(), super::QUICK_CHAT_CARD, 1));
                    } else if kind == Some("SIText") && under == "0/qc" && st.3 {
                        m.push(text(
                            "0/qc/exit".into(),
                            "Terminar conversa",
                            &[super::QUICK_CHAT_EXIT, "StandardButton"],
                        ));
                    } else if kind == Some("SIText") && under.is_empty() && st.0 {
                        m.push(text(
                            "0/pr/tabs/dp".into(),
                            "Dados Pessoais",
                            &[super::SECONDARY_TABS],
                        ));
                    } else if kind == Some("DropdownRow") && under == "0/menu/0" && st.1 >= 1 {
                        m.push(node("0/menu/0/inter".into(), "DropdownRow", 2));
                    } else if kind == Some("SIText") && under == "0/menu/0/inter" {
                        m.push(text("0/menu/0/inter/lbl".into(), "Interacção", &[]));
                    } else if name == Some(super::CHILD_DROPDOWN) && under == "0/menu/0/inter" {
                        m.push(node(
                            "0/menu/0/inter/child".into(),
                            super::CHILD_DROPDOWN,
                            0,
                        ));
                    } else if kind == Some("DropdownRow") && under == "0/menu/1" && st.1 >= 2 {
                        for (key, _, _) in CATS {
                            m.push(node(format!("0/menu/1/{key}"), "DropdownRow", 2));
                        }
                    } else if let Some((key, label, _)) = CATS
                        .iter()
                        .find(|(key, ..)| under == format!("0/menu/1/{key}"))
                    {
                        if kind == Some("SIText") {
                            m.push(text(format!("0/menu/1/{key}/lbl"), label, &[]));
                        } else if name == Some(super::CHILD_DROPDOWN) {
                            m.push(node(
                                format!("0/menu/1/{key}/child"),
                                super::CHILD_DROPDOWN,
                                0,
                            ));
                        }
                    } else if kind == Some("DropdownRow") && under == "0/menu/2" && st.1 >= 3 {
                        for i in 0..2 {
                            m.push(node(format!("0/menu/2/t{i}"), "DropdownRow", 1));
                        }
                    } else if kind == Some("SIText") && under.starts_with("0/menu/2/t") && st.1 >= 3
                    {
                        let (_, _, topics) = CATS.iter().find(|(k, ..)| Some(*k) == st.2).unwrap();
                        let i: usize = under["0/menu/2/t".len()..].parse().unwrap();
                        m.push(text(format!("{under}/lbl"), topics[i], &[]));
                    }
                    json!({"matches": m, "complete": true})
                }
                "ui_hover" => {
                    let path = req["path"].as_str().unwrap();
                    let hovered = CATS.iter().find(|(key, ..)| {
                        path == format!("0/menu/1/{key}/child") || path == format!("0/menu/1/{key}")
                    });
                    if let Some((key, ..)) = hovered
                        && stubborn.is_some_and(|(stub, _)| stub == *key)
                    {
                        return json!({"id": id_of(line), "ok": false,
                            "error": "hover delivered no pointer event"})
                        .to_string();
                    }
                    if let Some((key, ..)) = hovered
                        && path.ends_with("/child")
                        && st.1 >= 2
                    {
                        st.1 = 3;
                        st.2 = Some(key);
                    }
                    json!({"hovered": true})
                }
                "ui_press" => {
                    let path = req["path"].as_str().unwrap();
                    match path {
                        "0/squad/row0/name" => st.0 = true,
                        "0/pr/tabs/dp" => st.1 = 1,
                        "0/menu/0/inter/child" => st.1 = 2,
                        "0/qc/exit" => st.3 = false,
                        p if p.starts_with("0/menu/2/t") && st.1 >= 3 => {
                            st.1 = 0;
                            st.3 = true;
                        }
                        p => match stubborn {
                            Some((key, how)) if p == format!("0/menu/1/{key}/child") => match how {
                                Stubborn::OpensOnPress => {
                                    st.1 = 3;
                                    st.2 = Some(key);
                                }
                                Stubborn::ClosesOnPress if st.1 >= 3 => {
                                    st.1 = 2;
                                    st.2 = None;
                                }
                                Stubborn::ClosesOnPress => {}
                            },
                            // A category's ChildDropdown: highlighted, nothing opens.
                            _ => {}
                        },
                    }
                    json!({"via": "SIButton.Invoke"})
                }
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        (server, state)
    }

    #[test]
    fn player_talk_lists_every_category_whose_topics_open_on_hover() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, _state) = talk_menu_server(None);
        let _env = BridgeEnv::set(server.addr());
        let listed = super::player_talk(&json!({"player": "Max Dowman"})).unwrap();
        assert_eq!(listed["started"], json!(false));
        assert_eq!(listed["count"], json!(6));
        assert_eq!(
            listed["categories"],
            json!([
                {"category": "Conselho", "topics": ["Aconselhar sobre a forma", "Aconselhar sobre treinos"]},
                {"category": "Elogiar", "topics": ["Elogiar conduta", "Elogiar treinos/evolução"]},
                {"category": "Avisar", "topics": ["Avisar sobre conduta", "Avisar sobre treinos"]},
            ])
        );
    }

    #[test]
    fn player_talk_reopens_an_earlier_category_by_hover_to_start_its_topic() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, state) = talk_menu_server(None);
        let _env = BridgeEnv::set(server.addr());
        let talked = super::player_talk(&json!({
            "player": "Max Dowman",
            "topic": "Aconselhar sobre treinos",
        }))
        .unwrap();
        assert_eq!(talked["started"], json!(true));
        assert_eq!(talked["finished"], json!(true));
        assert_eq!(talked["category"], json!("Conselho"));
        assert_eq!(talked["topic"], json!("Aconselhar sobre treinos"));
        assert!(!state.lock().unwrap().3, "the quick chat was ended");
        let pressed: Vec<String> = server
            .requests()
            .iter()
            .filter(|r| r["op"] == json!("ui_press"))
            .map(|r| r["path"].as_str().unwrap().to_string())
            .collect();
        assert!(pressed.contains(&"0/menu/2/t1/lbl".to_string()));
    }

    #[test]
    fn player_talk_hovers_the_child_dropdown_not_its_row() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, _state) = talk_menu_server(None);
        let _env = BridgeEnv::set(server.addr());
        super::player_talk(&json!({"player": "Max Dowman"})).unwrap();
        let hovered: Vec<String> = server
            .requests()
            .iter()
            .filter(|r| r["op"] == json!("ui_hover"))
            .map(|r| r["path"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            hovered,
            [
                "0/menu/1/cons/child",
                "0/menu/1/elog/child",
                "0/menu/1/avis/child"
            ]
        );
    }

    #[test]
    fn a_category_that_refuses_the_hover_is_opened_by_pressing_its_dropdown() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, _state) = talk_menu_server(Some(("avis", Stubborn::OpensOnPress)));
        let _env = BridgeEnv::set(server.addr());
        let listed = super::player_talk(&json!({"player": "Max Dowman"})).unwrap();
        assert_eq!(listed["count"], json!(6));
        assert_eq!(
            listed["categories"][2],
            json!({"category": "Avisar", "topics": ["Avisar sobre conduta", "Avisar sobre treinos"]})
        );
        let pressed: Vec<String> = server
            .requests()
            .iter()
            .filter(|r| r["op"] == json!("ui_press"))
            .map(|r| r["path"].as_str().unwrap().to_string())
            .collect();
        assert!(pressed.contains(&"0/menu/1/avis/child".to_string()));
    }

    #[test]
    fn a_category_that_never_opens_is_listed_unopened_beside_the_others() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, _state) = talk_menu_server(Some(("avis", Stubborn::ClosesOnPress)));
        let _env = BridgeEnv::set(server.addr());
        let listed = super::player_talk(&json!({"player": "Max Dowman"})).unwrap();
        assert_eq!(listed["count"], json!(4));
        assert_eq!(
            listed["categories"][2],
            json!({"category": "Avisar", "topics": [], "opened": false})
        );
    }

    /// Elogiar opens its level, then Avisar's press fallback closes it and opens nothing: the
    /// matched Elogiar level is reopened rather than read from its stale path.
    #[test]
    fn a_level_closed_by_a_later_stubborn_category_is_reopened_before_the_topic() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, state) = talk_menu_server(Some(("avis", Stubborn::ClosesOnPress)));
        let _env = BridgeEnv::set(server.addr());
        let talked = super::player_talk(&json!({
            "player": "Max Dowman",
            "topic": "Elogiar conduta",
        }))
        .unwrap();
        assert_eq!(talked["started"], json!(true));
        assert_eq!(talked["category"], json!("Elogiar"));
        assert!(!state.lock().unwrap().3, "the quick chat was ended");
        let hovered: Vec<String> = server
            .requests()
            .iter()
            .filter(|r| r["op"] == json!("ui_hover"))
            .map(|r| r["path"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            hovered.last().map(String::as_str),
            Some("0/menu/1/elog/child")
        );
    }

    #[test]
    fn a_follow_up_question_is_reported_and_left_open() {
        use crate::game::bridge::tests::BridgeEnv;
        let (server, stage) = question_then_notice_server(true);
        let _env = BridgeEnv::set(server.addr());
        let modal = super::wait_for_modal().unwrap().unwrap();
        let (closed, followup) = super::answer_modal_chain(&modal, true).unwrap();
        assert!(!closed, "the follow-up question is still on screen");
        let followup = followup.expect("the follow-up question is reported");
        assert_eq!(
            followup.message.as_deref(),
            Some("Luuk de Jong pede alojamento pago pelo clube. Aceitar?")
        );
        assert_eq!(
            *stage.lock().unwrap(),
            1,
            "only the first question was answered"
        );
    }

    /// The `Colocar Anúncio` menu on `JobCentreCard`: the button's label toggles it; its first
    /// level lists two departments, each a row with a `ChildDropdown` that opens its roles as the
    /// menu's second level, replaces another department's, and toggles its own closed (#186).
    mod job_advert {
        use std::sync::{Arc, Mutex};

        use serde_json::{Value, json};

        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::reply::Code;

        const DEPARTMENTS: [(&str, &[&str]); 2] = [
            ("Treino", &["Adjunto", "Preparador Físico"]),
            (
                "Observação",
                &["Director Técnico", "Olheiro", "Analista de Recrutamento"],
            ),
        ];

        #[derive(Default)]
        struct Menu {
            open: bool,
            sub: Option<usize>,
            presses: Vec<String>,
            placed: Option<String>,
            dropped: Vec<(usize, usize)>,
            department_presses: [usize; 2],
        }

        fn el(path: &str, kind: &str, name: Option<&str>, text: Option<&str>) -> Value {
            json!({
                "path": path, "type": kind, "name": name, "text": text,
                "shown": true, "enabled": true,
            })
        }

        fn elements(menu: &Menu) -> Vec<Value> {
            let mut out = vec![
                el("0/jc", "VisualElement", Some("JobCentreCard"), None),
                el(
                    "0/jc/btn",
                    "VisualElement",
                    Some("place-advert-action-button"),
                    None,
                ),
                el("0/jc/btn/t", "SIText", None, Some("Colocar Anúncio")),
            ];
            if !menu.open {
                return out;
            }
            let mut root = el("0/menu", "VisualElement", Some("FloatingElement"), None);
            root["children"] = json!(1 + usize::from(menu.sub.is_some()));
            out.push(root);
            for (i, (label, _)) in DEPARTMENTS.iter().enumerate() {
                let row = format!("0/menu/0/{i}");
                out.push(el(&row, "DropdownRow", None, None));
                out.push(el(&format!("{row}/t"), "SIText", None, Some(label)));
                out.push(el(
                    &format!("{row}/dd"),
                    "SIDropdown",
                    Some("ChildDropdown"),
                    None,
                ));
            }
            if let Some(dept) = menu.sub {
                for (j, label) in DEPARTMENTS[dept].1.iter().enumerate() {
                    let row = format!("0/menu/1/{j}");
                    out.push(el(&row, "DropdownRow", None, None));
                    out.push(el(&format!("{row}/t"), "SIText", None, Some(label)));
                }
            }
            out
        }

        fn server_with(
            open_on: Option<Option<usize>>,
            setup: impl FnOnce(&mut Menu),
        ) -> (ScriptedServer, Arc<Mutex<Menu>>) {
            let mut menu = Menu {
                open: open_on.is_some(),
                sub: open_on.flatten(),
                ..Menu::default()
            };
            setup(&mut menu);
            let state = Arc::new(Mutex::new(menu));
            let shared = state.clone();
            let server = ScriptedServer::start(move |line| {
                let request: Value = serde_json::from_str(line).unwrap();
                let mut menu = shared.lock().unwrap();
                let result = match request["op"].as_str().unwrap() {
                    "game_state" => json!({"open_panels": ["RecruitmentScreen", "JobCentreCard"]}),
                    "ui_find" => crate::game::ui::fake::find(&elements(&menu), &request),
                    "ui_press" => {
                        let path = request["path"].as_str().unwrap().to_string();
                        menu.presses.push(path.clone());
                        if path == "0/jc/btn/t" {
                            menu.open = !menu.open;
                            menu.sub = None;
                        } else if let Some(dept) = path
                            .strip_prefix("0/menu/0/")
                            .and_then(|rest| rest.strip_suffix("/dd"))
                        {
                            let dept: usize = dept.parse().unwrap();
                            let nth = menu.department_presses[dept];
                            menu.department_presses[dept] += 1;
                            if !menu.dropped.contains(&(dept, nth)) {
                                menu.sub = (menu.sub != Some(dept)).then_some(dept);
                            }
                        } else if let Some(row) = path
                            .strip_prefix("0/menu/1/")
                            .and_then(|rest| rest.strip_suffix("/t"))
                        {
                            let row: usize = row.parse().unwrap();
                            let dept = menu.sub.expect("a role pressed in a closed submenu");
                            menu.placed = Some(DEPARTMENTS[dept].1[row].to_string());
                            menu.open = false;
                            menu.sub = None;
                        }
                        json!({"pressed": true})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            (server, state)
        }

        fn server(open_on: Option<Option<usize>>) -> (ScriptedServer, Arc<Mutex<Menu>>) {
            server_with(open_on, |_| {})
        }

        #[test]
        fn a_role_in_the_only_scanned_department_is_pressed_in_its_open_submenu() {
            // Live (2026-12-09, #186): with `department`, only that submenu was opened, and
            // pressing its ChildDropdown again to "reopen" it closed it.
            let (server, state) = server(None);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::staff_advert_place(&json!({
                "department": "Observação", "role": "Analista de Recrutamento", "apply": true,
            }))
            .unwrap();
            assert_eq!(reply["placed"], json!(true));
            crate::tools::assert_reply_declared("game_staff_advert_place", &reply);
            let menu = state.lock().unwrap();
            assert_eq!(menu.placed.as_deref(), Some("Analista de Recrutamento"));
            assert_eq!(
                menu.presses,
                ["0/jc/btn/t", "0/menu/0/1/dd", "0/menu/1/2/t"]
            );
        }

        #[test]
        fn a_listing_reads_each_departments_own_roles_and_closes_the_menu() {
            let (server, state) = server(None);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::staff_advert_place(&json!({})).unwrap();
            assert_eq!(reply["count"], json!(5));
            assert_eq!(
                reply["departments"][1]["roles"],
                json!(["Director Técnico", "Olheiro", "Analista de Recrutamento"])
            );
            assert!(
                !state.lock().unwrap().open,
                "the listing left the menu open"
            );
            crate::tools::assert_reply_declared("game_staff_advert_place", &reply);
        }

        #[test]
        fn a_menu_left_open_is_taken_as_it_is_not_toggled_closed() {
            let (server, state) = server(Some(Some(1)));
            let _env = BridgeEnv::set(server.addr());
            super::super::staff_advert_place(&json!({
                "department": "Observação", "role": "Olheiro", "apply": true,
            }))
            .unwrap();
            let menu = state.lock().unwrap();
            assert_eq!(menu.placed.as_deref(), Some("Olheiro"));
            // Observação's submenu was the open one: its press toggled it closed, so once more.
            assert_eq!(
                menu.presses,
                ["0/menu/0/1/dd", "0/menu/0/1/dd", "0/menu/1/1/t"]
            );
        }

        #[test]
        fn a_role_in_an_earlier_department_reopens_it_and_retries_a_dropped_press() {
            // Treino, then Observação; the press going back to Treino is dropped once, so
            // Observação's rows stay on screen and must not be searched for Treino's role.
            let (server, state) = server_with(None, |menu| menu.dropped = vec![(0, 1)]);
            let _env = BridgeEnv::set(server.addr());
            super::super::staff_advert_place(&json!({"role": "Preparador Físico", "apply": true}))
                .unwrap();
            let menu = state.lock().unwrap();
            assert_eq!(menu.placed.as_deref(), Some("Preparador Físico"));
            assert_eq!(
                menu.presses,
                [
                    "0/jc/btn/t",
                    "0/menu/0/0/dd",
                    "0/menu/0/1/dd",
                    "0/menu/0/0/dd",
                    "0/menu/0/0/dd",
                    "0/menu/1/1/t",
                ]
            );
        }

        #[test]
        fn a_dropped_press_under_another_departments_submenu_left_open_is_retried() {
            // An earlier call left Treino's submenu open; the first press on Observação is
            // dropped, so Treino's rows still show and must not be read as Observação's.
            let (server, state) = server_with(Some(Some(0)), |menu| menu.dropped = vec![(1, 0)]);
            let _env = BridgeEnv::set(server.addr());
            let reply = super::super::staff_advert_place(&json!({
                "department": "Observação", "role": "Olheiro", "apply": true,
            }))
            .unwrap();
            assert_eq!(reply["placed"], json!(true));
            let menu = state.lock().unwrap();
            assert_eq!(menu.placed.as_deref(), Some("Olheiro"));
            assert_eq!(
                menu.presses,
                ["0/menu/0/1/dd", "0/menu/0/1/dd", "0/menu/1/1/t"]
            );
        }

        #[test]
        fn another_departments_submenu_left_open_is_never_listed_as_this_ones() {
            // Every press on Observação is dropped: Treino's rows stay, and the listing fails
            // rather than give them as Observação's roles.
            let (server, state) = server_with(Some(Some(0)), |menu| {
                menu.dropped = (0..10).map(|nth| (1, nth)).collect();
            });
            let _env = BridgeEnv::set(server.addr());
            let error =
                super::super::staff_advert_place(&json!({"department": "Observação"})).unwrap_err();
            assert_eq!(error.code, Code::NotConfirmed);
            let menu = state.lock().unwrap();
            assert!(menu.placed.is_none());
            assert_eq!(menu.presses, ["0/menu/0/1/dd", "0/menu/0/1/dd"]);
        }

        #[test]
        fn a_department_whose_submenu_never_replaces_the_last_one_fails() {
            let (server, state) = server_with(None, |menu| {
                menu.dropped = (0..10).map(|nth| (1, nth)).collect();
            });
            let _env = BridgeEnv::set(server.addr());
            let error = super::super::staff_advert_place(&json!({})).unwrap_err();
            assert_eq!(error.code, Code::NotConfirmed);
            assert!(state.lock().unwrap().placed.is_none());
        }
    }

    #[test]
    #[test]
    fn filter_sections_handles_scrollview_h0_container_paths_on_fm27_build_27314995() {
        let mk = |path: &str, value: &str| {
            Element::parse(&json!({
                "path": path,
                "name": "CheckboxDefault",
                "type": "SICheckBox",
                "value": value,
                "shown": true,
                "enabled": true,
                "ancestors": ["filterobjectlist", "FloatingElement"],
            }))
        };
        let list = FilterList {
            containers: vec![
                "0/22/0/0/1/0/0/0/0/0/0/h0/0/0".into(),
                "0/22/0/0/1/0/0/0/0/0/0/0/0/0/0/1/0/0/h0/0/0".into(),
                "0/22/0/0/1/0/0/0/0/0/0/0/1/0/0/1/0/0/h0/0/0".into(),
            ],
            boxes: vec![
                mk(
                    "0/22/0/0/1/0/0/0/0/0/0/0/0/0/0/1/0/0/0/0/0/0/0/0/0/0",
                    "true",
                ),
                mk(
                    "0/22/0/0/1/0/0/0/0/0/0/0/0/0/0/1/0/0/0/1/0/0/0/0/0/0",
                    "true",
                ),
                mk(
                    "0/22/0/0/1/0/0/0/0/0/0/0/0/0/0/1/0/0/0/2/0/0/0/0/0/0",
                    "true",
                ),
                mk(
                    "0/22/0/0/1/0/0/0/0/0/0/0/0/0/0/1/0/0/0/3/0/0/0/0/0/0",
                    "true",
                ),
            ],
        };
        let sections = filter_sections(&list);
        let job_scope = sections.get(&0).expect("section 0 (Job Scope)");
        assert_eq!(job_scope.len(), 4);
        assert!(job_scope.contains_key(&1));
        assert!(job_scope.contains_key(&2));
        assert!(job_scope.contains_key(&3));
    }

    fn job_market_filter_button_skips_apply_for_all_jobs_on_fm27_build_27314995() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake;

        for (apply_label, filter_label) in [
            ("Apply for all jobs", "Filter"),
            ("Candidatar-se a todos os empregos", "Filtrar"),
        ] {
            let elements = vec![
                fake::element("0/7", Some("JobMarketReport"), "View", None, &[]),
                fake::element(
                    "0/7/1",
                    Some(JOB_TABLE_ACTIONS),
                    "View",
                    None,
                    &["header", JOB_TABLE_BLOCK, "JobMarketReport"],
                ),
                fake::element(
                    "0/7/1/0/2",
                    None,
                    "SIText",
                    Some(apply_label),
                    &[
                        "SimpleButton",
                        "apply-for-all-jobs",
                        JOB_TABLE_ACTIONS,
                        "header",
                        JOB_TABLE_BLOCK,
                    ],
                ),
                fake::element(
                    "0/7/1/1/0",
                    None,
                    "SIText",
                    Some(filter_label),
                    &[JOB_TABLE_ACTIONS, "header", JOB_TABLE_BLOCK],
                ),
            ];
            let server = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let res = match req["op"].as_str().unwrap() {
                    "ui_find" => fake::find(&elements, &req),
                    "translations" => json!({ "strings": {} }),
                    other => panic!("unexpected op {other}"),
                };
                json!({ "id": id_of(line), "ok": true, "result": res }).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let btn = filter_button("0/7").expect("must find Filter button (#424)");
            assert_eq!(btn.path, "0/7/1/1/0");
            assert_eq!(btn.text.as_deref(), Some(filter_label));
        }
    }
}
