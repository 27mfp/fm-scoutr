//! Live tactical effectiveness and per-slot role fit (#53), read directly from FM 27's live
//! bindings on `TacticalPlannerTool` without clicking dropdowns (ADR 0012).
//!
//! Reads:
//! - Team-level `TacticalEffectiveness` (`OverallEffectiveness`, `TacticalUnderstanding` and its
//!   sub-areas, `PlayerAbility`, `PlayerBuyIn`, `NextMatchInformation`, `StatusFlags`).
//! - Per-slot `Table7.Items.<row>` bindings: `teamselectionref` (`Index`, `PlayerIndex`),
//!   `effectiveness.OverallEffectiveness`, `starrating`, in-possession (`.3.1.2.4.`) and
//!   out-of-possession (`.4.1.2.4.`) `Tactic.AvailableRolesDropdown` (`Role`, `TacticsRoleName`,
//!   `Selected`, `StarRange`), and optionally candidate players from `PlayerColumnDropdownOptions`.
//! - Available tactic slots from `tactics-picker` (and optionally iterates slots with
//!   `all_slots: true`, restoring the originally active tactic).
//!
//! 100% fog-of-war safe: reads only what the live game UI shows.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::roles;
use crate::game::tactics::{Picker, parse_picker};
use crate::game::team_sheet::{self, SheetRow};
use crate::game::ui::{panel_open, pause, press, shown, strip_markup, wait_for, wait_for_panel};
use crate::reply::{Backend, Code, ToolError, ToolResult};

const TACTIC_TOOL: &str = "TacticalPlannerTool";

