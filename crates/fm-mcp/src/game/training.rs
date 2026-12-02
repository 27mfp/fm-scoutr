//! Live training screens composed in Rust on the UI bridge primitives (ADR 0011):
//! - `TrainingIntensityCard` (`TrainingScreen` -> "Intensidade de Treino")
//! - `MentoringCard` (`TrainingScreen` -> "Orientar")

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{
    Element, find, labels, not_confirmed, open_panels, pause, press, shown, strip_markup, wait_for,
    wait_for_panel,
};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const TRAINING_SCREEN: &str = "TrainingScreen";
const INTENSITY_CARD: &str = "TrainingIntensityCard";
const MENTORING_CARD: &str = "MentoringCard";
const SECONDARY_TABS: &str = "SecondaryTabsList";
const INTENSITY_TABS: [&str; 2] = ["intensidade de treino", "training intensity"];
const MENTORING_TABS: [&str; 2] = ["orientar", "mentoring"];
const ASK_ASSISTANT_PREFIXES: [&str; 2] = ["pedir a ", "ask "];
const ASK_ASSISTANT_KEYWORDS: [&str; 2] = ["mentoria", "mentoring"];

fn panel_open(panel: &str) -> Result<bool, ToolError> {
    Ok(open_panels()?.iter().any(|open| open == panel))
}

fn plain(el: &Element) -> Option<String> {
    let text = strip_markup(el.text.as_deref()?);
    (!text.is_empty()).then_some(text)
}

fn matches_any(label: &str, candidates: &[&str]) -> bool {
    let lower = label.trim().to_lowercase();
    candidates.iter().any(|want| lower == *want)
}

/// Open a child card from `TrainingScreen`'s secondary tabs (`TrainingIntensityCard` or
/// `MentoringCard`).
fn open_training_card(card_panel: &str, tab_labels: &[&str]) -> Result<String, ToolError> {
    if !panel_open(card_panel)? {
        if !panel_open(TRAINING_SCREEN)? {
            bridge::open_tab(Some(TRAINING_SCREEN))?;
            wait_for_panel(card_panel, TRAINING_SCREEN)?;
            pause();
        }
        let tab = wait_for(card_panel, "the training secondary tab showing", || {
            Ok(shown(json!({"type": "SIText", "limit": 80}))?
                .into_iter()
                .find(|el| {
                    el.under(SECONDARY_TABS)
                        && plain(el)
                            .as_deref()
                            .is_some_and(|l| matches_any(l, tab_labels))
                }))
        })?;
        press(&tab)?;
        wait_for_panel(card_panel, card_panel)?;
        pause();
    }
    find(json!({"name": card_panel, "limit": 3}))?
        .into_iter()
        .next()
        .map(|el| el.path)
        .ok_or_else(|| {
            not_confirmed(
                card_panel,
                format!("{card_panel} is open but no element carries its name"),
            )
        })
}

/// Read the 5 condition-band rows (`ConditionText` + its `SIDropdown`) on `TrainingIntensityCard`.
fn read_intensity_bands(card: &str) -> Result<Vec<(String, Element, String)>, ToolError> {
    let conds = shown(json!({"name": "ConditionText", "under": card, "limit": 10}))?;
    let dropdowns = shown(json!({"type": "SIDropdown", "under": card, "limit": 10}))?;
    let dd_labels = labels(&dropdowns)?;
    let mut bands = Vec::new();
    for (cond, (dd, label)) in conds.into_iter().zip(dropdowns.into_iter().zip(dd_labels)) {
        let Some(condition) = plain(&cond) else {
            continue;
        };
        let intensity = label.map(|t| strip_markup(&t)).unwrap_or_default();
        bands.push((condition, dd, intensity));
    }
    Ok(bands)
}

/// The `game_training_intensity_read` tool: open `TrainingIntensityCard` and read the automatic
/// training intensity for each physical condition band.
pub fn training_intensity_read(_arguments: &Value) -> ToolResult {
    let card = open_training_card(INTENSITY_CARD, &INTENSITY_TABS)?;
    let bands = read_intensity_bands(&card)?;
    let rows: Vec<Value> = bands
        .into_iter()
        .enumerate()
        .map(|(index, (condition, dd, intensity))| {
            json!({
                "index": index,
                "condition": condition,
                "intensity": intensity,
                "enabled": dd.enabled,
            })
        })
        .collect();
    Ok(json!({
        "count": rows.len(),
        "bands": rows,
    }))
}

