//! The Staff Search tile reports two distinct counters. Neither proves which
//! club owns the created adverts, and the tile is not an adverts list.
use super::super::{ui, visible_actions::*};
use serde_json::{Value, json};

const REPORT: &str = "StaffSearchReport";
const TILE: &str = "JobBoard";
const TITLE: &str = "ANÚNCIOS PARA ELEMENTOS DA EQUIPA TÉCNICA";
const CREATED: &str = " anúncios de emprego criados";
const GLOBAL: &str = " anúncios de emprego no total";

#[derive(PartialEq)]
struct Capture {
    report: ui::Element,
    tile: ui::Element,
    title: ui::Element,
    created: (ui::Element, u64),
    global: (ui::Element, u64),
}

fn counter(labels: &[ui::Element], suffix: &str, slot: &str) -> R<(ui::Element, u64)> {
    let bad = || unavailable("JobBoard counter has an unknown text or position");
    let (label, digits) = unique(
        labels
            .iter()
            .filter_map(|el| {
                let text = ui::plain(el)?;
                Some((el, text.strip_suffix(suffix)?.to_owned()))
            })
            .collect(),
        "JobBoard counter with the expected Portuguese label",
    )?;
    if label.name.is_some()
        || !label.under(TILE)
        || !label.under("tile-templates-4x2-template-1")
        || !label.under("states-templates-tile-content")
        || !label.under("tile-wide-4x2")
        || label.path.rsplit_once('/').map(|(_, i)| i) != Some(slot)
        || digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    Ok((label.clone(), digits.parse().map_err(|_| bad())?))
}

fn capture() -> R<Option<Capture>> {
    let candidates = visible(json!({"name": TILE}))?;
    if candidates.is_empty() {
        return Ok(None);
    }
    let report = panel(&[REPORT])?;
    let tile = unique(candidates, "JobBoard tile")?;
    if tile.name.as_deref() != Some(TILE) || !report.contains(&tile) {
        return Err(unavailable(
            "visible JobBoard is not inside StaffSearchReport",
        ));
    }
    let labels = texts(&tile)?;
    if labels.iter().any(|label| !tile.contains(label)) {
        return Err(unavailable("JobBoard text escaped its tile"));
    }
    let title = unique(
        labels
            .iter()
            .filter(|el| ui::plain(el).as_deref() == Some(TITLE))
            .cloned()
            .collect(),
        "JobBoard title with the expected Portuguese label",
    )?;
    // The title's ancestor diagnostics stop at 12 and do not reach JobBoard.
    // Its scoped, checked path is the ownership proof for the title itself.
    if title.name.as_deref() != Some("title-text")
        || !title.under("layout-tile-interaction-button")
        || !title.under("tile-wide-4x2")
    {
        return Err(unavailable(
            "JobBoard title is not in the captured tile layout",
        ));
    }
    let created = counter(&labels, CREATED, "0")?;
    let global = counter(&labels, GLOBAL, "1")?;
    if ui::parent(&created.0.path) != ui::parent(&global.0.path) {
        return Err(unavailable(
            "JobBoard counters do not share one content parent",
        ));
    }
    Ok(Some(Capture {
        report,
        tile,
        title,
        created,
        global,
    }))
}

/// Never enters this surface, or uses its count as the own-club list's total.
pub(super) fn read_visible(panels: &[String]) -> R<Option<Value>> {
    let has = |id| panels.iter().any(|name| name == id);
    if !has("ClubScreen") || !has(REPORT) {
        return Ok(None);
    }
    if has("GenericModalDialog") {
        return Err(unavailable("a modal obscures the Staff Search Job Board"));
    }
    let first = capture()?.ok_or_else(|| unavailable("no visible JobBoard on Staff Search"))?;
    if capture()?.as_ref() != Some(&first) || ui::open_panels()? != panels {
        return Err(unavailable("Staff Search JobBoard changed during read"));
    }
    Ok(Some(json!({
        "scope": "visible_job_board_summary",
        "panel": REPORT,
        "summary": {
            "created": first.created.1,
            "total_listings": first.global.1,
            "owner_verified": false
        },
        "total": null,
        "verified": false
    })))
}

#[cfg(test)]
mod tests;
