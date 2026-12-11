//! Scoped actions for the already-open affiliate, league and player screens. The
//! server never sends a bare event reference, guesses an index or retries a mutation.
use super::{
    ui::{self, Element},
    visible_actions::*,
};
use crate::reply::ToolResult;
use serde_json::{Value, json};

const AFF: &[&str] = &["ClubAffiliatesCard"];
const LEAGUES: &[&str] = &["AddRemoveLeaguesCard", "AddRemoveLeaguesScreen"];
const ACTIVE: &[&str] = &["ActiveAffiliates", "AffiliatesList"];
const CANDIDATES: &[&str] = &["AffiliateCandidates", "AvailableAffiliateClubs"];
const PENDING: &[&str] = &["PendingAffiliates", "ProposedAffiliates"];
const AVAILABLE: &[&str] = &["AvailableLeagues", "AvailableLeaguesList"];
const PLAYABLE: &[&str] = &["PlayableLeagues", "SelectedLeagues"];
const SCHEDULED: &[&str] = &["ScheduledLeagues", "PendingLeagueAdditions"];
fn section(panel_ids: &[&str], ids: &[&str]) -> R<Element> {
    unique(named(&panel(panel_ids)?, ids)?, "visible list section")
}
fn labels(root: &Element) -> R<Vec<String>> {
    let names = named(root, &["ClubName", "LeagueName", "primary-text"])?;
    Ok(names
        .into_iter()
        .filter(|n| !n.under("column-headers") && !n.under("NationLink"))
        .filter_map(|n| ui::plain(&n))
        .collect())
}
fn listed(root: &Element) -> R<Vec<String>> {
    let values = labels(root)?;
    if values.is_empty() && named(root, &["EmptyState", "NoResults"])?.is_empty() {
        return Err(unavailable(
            "list has not bound or has no visible empty-state evidence",
        ));
    }
    Ok(values)
}
fn action(root: &Element, name: &str, event: &[&str], ids: &[&str]) -> R<Element> {
    if labels(root)?.iter().filter(|x| *x == name).count() != 1 {
        return Err(unavailable(
            "target must have exactly one rendered entity name in this list",
        ));
    }
    button(&target(root, name)?, event, ids)
}
fn contains_one(root: &Element, name: &str) -> R<bool> {
    let n = labels(root)?.iter().filter(|s| s.as_str() == name).count();
    if n > 1 {
        return Err(unavailable("target is ambiguous"));
    }
    Ok(n == 1)
}
fn confirm_target(dialog: &Element, name: &str) -> R<()> {
    let fields = named(dialog, &["ClubName", "LeagueName", "TargetName"])?;
    if fields.len() != 1 || ui::plain(&fields[0]).as_deref() != Some(name) {
        return Err(unavailable(
            "confirmation does not identify exactly the requested target; left open",
        ));
    }
    Ok(())
}
fn marked(root: &Element, name: &str, ids: &[&str]) -> R<bool> {
    Ok(!named(&target(root, name)?, ids)?.is_empty())
}
fn active() -> R<Element> {
    let card = panel(AFF)?;
    let lists = named(&card, ACTIVE)?;
    if lists.is_empty() && !named(&card, &["button-affiliated-club"])?.is_empty() {
        return Ok(card);
    }
    unique(lists, "active affiliate list")
}
fn active_names() -> R<Vec<String>> {
    let root = active()?;
    if root.name.as_deref() == Some("ClubAffiliatesCard") {
        let mut out = vec![];
        for row in named(&root, &["button-affiliated-club"])? {
            let name = unique(named(&row, &["primary-text"])?, "affiliated club name")?;
            out.push(ui::plain(&name).ok_or_else(|| unavailable("empty affiliate name"))?);
        }
        Ok(out)
    } else {
        listed(&root)
    }
}
fn cancel_row(name: &str) -> R<Element> {
    let root = active()?;
    if root.name.as_deref() == Some("ClubAffiliatesCard") {
        let mut rows = vec![];
        for r in named(&root, &["button-affiliated-club"])? {
            if named(&r, &["primary-text"])?
                .iter()
                .any(|n| ui::plain(n).as_deref() == Some(name))
            {
                rows.push(r)
            }
        }
        unique(rows, "affiliate row")
    } else {
        target(&root, name)
    }
}
pub(crate) fn affiliates_list() -> ToolResult {
    Ok(json!({"affiliates":active_names()?,"scope":"visible_rows"}))
}
pub(crate) fn affiliates(v: &Value) -> ToolResult {
    let club = required(v, "club")?;
    match v["action"].as_str() {
        Some("propose") => {
            if contains_one(&section(AFF, PENDING)?, club)? {
                return Ok(json!({"club":club,"changed":false,"verified":true,"state":"proposed"}));
            }
            checked_click(|| {
                action(
                    &section(AFF, CANDIDATES)?,
                    club,
                    &["EventFmxProposeAffiliateLink"],
                    &[],
                )
            })?;
            verified("affiliate proposal", || {
                Ok(contains_one(&section(AFF, PENDING)?, club)?.then_some(()))
            })?;
            Ok(json!({"club":club,"changed":true,"verified":true,"state":"proposed"}))
        }
        Some("cancel") => {
            if v["confirm_cancel"] != true {
                return Err(unavailable(
                    "confirm_cancel:true is required in addition to apply:true",
                ));
            }
            let prior = active_names()?;
            let complete_before = {
                let r = active()?;
                let cs = named(&r, &["AffiliateCount"])?;
                cs.len() == 1
                    && ui::plain(&cs[0]).and_then(|x| x.parse::<usize>().ok()) == Some(prior.len())
            };
            if prior.iter().filter(|n| n.as_str() == club).count() != 1 {
                return Err(unavailable(
                    "expected exactly one matching active affiliate",
                ));
            }
            let cancelled_marker = || -> R<bool> {
                let xs = named(&panel(AFF)?, &["CancelledAffiliates"])?;
                if xs.is_empty() {
                    return Ok(false);
                }
                contains_one(&unique(xs, "cancelled affiliates list")?, club)
            };
            let was_marked = cancelled_marker()?;
            checked_click(|| button(&cancel_row(club)?, &["EventFmxAffiliateCancelLink"], &[]))?;
            let ids = &["AffiliateCancelLinkConfirm", "CancelAffiliateLinkDialog"];
            wait_panel(ids)?;
            checked_click(|| {
                let d = panel(ids)?;
                confirm_target(&d, club)?;
                button(&d, &["EventFmxAffiliateCancelLinkConfirm"], &[])
            })?;
            // An item disappearing from a virtualized list is not proof. Require positive
            // cancelled-row evidence or a complete, counted snapshot with all other entries intact.
            verified("affiliate cancellation", || {
                if maybe_panel(ids)?.is_some() {
                    return Ok(None);
                }
                if !was_marked && cancelled_marker()? && !active_names()?.iter().any(|n| n == club)
                {
                    return Ok(Some(()));
                }
                if !complete_before {
                    return Ok(None);
                }
                let r = active()?;
                let Some(total) = unique(named(&r, &["AffiliateCount"])?, "active affiliate count")
                    .ok()
                    .and_then(|c| ui::plain(&c))
                    .and_then(|s| s.parse::<usize>().ok())
                else {
                    return Ok(None);
                };
                let mut after = active_names()?;
                let mut expected = prior.clone();
                expected.retain(|s| s != club);
                after.sort();
                expected.sort();
                Ok((total == after.len() && after == expected).then_some(()))
            })?;
            Ok(json!({"club":club,"changed":true,"verified":true,"state":"cancelled"}))
        }
        _ => Err(unavailable("invalid affiliate mutation")),
    }
}
pub(crate) fn leagues_list() -> ToolResult {
    let screen = panel(LEAGUES)?;
    let mut v = json!({"scope":"visible_rows"});
    for (field, ids) in [
        ("available", AVAILABLE),
        ("playable", PLAYABLE),
        ("scheduled", SCHEDULED),
    ] {
        let rows = named(&screen, ids)?;
        if !rows.is_empty() {
            v[field] = json!(listed(&unique(rows, field)?)?)
        }
    }
    if v.as_object().is_none_or(|m| m.len() < 2) {
        return Err(unavailable("no identified league sections are rendered"));
    }
    Ok(v)
}
fn persisted(league: &str) -> R<bool> {
    let screen = panel(LEAGUES)?;
    for ids in [PLAYABLE, SCHEDULED] {
        let xs = named(&screen, ids)?;
        if !xs.is_empty() && contains_one(&unique(xs, "league status list")?, league)? {
            return Ok(true);
        }
    }
    Ok(false)
}
pub(crate) fn leagues(v: &Value) -> ToolResult {
    let league = required(v, "league")?;
    if persisted(league)? {
        return Ok(json!({"league":league,"verified":true,"changed":false}));
    }
    checked_click(|| {
        // Staging is itself a state change: do not even stage if someone else has
        // a pending edit, or if the screen cannot positively establish a clean batch.
        let p = section(LEAGUES, &["PendingLeagueChanges"])?;
        let c = unique(
            named(&p, &["PendingCount"])?,
            "pending league count before staging",
        )?;
        if ui::plain(&c).as_deref() != Some("0") || !labels(&p)?.is_empty() {
            return Err(unavailable(
                "unrelated or unverified pending changes; nothing staged",
            ));
        }
        action(
            &section(LEAGUES, AVAILABLE)?,
            league,
            &["EventFmxAddLeague"],
            &[],
        )
    })?;
    // The confirm event commits the whole batch, so refuse if other pending changes exist.
    let pending = || -> R<Element> {
        let r = section(LEAGUES, &["PendingLeagueChanges"])?;
        let count = unique(named(&r, &["PendingCount"])?, "pending change count")?;
        if ui::plain(&count).as_deref() != Some("1")
            || labels(&r)? != [league]
            || !marked(&r, league, &["PendingAddition"])?
        {
            return Err(unavailable(
                "confirmation requires exactly one staged addition for the requested league; do not confirm the batch",
            ));
        }
        Ok(r)
    };
    verified("staged league addition", || Ok(pending().ok().map(|_| ())))?;
    checked_click(|| {
        pending()?;
        button(&panel(LEAGUES)?, &["EventFmxConfirmAddRemoveLeagues"], &[])
    })?;
    verified("league committed", || {
        Ok((persisted(league)?
            && named(&panel(LEAGUES)?, &["PendingLeagueChanges"])?
                .into_iter()
                .all(|p| labels(&p).is_ok_and(|x| x.is_empty())))
        .then_some(()))
    })?;
    Ok(json!({"league":league,"changed":true,"verified":true}))
}
const PLAYER: &[&str] = &[
    "PlayerReport",
    "PlayerProfile",
    "PlayerProfileCard",
    "PlayerProfileSite",
    "PersonProfilePanel",
];
const PROFILE_ACTIONS: &[&str] = &["FrameActions", "PlayerHeaderActions"];
/// The overview bar also contains controls such as Continue. A label in a
/// button, menu, tab, tooltip, or the actions frame is not the profile title.
fn overview_title(bar: &Element) -> R<Element> {
    let mut excluded = Vec::new();
    for kind in [
        "SIButton",
        "SIDropdown",
        "DropdownRow",
        "EntryElement",
        "ListView",
        "SIScrollView",
    ] {
        excluded.extend(visible(json!({"under":bar.path,"type":kind}))?);
    }
    // The title may be a named SIText or a rich-text child of the title frame.
    // Never use the first or the only matching name in the whole bar: a menu,
    // breadcrumb or search result can also name somebody other than the subject.
    let heading_ids = [
        "PlayerName",
        "PersonName",
        "PlayerHeaderName",
        "title",
        "Title",
        "title-text",
    ];
    let headings = texts(bar)?
        .into_iter()
        .filter(|n| {
            bar.contains(n)
                && ui::plain(n).is_some()
                && heading_ids
                    .iter()
                    .any(|id| n.name.as_deref() == Some(*id) || n.under(id))
                && !excluded.iter().any(|e| e.contains(n))
                && ![
                    "FrameActions",
                    "PlayerHeaderActions",
                    "ContinueButton",
                    "BackButton",
                    "TabButtons",
                    "SecondaryTabsList",
                    "FloatingElement",
                    "TooltipLabel",
                    "column-headers",
                    "Breadcrumb",
                    "Breadcrumbs",
                    "SearchResults",
                ]
                .iter()
                .any(|id| n.name.as_deref() == Some(*id) || n.under(id))
        })
        .collect();
    unique(headings, "OverviewTitleBar profile heading")
}