/// Strip FM's embedded rich-link control bytes (`\x01<base64>\x02<display>\x01`) plus markup tags.
pub(crate) fn clean_fm_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x01 {
            // Skip payload until 0x02 (start of display text) or next 0x01 (end of link).
            i += 1;
            let mut found_display = false;
            while i < bytes.len() {
                if bytes[i] == 0x02 {
                    i += 1;
                    found_display = true;
                    break;
                }
                if bytes[i] == 0x01 {
                    i += 1;
                    break;
                }
                i += 1;
            }
            if found_display {
                // Copy UTF-8 display text until closing 0x01.
                let start = i;
                while i < bytes.len() && bytes[i] != 0x01 {
                    i += 1;
                }
                out.push_str(&raw[start..i]);
                if i < bytes.len() && bytes[i] == 0x01 {
                    i += 1;
                }
            }
        } else {
            let ch = raw[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    strip_markup(&out)
}

/// Extract a `{min, max}` score from an `OverallEffectiveness` / `StarRange` object.
fn score_range(value: Option<&Value>) -> Option<Value> {
    let obj = value?.as_object()?;
    let min = obj.get("MinValue").and_then(Value::as_i64)?;
    let max = obj.get("MaxValue").and_then(Value::as_i64).unwrap_or(min);
    let mut out = json!({ "min": min, "max": max });
    if min == max {
        out["value"] = json!(min);
    }
    if let Some(uses_range) = obj.get("UsesRange").and_then(Value::as_bool) {
        out["uses_range"] = json!(uses_range);
    }
    Some(out)
}

/// Extract a star rating (0..20 raw scale -> 0.0..5.0 stars).
fn star_range(value: Option<&Value>) -> Option<Value> {
    let obj = value?.as_object()?;
    let min = obj.get("MinValue").and_then(Value::as_i64)?;
    let max = obj.get("MaxValue").and_then(Value::as_i64).unwrap_or(min);
    Some(json!({
        "rating_min": min,
        "rating_max": max,
        "stars_min": (min as f64) / 4.0,
        "stars_max": (max as f64) / 4.0,
    }))
}

fn advice_json(value: Option<&Value>) -> Option<Value> {
    let obj = value?.as_object()?;
    let text = obj.get("Text").and_then(Value::as_str).map(clean_fm_text)?;
    if text.is_empty() {
        return None;
    }
    Some(json!({
        "text": text,
        "is_pro": obj.get("IsPro").and_then(Value::as_bool),
    }))
}

fn area_score(parent: &Value, key: &str) -> Option<Value> {
    let area = parent.get(key)?;
    score_range(area.get("OverallEffectiveness").or_else(|| {
        area.get("AsKeyFactor")
            .and_then(|kf| kf.get("OverallEffectiveness"))
    }))
}

/// Parse the team-level `TacticalEffectiveness` record into a clean JSON summary.
pub(crate) fn parse_team_effectiveness(
    eff_record: &Value,
    understanding_record: Option<&Value>,
) -> Value {
    let overall = score_range(eff_record.get("OverallEffectiveness"));

    let understanding = understanding_record.or_else(|| eff_record.get("TacticalUnderstanding"));
    let understanding_json = understanding.map(|u| {
        json!({
            "overall": score_range(u.get("OverallEffectiveness")),
            "build_up_strategy": area_score(u, "BuildUpStrategy"),
            "chance_creation": area_score(u, "ChanceCreation"),
            "in_possession_shape": area_score(u, "InPossessionShape"),
            "out_of_possession_shape": area_score(u, "OutOfPossessionShape"),
            "line_of_engagement": area_score(u, "LineOfEngagement"),
            "passing_style": area_score(u, "PassingStyle"),
            "pressing_intensity": area_score(u, "PressingIntensity"),
            "pressing_trap": area_score(u, "PressingTrap"),
            "tactical_complexity": area_score(u, "TacticalComplexity"),
            "tactical_ability": score_range(
                u.get("TacticalAbilityKeyFactor")
                    .and_then(|kf| kf.get("OverallEffectiveness"))
            ),
            "advice_areas": advice_json(u.get("AdviceForTacticalAreas")),
            "advice_comprehension": advice_json(u.get("AdviceForTacticalComprehension")),
        })
    });

    let player_ability = eff_record.get("PlayerAbility").map(|pa| {
        json!({
            "overall": score_range(
                pa.get("OverallEffectiveness")
                    .or_else(|| pa.get("CapabilityKeyFactor").and_then(|kf| kf.get("OverallEffectiveness")))
            ),
            "advice": advice_json(pa.get("AdviceForComponent")),
        })
    });

    let player_buy_in = eff_record.get("PlayerBuyIn").map(|pb| {
        json!({
            "overall": score_range(
                pb.get("OverallEffectiveness")
                    .or_else(|| pb.get("ManagerSupportKeyFactor").and_then(|kf| kf.get("OverallEffectiveness")))
            ),
            "advice": advice_json(pb.get("AdviceForComponent")),
        })
    });

    let next_match = eff_record.get("NextMatchInformation").map(|nm| {
        json!({
            "overall": score_range(
                nm.get("OverallEffectiveness")
                    .or_else(|| nm.get("OppositionPlayerKnowledgeKeyFactor").and_then(|kf| kf.get("OverallEffectiveness")))
            ),
            "advice": advice_json(nm.get("AdviceForComponent")),
        })
    });

    let active_warnings: Vec<String> = eff_record
        .get("StatusFlags")
        .and_then(Value::as_object)
        .map(|flags| {
            flags
                .iter()
                .filter(|(_, v)| v.as_bool() == Some(true))
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();

    json!({
        "overall": overall,
        "understanding": understanding_json,
        "player_ability": player_ability,
        "player_buy_in": player_buy_in,
        "next_match": next_match,
        "warnings": active_warnings,
    })
}

/// Extract the `Table7.Items.<row_key>` key from a binding path.
pub(crate) fn table_row_key(path: &str) -> Option<&str> {
    let rest = path.split("Table7.Items.").nth(1)?;
    let key = rest.split('.').next()?;
    (!key.is_empty()).then_some(key)
}

/// Extract whether an `AvailableRolesDropdown` path belongs to `in_possession` or `out_of_possession`.
pub(crate) fn role_phase_from_path(path: &str) -> &'static str {
    if path.contains(".6.5.4.") {
        "out_of_possession"
    } else {
        "in_possession"
    }
}

/// Parse one `AvailableRolesDropdown` bound record into a role-fit entry (skips non-role menu items).
pub(crate) fn parse_role_option(record: &Value) -> Option<Value> {
    let row_data = record.get("RowData")?;
    let display = row_data.get("DisplayValue")?.as_object()?;
    let role_name = display.get("TacticsRoleName").and_then(Value::as_str)?;
    let role_id = display.get("Role").and_then(Value::as_u64);
    let selected = display
        .get("Selected")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let stars = star_range(display.get("StarRange"));
    Some(json!({
        "role_id": role_id,
        "role_name": strip_markup(role_name),
        "selected": selected,
        "fit": stars,
    }))
}

/// Parse one `PlayerColumnDropdownOptions` bound record into a candidate player entry.
pub(crate) fn parse_candidate_option(
    record: &Value,
    people_by_index: &HashMap<i64, String>,
) -> Option<Value> {
    let row_data = record.get("RowData")?;
    let display = row_data.get("DisplayValue")?.as_object()?;
    let player_index = display.get("Index").and_then(Value::as_i64)?;
    let selection_index = display
        .get("PlayerTeamSelectionIndex")
        .and_then(Value::as_i64);
    let fit = star_range(display.get("StarRange"));
    Some(json!({
        "player_index": player_index,
        "player": people_by_index.get(&player_index),
        "current_selection_slot": selection_index,
        "fit": fit,
    }))
}

fn require_records(filter: &str, record_has: &[&str], limit: u32) -> Result<Vec<Value>, ToolError> {
    let Some(reply) = bridge::ui_bound_records_limit(Some(filter), record_has, Some(limit))? else {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the installed FmAgent.dll does not support ui_bindings",
            "Build and install the current FmAgent.dll (fm-mcp setup), then retry.",
        ));
    };
    Ok(reply["records"].as_array().cloned().unwrap_or_default())
}

