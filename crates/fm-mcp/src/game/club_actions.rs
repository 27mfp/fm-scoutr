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
    let list = unique(lists, "active affiliate list")?;
    if inactive_sections(&card)?
        .iter()
        .any(|other| other.contains(&list) || list.contains(other))
    {
        return Err(unavailable(
            "active and non-active affiliate sections overlap",
        ));
    }
    Ok(list)
}

fn inactive_sections(card: &Element) -> R<Vec<Element>> {
    let mut excluded = named(card, CANDIDATES)?;
    excluded.extend(named(card, PENDING)?);
    excluded.extend(named(card, &["CancelledAffiliates", "FloatingElement"])?);
    Ok(excluded)
}
// A card can also show candidates, pending proposals and terminated links.
// Use actual paths: the bridge truncates the named-ancestor list. Never
// make a button from one of those sections eligible for cancellation.
fn affiliate_buttons(card: &Element, allow_partial: bool) -> R<Vec<Element>> {
    let excluded = inactive_sections(card)?;
    let mut rows = named(card, &["button-affiliated-club"])?;
    let n = rows.len();
    rows.retain(|row| !excluded.iter().any(|x| x.contains(row)));
    if !allow_partial && rows.len() != n {
        return Err(unavailable(
            "mixed affiliate sections; refusing cancellation",
        ));
    }
    if rows.is_empty() {
        return Err(unavailable(
            "no rendered active affiliate row; non-active sections cannot prove an empty list",
        ));
    }
    Ok(rows)
}

