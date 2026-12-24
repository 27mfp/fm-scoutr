//! Filter only rendered and identifiable rows in Player Search. Never substitute a
//! hidden player's contract, a loan end date or this computer's clock.
use super::*;
use crate::game::{bridge, labels, profile::parse_date, ui::pause};
type Date = (u32, u32, u32);
fn iso(s: &str) -> Option<Date> {
    let d = parse_date(s)?;
    ((1900..=9999).contains(&d.0) && fmt(d) == s).then_some(d)
}
fn date(s: &str, order: Option<&str>) -> Option<Date> {
    if let Some(d) = iso(s) {
        return Some(d);
    }
    let parts: Vec<_> = s.split('/').collect();
    if parts.len() != 3
        || parts[2].len() != 4
        || parts[..2]
            .iter()
            .any(|p| !(1..=2).contains(&p.len()) || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (a, b) = (parts[0].parse::<u32>().ok()?, parts[1].parse::<u32>().ok()?);
    let (d, m) = match order {
        Some("dmy") => (a, b),
        Some("mdy") => (b, a),
        _ => return None,
    };
    iso(&format!("{}-{m:02}-{d:02}", parts[2]))
}
fn until((y, m, d): Date, months: u32) -> Option<Date> {
    let mi = m - 1 + months;
    let (year, month) = (y + mi / 12, mi % 12 + 1);
    (1..=d)
        .rev()
        .find_map(|day| iso(&format!("{year:04}-{month:02}-{day:02}")))
}
fn fmt((y, m, d): Date) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}
fn playertable_row(table: &Element, name: &Element) -> Option<Element> {
    // Same FM table body identity used by shortlist parsing: 2/0/0/<row>/<column>.
    let p = name.path.strip_prefix(&(table.path.clone() + "/"))?;
    let seg: Vec<_> = p.split('/').collect();
    if seg.len() < 5
        || seg[..3] != ["2", "0", "0"]
        || seg[3].parse::<usize>().is_err()
        || seg[4].parse::<usize>().is_err()
    {
        return None;
    }
    let mut r = table.clone();
    r.path = format!("{}/{}", table.path, seg[..4].join("/"));
    Some(r)
}

/// Switch `PlayerSearchReport`'s `ViewDropdown` to the built-in `Contract` / `Contrato` view
/// when the active view does not render contract expiry cells (#426).
fn switch_to_contract_view(root: &Element) -> R<bool> {
    let dropdowns = named(root, &["ViewDropdown"])?;
    let Some(vd) = dropdowns.into_iter().find(|d| d.enabled) else {
        return Ok(false);
    };
    click(&vd)?;
    let chosen = ui::poll_for(ui::MENU_TRIES, || {
        for fl in visible(json!({"name": "FloatingElement", "limit": 10}))? {
            for t in visible(json!({"under": fl.path, "type": "SIText", "limit": 50}))? {
                if let Some(txt) = known(&t)
                    && labels::is_label(&txt, &["Contrato", "Contract"])
                {
                    return Ok(Some(t));
                }
            }
        }
        Ok(None)
    })?;
    let Some(opt) = chosen else {
        // Close the dropdown again if Contract view was not found.
        let _ = click(&vd);
        return Ok(false);
    };
    click(&opt)?;
    // Wait briefly for `end-date-text` cells to bind after switching view.
    let _ = ui::poll_for(ui::READ_BACK_TRIES, || {
        let dates =
            visible(json!({"name": "end-date-text", "type": "SIText", "under": root.path}))?;
        Ok((!dates.is_empty()).then_some(()))
    })?;
    Ok(true)
}

fn club_cell(row: &Element, ns: &[Element], club_links: &[Element]) -> R<Option<String>> {
    if let Some(named_club) = cell(row, ns, &["ClubName", "CurrentClubName"])? {
        return Ok(Some(named_club));
    }
    let linked: Vec<_> = club_links
        .iter()
        .filter(|n| row.contains(n))
        .filter_map(known)
        .collect();
    match linked.len() {
        0 => Ok(None),
        1 => Ok(linked.into_iter().next()),
        _ => Err(unavailable("multiple rendered ClubLink values in one row")),
    }
}