/// Read the active tactic's team effectiveness + per-slot role fit from the open `TacticalPlannerTool`.
fn read_active_snapshot(
    slot_filter: Option<i64>,
    player_filter: Option<&str>,
    include_candidates: bool,
) -> Result<Value, ToolError> {
    // 1. Wait briefly for TacticalEffectiveness to bind.
    let team_eff_records = wait_for(
        TACTIC_TOOL,
        "TacticalEffectiveness binding on TacticalPlannerTool",
        || {
            let recs = require_records(
                "TacticalEffectiveness",
                &["OverallEffectiveness", "TacticalUnderstanding"],
                16,
            )?;
            Ok((!recs.is_empty()).then_some(recs))
        },
    )?;

    let team_eff_rec = &team_eff_records[0]["record"];
    let understanding_recs = require_records(
        "TacticalEffectiveness.TacticalUnderstanding",
        &["BuildUpStrategy"],
        8,
    )?;
    let understanding_rec = understanding_recs.first().map(|r| &r["record"]);
    let effectiveness = parse_team_effectiveness(team_eff_rec, understanding_rec);

    // 2. Resolve human player display names and position labels from the tactics table + people().
    let mut name_by_slot: HashMap<i64, (String, Option<String>)> = HashMap::new();
    let mut name_by_player_index: HashMap<i64, String> = HashMap::new();
    if let Ok(people_reply) = bridge::people(None)
        && let Ok(scroll) = team_sheet::table_scroll()
        && let Ok(mut sheet_rows) = team_sheet::rows_at(&scroll)
    {
        sheet_rows.sort_by_key(|row: &SheetRow| match row.place {
            "pitch" => 0,
            "bench" => 1,
            _ => 2,
        });
        let order = roles::table_order(&roles::slots_in(&people_reply));
        let indexes = team_sheet::selection_indexes(&sheet_rows, order.as_deref());
        let people_arr = people_reply["people"].as_array();
        for (row, sel_idx) in sheet_rows.into_iter().zip(indexes) {
            if let Some(sel) = sel_idx {
                name_by_slot.insert(sel, (row.name.clone(), row.slot.clone()));
                if let Some(pidx) = people_arr.and_then(|arr| {
                    arr.iter()
                        .find(|p| p["selection_index"].as_i64() == Some(sel))
                        .and_then(|p| p["player_index"].as_i64())
                }) {
                    name_by_player_index.insert(pidx, row.name);
                }
            }
        }
    }

    // 3. Collect per-row slot & player identity from `teamselectionref`.
    #[derive(Default)]
    struct RowInfo {
        slot: Option<i64>,
        position: Option<String>,
        player_index: Option<i64>,
        player_name: Option<String>,
        effectiveness: Option<Value>,
        current_star_fit: Option<Value>,
        in_possession_roles: Vec<Value>,
        out_of_possession_roles: Vec<Value>,
        candidates: Vec<Value>,
    }

    let mut by_row: HashMap<String, RowInfo> = HashMap::new();
    for item in require_records("teamselectionref", &["PlayerIndex"], 120)? {
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(row_key) = table_row_key(path) else {
            continue;
        };
        let rec = &item["record"];
        let entry = by_row.entry(row_key.to_string()).or_default();
        if entry.slot.is_none() {
            entry.slot = rec.get("Index").and_then(Value::as_i64);
        }
        if entry.player_index.is_none()
            && let Some(pidx) = rec.get("PlayerIndex").and_then(Value::as_i64)
        {
            entry.player_index = Some(pidx);
        }
        if entry.player_name.is_none() {
            if let Some(sel) = entry.slot
                && let Some((name, pos)) = name_by_slot.get(&sel)
            {
                entry.player_name = Some(name.clone());
                entry.position = pos.clone();
            } else if let Some(pidx) = entry.player_index
                && let Some(name) = name_by_player_index.get(&pidx)
            {
                entry.player_name = Some(name.clone());
            }
        }
    }

    // 4. Per-row player tactical effectiveness.
    for item in require_records("effectiveness.OverallEffectiveness", &["MinValue"], 120)? {
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(row_key) = table_row_key(path) else {
            continue;
        };
        if let Some(entry) = by_row.get_mut(row_key)
            && entry.effectiveness.is_none()
        {
            entry.effectiveness = score_range(Some(&item["record"]));
        }
    }

    // 5. Per-row current role star rating.
    for item in require_records("starrating", &["MinValue"], 120)? {
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(row_key) = table_row_key(path) else {
            continue;
        };
        if let Some(entry) = by_row.get_mut(row_key)
            && entry.current_star_fit.is_none()
        {
            entry.current_star_fit = star_range(Some(&item["record"]));
        }
    }

    // 6. Per-row role fit across every available role (in-possession & out-of-possession).
    for item in require_records("AvailableRolesDropdown", &["RowData"], 500)? {
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(row_key) = table_row_key(path) else {
            continue;
        };
        let Some(role) = parse_role_option(&item["record"]) else {
            continue;
        };
        if let Some(entry) = by_row.get_mut(row_key) {
            if role_phase_from_path(path) == "out_of_possession" {
                entry.out_of_possession_roles.push(role);
            } else {
                entry.in_possession_roles.push(role);
            }
        }
    }

    // 7. Optional candidate players per slot.
    if include_candidates {
        for item in require_records("PlayerColumnDropdownOptions", &["RowData"], 500)? {
            let Some(path) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            let Some(row_key) = table_row_key(path) else {
                continue;
            };
            let Some(cand) = parse_candidate_option(&item["record"], &name_by_player_index) else {
                continue;
            };
            if let Some(entry) = by_row.get_mut(row_key) {
                entry.candidates.push(cand);
            }
        }
    }

    // Sort by slot index (0..10 starters first, then bench/others).
    let mut ordered: BTreeMap<(i64, String), RowInfo> = BTreeMap::new();
    for (row_key, info) in by_row {
        let sort_slot = info.slot.unwrap_or(999);
        if let Some(want_slot) = slot_filter
            && info.slot != Some(want_slot)
        {
            continue;
        }
        if let Some(want_player) = player_filter {
            let matches = info.player_name.as_deref().is_some_and(|name| {
                name.to_ascii_lowercase()
                    .contains(&want_player.to_ascii_lowercase())
            });
            if !matches {
                continue;
            }
        }
        ordered.insert((sort_slot, row_key), info);
    }

    let slots: Vec<Value> = ordered
        .into_values()
        .map(|info| {
            let mut obj = json!({
                "slot": info.slot,
                "position": info.position,
                "player_index": info.player_index,
                "player": info.player_name,
                "effectiveness": info.effectiveness,
                "current_role_fit": info.current_star_fit,
                "in_possession_roles": info.in_possession_roles,
                "out_of_possession_roles": info.out_of_possession_roles,
            });
            if include_candidates {
                obj["candidates"] = json!(info.candidates);
            }
            obj
        })
        .collect();

    Ok(json!({
        "effectiveness": effectiveness,
        "slots_count": slots.len(),
        "slots": slots,
    }))
}