/// The `game_training_intensity_set` tool: change the automatic training intensity for one
/// condition band (by 0-based `index` or `condition` label) on `TrainingIntensityCard`.
pub fn training_intensity_set(arguments: &Value) -> ToolResult {
    let index = arguments
        .get("index")
        .and_then(Value::as_u64)
        .map(|v| v as usize);
    let condition_arg = arguments
        .get("condition")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let intensity_arg = arguments
        .get("intensity")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "intensity must be a non-empty string",
                "Pass intensity as the option label shown in the dropdown (for example \"Intensidade Normal\", \"Meia Intensidade\", \"Intensidade Dupla\").",
            )
        })?;
    if index.is_none() && condition_arg.is_none() {
        return Err(ToolError::invalid(
            "pass either index (0..4) or condition to identify the band",
            "Call game_training_intensity_read to see each band's index and condition label.",
        ));
    }

    let card = open_training_card(INTENSITY_CARD, &INTENSITY_TABS)?;
    let bands = read_intensity_bands(&card)?;
    let chosen_idx = match (index, condition_arg) {
        (Some(i), _) if i < bands.len() => i,
        (Some(i), _) => {
            return Err(ToolError::invalid(
                format!("band index {i} is out of range (0..{})", bands.len()),
                "Call game_training_intensity_read to see the available bands.",
            ));
        }
        (None, Some(want)) => {
            let needle = want.to_lowercase();
            bands
                .iter()
                .position(|(cond, _, _)| {
                    cond.to_lowercase() == needle || cond.to_lowercase().contains(&needle)
                })
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("no condition band matches {want:?}"),
                        "Pass one of the condition labels returned by game_training_intensity_read.",
                    )
                })?
        }
        (None, None) => unreachable!(),
    };

    let (condition, dropdown, before) = bands[chosen_idx].clone();
    if before.eq_ignore_ascii_case(intensity_arg) {
        return Ok(json!({
            "confirmed": true,
            "changed": false,
            "index": chosen_idx,
            "condition": condition,
            "before": before,
            "after": before,
        }));
    }
    if !dropdown.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the intensity dropdown for {condition:?} is disabled"),
            "Check if the assistant manager controls training.",
        ));
    }

    press(&dropdown)?;
    let options = wait_for(INTENSITY_CARD, "the intensity dropdown opening", || {
        let rows = shown(json!({"type": "DropdownRow", "limit": 20}))?;
        Ok((!rows.is_empty()).then_some(rows))
    })?;
    let option_labels = labels(&options)?;
    let needle = intensity_arg.to_lowercase();
    let matched = options
        .iter()
        .zip(&option_labels)
        .find(|(_, label)| {
            label.as_deref().is_some_and(|t| {
                let clean = strip_markup(t).to_lowercase();
                clean == needle || clean.contains(&needle)
            })
        })
        .map(|(el, _)| el);

    let Some(option_el) = matched else {
        // Close the open dropdown by pressing the row matching `before` so nothing changes.
        let keep = options
            .iter()
            .zip(&option_labels)
            .find(|(_, label)| {
                label
                    .as_deref()
                    .is_some_and(|t| strip_markup(t).eq_ignore_ascii_case(&before))
            })
            .map(|(el, _)| el)
            .or_else(|| options.iter().find(|o| o.enabled));
        if let Some(fallback) = keep {
            let _ = press(fallback);
        }
        let offered: Vec<String> = option_labels
            .into_iter()
            .flatten()
            .map(|t| strip_markup(&t))
            .collect();
        return Err(ToolError::invalid(
            format!("{intensity_arg:?} is not an intensity option for {condition:?}"),
            "Pass one of the listed options.",
        )
        .with_details(json!({ "options": offered })));
    };

    press(option_el)?;
    pause();
    let after_bands = read_intensity_bands(&card)?;
    let after = after_bands
        .get(chosen_idx)
        .map(|(_, _, val)| val.clone())
        .unwrap_or_default();
    if !after.to_lowercase().contains(&needle) && after == before {
        return Err(not_confirmed(
            INTENSITY_CARD,
            format!(
                "pressed {intensity_arg:?} for {condition:?} but the dropdown still reads {after:?}"
            ),
        ));
    }

    Ok(json!({
        "confirmed": true,
        "changed": after != before,
        "index": chosen_idx,
        "condition": condition,
        "before": before,
        "after": after,
    }))
}

/// The `game_mentoring_read` tool: open `MentoringCard` (`TrainingScreen` -> "Orientar") and read
/// the current mentoring groups and available actions (or optionally ask the assistant to assign
/// mentoring groups with `ask_assistant: true`).
pub fn mentoring_manage(arguments: &Value) -> ToolResult {
    let ask_assistant = arguments
        .get("ask_assistant")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let card = open_training_card(MENTORING_CARD, &MENTORING_TABS)?;

    let mut asked = None;
    if ask_assistant {
        let btn = shown(json!({"type": "SIText", "under": card, "limit": 80}))?
            .into_iter()
            .find(|el| {
                plain(el).is_some_and(|text| {
                    let lower = text.to_lowercase();
                    ASK_ASSISTANT_PREFIXES.iter().any(|p| lower.starts_with(p))
                        && ASK_ASSISTANT_KEYWORDS.iter().any(|k| lower.contains(k))
                })
            })
            .ok_or_else(|| {
                not_confirmed(
                    MENTORING_CARD,
                    "MentoringCard shows no ask-assistant button to assign mentoring groups",
                )
            })?;
        let label = plain(&btn).unwrap_or_default();
        press(&btn)?;
        pause();
        pause();
        asked = Some(label);
    }

    let raw = shown(json!({"type": "SIText", "under": card, "limit": 120}))?;
    let texts: Vec<String> = raw.into_iter().filter_map(|el| plain(&el)).collect();
    let empty_notice = texts.iter().any(|t| {
        let l = t.to_lowercase();
        l.contains("não tens grupos de mentoria") || l.contains("no mentoring groups")
    });
    let actions: Vec<String> = texts
        .iter()
        .filter(|t| {
            let l = t.to_lowercase();
            l.contains("criar novo grupo")
                || l.contains("create new mentoring")
                || (ASK_ASSISTANT_PREFIXES.iter().any(|p| l.starts_with(p))
                    && ASK_ASSISTANT_KEYWORDS.iter().any(|k| l.contains(k)))
        })
        .cloned()
        .collect();

    Ok(json!({
        "asked_assistant": asked,
        "has_groups": !empty_notice,
        "actions": actions,
        "texts": texts,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn training_intensity_set_validates_arguments_before_the_game() {
        let missing_int = training_intensity_set(&json!({"index": 0})).unwrap_err();
        assert_eq!(missing_int.code, Code::InvalidArgument);

        let missing_band = training_intensity_set(&json!({"intensity": "Normal"})).unwrap_err();
        assert_eq!(missing_band.code, Code::InvalidArgument);
    }
}
