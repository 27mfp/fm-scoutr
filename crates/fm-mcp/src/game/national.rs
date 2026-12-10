//! A managed nation's own visible pool, not the club's Internationals report.
use super::{ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};

// Eligible panel identities, never labels or indices into an arbitrary squad.
const POOL: &[&str] = &[
    "NationalPoolTool",
    "NationalPoolReport",
    "NationalPoolTable",
];
const SQUAD: &[&str] = &[
    "NationalSquadTool",
    "NationalTeamSquadReport",
    "NationalSquadTable",
];
const CALL: &[&str] = &["EventFmxCallUpToNationalSquad", "EventFmxCallUpPlayer"];
const REMOVE: &[&str] = &[
    "EventFmxRemoveFromNationalSquad",
    "EventFmxWithdrawNationalCallUp",
];
fn people(cells: &[ui::Element]) -> Vec<&ui::Element> {
    cells
        .iter()
        .filter(|n| {
            n.shown
                && !n.under("NationLink")
                && !n.under("ClubLink")
                && !n.under("column-headers")
                && n.text.as_deref().is_some_and(|s| s.contains("<link="))
                && (n.under("PersonLink")
                    || n.under("PlayerLink")
                    || n.name.as_deref() == Some("primary-text"))
        })
        .collect()
}
fn person_rows(root: &ui::Element) -> R<Vec<(String, ui::Element)>> {
    let mut out = vec![];
    for cell in people(&texts(root)?) {
        if let Some(name) = ui::plain(cell) {
            out.push((name, row_for(root, cell)?))
        }
    }
    if out.is_empty() && named(root, &["EmptyState", "NoResults"])?.is_empty() {
        return Err(unavailable(
            "no bound player rows or known empty state in the national table",
        ));
    }
    Ok(out)
}
fn selected(root: &ui::Element, player: &str) -> R<ui::Element> {
    unique(
        person_rows(root)?
            .into_iter()
            .filter(|(n, _)| n == player)
            .map(|(_, r)| r)
            .collect(),
        "player (exact visible name)",
    )
}
pub(crate) fn pool(v: &Value) -> ToolResult {
    let squad = v["view"] == "squad";
    let root = panel(if squad { SQUAD } else { POOL })?;
    let players = person_rows(&root)?
        .into_iter()
        .map(|(name, _)| json!({"name":name}))
        .collect::<Vec<_>>();
    Ok(
        json!({"view":if squad{"squad"}else{"pool"},"count":players.len(),"players":players,"scope":"visible_rows","panel":root.name}),
    )
}
pub(crate) fn manage(v: &Value) -> ToolResult {
    let player = required(v, "player")?;
    let call = match required(v, "action")? {
        "call_up" => true,
        "remove" => false,
        _ => return Err(unavailable("unknown squad action")),
    };
    let ids = if call { POOL } else { SQUAD };
    let (ev, names): (&[&str], &[&str]) = if call {
        (CALL, &["CallUpToNationalSquadButton"])
    } else {
        (REMOVE, &["RemoveFromNationalSquadButton"])
    };
    let cursor = || {
        let root = panel(ids)?;
        let row = selected(&root, player)?;
        let opposed = if call {
            controls(&row, REMOVE, &["RemoveFromNationalSquadButton"])?
        } else {
            controls(&row, CALL, &["CallUpToNationalSquadButton"])?
        };
        if !opposed.is_empty() {
            return Err(unavailable(
                "both opposite squad actions are present for this player; membership is ambiguous",
            ));
        }
        button(&row, ev, names)
    };
    checked_click(cursor)?;
    // Positive evidence only: a turned-around action on the same player, or the named player's
    // presence on the destination squad (never infer a removal from a missing recycled row).
    verified("national squad", || {
        for id in POOL.iter().chain(SQUAD) {
            let roots = visible(json!({"name":id}))?;
            if roots.len() > 1 {
                return Err(unavailable("ambiguous national table after dispatch"));
            }
            if let Some(root) = roots.first() {
                let rows = person_rows(root)?;
                let matched: Vec<_> = rows.iter().filter(|(n, _)| n == player).collect();
                if matched.len() > 1 {
                    return Err(unavailable("duplicate player after dispatch"));
                }
                if let Some((_, row)) = matched.first() {
                    let reverse = if call {
                        controls(row, REMOVE, &["RemoveFromNationalSquadButton"])?
                    } else {
                        controls(row, CALL, &["CallUpToNationalSquadButton"])?
                    };
                    if reverse.len() == 1 || (call && SQUAD.contains(id)) {
                        return Ok(Some(()));
                    }
                }
            }
        }
        Ok(None)
    })?;
    Ok(json!({"player":player,"action":v["action"],"verified":true}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn national_names_only_from_visible_player_links_in_either_language() {
        for (p, g) in [("João Neves", "Portugal"), ("Ben White", "England")] {
            let cell = |name: &str, anc: &str, shown: bool| {
                ui::Element::parse(
                    &json!({"path":"0/1","shown":shown,"name":"primary-text","text":format!("<link=\"0\">{name}</link>"),"ancestors":[anc]}),
                )
            };
            let nodes = [
                cell(p, "PersonLink", true),
                cell(g, "NationLink", true),
                cell(p, "column-headers", true),
                cell(p, "PersonLink", false),
            ];
            assert_eq!(
                people(&nodes)
                    .iter()
                    .filter_map(|e| ui::plain(e))
                    .collect::<Vec<_>>(),
                [p]
            );
        }
    }
}
