//! Visible-only additions to the recruitment desk. No raw Person, TrialContract or
//! shortlist collection lookup; missing UI evidence is not a negative answer.
use super::{
    ui::{self, Element},
    visible_actions::*,
};
use crate::reply::ToolResult;
use serde_json::{Value, json};
mod expiry;
mod manage;
pub(crate) use expiry::run as expiring;
pub(crate) use manage::run as manage_lists;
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
pub(super) fn known(n: &Element) -> Option<String> {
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
// These two tools read the open report; they never resolve a Person or dispatch an
// action. A compatible initial is useful for a read but does not prove a full name.
#[derive(Debug, PartialEq)]
struct ReportTitle {
    path: String,
    shown: String,
    name_match: &'static str,
}

fn name_match(shown: &str, requested: &str) -> Option<&'static str> {
    let shown = shown.to_lowercase();
    let requested = requested.to_lowercase();
    let mut left = shown.split_whitespace();
    let mut right = requested.split_whitespace();
    let first = left.next()?;
    let wanted = right.next()?;
    // Only the first given name may be abbreviated. Do not ignore different
    // compound surnames, accept surname-only queries or use prefix matching.
    let initial = first.strip_suffix('.').filter(|s| {
        s.chars().count() == 1
            && s.chars().all(char::is_alphabetic)
            && left.clone().next().is_some()
    });
    let matched = if let Some(i) = initial {
        (wanted == first || wanted.starts_with(i) && wanted.chars().all(char::is_alphabetic))
            .then_some("compatible_abbreviation")
    } else {
        (first == wanted).then_some("exact_title")
    };
    matched.filter(|_| left.eq(right))
}

fn player_identity(name: &str) -> R<(Element, ReportTitle)> {
    let r = panel(&["PlayerReport"])?;
    // A report may itself contain names of teammates/opponents. Only a direct title
    // or an explicitly owned profile header can stand in for the page-shell title.
    let inside: Vec<_> = named(&r, &["PlayerName"])?
        .into_iter()
        .filter(|n| {
            !n.under("column-headers")
                && (n.path.rsplit_once('/').is_some_and(|(p, _)| p == r.path)
                    || n.under("PlayerProfileHeader")
                    || n.under("PlayerReportHeader"))
        })
        .collect();
    let mut titles = Vec::new();
    if !inside.is_empty() {
        titles.push(unique(inside, "profile title")?);
    }
    if let Some(bar) = maybe_panel(&["OverviewTitleBar"])? {
        // In the live FM27 layout the heading is in the page shell, not a child
        // of the report. Require the Player branch of its viewed-entity switch.
        if bar.path.split('/').next() != r.path.split('/').next() {
            return Err(unavailable(
                "profile heading and report belong to different UI documents",
            ));
        }
        let names: Vec<_> = named(&bar, &["PlayerName"])?
            .into_iter()
            .filter(|n| n.under("Player") && n.under("ViewedEntityTypeSwitch"))
            .collect();
        if !names.is_empty() {
            titles.push(unique(
                names,
                "player heading in the active overview title bar",
            )?);
        }
    }
    if titles
        .iter()
        .any(|t| known(t).and_then(|s| name_match(&s, name)).is_none())
    {
        return Err(unavailable("open the exact named player's report first"));
    }
    let title = titles
        .into_iter()
        .next()
        .ok_or_else(|| unavailable("no visible player profile heading"))?;
    let shown =
        known(&title).ok_or_else(|| unavailable("no rendered player name in the heading"))?;
    let name_match = name_match(&shown, name)
        .ok_or_else(|| unavailable("open the exact named player's report first"))?;
    Ok((
        r,
        ReportTitle {
            path: title.path,
            shown,
            name_match,
        },
    ))
}
const NO_VISIBLE_EVIDENCE: &str = "no visible evidence for this player; open the relevant permit or trial details, do not interpret missing data as no permit or no trial";

enum VisibleProfile {
    Found(Value),
    Empty { report: Element, title: ReportTitle },
}