/// Read the tactic slots shown in `tactics-picker` using `tactics::parse_picker` without clicking.
fn read_tactic_picker() -> Result<Picker, ToolError> {
    Ok(parse_picker(&shown(json!({ "type": "SIText" }))?))
}

/// The `game_tactic_effectiveness_read` tool: read team tactical effectiveness breakdown and
/// per-slot role fit ratings directly from live `TacticalPlannerTool` bindings (fog-on safe).
pub fn tactic_effectiveness_read(arguments: &Value) -> ToolResult {
    let slot_filter = arguments.get("slot").and_then(Value::as_i64);
    let player_filter = arguments
        .get("player")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let include_candidates = arguments
        .get("include_candidates")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let all_slots = arguments
        .get("all_slots")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if !panel_open(TACTIC_TOOL)? {
        bridge::open_tab(Some(TACTIC_TOOL))?;
        wait_for_panel(TACTIC_TOOL, TACTIC_TOOL)?;
        pause();
    }

    let picker = read_tactic_picker().unwrap_or_default();
    let active_snapshot = read_active_snapshot(slot_filter, player_filter, include_candidates)?;

    let mut tactic_slots: Vec<Value> = Vec::new();
    if let Some((active_num, active_label)) = &picker.active {
        tactic_slots.push(json!({
            "tactic_slot": active_num,
            "name": active_label,
            "active": true,
            "effectiveness": active_snapshot["effectiveness"],
        }));
        for (other_num, btn) in &picker.others {
            if all_slots {
                if press(btn).is_ok() {
                    pause();
                    pause();
                    let label = read_tactic_picker()
                        .ok()
                        .and_then(|p| p.active.map(|(_, l)| l))
                        .unwrap_or_default();
                    let snap = read_active_snapshot(None, None, false).ok();
                    tactic_slots.push(json!({
                        "tactic_slot": other_num,
                        "name": label,
                        "active": false,
                        "effectiveness": snap.map(|s| s["effectiveness"].clone()).unwrap_or(Value::Null),
                    }));
                }
            } else {
                tactic_slots.push(json!({
                    "tactic_slot": other_num,
                    "name": null,
                    "active": false,
                    "effectiveness": null,
                }));
            }
        }
        // Restore originally active slot if we switched.
        if all_slots
            && !picker.others.is_empty()
            && let Ok(now_picker) = read_tactic_picker()
            && let Some((_, orig_btn)) = now_picker.others.iter().find(|(n, _)| n == active_num)
        {
            let _ = press(orig_btn);
            pause();
        }
        tactic_slots.sort_by_key(|s| s["tactic_slot"].as_u64().unwrap_or(99));
    }

    Ok(json!({
        "fog_of_war_safe": true,
        "tactic_slots": tactic_slots,
        "effectiveness": active_snapshot["effectiveness"],
        "slots_count": active_snapshot["slots_count"],
        "slots": active_snapshot["slots"],
        "scale_note": "Effectiveness scores are 0-100; role fit ratings are FM's 0-20 scale (stars = rating / 4.0, 0.0-5.0 stars).",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_fm_text_strips_embedded_link_headers_and_keeps_display_text() {
        let raw = "Temos conhecimento do \x01AwAAACAxMTE\x02Santa Clara\x01.";
        assert_eq!(clean_fm_text(raw), "Temos conhecimento do Santa Clara.");
    }

    #[test]
    fn table_row_key_and_phase_parse_live_binding_paths() {
        let ip = "549f.Table7.Items.A.row-remapper2.6.5.3.1.2.4.Tactic.AvailableRolesDropdown";
        let oop = "549f.Table7.Items.0.row-remapper3.6.5.4.1.2.4.Tactic.AvailableRolesDropdown";
        assert_eq!(table_row_key(ip), Some("A"));
        assert_eq!(table_row_key(oop), Some("0"));
        assert_eq!(role_phase_from_path(ip), "in_possession");
        assert_eq!(role_phase_from_path(oop), "out_of_possession");
    }

    #[test]
    fn parse_role_option_decodes_role_and_skips_menu_navigation_items() {
        let role = json!({
            "RowData": {
                "PropertyValue": 1,
                "DisplayValue": {
                    "Role": 4398046511104u64,
                    "StarRange": {"MinValue": 14, "MaxValue": 14, "IsScoutsOpinion": false},
                    "Selected": true,
                    "TacticsRoleName": "Avançado"
                }
            }
        });
        let parsed = parse_role_option(&role).unwrap();
        assert_eq!(parsed["role_name"], json!("Avançado"));
        assert_eq!(parsed["selected"], json!(true));
        assert_eq!(parsed["fit"]["rating_min"], json!(14));
        assert_eq!(parsed["fit"]["stars_min"], json!(3.5));

        let nav = json!({
            "RowData": {
                "PropertyValue": 0,
                "DisplayValue": "Ir para Selecção da função"
            }
        });
        assert!(parse_role_option(&nav).is_none());
    }

    #[test]
    fn parse_team_effectiveness_extracts_overall_understanding_and_warnings() {
        let eff = json!({
            "OverallEffectiveness": {"MinValue": 65, "MaxValue": 65, "UsesRange": false},
            "StatusFlags": {"IncompleteLineupWarning": false, "PlayerBelowThresholdWarning": true},
            "PlayerAbility": {
                "AdviceForComponent": {"IsPro": true, "Text": "Good fit."}
            }
        });
        let understanding = json!({
            "OverallEffectiveness": {"MinValue": 56, "MaxValue": 56, "UsesRange": false},
            "BuildUpStrategy": {"AsKeyFactor": {"OverallEffectiveness": {"MinValue": 44, "MaxValue": 44}}},
            "PressingTrap": {"AsKeyFactor": {"OverallEffectiveness": {"MinValue": 65, "MaxValue": 65}}},
            "AdviceForTacticalAreas": {"IsPro": false, "Text": "Train pressing."}
        });
        let parsed = parse_team_effectiveness(&eff, Some(&understanding));
        assert_eq!(parsed["overall"]["value"], json!(65));
        assert_eq!(parsed["understanding"]["overall"]["value"], json!(56));
        assert_eq!(
            parsed["understanding"]["build_up_strategy"]["value"],
            json!(44)
        );
        assert_eq!(parsed["understanding"]["pressing_trap"]["value"], json!(65));
        assert_eq!(parsed["warnings"], json!(["PlayerBelowThresholdWarning"]));
    }
}
