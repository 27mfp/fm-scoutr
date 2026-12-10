use super::{ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};

const DRAW: &[&str] = &[
    "CupDrawScreen",
    "CompetitionDrawScreen",
    "CupDrawCard",
    "CompetitionDrawCard",
];
#[derive(Debug, PartialEq)]
struct State {
    teams: Vec<String>,
    remaining: Option<usize>,
    next: bool,
    all: bool,
    complete: bool,
}
fn state(root: &ui::Element) -> R<State> {
    let results = named(root, &["DrawResults", "DrawnTeams", "DrawPairs"])?;
    let mut teams = vec![];
    if results.len() > 1 {
        return Err(unavailable("ambiguous draw results"));
    }
    if let Some(results) = results.first() {
        for x in texts(results)? {
            if x.shown
                && !x.under("column-headers")
                && (x.under("TeamLink")
                    || x.under("ClubLink")
                    || x.name.as_deref() == Some("team-name"))
                && let Some(t) = ui::plain(&x)
            {
                teams.push(t)
            }
        }
    }
    let counts = named(root, &["RemainingTeamsCount", "teams-remaining-count"])?;
    let remaining = if counts.len() == 1 {
        ui::plain(&counts[0]).and_then(|s| s.parse().ok())
    } else {
        None
    };
    Ok(State {
        teams,
        remaining,
        next: !controls(root, &["EventFmxDrawNextTeam"], &[])?.is_empty(),
        all: !controls(root, &["EventFmxDrawAllTeams"], &[])?.is_empty(),
        complete: !named(root, &["DrawComplete", "DrawCompletedState"])?.is_empty(),
    })
}
fn counted(old: &[String], new: &[String]) -> bool {
    let mut rest = new.to_vec();
    for id in old {
        let Some(at) = rest.iter().position(|s| s == id) else {
            return false;
        };
        rest.swap_remove(at);
    }
    true
}
fn progressed(a: &State, b: &State, op: &str) -> bool {
    match op {
        "start" => !a.next && !a.all && (b.next || b.all),
        "next_team" => {
            b.teams.len() == a.teams.len() + 1
                && counted(&a.teams, &b.teams)
                && a.remaining
                    .zip(b.remaining)
                    .is_none_or(|(x, y)| x.checked_sub(1) == Some(y))
        }
        "draw_all" => {
            !a.complete
                && (b.complete || b.remaining == Some(0))
                && !b.next
                && !b.all
                && !b.teams.is_empty()
                && counted(&a.teams, &b.teams)
                && b.teams.len() > a.teams.len()
        }
        _ => false,
    }
}
pub(crate) fn run(v: &Value) -> ToolResult {
    let action = required(v, "action")?;
    if action == "open" {
        let already = maybe_panel(DRAW)?.is_some();
        if !already {
            // Only the event offered on the *current* competition/news item; never open a
            // random loaded PanelID asset, nor select a different inbox item.
            let source = panel(&[
                "CompetitionOverviewCard",
                "CompetitionDrawPreviewCard",
                "PortalMessagesTool",
            ])?;
            checked_click(|| button(&source, &["EventFmxDrawScreenOpened"], &[]))?;
        }
        let p = wait_panel(DRAW)?;
        return Ok(json!({"action":action,"panel":p.name,"verified":true,"changed":!already}));
    }
    let event = match action {
        "start" => "EventFmxStartDraw",
        "next_team" => "EventFmxDrawNextTeam",
        "draw_all" => "EventFmxDrawAllTeams",
        _ => return Err(unavailable("unknown draw action")),
    };
    let root = panel(DRAW)?;
    let old = state(&root)?;
    if action != "start" && named(&root, &["DrawResults", "DrawnTeams", "DrawPairs"])?.len() != 1 {
        return Err(unavailable("no unique result list to verify the draw"));
    }
    checked_click(|| {
        let cur = panel(DRAW)?;
        if cur.path != root.path || state(&cur)? != old {
            return Err(unavailable("draw changed before dispatch"));
        }
        button(&cur, &[event], &[])
    })?;
    let after = verified("cup draw", || {
        let cur = panel(DRAW)?;
        let b = state(&cur)?;
        Ok((cur.path == root.path && progressed(&old, &b, action)).then_some(b))
    })?;
    Ok(json!({"action":action,"teams":after.teams,"remaining":after.remaining,"verified":true}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn correct_draw_must_progress_not_just_repaint() {
        for name in ["Portugal", "England"] {
            let state = |n: Vec<String>, remaining| State {
                teams: n,
                remaining: Some(remaining),
                next: remaining != 0,
                all: remaining != 0,
                complete: remaining == 0,
            };
            let a = state(vec![name.into()], 2);
            assert!(!progressed(&a, &a, "next_team"));
            assert!(progressed(
                &a,
                &state(vec![name.into(), "X".into()], 1),
                "next_team"
            ));
            assert!(!progressed(
                &a,
                &state(vec!["X".into(), "Y".into()], 1),
                "next_team"
            ));
            assert!(progressed(
                &a,
                &state(vec![name.into(), "X".into(), "Y".into()], 0),
                "draw_all"
            ));
        }
    }
}