fn read_visible_profile(name: &str, fields: &[(&str, &[&str])]) -> R<VisibleProfile> {
    let (r, title) = player_identity(name)?;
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
        return Ok(VisibleProfile::Empty { report: r, title });
    }
    let (after, after_title) = player_identity(name)?;
    if after.path != r.path || after_title != title {
        return Err(unavailable("player report changed during read"));
    }
    Ok(VisibleProfile::Found(
        json!({"player":title.shown,"requested_player":name,"name_match":title.name_match,"fields":data,"not_rendered":missing,"scope":"visible_player_report"}),
    ))
}

fn fold_diacritic(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        'ł' | 'ĺ' | 'ļ' | 'ľ' => 'l',
        'đ' | 'ď' => 'd',
        'ğ' | 'ĝ' | 'ġ' | 'ģ' => 'g',
        'ř' | 'ŕ' | 'ŗ' => 'r',
        'ť' | 'ţ' | 'ț' => 't',
        _ => c,
    }
}

fn normalized_name_tokens(raw: &str) -> Vec<String> {
    ui::strip_markup(raw)
        .split_whitespace()
        .map(|tok| {
            tok.to_lowercase()
                .chars()
                .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
                .map(fold_diacritic)
                .collect::<String>()
        })
        .filter(|tok| !tok.is_empty())
        .collect()
}

fn is_initial_token(tok: &str) -> Option<char> {
    let base = tok.strip_suffix('.')?;
    let mut chars = base.chars();
    let ch = chars.next()?;
    (chars.next().is_none() && ch.is_alphabetic()).then_some(ch)
}

fn first_token_matches(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if let Some(ch) = is_initial_token(a) {
        return b.starts_with(ch) && b.chars().all(char::is_alphabetic);
    }
    if let Some(ch) = is_initial_token(b) {
        return a.starts_with(ch) && a.chars().all(char::is_alphabetic);
    }
    false
}

fn ordered_subsequence(shorter: &[String], longer: &[String]) -> bool {
    let mut iter = longer.iter();
    shorter
        .iter()
        .all(|want| iter.by_ref().any(|cand| cand == want))
}

fn native_person_name_matches(person_name: &str, requested: &str) -> bool {
    let a = normalized_name_tokens(person_name);
    let b = normalized_name_tokens(requested);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    if a.len() < 2 || b.len() < 2 {
        return false;
    }
    if !first_token_matches(&a[0], &b[0]) || a.last() != b.last() {
        return false;
    }
    let (short_tail, long_tail) = if a.len() <= b.len() {
        (&a[1..], &b[1..])
    } else {
        (&b[1..], &a[1..])
    };
    ordered_subsequence(short_tail, long_tail)
}

