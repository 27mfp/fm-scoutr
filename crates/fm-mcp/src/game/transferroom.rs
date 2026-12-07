//! Live TransferRoom (`TransferRoomOutTool`, `TransferRoomInTool`, #137) and Scout
//! Recommendations (`RecruitmentPlayerRecommendationsCard`, #138) readers composed in Rust over
//! the UI bridge primitives (ADR 0011, ADR 0012).
//!
//! 100% fog-of-war safe: reads only what the live game UI shows.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::scouting::position_matches_filter;
use crate::game::secondary_tabs::open_by_event;
use crate::game::ui::{
    Element, find, not_confirmed, pause, plain, press, shown, wait_for, wait_for_panel,
};
use crate::reply::{ToolError, ToolResult};

const RECRUITMENT_SCREEN: &str = "RecruitmentScreen";
const TRANSFERROOM_OUT: &str = "TransferRoomOutTool";
const TRANSFERROOM_IN: &str = "TransferRoomInTool";
const RECOMMENDATIONS_CARD: &str = "RecruitmentPlayerRecommendationsCard";

/// Extract an integer inside parentheses, e.g. `"Oportunidades (35)"` -> `Some(35)`.
pub(crate) fn extract_paren_count(text: &str) -> Option<u32> {
    let start = text.rfind('(')?;
    let end = text[start + 1..].find(')')?;
    text[start + 1..start + 1 + end].trim().parse::<u32>().ok()
}

/// Extract a leading integer token, e.g. `"36 Jogadores Recomendados"` -> `Some(36)`.
pub(crate) fn extract_leading_u32(text: &str) -> Option<u32> {
    text.split_whitespace().next()?.parse::<u32>().ok()
}

/// Treat placeholder cells (`"-"`, `"–"`, `"—"`) as absent.
pub(crate) fn non_dash(text: Option<String>) -> Option<String> {
    text.filter(|s| !matches!(s.trim(), "" | "-" | "–" | "—"))
}

/// Group `SIText` elements under a virtualised `SIScrollView` (`scroll_path`) into
/// `row -> col -> Vec<&Element>` using the relative path pattern `{scroll_path}/0/<row>/<col>/...`.
pub(crate) fn group_scroll_cells<'a>(
    texts: &'a [Element],
    scroll_path: &str,
) -> BTreeMap<usize, BTreeMap<usize, Vec<&'a Element>>> {
    let prefix = format!("{scroll_path}/0/");
    let mut rows: BTreeMap<usize, BTreeMap<usize, Vec<&'a Element>>> = BTreeMap::new();
    for el in texts {
        let Some(rest) = el.path.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts = rest.split('/');
        let Some(row) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        let Some(col) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        rows.entry(row)
            .or_default()
            .entry(col)
            .or_default()
            .push(el);
    }
    rows
}