fn active_names(allow_partial: bool) -> R<Vec<String>> {
    let root = active()?;
    if root.name.as_deref() == Some("ClubAffiliatesCard") {
        let mut out = vec![];
        for row in affiliate_buttons(&root, allow_partial)? {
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
        for r in affiliate_buttons(&root, false)? {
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
fn open_affiliates() -> R<()> {
    if maybe_panel(AFF)?.is_none() {
        // Recorded SelectSubtabEvent binds the managed club (not a GUID-only open).
        if !super::secondary_tabs::open_by_event("ClubScreen", AFF[0])? {
            return Err(unavailable(
                "Club → Affiliates could not be opened for the managed club",
            ));
        }
        ui::wait_for(AFF[0], "visible ClubAffiliatesCard", || maybe_panel(AFF))?;
    }
    Ok(())
}
pub(crate) fn affiliates_list() -> ToolResult {
    open_affiliates()?;
    Ok(json!({"affiliates":active_names(true)?,"scope":"visible_rows"}))
}
pub(crate) fn affiliates(v: &Value) -> ToolResult {
    let club = required(v, "club")?;
    open_affiliates()?;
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
            let prior = active_names(false)?;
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
                if !was_marked
                    && cancelled_marker()?
                    && !active_names(false)?.iter().any(|n| n == club)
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
                let mut after = active_names(false)?;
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

/// A previous read or an abbreviation alone is not identity evidence for a write. Read
/// the subject inside the current report, not a row, breadcrumb or label in a background
/// title bar. The name slot can itself be the text or a container for the rendered name.
fn report_subject(report: &Element) -> R<Element> {
    let names = [
        "PlayerName",
        "PersonName",
        "PlayerHeaderName",
        "PlayerFullName",
    ];
    let mut excluded = Vec::new();
    for kind in ["ListView", "TableView", "DropdownRow", "EntryElement"] {
        excluded.extend(visible(json!({"type":kind,"under":report.path}))?);
    }
    excluded.extend(named(
        report,
        &[
            "FrameActions",
            "PlayerHeaderActions",
            "Breadcrumb",
            "Breadcrumbs",
            "SearchResults",
            "TableRow",
            "PlayerRow",
            "FloatingElement",
            "TabButtons",
        ],
    )?);
    let subject_scope = |e: &Element| {
        report.contains(e)
            && !excluded.iter().any(|p| p.path == e.path || p.contains(e))
            && !e.ancestors.iter().any(|id| {
                id.ends_with("Row")
                    || [
                        "NationLink",
                        "ClubLink",
                        "column-headers",
                        "Breadcrumb",
                        "Breadcrumbs",
                        "SearchResults",
                        "TableRow",
                        "PlayerRow",
                        "FloatingElement",
                        "TooltipLabel",
                        "FrameActions",
                        "PlayerHeaderActions",
                        "TabButtons",
                    ]
                    .contains(&id.as_str())
            })
    };
    let mut titles = vec![];
    for slot in named(report, &names)?.into_iter().filter(&subject_scope) {
        if ui::plain(&slot).is_some() {
            titles.push(slot);
        } else {
            titles.extend(
                texts(&slot)?
                    .into_iter()
                    .filter(|e| subject_scope(e) && ui::plain(e).is_some()),
            );
        }
    }
    if titles.is_empty() {
        // A generic "title" in the whole report might be an attribute, comparison or tab;
        // it is a candidate only inside a dedicated, visible player header in this report.
        for header in named(report, &["PlayerReportHeader", "PlayerProfileHeader"])?
            .into_iter()
            .filter(&subject_scope)
        {
            titles.push(overview_title(&header)?);
        }
    }
    titles.sort_by(|a, b| a.path.cmp(&b.path));
    titles.dedup_by(|a, b| a.path == b.path);
    if titles.is_empty() {
        return Err(unavailable("the active PlayerReport does not show a unique full player identity")
            .next("Capture the active PlayerReport identity with game_ui_find and the actual Follow and Unfollow controls with game_ui_find and their event IDs with game_event_log. A short name in OverviewTitleBar and the BookmarkButton do not prove this action."));
    }
    unique(titles, "report-owned player heading")
}

fn profile_actions(name: &str) -> R<Element> {
    let report = panel(PLAYER)?;
    if report.name.as_deref() != Some("PlayerReport") {
        let title = unique(
            named(&report, &["PlayerName", "PersonName", "PlayerHeaderName"])?,
            "profile identity",
        )?;
        if ui::plain(&title).as_deref() != Some(name) {
            return Err(unavailable("profile is not the exact requested player"));
        }
        return unique(named(&report, PROFILE_ACTIONS)?, "profile action area");
    }

    let subject = report_subject(&report)?;
    // Even exact string equality on "D. Costa" does not distinguish Diogo from Daniel.
    let abbreviated = name.split_whitespace().any(|token| {
        token.ends_with('.')
            && token
                .trim_end_matches('.')
                .split(['.', '-'])
                .all(|part| part.chars().count() == 1 && part.chars().all(char::is_alphabetic))
    });
    if abbreviated || ui::plain(&subject).as_deref() != Some(name) {
        return Err(unavailable(
            "the report's own heading does not prove the exact requested player; an abbreviation alone cannot identify them",
        ));
    }
    let frames = named(&report, PROFILE_ACTIONS)?;
    if !frames.is_empty() {
        // Both owner and frame are inside PlayerReport. A concurrently rendered Portal,
        // National Pool, or abbreviated generic overview title is not the active subject.
        return unique(frames, "report-owned player action area");
    }

    // Some reports render the toolbar separately. Use it only with independent agreement
    // between the report's own full name and that toolbar's own heading (and just one frame).
    let mut candidates = Vec::new();
    for id in ["TitleBar", "OverviewTitleBar"] {
        for bar in visible(json!({"name":id}))?
            .into_iter()
            .filter(|bar| ui::shared_segments(&report.path, &bar.path) > 0 && !report.contains(bar))
        {
            let owned_frames = named(&bar, PROFILE_ACTIONS)?;
            if owned_frames.is_empty() {
                continue;
            }
            if ui::plain(&overview_title(&bar)?).as_deref() == Some(name) {
                candidates.extend(owned_frames);
            }
        }
    }
    unique(
        candidates,
        "action frame independently corroborated by the full report identity",
    )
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