pub(crate) fn permit(v: &Value) -> ToolResult {
    let name = required(v, "player")?;
    let (r, title) = match read_visible_profile(name, PERMIT)? {
        VisibleProfile::Found(out) => return Ok(out),
        VisibleProfile::Empty { report, title } => (report, title),
    };
    require_unobscured("player report")?;
    let Some(native) = super::bridge::work_permit_read()? else {
        return Err(unavailable(NO_VISIBLE_EVIDENCE));
    };
    let Some(fields) = native["fields"].as_object().filter(|map| !map.is_empty()) else {
        return Err(unavailable(NO_VISIBLE_EVIDENCE));
    };
    if native["verified"].as_bool() != Some(true) {
        return Err(unavailable("native work permit read was not verified"));
    }
    if let Some(person_name) = native["person_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !native_person_name_matches(person_name, name)
    {
        return Err(unavailable(
            "native work permit person binding does not match the requested player",
        ));
    }
    require_unobscured("player report")?;
    let (after, after_title) = player_identity(name)?;
    if after.path != r.path || after_title != title {
        return Err(unavailable("player report changed during read"));
    }
    let not_rendered: Vec<Value> = native["missing_properties"]
        .as_array()
        .map(|arr| arr.iter().filter(|v| v.is_string()).cloned().collect())
        .unwrap_or_default();
    Ok(json!({
        "player": title.shown,
        "requested_player": name,
        "name_match": title.name_match,
        "fields": fields,
        "not_rendered": not_rendered,
        "scope": "native_player_report_work_permit",
        "verified": true,
    }))
}

pub(crate) fn trial(v: &Value) -> ToolResult {
    let name = required(v, "player")?;
    match read_visible_profile(name, TRIAL)? {
        VisibleProfile::Found(out) => Ok(out),
        VisibleProfile::Empty { .. } => Err(unavailable(NO_VISIBLE_EVIDENCE)),
    }
}

pub(super) const SHORTLIST: &[&str] = &["RecruitmentShortlistTool"];
const SELECT: &[&str] = &["EventFmxSetActiveShortlist"];
const SELECTION_DROPDOWN: &str = "shortlist-selection-dropdown";
pub(super) const MODAL_LAYER: &str = "ModalDialog";
pub(super) const GENERIC_MODAL: &str = "GenericModalDialog";
pub(super) const FLOATING_LAYER: &str = "FloatingElement";
pub(super) const DROPDOWN_ROW: &str = "DropdownRow";
// A recycled UI path is not a stable owner. Ignore purely visual state (hover,
// child counts), but compare the whole ordered ancestry reported by the bridge.
pub(super) fn same_source(a: &Element, b: &Element) -> bool {
    a.path == b.path && a.name == b.name && a.ancestors == b.ancestors
}

pub(super) fn active_title(r: &Element) -> R<(String, Element)> {
    let n = unique(
        named(r, &["shortlist-name"])?,
        "bound active shortlist name",
    )?;
    let name = known(&n).ok_or_else(|| unavailable("active shortlist name not bound"))?;
    Ok((name, n))
}
fn require_unobscured(view_label: &str) -> R<()> {
    if maybe_panel(&[GENERIC_MODAL])?.is_some() {
        return Err(unavailable(format!("a modal obscures the {view_label}"))
            .with_details(json!({"blocking_dialog": GENERIC_MODAL}))
            .next("Inspect the dialog in FM. Only retry after it is closed."));
    }
    for layer in visible(json!({"name": MODAL_LAYER}))? {
        if let Some(dialog) = visible(json!({"under": layer.path, "type": "Panel"}))?
            .into_iter()
            .find(|p| layer.contains(p))
        {
            let name = dialog.name.as_deref().unwrap_or(MODAL_LAYER);
            return Err(unavailable(format!("a modal obscures the {view_label}"))
                .with_details(json!({"blocking_dialog": name}))
                .next("Inspect the dialog in FM. Only retry after it is closed."));
        }
    }
    Ok(())
}

pub(super) fn require_unobscured_shortlist() -> R<()> {
    require_unobscured("shortlist view")
}

struct Selector {
    label: String,
    button: Element,
    caption: Element,
}

fn same_selector(a: &Selector, b: &Selector) -> bool {
    a.label == b.label && same_source(&a.button, &b.button) && same_source(&a.caption, &b.caption)
}

/// Require one exact EventFmxSetActiveShortlist binding per selector button.
/// A button carrying multiple events or incomplete binding metadata is refused.
fn selector_buttons(r: &Element) -> R<Vec<Element>> {
    let bad = || unavailable("ambiguous or incomplete shortlist selector bindings");
    let buttons = visible(json!({"under": r.path, "type": "SIButton"}))?;
    if buttons.iter().any(|b| !r.contains(b)) {
        return Err(unavailable("shortlist selector outside shortlist panel"));
    }
    let mut found = Vec::new();
    for chunk in buttons.chunks(64) {
        let paths: Vec<_> = chunk.iter().map(|b| b.path.clone()).collect();
        let Some(reply) = super::bridge::ui_bindings(&paths, false)? else {
            return Ok(Vec::new());
        };
        let items = reply["items"].as_array().ok_or_else(bad)?.as_slice();
        if items
            .iter()
            .any(|it| !paths.iter().any(|p| it["path"] == *p))
        {
            return Err(bad());
        }
        for b in chunk.iter().filter(|b| b.enabled) {
            let mut matching = items.iter().filter(|it| it["path"] == b.path);
            let item = matching.next().ok_or_else(bad)?;
            if matching.next().is_some() {
                return Err(bad());
            }
            match item["events"].as_array().ok_or_else(bad)?.as_slice() {
                [event] if event["event_name"] == SELECT[0] => found.push(b.clone()),
                _ if matches_event(item, SELECT) => return Err(bad()),
                _ => {}
            }
        }
    }
    Ok(found)
}

fn options(r: &Element) -> R<Vec<Selector>> {
    let mut found = vec![];
    // Resolve by exact event on an enabled button in the shortlist panel, never by an
    // arbitrary piece of text in a global floating menu or by its list index.
    for button in selector_buttons(r)? {
        let (label, caption) = if let Some(s) = known(&button) {
            (s, button.clone())
        } else {
            let values = texts(&button)?
                .into_iter()
                .filter_map(|n| known(&n).map(|s| (s, n)))
                .collect();
            let (label, node) = unique(values, "shortlist selector caption")?;
            if !button.contains(&node) {
                return Err(unavailable("caption outside shortlist selector"));
            }
            (label, node)
        };
        found.push(Selector {
            label,
            button,
            caption,
        });
    }
    Ok(found)
}
fn selection_dropdown(root: &Element, title: &Element) -> R<Option<Element>> {
    let containers = named(root, &[SELECTION_DROPDOWN])?;
    if containers.is_empty() {
        return Ok(None);
    }
    let container = unique(containers, "shortlist selection dropdown container")?;
    let dropdowns = visible(json!({"under": container.path, "type": "SIDropdown"}))?
        .into_iter()
        .filter(|d| root.contains(d) && container.contains(d) && d.contains(title))
        .collect();
    let dropdown = unique(dropdowns, "shortlist selection dropdown")?;
    if !dropdown.enabled {
        return Err(unavailable("shortlist selection dropdown is disabled"));
    }
    Ok(Some(dropdown))
}

fn visible_dropdown_rows() -> R<Vec<Element>> {
    visible(json!({"type": DROPDOWN_ROW}))
}

/// Live FM27 renders shortlist choices as FloatingElement DropdownRows whose
/// caption is a uniquely named `shortlist-name` SIText (distinguishing them
/// from the gear options menu and other dropdowns).
fn parse_shortlist_dropdown_rows(rows: Vec<Element>) -> R<Vec<Selector>> {
    if rows.is_empty() {
        return Err(unavailable("shortlist dropdown has no rendered options"));
    }
    let mut found = Vec::with_capacity(rows.len());
    for row in rows {
        if !row.under(FLOATING_LAYER) {
            return Err(unavailable("dropdown row outside floating menu layer"));
        }
        if !row.enabled {
            return Err(unavailable("shortlist dropdown option is disabled"));
        }
        let titles = named(&row, &["shortlist-name"])?
            .into_iter()
            .filter_map(|n| known(&n).map(|s| (s, n)))
            .collect();
        let (label, caption) = unique(titles, "shortlist dropdown option name")?;
        if !row.contains(&caption) {
            return Err(unavailable("caption outside shortlist dropdown row"));
        }
        found.push(Selector {
            label,
            button: row,
            caption,
        });
    }
    Ok(found)
}

fn close_selection_dropdown(dropdown: &Element) -> R<()> {
    if visible_dropdown_rows()?.is_empty() {
        return Ok(());
    }
    click(dropdown)?;
    ui::poll_for(ui::READ_BACK_TRIES, || {
        Ok(visible_dropdown_rows()?.is_empty().then_some(()))
    })?
    .ok_or_else(|| unavailable("shortlist selection dropdown did not close"))
}

fn ensure_selection_dropdown_open(
    root: &Element,
    title: &Element,
    prev: &str,
    dropdown: &Element,
) -> R<bool> {
    let existing = visible_dropdown_rows()?;
    if !existing.is_empty() {
        parse_shortlist_dropdown_rows(existing)?;
        return Ok(false);
    }
    require_unobscured_shortlist()?;
    let now = panel(SHORTLIST)?;
    let (cur, cur_title) = active_title(&now)?;
    let cur_dd = selection_dropdown(&now, &cur_title)?
        .ok_or_else(|| unavailable("shortlist selection dropdown disappeared"))?;
    if !same_source(root, &now)
        || cur != prev
        || !same_source(title, &cur_title)
        || !same_source(dropdown, &cur_dd)
    {
        return Err(unavailable(
            "shortlist panel, active title or dropdown changed before opening",
        ));
    }
    require_unobscured_shortlist()?;
    click(&cur_dd)?;
    let opened = ui::poll_for(ui::READ_BACK_TRIES, || {
        require_unobscured_shortlist()?;
        let rows = visible_dropdown_rows()?;
        if rows.is_empty() {
            return Ok(None);
        }
        parse_shortlist_dropdown_rows(rows)?;
        Ok(Some(()))
    })?;
    if opened.is_none() {
        let _ = close_selection_dropdown(&cur_dd);
        return Err(unavailable(
            "shortlist selection dropdown did not render selectable rows",
        ));
    }
    Ok(true)
}

fn confirm_shortlist_active(
    root: &Element,
    title: &Element,
    want: &str,
    expect_dropdown_closed: bool,
) -> R<()> {
    const INSPECT: &str = "Do not repeat shortlist selection. Inspect the active shortlist title and any open dialog with game_ui_find.";
    let mut previous = None;
    verified("selected shortlist", || {
        require_unobscured_shortlist()?;
        if expect_dropdown_closed && !visible_dropdown_rows()?.is_empty() {
            previous = None;
            return Ok(None);
        }
        let now = panel(SHORTLIST)?;
        if !same_source(root, &now) {
            return Err(unavailable("shortlist panel changed during read-back"));
        }
        let (cur, cur_title) = active_title(&now)?;
        if !same_source(title, &cur_title) {
            return Err(unavailable(
                "shortlist title element changed during read-back",
            ));
        }
        if !same_source(root, &panel(SHORTLIST)?) {
            return Err(unavailable("shortlist panel changed during read-back"));
        }
        require_unobscured_shortlist()?;
        let matched = (cur == want).then_some(cur);
        let stable = matched.is_some() && previous == matched;
        previous = matched;
        Ok(stable.then_some(()))
    })
    .map_err(|e| e.next(INSPECT))
}

pub(crate) fn lists(_: &Value) -> ToolResult {
    require_unobscured_shortlist()?;
    let root = panel(SHORTLIST)?;
    let (name, title) = active_title(&root)?;
    let direct = options(&root)?;
    if !direct.is_empty() {
        // Buttons, bound events and labels are separate bridge reads. Re-resolve
        // them all, then check the title and panel enclosing both reads.
        let check = options(&root)?;
        let (after, end_title) = active_title(&root)?;
        if !same_source(&root, &panel(SHORTLIST)?)
            || name != after
            || !same_source(&title, &end_title)
            || direct.len() != check.len()
            || direct.iter().zip(&check).any(|(a, b)| !same_selector(a, b))
        {
            return Err(unavailable(
                "shortlist panel, active title or selectors changed during read",
            ));
        }
        require_unobscured_shortlist()?;
        let selectable = direct.into_iter().map(|c| c.label).collect::<Vec<_>>();
        return Ok(
            json!({"active":name,"selectable":selectable,"scope":"currently_rendered_selectors"}),
        );
    }
    if let Some(dropdown) = selection_dropdown(&root, &title)? {
        let opened_here = ensure_selection_dropdown_open(&root, &title, &name, &dropdown)?;
        let read = (|| -> R<Vec<String>> {
            require_unobscured_shortlist()?;
            let first = parse_shortlist_dropdown_rows(visible_dropdown_rows()?)?;
            let second = parse_shortlist_dropdown_rows(visible_dropdown_rows()?)?;
            let (after, end_title) = active_title(&root)?;
            if !same_source(&root, &panel(SHORTLIST)?)
                || name != after
                || !same_source(&title, &end_title)
                || first.len() != second.len()
                || first.iter().zip(&second).any(|(a, b)| !same_selector(a, b))
            {
                return Err(unavailable(
                    "shortlist panel, active title or selectors changed during read",
                ));
            }
            require_unobscured_shortlist()?;
            Ok(first.into_iter().map(|c| c.label).collect())
        })();
        if opened_here {
            let close_res = close_selection_dropdown(&dropdown);
            let selectable = read?;
            close_res?;
            return Ok(
                json!({"active":name,"selectable":selectable,"scope":"currently_rendered_selectors"}),
            );
        }
        let selectable = read?;
        return Ok(
            json!({"active":name,"selectable":selectable,"scope":"currently_rendered_selectors"}),
        );
    }
    let check = options(&root)?;
    let (after, end_title) = active_title(&root)?;
    if !same_source(&root, &panel(SHORTLIST)?)
        || name != after
        || !same_source(&title, &end_title)
        || !check.is_empty()
    {
        return Err(unavailable(
            "shortlist panel, active title or selectors changed during read",
        ));
    }
    require_unobscured_shortlist()?;
    Ok(json!({"active":name,"selectable":[],"scope":"currently_rendered_selectors"}))
}
pub(crate) fn select(v: &Value) -> ToolResult {
    let want = required(v, "name")?;
    require_unobscured_shortlist()?;
    let root = panel(SHORTLIST)?;
    let (prev, title) = active_title(&root)?;
    if prev == want {
        let (after, end_title) = active_title(&root)?;
        if !same_source(&root, &panel(SHORTLIST)?)
            || after != prev
            || !same_source(&title, &end_title)
        {
            return Err(unavailable(
                "shortlist panel or active title changed during verification",
            ));
        }
        require_unobscured_shortlist()?;
        return Ok(json!({"active":prev,"changed":false,"verified":true}));
    }
    if let Some(dropdown) = selection_dropdown(&root, &title)?
        && options(&root)?.is_empty()
    {
        let opened_here = ensure_selection_dropdown_open(&root, &title, &prev, &dropdown)?;
        let resolve_row = || -> R<Selector> {
            require_unobscured_shortlist()?;
            let now = panel(SHORTLIST)?;
            if !same_source(&root, &now) {
                return Err(unavailable("shortlist panel changed before dispatch"));
            }
            let (cur, cur_title) = active_title(&now)?;
            if cur != prev || !same_source(&title, &cur_title) {
                return Err(unavailable("active shortlist changed before dispatch"));
            }
            let choice = unique(
                parse_shortlist_dropdown_rows(visible_dropdown_rows()?)?
                    .into_iter()
                    .filter(|choice| choice.label == want)
                    .collect(),
                "uniquely named shortlist selector",
            )?;
            let (check_cur, check_title) = active_title(&now)?;
            if !same_source(&root, &panel(SHORTLIST)?)
                || check_cur != prev
                || !same_source(&title, &check_title)
            {
                return Err(unavailable(
                    "shortlist panel or active title changed before dispatch",
                ));
            }
            require_unobscured_shortlist()?;
            Ok(choice)
        };
        let resolved = (|| -> R<Selector> {
            let first = resolve_row()?;
            let second = resolve_row()?;
            if !same_selector(&first, &second) {
                return Err(unavailable(
                    "shortlist selector or caption changed before dispatch",
                ));
            }
            Ok(second)
        })();
        let chosen = match resolved {
            Ok(choice) => choice,
            Err(err) => {
                if opened_here {
                    let _ = close_selection_dropdown(&dropdown);
                }
                return Err(err);
            }
        };
        click(&chosen.button)?;
        confirm_shortlist_active(&root, &title, want, true)?;
        return Ok(json!({"previous":prev,"active":want,"changed":true,"verified":true}));
    }
    let resolve = || -> R<Selector> {
        require_unobscured_shortlist()?;
        let now = panel(SHORTLIST)?;
        if !same_source(&root, &now) {
            return Err(unavailable("shortlist panel changed before dispatch"));
        }
        let (cur, cur_title) = active_title(&now)?;
        if cur != prev || !same_source(&title, &cur_title) {
            return Err(unavailable("active shortlist changed before dispatch"));
        }
        let choice = unique(
            options(&now)?
                .into_iter()
                .filter(|choice| choice.label == want)
                .collect(),
            "uniquely named shortlist selector",
        )?;
        let (check_cur, check_title) = active_title(&now)?;
        if !same_source(&root, &panel(SHORTLIST)?)
            || check_cur != prev
            || !same_source(&title, &check_title)
        {
            return Err(unavailable(
                "shortlist panel or active title changed before dispatch",
            ));
        }
        require_unobscured_shortlist()?;
        Ok(choice)
    };
    let first = resolve()?;
    let second = resolve()?;
    if !same_selector(&first, &second) {
        return Err(unavailable(
            "shortlist selector or caption changed before dispatch",
        ));
    }
    click(&second.button)?;
    confirm_shortlist_active(&root, &title, want, false)?;
    Ok(json!({"previous":prev,"active":want,"changed":true,"verified":true}))
}