fn action_frame(report: &Element, bar: &Element) -> R<Element> {
    let mut frames = named(report, PROFILE_ACTIONS)?;
    frames.extend(named(bar, PROFILE_ACTIONS)?);
    frames.sort_by(|a, b| a.path.cmp(&b.path));
    frames.dedup_by(|a, b| a.path == b.path);
    unique(frames, "profile action area")
}
fn profile_actions(name: &str) -> R<Element> {
    let report = panel(PLAYER)?;
    let inside = named(&report, &["PlayerName", "PersonName", "PlayerHeaderName"])?;
    if report.name.as_deref() == Some("PlayerReport") {
        let bars = visible(json!({"name":"OverviewTitleBar"}))?
            .into_iter()
            .filter(|bar| ui::shared_segments(&report.path, &bar.path) > 0)
            .collect::<Vec<_>>();
        if !bars.is_empty() {
            let bar = unique(bars, "OverviewTitleBar for this report")?;
            if ui::plain(&overview_title(&bar)?).as_deref() != Some(name) {
                return Err(unavailable(
                    "overview title is not the exact requested player",
                ));
            }
            if !inside.is_empty()
                && ui::plain(&unique(inside, "profile identity")?).as_deref() != Some(name)
            {
                return Err(unavailable(
                    "report and overview title identify different players",
                ));
            }
            return action_frame(&report, &bar);
        }
    }

    if !inside.is_empty() {
        let title = unique(inside, "profile identity")?;
        if ui::plain(&title).as_deref() != Some(name) {
            return Err(unavailable("profile is not the exact requested player"));
        }
        return unique(named(&report, PROFILE_ACTIONS)?, "profile action area");
    }

    // PlayerReport's content and the title bar can be siblings. The existing
    // recruitment::report_player reads PlayerName independently for that reason.
    // For a write, never accept a random visible PlayerName (e.g. pitch cards):
    // require the one exact identity inside a visible title bar, not a row, and
    // keep the action scoped to that bar or the same visible report.
    if report.name.as_deref() != Some("PlayerReport") {
        return Err(unavailable("no identity in the requested profile"));
    }
    let bars = visible(json!({"name":"TitleBar"}))?;
    let titles = visible(json!({"name":"PlayerName", "type":"SIText"}))?;
    let mut candidates = Vec::new();
    for title in titles {
        if ui::shared_segments(&report.path, &title.path) == 0 {
            continue; // a different Unity document may still render behind the report
        }
        let owners: Vec<_> = bars.iter().filter(|bar| bar.contains(&title)).collect();
        if !owners.is_empty() {
            candidates.push((unique(owners, "owner of the profile title")?, title));
        }
    }
    let (bar, title) = unique(candidates, "title-bar profile identity")?;
    if ui::plain(&title).as_deref() != Some(name) {
        return Err(unavailable("title bar is not the exact requested player"));
    }
    action_frame(&report, bar)
}

