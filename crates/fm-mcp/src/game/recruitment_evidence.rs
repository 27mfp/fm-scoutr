//! Visible-only additions to the recruitment desk. No raw Person, TrialContract or
//! shortlist collection lookup; missing UI evidence is not a negative answer.
use super::{
    ui::{self, Element},
    visible_actions::*,
};
use crate::reply::ToolResult;
use serde_json::{Value, json};
mod expiry;
pub(crate) use expiry::run as expiring;
#[cfg(test)]
mod tests;
const PERMIT: &[(&str, &[&str])] = &[
    ("required", &["RequiresPlayingWorkPermit"]),
    ("status", &["WorkPermitStatus"]),
    ("chance", &["WorkPermitChance"]),
    ("has_application", &["WorkPermitHasCurrentApplication"]),
    (
        "application_status",
        &["WorkPermitCurrentApplicationStatus"],
    ),
    ("details", &["WorkPermitCurrentApplicationDetails"]),
    ("application_cost", &["WorkPermitApplicationCost"]),
    ("appeal_cost", &["WorkPermitAppealCost"]),
    ("feedback", &["WorkPermitFutureApplicationFeedback"]),
];
const TRIAL: &[(&str, &[&str])] = &[
    ("status", &["TrialStatus", "TrialContractStatus"]),
    ("start", &["TrialStartDate"]),
    ("end", &["TrialEndDate", "TrialContractEndDate"]),
    ("trial_club", &["TrialClubName"]),
    ("terms", &["TrialTerms"]),
    ("offer_status", &["TrialOfferStatus"]),
];
fn known(n: &Element) -> Option<String> {
    if !n.shown || n.under("column-headers") {
        return None;
    }
    ui::plain(n).filter(|s| {
        !matches!(
            s.trim().to_lowercase().as_str(),
            "" | "unknown" | "desconhecido" | "n/a" | "n/d" | "-" | "—"
        )
    })
}
// A whole PlayerReport or result table can easily contain more than ui_find’s
// 200-match cap. Ask for known field identities, then read only their visible values.
fn field_nodes(root: &Element, ids: &[&str]) -> R<Vec<Element>> {
    let mut by_path = std::collections::BTreeMap::new();
    for field in named(root, ids)? {
        if field.text.is_some() {
            by_path.insert(field.path.clone(), field);
        } else {
            for n in texts(&field)?.into_iter().filter(|n| field.contains(n)) {
                by_path.insert(n.path.clone(), n);
            }
        }
    }
    Ok(by_path.into_values().collect())
}
fn cell(root: &Element, ns: &[Element], ids: &[&str]) -> R<Option<String>> {
    let values: Vec<_> = ns
        .iter()
        .filter(|n| {
            root.contains(n)
                && (n.name.as_deref().is_some_and(|id| ids.contains(&id))
                    || n.name.as_deref().is_some_and(|id| {
                        matches!(id, "value" | "Value" | "value-text" | "text-value")
                    }) && ids.iter().any(|id| n.under(id)))
        })
        .filter_map(known)
        .collect();
    match values.len() {
        0 => Ok(None),
        1 => Ok(values.into_iter().next()),
        _ => Err(unavailable(format!(
            "multiple rendered values for {}",
            ids[0]
        ))),
    }
}
fn player_identity(name: &str) -> R<Element> {
    let r = panel(&["PlayerReport"])?;
    let title = unique(
        named(&r, &["PlayerName"])?
            .into_iter()
            .filter(|n| n.shown)
            .collect(),
        "profile title",
    )?;
    if known(&title).as_deref() != Some(name) {
        return Err(unavailable("open the exact named player's report first"));
    }
    Ok(r)
}
fn profile(v: &Value, fields: &[(&str, &[&str])]) -> ToolResult {
    let name = required(v, "player")?;
    let r = player_identity(name)?;
    let ids: Vec<_> = fields
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    let ns = field_nodes(&r, &ids)?;
    let mut data = serde_json::Map::new();
    let mut missing = vec![];
    for &(key, ids) in fields {
        if let Some(s) = cell(&r, &ns, ids)? {
            data.insert(key.into(), json!(s));
        } else {
            missing.push(key)
        }
    }
    if data.is_empty() {
        return Err(unavailable(
            "no visible evidence for this player; open the relevant permit or trial details, do not interpret missing data as no permit or no trial",
        ));
    }
    if player_identity(name)?.path != r.path {
        return Err(unavailable("player report changed during read"));
    }
    Ok(json!({"player":name,"fields":data,"not_rendered":missing,"scope":"visible_player_report"}))
}
pub(crate) fn permit(v: &Value) -> ToolResult {
    profile(v, PERMIT)
}
pub(crate) fn trial(v: &Value) -> ToolResult {
    profile(v, TRIAL)
}

const SHORTLIST: &[&str] = &["RecruitmentShortlistTool"];
const SELECT: &[&str] = &["EventFmxSetActiveShortlist"];
fn active(r: &Element) -> R<String> {
    let n = unique(
        named(r, &["shortlist-name"])?,
        "bound active shortlist name",
    )?;
    known(&n).ok_or_else(|| unavailable("active shortlist name not bound"))
}
fn options(r: &Element) -> R<Vec<(String, Element)>> {
    let mut found = vec![];
    // Resolve by exact event on an enabled button in the shortlist panel, never by an
    // arbitrary piece of text in a global floating menu or by its list index.
    for b in controls(r, SELECT, &[])? {
        let caption = if let Some(s) = known(&b) {
            s
        } else {
            let values = texts(&b)?.iter().filter_map(known).collect::<Vec<_>>();
            unique(values, "shortlist selector caption")?
        };
        found.push((caption, b));
    }
    Ok(found)
}
pub(crate) fn lists(_: &Value) -> ToolResult {
    let r = panel(SHORTLIST)?;
    let name = active(&r)?;
    let options = options(&r)?;
    Ok(
        json!({"active":name,"selectable":options.iter().map(|(s,_)|s).collect::<Vec<_>>(),"scope":"currently_rendered_selectors"}),
    )
}
pub(crate) fn select(v: &Value) -> ToolResult {
    let want = required(v, "name")?;
    let prev = active(&panel(SHORTLIST)?)?;
    if prev == want {
        return Ok(json!({"active":prev,"changed":false,"verified":true}));
    }
    checked_click(|| {
        let r = panel(SHORTLIST)?;
        if active(&r)? != prev {
            return Err(unavailable("active shortlist changed before dispatch"));
        }
        unique(
            options(&r)?
                .into_iter()
                .filter(|(s, _)| s == want)
                .map(|(_, n)| n)
                .collect(),
            "uniquely named shortlist selector",
        )
    })?;
    verified("selected shortlist", || {
        Ok((active(&panel(SHORTLIST)?)? == want).then_some(()))
    })?;
    Ok(json!({"previous":prev,"active":want,"changed":true,"verified":true}))
}
