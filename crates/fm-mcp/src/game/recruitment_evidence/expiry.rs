//! Filter only rendered and identifiable rows in Player Search. Never substitute a
//! hidden player's contract, a loan end date or this computer's clock.
use super::*;
use crate::game::profile::parse_date;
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
pub(crate) fn run(v: &Value) -> ToolResult {
    let league = required(v, "league")?;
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
    let root = panel(&["PlayerSearchReport"])?;
    let rendered_table = || {
        unique(
            named(&root, &["playertable"])?,
            "rendered search results table",
        )
    };
    let table = rendered_table()?;
    let identities = || -> R<Vec<Element>> {
        Ok(
            visible(json!({"name":"primary-text","type":"SIText","under":table.path}))?
                .into_iter()
                .filter(|n| {
                    table.contains(n)
                        && n.under("player-name-button-template")
                        && !n.under("column-headers")
                })
                .collect(),
        )
    };
    let names = identities()?;
    let fields = || {
        field_nodes(
            &table,
            &[
                "ClubName",
                "CurrentClubName",
                "DivisionName",
                "ClubDivision",
                "CompetitionName",
                "ContractEndDate",
                "ContractExpiryDate",
                "ContractExpiry",
            ],
        )
    };
    let ns = fields()?;
    let empty = || named(&table, &["EmptyState", "NoResults"]);
    let markers = empty()?;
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
    let mut players = vec![];
    let mut unclassified = 0;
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
        let club = cell(&r, &ns, &["ClubName", "CurrentClubName"])?;
        let division = cell(
            &r,
            &ns,
            &["DivisionName", "ClubDivision", "CompetitionName"],
        )?;
        let expires = cell(
            &r,
            &ns,
            &["ContractEndDate", "ContractExpiryDate", "ContractExpiry"],
        )?;
        let (Some(club), Some(division), Some(expires)) = (club, division, expires) else {
            unclassified += 1;
            continue;
        };
        let Some(expiry) = date(&expires, v["date_order"].as_str()) else {
            unclassified += 1;
            continue;
        };
        if own_key(&club) != own_name && division == league && (from..=end).contains(&expiry) {
            players.push(
                json!({"player":player,"club":club,"league":division,"contract_end":fmt(expiry)}),
            )
        }
    }
    // Multiple narrow queries avoid a 200-cell traversal but rows can be recycled
    // between them. Names can remain unchanged while club, division or expiry
    // are still binding. Recheck the rendered evidence, not just the names.
    if fields()? != ns || empty()? != markers || identities()? != names {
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
    if !names.is_empty() && unclassified == names.len() {
        return Err(unavailable(
            "no fully identifiable rows: include club, division and contract expiry in the view; pass date_order for numeric non-ISO dates",
        ));
    }
    Ok(
        json!({"league":league,"excluded_club":own,"from":fmt(from),"through":fmt(end),"observed":names.len(),"unclassified":unclassified,"players":players,"scope":"rendered_rows_only"}),
    )
}