/// Both sides of the toggle must be observed in the *same* identity-checked
/// frame. The clicked button is re-resolved by checked_click before dispatch.
fn follow_state(name: &str) -> R<(bool, Element)> {
    let frame = profile_actions(name)?;
    let follow = controls(
        &frame,
        &["EventFmxAddPlayerToFavourite"],
        &["FollowPlayerButton"],
    )?;
    let unfollow = controls(
        &frame,
        &["EventFmxRemovePlayerFromFavourite"],
        &["UnfollowPlayerButton"],
    )?;
    match (follow.as_slice(), unfollow.as_slice()) {
        ([button], []) => Ok((false, button.clone())),
        ([], [button]) => Ok((true, button.clone())),
        _ => Err(unavailable(
            "ambiguous or absent follow state for this player",
        )),
    }
}
pub(crate) fn follow(v: &Value) -> ToolResult {
    let name = required(v, "player")?;
    let desired = v["action"] == "follow";
    let changed = follow_state(name)?.0 != desired;
    if changed {
        checked_click(|| {
            let (following, button) = follow_state(name)?;
            if following == desired {
                return Err(unavailable("player follow state changed before dispatch"));
            }
            Ok(button)
        })?;
        verified("player follow state", || {
            Ok((follow_state(name)?.0 == desired).then_some(()))
        })?;
    }
    Ok(json!({"player":name,"following":desired,"changed":changed,"verified":true}))
}

#[cfg(test)]
mod tests;