fn open_recruitment_panel(panel: &str) -> Result<String, ToolError> {
    if !open_by_event(RECRUITMENT_SCREEN, panel)? {
        bridge::open_tab(Some(RECRUITMENT_SCREEN))?;
        wait_for_panel(panel, RECRUITMENT_SCREEN)?;
        pause();
    }
    let root = wait_for(panel, &format!("{panel} showing"), || {
        Ok(find(json!({ "name": panel, "limit": 3 }))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })?;
    pause();
    Ok(root)
}

fn press_button_named(root: &str, name: &str) -> Result<bool, ToolError> {
    let Some(btn) = shown(json!({ "type": "SIButton", "under": root, "limit": 40 }))?
        .into_iter()
        .find(|el| el.name.as_deref() == Some(name) || el.under(name))
    else {
        return Ok(false);
    };
    press(&btn)?;
    pause();
    pause();
    Ok(true)
}

/// Parse one page of rows from `TransferRoomOutTool`'s `transfers-table` or `loans-table`.
pub(crate) fn parse_transferroom_out_rows(texts: &[Element], scroll_path: &str) -> Vec<Value> {
    let grouped = group_scroll_cells(texts, scroll_path);
    let mut out = Vec::new();
    for cols in grouped.values() {
        let col1 = cols.get(&1).map(Vec::as_slice).unwrap_or(&[]);
        let club = col1
            .iter()
            .find(|el| el.under("ClubName"))
            .and_then(|el| plain(el))
            .or_else(|| col1.first().and_then(|el| plain(el)));
        let Some(club) = club else {
            continue;
        };
        let club_division = col1
            .iter()
            .find(|el| el.under("ClubDivision"))
            .and_then(|el| plain(el));
        let division = cols.get(&2).and_then(|c| c.iter().find_map(|el| plain(el)));

        let col3 = cols.get(&3).map(Vec::as_slice).unwrap_or(&[]);
        let pos_in = non_dash(
            col3.iter()
                .find(|el| el.name.as_deref() == Some("TextPosition"))
                .and_then(|el| plain(el)),
        );
        let role_in = non_dash(
            col3.iter()
                .find(|el| el.name.as_deref() == Some("TextRole"))
                .and_then(|el| plain(el)),
        );

        let col4 = cols.get(&4).map(Vec::as_slice).unwrap_or(&[]);
        let pos_out = non_dash(
            col4.iter()
                .find(|el| el.name.as_deref() == Some("TextPosition"))
                .and_then(|el| plain(el)),
        );
        let role_out = non_dash(
            col4.iter()
                .find(|el| el.name.as_deref() == Some("TextRole"))
                .and_then(|el| plain(el)),
        );

        let age = non_dash(cols.get(&5).and_then(|c| c.iter().find_map(|el| plain(el))));
        let playing_time = non_dash(cols.get(&6).and_then(|c| c.iter().find_map(|el| plain(el))));
        let recommended_players =
            non_dash(cols.get(&7).and_then(|c| c.iter().find_map(|el| plain(el))));
        let recommended_count = recommended_players.as_deref().and_then(extract_leading_u32);

        out.push(json!({
            "club": club,
            "club_division": club_division,
            "division": division,
            "position_in_possession": pos_in,
            "role_in_possession": role_in,
            "position_out_of_possession": pos_out,
            "role_out_of_possession": role_out,
            "age": age,
            "playing_time": playing_time,
            "recommended_players": recommended_players,
            "recommended_count": recommended_count,
        }));
    }
    out
}

/// Generic column-array fallback parser for `TransferRoomInTool` rows when populated.
pub(crate) fn parse_generic_table_rows(texts: &[Element], scroll_path: &str) -> Vec<Value> {
    let grouped = group_scroll_cells(texts, scroll_path);
    let mut out = Vec::new();
    for cols in grouped.values() {
        let cells: Vec<String> = cols
            .values()
            .filter_map(|els| {
                let joined: Vec<String> = els.iter().filter_map(|el| plain(el)).collect();
                (!joined.is_empty()).then(|| joined.join(" / "))
            })
            .collect();
        if !cells.is_empty() {
            out.push(json!({ "cells": cells }));
        }
    }
    out
}

fn scroll_collect<K, F, M>(
    scroll_path: &str,
    limit: usize,
    max_pages: usize,
    mut parse_page: F,
    mut key_of: M,
) -> Result<(Vec<Value>, usize), ToolError>
where
    K: Eq + std::hash::Hash,
    F: FnMut(&[Element], &str) -> Vec<Value>,
    M: FnMut(&Value) -> (K, bool),
{
    let mut items: Vec<Value> = Vec::new();
    let mut seen: HashSet<K> = HashSet::new();

    let max = bridge::ui_set_value(scroll_path, json!(0))
        .ok()
        .and_then(|v| v["max"].as_f64())
        .unwrap_or(0.0);
    pause();

    let mut collect = |texts: &[Element], items: &mut Vec<Value>, seen: &mut HashSet<K>| -> usize {
        let mut newly_seen = 0usize;
        for row in parse_page(texts, scroll_path) {
            let (key, keep) = key_of(&row);
            if seen.insert(key) {
                newly_seen += 1;
                if keep && items.len() < limit {
                    items.push(row);
                }
            }
        }
        newly_seen
    };

    let first_texts = shown(json!({ "type": "SIText", "under": scroll_path, "limit": 800 }))?;
    collect(&first_texts, &mut items, &mut seen);

    let mut offset = 0.0_f64;
    let mut stale_pages = 0usize;
    for _ in 0..max_pages {
        if items.len() >= limit || stale_pages >= 2 || offset >= max {
            break;
        }
        offset = (offset + 520.0).min(max);
        if bridge::ui_set_value(scroll_path, json!(offset)).is_err() {
            break;
        }
        pause();
        let page_texts = shown(json!({ "type": "SIText", "under": scroll_path, "limit": 800 }))?;
        let newly_seen = collect(&page_texts, &mut items, &mut seen);
        if newly_seen == 0 {
            stale_pages += 1;
        } else {
            stale_pages = 0;
        }
    }
    let _ = bridge::ui_set_value(scroll_path, json!(0.0));
    Ok((items, seen.len()))
}

/// The `game_transferroom_read` tool (#137): read `TransferRoomOutTool` (outgoing transfer/loan
/// opportunities and activity) or `TransferRoomInTool` (incoming requirements and responses).
pub fn transferroom_read(arguments: &Value) -> ToolResult {
    let section = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("out");
    let kind = arguments
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("transfer");
    if !matches!(kind, "transfer" | "loan") {
        return Err(ToolError::invalid(
            format!("unknown transferroom kind {kind:?}"),
            "Pass kind as transfer or loan.",
        ));
    }
    let position_filter = arguments
        .get("position")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let division_filter = arguments
        .get("division")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 100))
        .unwrap_or(50);

    match section {
        "out" => {
            let tab = arguments
                .get("tab")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("opportunities");
            if !matches!(tab, "opportunities" | "activity") {
                return Err(ToolError::invalid(
                    format!("unknown transferroom out tab {tab:?}"),
                    "Pass tab as opportunities or activity for section out.",
                ));
            }
            let root = open_recruitment_panel(TRANSFERROOM_OUT)?;
            let tab_anchor = if tab == "activity" {
                "activity-tab-button"
            } else {
                "opportunities-tab-button"
            };
            let _ = press_button_named(&root, tab_anchor)?;

            if tab == "opportunities" {
                let sub_btn = if kind == "loan" {
                    "loans-tab-button"
                } else {
                    "transfers-tab-button"
                };
                let _ = press_button_named(&root, sub_btn)?;
            }

            let header_texts = shown(json!({ "type": "SIText", "under": root, "limit": 80 }))?;
            let opportunities_count = header_texts
                .iter()
                .find(|el| el.under("opportunities-tab-button"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let activity_count = header_texts
                .iter()
                .find(|el| el.under("activity-tab-button"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let transfers_count = header_texts
                .iter()
                .find(|el| el.name.as_deref() == Some("transfers-button-text"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let loans_count = header_texts
                .iter()
                .find(|el| el.name.as_deref() == Some("loans-button-text"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let empty_message = header_texts
                .iter()
                .find(|el| el.under("no-items-content"))
                .and_then(plain);

            let table_anchor = if kind == "loan" {
                "loans-table"
            } else {
                "transfers-table"
            };
            let scroll = find(json!({ "type": "SIScrollView", "under": root, "limit": 16 }))?
                .into_iter()
                .find(|el| el.shown && el.name.is_none() && el.under(table_anchor));

            let (items, scanned) = if let Some(scroll) = scroll {
                let max_pages = if position_filter.is_some() || division_filter.is_some() {
                    30
                } else {
                    20
                };
                scroll_collect(
                    &scroll.path,
                    limit,
                    max_pages,
                    parse_transferroom_out_rows,
                    |row| {
                        let key = (
                            row["club"].as_str().unwrap_or_default().to_lowercase(),
                            row["division"].as_str().unwrap_or_default().to_lowercase(),
                            row["position_in_possession"]
                                .as_str()
                                .unwrap_or_default()
                                .to_lowercase(),
                            row["position_out_of_possession"]
                                .as_str()
                                .unwrap_or_default()
                                .to_lowercase(),
                            row["age"].as_str().unwrap_or_default().to_lowercase(),
                            row["playing_time"]
                                .as_str()
                                .unwrap_or_default()
                                .to_lowercase(),
                        );
                        let pos_ok = position_filter.is_none_or(|q| {
                            position_matches_filter(row["position_in_possession"].as_str(), q)
                                || position_matches_filter(row["role_in_possession"].as_str(), q)
                                || position_matches_filter(
                                    row["position_out_of_possession"].as_str(),
                                    q,
                                )
                                || position_matches_filter(
                                    row["role_out_of_possession"].as_str(),
                                    q,
                                )
                        });
                        let div_ok = division_filter.as_deref().is_none_or(|q| {
                            row["division"]
                                .as_str()
                                .is_some_and(|d| d.to_lowercase().contains(q))
                                || row["club_division"]
                                    .as_str()
                                    .is_some_and(|d| d.to_lowercase().contains(q))
                        });
                        (key, pos_ok && div_ok)
                    },
                )?
            } else {
                (Vec::new(), 0)
            };

            Ok(json!({
                "fog_of_war_safe": true,
                "section": "out",
                "tab": tab,
                "kind": kind,
                "opportunities_count": opportunities_count,
                "activity_count": activity_count,
                "transfers_count": transfers_count,
                "loans_count": loans_count,
                "empty_message": empty_message,
                "scanned": scanned,
                "count": items.len(),
                "opportunities": items,
            }))
        }
        "in" => {
            let tab = arguments
                .get("tab")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("requirements");
            if !matches!(tab, "requirements" | "responses") {
                return Err(ToolError::invalid(
                    format!("unknown transferroom in tab {tab:?}"),
                    "Pass tab as requirements or responses for section in.",
                ));
            }
            let root = open_recruitment_panel(TRANSFERROOM_IN)?;
            let tab_anchor = if tab == "responses" {
                "responses-tab-button"
            } else {
                "adverts-tab-button"
            };
            let _ = press_button_named(&root, tab_anchor)?;

            let sub_btn = if kind == "loan" {
                "loans-tab-button"
            } else {
                "transfers-tab-button"
            };
            let _ = press_button_named(&root, sub_btn)?;

            let header_texts = shown(json!({ "type": "SIText", "under": root, "limit": 80 }))?;
            let requirements_count = header_texts
                .iter()
                .find(|el| el.under("adverts-tab-button"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let responses_count = header_texts
                .iter()
                .find(|el| el.under("responses-tab-button"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let transfers_count = header_texts
                .iter()
                .find(|el| el.name.as_deref() == Some("transfers-button-text"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let loans_count = header_texts
                .iter()
                .find(|el| el.name.as_deref() == Some("loans-button-text"))
                .and_then(plain)
                .and_then(|t| extract_paren_count(&t));
            let empty_message = header_texts
                .iter()
                .find(|el| {
                    el.name.as_deref() == Some("transfer-table-fallback-text")
                        || el.under("no-items-content")
                })
                .and_then(plain);
            let can_create_requirement =
                shown(json!({ "type": "SIButton", "under": root, "limit": 30 }))?
                    .iter()
                    .any(|el| el.under("create-requirement-button") && el.enabled);

            let table_anchor = if kind == "loan" {
                "loans-table"
            } else {
                "transfers-table"
            };
            let scroll = find(json!({ "type": "SIScrollView", "under": root, "limit": 16 }))?
                .into_iter()
                .find(|el| el.shown && el.name.is_none() && el.under(table_anchor));

            let (items, scanned) = if let Some(scroll) = scroll {
                scroll_collect(&scroll.path, limit, 15, parse_generic_table_rows, |row| {
                    (row.to_string(), true)
                })?
            } else {
                (Vec::new(), 0)
            };

            Ok(json!({
                "fog_of_war_safe": true,
                "section": "in",
                "tab": tab,
                "kind": kind,
                "requirements_count": requirements_count,
                "responses_count": responses_count,
                "transfers_count": transfers_count,
                "loans_count": loans_count,
                "can_create_requirement": can_create_requirement,
                "empty_message": empty_message,
                "scanned": scanned,
                "count": items.len(),
                "items": items,
            }))
        }
        other => Err(ToolError::invalid(
            format!("unknown transferroom section {other:?}"),
            "Pass section as out or in.",
        )),
    }
}

/// Parse one page of rows from `RecruitmentPlayerRecommendationsCard`'s virtualised `table`.
pub(crate) fn parse_scout_recommendation_rows(texts: &[Element], scroll_path: &str) -> Vec<Value> {
    let grouped = group_scroll_cells(texts, scroll_path);
    let mut out = Vec::new();
    for cols in grouped.values() {
        let col2 = cols.get(&2).map(Vec::as_slice).unwrap_or(&[]);
        let name = col2
            .iter()
            .find(|el| {
                el.name.as_deref() == Some("primary-text")
                    || el.under("player-name-button-template")
            })
            .and_then(|el| plain(el))
            .or_else(|| col2.first().and_then(|el| plain(el)));
        let Some(name) = name else {
            continue;
        };
        let status = cols.get(&1).and_then(|c| c.iter().find_map(|el| plain(el)));
        let age = cols
            .get(&3)
            .and_then(|c| c.iter().find_map(|el| plain(el)))
            .and_then(|s| s.parse::<u32>().ok());
        let nationality = non_dash(cols.get(&4).and_then(|c| c.iter().find_map(|el| plain(el))));
        let club = non_dash(cols.get(&5).and_then(|c| c.iter().find_map(|el| plain(el))));
        let division = non_dash(cols.get(&6).and_then(|c| c.iter().find_map(|el| plain(el))));

        let col7 = cols.get(&7).map(Vec::as_slice).unwrap_or(&[]);
        let position = non_dash(
            col7.iter()
                .find(|el| el.name.is_none())
                .and_then(|el| plain(el))
                .or_else(|| col7.first().and_then(|el| plain(el))),
        );
        let role = non_dash(
            col7.iter()
                .find(|el| el.name.as_deref() == Some("text"))
                .and_then(|el| plain(el)),
        );

        let estimated_value =
            non_dash(cols.get(&9).and_then(|c| c.iter().find_map(|el| plain(el))));

        let col10 = cols.get(&10).map(Vec::as_slice).unwrap_or(&[]);
        let recommendation = col10
            .iter()
            .find(|el| el.name.as_deref() == Some("grade-text"))
            .and_then(|el| plain(el))
            .and_then(|s| s.parse::<u32>().ok());
        let recommendation_label = non_dash(
            col10
                .iter()
                .find(|el| el.name.as_deref() != Some("grade-text"))
                .and_then(|el| plain(el)),
        );

        out.push(json!({
            "name": name,
            "status": status,
            "age": age,
            "nationality": nationality,
            "club": club,
            "division": division,
            "position": position,
            "role": role,
            "estimated_value": estimated_value,
            "recommendation": recommendation,
            "recommendation_label": recommendation_label,
        }));
    }
    out
}

/// The `game_scout_reports_read` tool (#138): open `RecruitmentPlayerRecommendationsCard`
/// (`Relatórios de olheiros`), scroll its virtualised `table`, and return structured scouted
/// player recommendations with optional filters.
pub fn scout_reports_read(arguments: &Value) -> ToolResult {
    let min_recommendation = arguments.get("min_recommendation").and_then(Value::as_u64);
    let min_age = arguments.get("min_age").and_then(Value::as_u64);
    let max_age = arguments.get("max_age").and_then(Value::as_u64);
    let position_filter = arguments
        .get("position")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let name_filter = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let club_filter = arguments
        .get("club")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 100))
        .unwrap_or(30);

    let root = open_recruitment_panel(RECOMMENDATIONS_CARD)?;

    // Ensure the table ("Lista") view is shown rather than the card view ("Cartões").
    let mut table_scroll = find(json!({ "type": "SIScrollView", "under": root, "limit": 12 }))?
        .into_iter()
        .find(|el| el.shown && el.name.is_none() && el.under("table"));
    if table_scroll.is_none()
        && let Some(list_tab) = shown(json!({ "type": "SIText", "under": root, "limit": 40 }))?
            .into_iter()
            .find(|el| el.under("SIStyleSetter_ButtonStateTrailing") && el.under("TabButtons"))
    {
        press(&list_tab)?;
        pause();
        pause();
        table_scroll = find(json!({ "type": "SIScrollView", "under": root, "limit": 12 }))?
            .into_iter()
            .find(|el| el.shown && el.name.is_none() && el.under("table"));
    }

    let header_texts = shown(json!({ "type": "SIText", "under": root, "limit": 40 }))?;
    let scouting_range = header_texts
        .iter()
        .find(|el| el.under("scouting-range-widget"))
        .and_then(plain);
    let scouted_count = header_texts
        .iter()
        .find(|el| el.under("Employed") && plain(el).and_then(|s| s.parse::<u32>().ok()).is_some())
        .and_then(plain)
        .and_then(|s| s.parse::<u32>().ok());
    let recommended_total = header_texts
        .iter()
        .find(|el| el.under("FilterDropdown"))
        .and_then(plain)
        .and_then(|t| extract_paren_count(&t))
        .or_else(|| {
            header_texts
                .iter()
                .find(|el| el.under("Options") && el.name.as_deref() == Some("text"))
                .and_then(plain)
                .and_then(|t| extract_leading_u32(&t))
        });

    let Some(scroll) = table_scroll else {
        if recommended_total == Some(0) {
            return Ok(json!({
                "fog_of_war_safe": true,
                "scouting_range": scouting_range,
                "scouted_count": scouted_count,
                "recommended_total": 0,
                "scanned": 0,
                "count": 0,
                "players": [],
            }));
        }
        return Err(not_confirmed(
            RECOMMENDATIONS_CARD,
            "the recommendations table scroll view was not found",
        ));
    };

    let has_filter = min_recommendation.is_some()
        || min_age.is_some()
        || max_age.is_some()
        || position_filter.is_some()
        || name_filter.is_some()
        || club_filter.is_some();
    let max_pages = if has_filter { 30 } else { 20 };

    let (players, scanned) = scroll_collect(
        &scroll.path,
        limit,
        max_pages,
        parse_scout_recommendation_rows,
        |row| {
            let key = (
                row["name"].as_str().unwrap_or_default().to_lowercase(),
                row["age"].as_u64(),
                row["club"].as_str().map(str::to_lowercase),
            );
            let mut keep = true;
            if let Some(min_r) = min_recommendation {
                keep &= row["recommendation"].as_u64().is_some_and(|r| r >= min_r);
            }
            if let Some(min_a) = min_age {
                keep &= row["age"].as_u64().is_some_and(|a| a >= min_a);
            }
            if let Some(max_a) = max_age {
                keep &= row["age"].as_u64().is_some_and(|a| a <= max_a);
            }
            if let Some(pos_q) = position_filter {
                keep &= position_matches_filter(row["position"].as_str(), pos_q)
                    || position_matches_filter(row["role"].as_str(), pos_q);
            }
            if let Some(q) = name_filter.as_deref() {
                keep &= row["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase().contains(q));
            }
            if let Some(q) = club_filter.as_deref() {
                keep &= row["club"]
                    .as_str()
                    .is_some_and(|c| c.to_lowercase().contains(q));
            }
            (key, keep)
        },
    )?;

    Ok(json!({
        "fog_of_war_safe": true,
        "scouting_range": scouting_range,
        "scouted_count": scouted_count,
        "recommended_total": recommended_total,
        "scanned": scanned,
        "count": players.len(),
        "players": players,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(path: &str, name: Option<&str>, text: &str, ancestors: &[&str]) -> Element {
        Element {
            path: path.to_string(),
            name: name.map(str::to_string),
            text: Some(text.to_string()),
            value: None,
            enabled: true,
            shown: true,
            children: 0,
            ancestors: ancestors.iter().map(|s| s.to_string()).collect(),
            classes: Vec::new(),
        }
    }

    #[test]
    fn extracts_counts_from_labels() {
        assert_eq!(extract_paren_count("Oportunidades (35)"), Some(35));
        assert_eq!(extract_paren_count("Transferência (0)"), Some(0));
        assert_eq!(extract_paren_count("Todos (36)"), Some(36));
        assert_eq!(extract_paren_count("No count"), None);
        assert_eq!(extract_leading_u32("36 Jogadores Recomendados"), Some(36));
        assert_eq!(extract_leading_u32("3 Jogadores"), Some(3));
        assert_eq!(extract_leading_u32("Jogadores"), None);
    }

    #[test]
    fn parses_transferroom_out_table_rows() {
        let scroll = "0/6/0/1/2/0";
        let texts = vec![
            el(
                "0/6/0/1/2/0/0/0/1/0/0/0/1/0",
                Some("text"),
                "<color=\"#FFFFFF\"><link=\"0\">Gil Vicente</link></color>",
                &["ClubName", "Frame"],
            ),
            el(
                "0/6/0/1/2/0/0/0/1/0/0/0/1/1",
                Some("text"),
                "Liga Portugal",
                &["ClubDivision", "Frame"],
            ),
            el(
                "0/6/0/1/2/0/0/0/2/0/0/1",
                Some("primary-text"),
                "Liga Portugal",
                &["View"],
            ),
            el(
                "0/6/0/1/2/0/0/0/3/0/1/0/0/0/0",
                Some("TextPosition"),
                "D (C)",
                &["Frame"],
            ),
            el(
                "0/6/0/1/2/0/0/0/3/0/1/0/0/1/0",
                Some("TextRole"),
                "-",
                &["Frame"],
            ),
            el(
                "0/6/0/1/2/0/0/0/4/0/1/0/0/0/0",
                Some("TextPosition"),
                "-",
                &["Frame"],
            ),
            el(
                "0/6/0/1/2/0/0/0/5/0/0/0",
                Some("text"),
                "Qualquer",
                &["View"],
            ),
            el(
                "0/6/0/1/2/0/0/0/6/0/0/0",
                None,
                "Titular Regular",
                &["View"],
            ),
            el("0/6/0/1/2/0/0/0/7/0/1", None, "3 Jogadores", &["View"]),
        ];
        let rows = parse_transferroom_out_rows(&texts, scroll);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["club"], json!("Gil Vicente"));
        assert_eq!(rows[0]["club_division"], json!("Liga Portugal"));
        assert_eq!(rows[0]["division"], json!("Liga Portugal"));
        assert_eq!(rows[0]["position_in_possession"], json!("D (C)"));
        assert_eq!(rows[0]["role_in_possession"], Value::Null);
        assert_eq!(rows[0]["position_out_of_possession"], Value::Null);
        assert_eq!(rows[0]["age"], json!("Qualquer"));
        assert_eq!(rows[0]["playing_time"], json!("Titular Regular"));
        assert_eq!(rows[0]["recommended_players"], json!("3 Jogadores"));
        assert_eq!(rows[0]["recommended_count"], json!(3));
    }

    #[test]
    fn parses_scout_recommendation_rows() {
        let scroll = "0/6/0/table/2/0";
        let texts = vec![
            el(
                "0/6/0/table/2/0/0/0/2/0/0/1",
                Some("primary-text"),
                "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">Ivan Mandić</style></link></color>",
                &["player-name-button-template", "BindingExpect"],
            ),
            el("0/6/0/table/2/0/0/0/3/0/0/0", Some("text"), "27", &["View"]),
            el(
                "0/6/0/table/2/0/0/0/4/0/0/1",
                Some("primary-text"),
                "Croácia",
                &["NationLink"],
            ),
            el(
                "0/6/0/table/2/0/0/0/5/0/0/1",
                Some("primary-text"),
                "Casa Pia",
                &["ClubLink"],
            ),
            el(
                "0/6/0/table/2/0/0/0/6/0/0/1",
                Some("primary-text"),
                "Liga Portugal 2",
                &["View"],
            ),
            el("0/6/0/table/2/0/0/0/7/0/0/0", None, "GR", &["frame"]),
            el(
                "0/6/0/table/2/0/0/0/7/0/0/1",
                Some("text"),
                "Guarda-Redes",
                &["frame"],
            ),
            el(
                "0/6/0/table/2/0/0/0/9/0/1/0",
                Some("data_display"),
                "425m € - 1,2M €",
                &["View"],
            ),
            el(
                "0/6/0/table/2/0/0/0/10/0/0/1",
                Some("grade-text"),
                "16",
                &["scaling-icons-grades-large-outline-0"],
            ),
            el(
                "0/6/0/table/2/0/0/0/10/0/1/0",
                Some("text"),
                "Qualidade",
                &["VisualElement"],
            ),
        ];
        let rows = parse_scout_recommendation_rows(&texts, scroll);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], json!("Ivan Mandić"));
        assert_eq!(rows[0]["age"], json!(27));
        assert_eq!(rows[0]["nationality"], json!("Croácia"));
        assert_eq!(rows[0]["club"], json!("Casa Pia"));
        assert_eq!(rows[0]["division"], json!("Liga Portugal 2"));
        assert_eq!(rows[0]["position"], json!("GR"));
        assert_eq!(rows[0]["role"], json!("Guarda-Redes"));
        assert_eq!(rows[0]["estimated_value"], json!("425m € - 1,2M €"));
        assert_eq!(rows[0]["recommendation"], json!(16));
        assert_eq!(rows[0]["recommendation_label"], json!("Qualidade"));
    }
}