pub(crate) fn run(v: &Value) -> ToolResult {
    let league = v["league"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let own = required(v, "managed_club")?;
    // Only broaden the exclusion: never fuzzy-match a candidate or a league.
    let own_key = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let own_name = own_key(own);
    let from = iso(required(v, "as_of")?)
        .ok_or_else(|| unavailable("as_of requires an exact YYYY-MM-DD in-game date"))?;
    let months = v["months"].as_u64().unwrap_or(6);
    let end = until(
        from,
        months
            .try_into()
            .ok()
            .filter(|m| (1..=24).contains(m))
            .ok_or_else(|| unavailable("months must be 1..24"))?,
    )
    .ok_or_else(|| unavailable("invalid end of date window"))?;
    let max_pages = match v["max_pages"].as_u64() {
        Some(n) if (1..=200).contains(&n) => n as usize,
        Some(_) => return Err(unavailable("max_pages must be 1..200")),
        None => 20,
    };
    let root = panel(&["PlayerSearchReport"])?;
    let rendered_table = || {
        unique(
            named(&root, &["playertable"])?,
            "rendered search results table",
        )
    };
    let mut table = rendered_table()?;
    let identities = |tbl: &Element| -> R<Vec<Element>> {
        Ok(
            visible(json!({"name":"primary-text","type":"SIText","under":tbl.path}))?
                .into_iter()
                .filter(|n| {
                    tbl.contains(n)
                        && n.under("player-name-button-template")
                        && !n.under("column-headers")
                })
                .collect(),
        )
    };
    let club_links_for = |tbl: &Element| -> R<Vec<Element>> {
        Ok(
            visible(json!({"name":"primary-text","type":"SIText","under":tbl.path}))?
                .into_iter()
                .filter(|n| tbl.contains(n) && n.under("ClubLink") && !n.under("column-headers"))
                .collect(),
        )
    };
    let fields_for = |tbl: &Element| {
        field_nodes(
            tbl,
            &[
                "ClubName",
                "CurrentClubName",
                "DivisionName",
                "ClubDivision",
                "CompetitionName",
                "ContractEndDate",
                "ContractExpiryDate",
                "ContractExpiry",
                "end-date-text",
            ],
        )
    };
    let mut names = identities(&table)?;
    let mut ns = fields_for(&table)?;
    let mut view_switched = false;
    let has_expiry_nodes = |nodes: &[Element]| {
        nodes.iter().any(|n| {
            n.name.as_deref().is_some_and(|id| {
                matches!(
                    id,
                    "ContractEndDate" | "ContractExpiryDate" | "ContractExpiry" | "end-date-text"
                )
            })
        })
    };
    if !names.is_empty() && !has_expiry_nodes(&ns) && switch_to_contract_view(&root)? {
        view_switched = true;
        table = rendered_table()?;
        names = identities(&table)?;
        ns = fields_for(&table)?;
    }
    let mut club_links = club_links_for(&table)?;
    let mut markers = named(&table, &["EmptyState", "NoResults"])?;
    if !names.is_empty() && !markers.is_empty() {
        return Err(unavailable(
            "both player rows and an empty state are visible; wait for results to settle",
        ));
    }
    if names.is_empty() && markers.is_empty() {
        return Err(unavailable(
            "search result rows not bound; open the player database and render club, division and contract end columns",
        ));
    }
    let mut scroll = None;
    for kind in ["SIScrollView", "ScrollView"] {
        scroll = visible(json!({"type": kind, "under": table.path}))?
            .into_iter()
            .find(|el| {
                !el.under("ScrollView_Headers")
                    && !el.under("footer-scrollview")
                    && el.name.as_deref().is_none_or(|name| {
                        name != "ScrollView_Headers" && name != "footer-scrollview"
                    })
            });
        if scroll.is_some() {
            break;
        }
    }
    let mut scroll_max: f64 = 0.0;
    let mut scroll_offset: f64 = 0.0;
    if let Some(scroll) = &scroll
        && let Ok(reply) = bridge::ui_set_value(&scroll.path, json!(0))
    {
        scroll_max = reply["max"].as_f64().unwrap_or(0.0).max(0.0);
    }
    let scan = (|| -> R<(Vec<Value>, usize, usize, usize, bool)> {
        let mut players = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut observed = 0usize;
        let mut unclassified_total = 0usize;
        let mut pages_scanned = 0usize;
        let mut truncated = false;
        loop {
            if pages_scanned > 0 {
                let page_root = panel(&["PlayerSearchReport"])?;
                let page_table = unique(
                    named(&page_root, &["playertable"])?,
                    "rendered search results table",
                )?;
                if !same_source(&table, &page_table) {
                    return Err(unavailable(
                        "player search report or table changed during scan",
                    ));
                }
                table = page_table;
                names = identities(&table)?;
                ns = fields_for(&table)?;
                club_links = club_links_for(&table)?;
                markers = named(&table, &["EmptyState", "NoResults"])?;
                if !names.is_empty() && !markers.is_empty() {
                    return Err(unavailable(
                        "both player rows and an empty state are visible; wait for results to settle",
                    ));
                }
                if names.is_empty() && markers.is_empty() {
                    return Err(unavailable(
                        "search result rows not bound; open the player database and render club, division and contract end columns",
                    ));
                }
            }
            let mut unclassified = 0usize;
            for name in &names {
                let Some(player) = known(name) else {
                    unclassified += 1;
                    continue;
                };
                let r = if let Some(row) = playertable_row(&table, name) {
                    row
                } else {
                    let Ok(row) = row_for(&table, name) else {
                        unclassified += 1;
                        continue;
                    };
                    row
                };
                if names.iter().filter(|n| r.contains(n)).count() != 1 {
                    unclassified += 1;
                    continue;
                }
                let club = club_cell(&r, &ns, &club_links)?;
                let division = cell(
                    &r,
                    &ns,
                    &["DivisionName", "ClubDivision", "CompetitionName"],
                )?;
                let expires = cell(
                    &r,
                    &ns,
                    &[
                        "ContractEndDate",
                        "ContractExpiryDate",
                        "ContractExpiry",
                        "end-date-text",
                    ],
                )?;
                let (Some(club), Some(expires)) = (club, expires) else {
                    unclassified += 1;
                    continue;
                };
                if league.is_some() && division.is_none() {
                    unclassified += 1;
                    continue;
                }
                let Some(expiry) = date(&expires, v["date_order"].as_str()) else {
                    unclassified += 1;
                    continue;
                };
                let league_ok = match league {
                    Some(want_league) => division.as_deref() == Some(want_league),
                    None => true,
                };
                if own_key(&club) != own_name && league_ok && (from..=end).contains(&expiry) {
                    let key = (player.clone(), club.clone(), fmt(expiry));
                    if seen.insert(key.clone()) {
                        players.push(json!({
                            "player": key.0,
                            "club": key.1,
                            "league": division,
                            "contract_end": key.2,
                        }));
                    }
                }
            }
            // Multiple narrow queries avoid a 200-cell traversal but rows can be recycled
            // between them. Names can remain unchanged while club, division or expiry
            // are still binding. Recheck the rendered evidence, not just the names.
            if fields_for(&table)? != ns
                || club_links_for(&table)? != club_links
                || named(&table, &["EmptyState", "NoResults"])? != markers
                || identities(&table)? != names
            {
                return Err(unavailable(
                    "player rows changed during scan; wait for the result page to settle and retry",
                ));
            }
            // Identical descendants (including an empty marker) may now belong to
            // a different table or screen at the same path.
            if !same_source(&table, &rendered_table()?)
                || !same_source(&root, &panel(&["PlayerSearchReport"])?)
            {
                return Err(unavailable(
                    "player search report or table changed during scan",
                ));
            }
            observed += names.len();
            unclassified_total += unclassified;
            pages_scanned += 1;
            let Some(scroll) = &scroll else {
                break;
            };
            if pages_scanned >= max_pages {
                truncated = scroll_offset < scroll_max;
                break;
            }
            if scroll_offset >= scroll_max {
                break;
            }
            let next = (scroll_offset + 300.0).min(scroll_max);
            if next <= scroll_offset {
                break;
            }
            bridge::ui_set_value(&scroll.path, json!(next))?;
            pause();
            pause();
            scroll_offset = next;
        }
        if observed > 0 && unclassified_total == observed {
            return Err(unavailable(
                "no fully identifiable rows: include club, division (if filtering by league) and contract expiry in the view; pass date_order for numeric non-ISO dates",
            ));
        }
        Ok((
            players,
            observed,
            unclassified_total,
            pages_scanned,
            truncated,
        ))
    })();
    if let Some(scroll) = &scroll {
        let _ = bridge::ui_set_value(&scroll.path, json!(0));
    }
    let (players, observed, unclassified_total, pages_scanned, truncated) = scan?;
    Ok(json!({
        "league": league,
        "excluded_club": own,
        "from": fmt(from),
        "through": fmt(end),
        "observed": observed,
        "unclassified": unclassified_total,
        "players": players,
        "scope": "rendered_rows_only",
        "view_switched": view_switched,
        "pages_scanned": pages_scanned,
        "truncated": truncated,
        "scroll_max": scroll_max,
    }))
}
