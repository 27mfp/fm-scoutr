//! Read only the staff rows FM renders. No save data, backing records or people lookup.
use crate::game::ui::{
    Element, MENU_TRIES, not_confirmed, panel_open, parent, pause, plain, shown, wait_for,
    wait_for_panel,
};
use crate::game::{bridge, labels, recruitment, secondary_tabs};
use crate::reply::{ToolError, ToolResult};
use serde_json::{Value, json};

const ALL: &str = "ClubAllStaffTool";
const SEARCH: &str = "StaffSearchReport";
const CONTRACTS: &str = "StaffContractsTable";

fn unique(mut els: Vec<Element>, step: &str) -> Result<Option<Element>, ToolError> {
    match els.len() {
        0 => Ok(None),
        1 => Ok(els.pop()),
        _ => Err(not_confirmed(
            step,
            "multiple visible controls match the requested staff table",
        )),
    }
}

fn open(screen: &str, panel: &str) -> Result<Element, ToolError> {
    // Always bring the managed club's primary screen to the front; a previous non-player
    // profile may otherwise cover the table although the panel id is still listed.
    bridge::open_tab(Some(screen))?;
    wait_for_panel(panel, screen)?;
    if !secondary_tabs::open_by_event(screen, panel)? {
        return Err(not_confirmed(
            panel,
            format!("the game's {panel} tab did not open"),
        ));
    }
    wait_for(panel, "a visible staff panel", || {
        unique(shown(json!({"name":panel}))?, panel)
    })
}

/// A national career exposes its directory as "Nation Staff" on NationScreen.
const NATION_STAFF_LABELS: &[&str] = &[
    "Nation Staff",
    "Equipa técnica da seleção",
    "Equipa técnica da selecção",
    "Equipa técnica",
    "Equipa técnica nacional",
    "Equipa técnica da seleção nacional",
    "Equipa técnica da selecção nacional",
    "Staff da seleção",
    "Staff da selecção",
];

fn national_directory(screen: &str) -> Result<Element, ToolError> {
    secondary_tabs::bring_to_front(screen)?;
    // Avoid drawing 200 unrelated text elements before even reaching the navigation.
    // On older bridges where only the labels are exposed, retain the ancestor check.
    let mut captions = Vec::new();
    let tab = crate::game::ui::poll_for(crate::game::ui::WAIT_TRIES, || {
        let nav = unique(shown(json!({"name":"SecondaryTabsList"}))?, screen)?;
        let labels = if let Some(nav) = &nav {
            shown(json!({"type":"SIText","under":nav.path,"limit":100}))?
        } else {
            shown(json!({"type":"SIText","limit":200}))?
        };
        let mut matches = Vec::new();
        captions.clear();
        for el in labels {
            if !el.enabled
                || !nav
                    .as_ref()
                    .map_or_else(|| el.under("SecondaryTabsList"), |n| n.contains(&el))
            {
                continue;
            }
            if let Some(label) = plain(&el) {
                if captions.len() < 12 {
                    captions.push(label.chars().take(60).collect::<String>());
                }
                if labels::is_label(&label, NATION_STAFF_LABELS) {
                    matches.push(el);
                }
            }
        }
        unique(matches, screen)
    })?
    .ok_or_else(|| {
        not_confirmed(
            screen,
            format!("no visible Nation Staff navigation tab; visible secondary tabs: {captions:?}"),
        )
    })?;
    let former_club_card = panel_open(ALL)?;
    crate::game::ui::press(&tab)?;
    // Ancestor lists in a dump can be shortened. Scope by full path to a unique
    // rendered primary (or to a newly opened, verified shared staff card).
    wait_for(
        screen,
        "the rendered national staff directory (StaffContractsTable)",
        || {
            let owners = if !former_club_card && panel_open(ALL)? {
                shown(json!({"name":ALL}))?
            } else {
                shown(json!({"name":screen}))?
            };
            let Some(owner) = unique(owners, screen)? else {
                return Ok(None);
            };
            unique(
                shown(json!({"name":CONTRACTS,"under":owner.path}))?
                    .into_iter()
                    .filter(|t| t.name.as_deref() == Some(CONTRACTS) && owner.contains(t))
                    .collect(),
                screen,
            )
        },
    )
}

fn names(root: &Element, search: bool) -> Result<Vec<Element>, ToolError> {
    let mut found = shown(json!({"name":"primary-text","under":root.path}))?;
    if !search {
        // On the club screen the same linked label is simply named "text".
        // Never treat arbitrary links elsewhere in the department as staff.
        let tables = if root.name.as_deref() == Some(CONTRACTS) {
            vec![root.clone()]
        } else {
            shown(json!({"name":CONTRACTS,"under":root.path}))?
        };
        for table in tables {
            found.extend(shown(
                json!({"name":"text","type":"SIText","text":"<link=","under":table.path}),
            )?);
        }
    }
    found.retain(|el| name_cell(el, search));
    Ok(found)
}

fn bound_names(root: &Element, search: bool) -> Result<Vec<Element>, ToolError> {
    for _ in 0..MENU_TRIES {
        pause();
        let found = names(root, search)?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(Vec::new())
}

const OVERVIEW: &str = "OverviewTabGridCompositionSet";
const TAB_BUTTON: &str = "navigation-tab-default-default";
const TAB_TITLE: &str = "navigation-tab-title-text";

// The same composition id occurs both on the TabButtons wrapper and in TabsContent.
// A press belongs on its navigation control, not on either composition.
fn tab_key(tab: &Element) -> Option<&str> {
    if !tab.shown || !tab.enabled {
        return None;
    }
    let bar = tab.ancestors.iter().position(|a| a == "TabButtons")?;
    tab.ancestors[..bar].iter().map(String::as_str).find(|id| {
        *id == OVERVIEW
            || (!id.starts_with("International") && id.ends_with("TeamTabGridCompositionSet"))
    })
}

fn tabs(root: &Element) -> Result<Vec<Element>, ToolError> {
    let mut buttons: Vec<_> = shown(json!({"name":TAB_BUTTON,"under":root.path}))?
        .into_iter()
        .filter(|t| tab_key(t).is_some())
        .collect();
    // Prefer the control itself. The named title child is a fallback for skins
    // without the named button; an arbitrary caption can be a non-clickable badge.
    let titles = shown(json!({"name":TAB_TITLE,"under":root.path}))?;
    let title_only: Vec<_> = titles
        .into_iter()
        .filter(|title| {
            tab_key(title).is_some_and(|key| !buttons.iter().any(|b| tab_key(b) == Some(key)))
        })
        .collect();
    buttons.extend(title_only);
    Ok(buttons)
}

fn tab_panel(root: &Element, key: &str) -> Result<Option<Element>, ToolError> {
    unique(
        shown(json!({"name":key,"under":root.path}))?
            .into_iter()
            .filter(|p| p.under("TabsContent") && !p.under("TabButtons"))
            .collect(),
        ALL,
    )
}

fn press_tab(root: &Element, key: &str) -> Result<Element, ToolError> {
    let tab = unique(
        tabs(root)?
            .into_iter()
            .filter(|t| tab_key(t) == Some(key))
            .collect(),
        ALL,
    )?
    .ok_or_else(|| {
        not_confirmed(
            ALL,
            format!("the visible navigation control for {key} disappeared"),
        )
    })?;
    bridge::ui_press(
        &tab.path,
        tab.text.as_deref().or(tab.name.as_deref()),
        false,
    )?;
    wait_for(ALL, &format!("visible {key} under TabsContent"), || {
        tab_panel(root, key)
    })
}

fn name_cell(el: &Element, search: bool) -> bool {
    el.shown
        && (el.name.as_deref() == Some("primary-text")
            || (!search && el.name.as_deref() == Some("text") && el.under(CONTRACTS)))
        && el.text.as_deref().is_some_and(|s| s.contains("<link="))
        && ![
            "ClubLink",
            "NationLink",
            "TeamLink",
            "PlayerLink",
            "column-headers",
            "ScrollView_Headers",
        ]
        .iter()
        .any(|a| el.under(a))
}

fn table_view(views: &[Element], names: &[Element]) -> Option<Element> {
    // FM's table widget binds rows immediately under its named View; an inner View used
    // to draw a cell must not be interpreted as the table or mix cells from different rows.
    let mut candidates = views.iter().filter(|v| {
        let parent = v.ancestors.first();
        // In the contracts layout the data View is inside the Unity scroll
        // wrappers. Recognise those specific wrappers, not a nested cell View.
        let contracts_body = v.ancestors.iter().map(String::as_str).find(|id| {
            !matches!(
                *id,
                "unity-content-container"
                    | "unity-content-viewport"
                    | "unity-content-and-vertical-scroll-container"
            )
        }) == Some(CONTRACTS);
        v.shown
            && (contracts_body
                || parent.is_some_and(|id| id.to_ascii_lowercase().contains("table")))
            && names.iter().any(|n| v.contains(n))
    });
    let view = candidates.next()?;
    candidates.next().is_none().then(|| view.clone())
}

fn row_root(view: &Element, cell: &Element) -> Option<String> {
    let rest = cell.path.strip_prefix(&format!("{}/", view.path))?;
    let (row, _) = rest.split_once('/')?;
    Some(format!("{}/{row}", view.path))
}

// A bound SelectionCell is a direct child of its data row (also used by job_rows).
// For layouts without that marker or a named table View, accept the row branch only
// when another visible person's link has the identical template tail in a sibling slot.
fn row_path(
    cell: &Element,
    names: &[Element],
    selections: &[Element],
    view: Option<&Element>,
    scroller: Option<&Element>,
) -> Option<String> {
    let own_row = |r: &str| {
        let prefix = format!("{r}/");
        names.iter().filter(|n| n.path.starts_with(&prefix)).count() == 1
    };
    if let Some(row) = selections
        .iter()
        .map(|s| parent(&s.path))
        .filter(|r| cell.path.starts_with(&format!("{r}/")) && own_row(r))
        .max_by_key(|r| r.len())
    {
        return Some(row.to_owned());
    }
    if let Some(row) = view.and_then(|v| row_root(v, cell)).filter(|r| own_row(r)) {
        return Some(row);
    }
    // Two unrelated sections can render similar-looking links: infer siblings only
    // below the confirmed table scroller, never across the whole screen.
    let scroll = scroller.filter(|s| s.contains(cell))?;
    let mut row = parent(&cell.path);
    while let Some((container, _)) = row.rsplit_once('/') {
        if row == scroll.path {
            break;
        }
        let tail = &cell.path[row.len()..];
        if own_row(row)
            && names.iter().filter(|n| n.path != cell.path).any(|n| {
                n.path.strip_suffix(tail).is_some_and(|sibling| {
                    sibling != row && parent(sibling) == container && own_row(sibling)
                })
            })
        {
            return Some(row.to_owned());
        }
        row = container;
    }
    None
}

fn table_scroll(root: &Element, people: &[Element]) -> Result<Option<Element>, ToolError> {
    let mut matches = Vec::new();
    if people.is_empty() {
        return Ok(None);
    }
    for kind in ["ScrollView", "SIScrollView"] {
        matches.extend(
            shown(json!({"type":kind,"under":root.path}))?
                .into_iter()
                .filter(|s| {
                    people.iter().all(|n| s.contains(n))
                        && !s.under("TabButtons")
                        && !s.under("ScrollView_Headers")
                }),
        );
    }
    Ok(matches.into_iter().max_by_key(|s| s.path.len()))
}

#[derive(Default)]
struct Page {
    staff: Vec<Value>,
    observed: usize,
    offset: Option<f64>,
    max: Option<f64>,
}

fn read_page(
    root: &Element,
    mut people: Vec<Element>,
    args: &Value,
    search: bool,
) -> Result<Page, ToolError> {
    let mut page = Page::default();
    let want = args["scroll_offset"].as_u64().unwrap_or(0);
    let scroller = table_scroll(root, &people)?;
    if let Some(scroll) = &scroller {
        // The bridge returns its actual scroll metrics only from the public scroll setter.
        // A call with no cursor reads page zero; never guess an offset from the requested value.
        let reply = bridge::ui_set_value(&scroll.path, json!(want))?;
        page.offset = reply["value"].as_f64();
        page.max = reply["max"].as_f64();
        people = bound_names(root, search)?;
    } else if want != 0 && !people.is_empty() {
        return Err(not_confirmed(
            if search { SEARCH } else { ALL },
            "no visible staff list can be scrolled",
        ));
    }
    page.observed = people.len();
    let views = shown(json!({"name":"View","under":root.path}))?;
    let table = table_view(&views, &people);
    let selections = shown(json!({"type":"SelectionCell","under":root.path}))?;
    let q = labels::norm(args["query"].as_str().unwrap_or(""));
    let filter = if search {
        args["name"].as_str().map(labels::norm)
    } else {
        None
    };
    for cell in &people {
        let Some(name) = plain(cell) else {
            continue;
        };
        if filter
            .as_ref()
            .is_some_and(|f| !labels::norm(&name).contains(f))
        {
            continue;
        }
        let mut cells = Vec::new();
        if let Some(row) = row_path(
            cell,
            &people,
            &selections,
            table.as_ref(),
            scroller.as_ref(),
        ) {
            let texts = shown(json!({"type":"SIText","under":row}))?;
            // A virtual row may have rebound after collecting names. Do not mix identities.
            let mut ids = texts.iter().filter(|t| name_cell(t, search));
            if !ids
                .next()
                .is_some_and(|t| t.path == cell.path && plain(t).as_ref() == Some(&name))
                || ids.next().is_some()
            {
                continue;
            }
            cells.extend(
                texts
                    .iter()
                    .filter(|t| t.path != cell.path)
                    .filter_map(plain),
            );
        }
        if q.is_empty()
            || labels::norm(&name).contains(&q)
            || cells.iter().any(|c| labels::norm(c).contains(&q))
        {
            page.staff.push(json!({"name":name,"visible_cells":cells}));
        }
    }
    Ok(page)
}

fn read(args: &Value, search: bool) -> ToolResult {
    let panel = if search { SEARCH } else { ALL };
    let screen = if search {
        "RecruitmentScreen"
    } else {
        "ClubScreen"
    };
    let national = secondary_tabs::national_primary(screen)?;
    let root = match national {
        Some(n) if !search => national_directory(n)?,
        Some(n) => {
            secondary_tabs::bring_to_front(n)?;
            if !secondary_tabs::open_current_by_event(panel)? {
                return Err(not_confirmed(
                    panel,
                    format!("The national-team navigation on {n} has no enabled {panel} entry."),
                ));
            }
            wait_for(panel, "a visible staff search panel", || {
                unique(shown(json!({"name":panel}))?, panel)
            })?
        }
        None => open(screen, panel)?,
    };
    if search
        && let Some(n) = args["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        recruitment::apply_name_search(n)?;
    }
    let overview_panel = if search {
        None
    } else {
        tab_panel(&root, OVERVIEW)?
    };
    let initial_root = overview_panel.as_ref().unwrap_or(&root);
    let initial = bound_names(initial_root, search)?;
    let mut page = Page::default();
    let mut departments = Vec::new();
    if !search && initial.is_empty() {
        let visible = tabs(&root)?;
        let has_overview =
            overview_panel.is_some() || visible.iter().any(|t| tab_key(t) == Some(OVERVIEW));
        let mut seen = std::collections::BTreeSet::new();
        let keys: Vec<_> = visible
            .iter()
            .filter_map(tab_key)
            .filter(|k| *k != OVERVIEW && seen.insert(*k))
            .collect();
        if has_overview && !keys.is_empty() {
            for id in keys {
                let panel = press_tab(&root, id)?;
                let people = bound_names(&panel, false)?;
                let mut part = read_page(&panel, people, args, false)?;
                for row in &mut part.staff {
                    row["department_tab"] = json!(id);
                }
                departments.push(json!({"tab":id,"observed_name_cells":part.observed,"scroll_offset":part.offset,"scroll_max":part.max}));
                page.staff.extend(part.staff);
                page.observed += part.observed;
                page.offset = page.offset.into_iter().chain(part.offset).reduce(f64::max);
                page.max = page.max.into_iter().chain(part.max).reduce(f64::max);
            }
            // Restore Overview once, after all reads. Per-department panel
            // confirmation and scoped rows already guard against a late switch.
            press_tab(&root, OVERVIEW)?;
        } else {
            // Older layouts provide a dedicated All Staff tab/StaffContractsTable instead.
            if let Some(tab) = unique(
                shown(json!({"name":"navigation-tab-title-text","under":root.path}))?
                    .into_iter()
                    .filter(|e| {
                        plain(e).is_some_and(|s| {
                            labels::is_label(&s, &["todos os funcionários", "All Staff"])
                        })
                    })
                    .collect(),
                ALL,
            )? {
                bridge::ui_press(&tab.path, tab.text.as_deref(), false)?;
                let contracts = wait_for(ALL, CONTRACTS, || {
                    unique(shown(json!({"name":CONTRACTS,"under":root.path}))?, ALL)
                })?;
                page = read_page(&contracts, bound_names(&contracts, false)?, args, false)?;
            }
        }
    } else {
        page = read_page(initial_root, initial, args, search)?;
    }
    let active_panel = national.filter(|_| !search).unwrap_or(panel);
    if !panel_open(active_panel)? {
        return Err(not_confirmed(
            active_panel,
            "staff panel closed during the read",
        ));
    }
    let mut result = json!({"panel":active_panel,"staff":page.staff,"scope":"rendered_rows","observed_name_cells":page.observed,
        "scroll_offset":page.offset,"scroll_max":page.max,"note":if page.observed==0 {
            "No staff name cells are currently visible. This does not establish that the club or database is empty."
        }else{"Only rendered names and cell text are returned. The default scroll page is zero."}});
    if !departments.is_empty() {
        result["department_pages"] = json!(departments);
        result["note"] = json!(
            "Visible club departments only. Scroll offsets are clamped per department; the summary gives the largest reported values."
        );
    }
    Ok(result)
}

pub fn staff_read(args: &Value) -> ToolResult {
    read(args, false)
}
pub fn staff_search(args: &Value) -> ToolResult {
    read(args, true)
}

#[cfg(test)]
mod tests {
    mod bug_history;

    use super::*;
    fn cell(path: &str, name: &str, text: &str, anc: &[&str], shown: bool) -> Element {
        Element::parse(&json!({"path":path,"name":name,"text":text,"shown":shown,"ancestors":anc}))
    }
    #[test]
    fn national_staff_opens_its_secondary_tab_and_ignores_outside_staff_tables() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use crate::game::ui::fake::{element, find};
        for label in [
            "Nation Staff",
            "Equipa técnica da seleção",
            "Equipa Técnica",
            "Equipa Técnica Nacional",
        ] {
            let mut active = false;
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let mut els = vec![
                    element("0/n", Some("NationScreen"), "VisualElement", None, &[]),
                    element(
                        "0/nav",
                        Some("SecondaryTabsList"),
                        "VisualElement",
                        None,
                        &[],
                    ),
                    element("0/foreign/text", Some("text"), "SIText", Some(label), &[]),
                    element(
                        "0/nav/staff",
                        Some("text"),
                        "SIText",
                        Some(label),
                        &["SecondaryTabsList"],
                    ),
                    element(
                        "0/foreign/table",
                        Some(CONTRACTS),
                        "StreamedTable",
                        None,
                        &["ClubAllStaffTool"],
                    ),
                ];
                if active {
                    els.push(element(
                        "0/n/dir/table",
                        Some(CONTRACTS),
                        "StreamedTable",
                        None,
                        &["View"],
                    ));
                }
                let value = match r["op"].as_str().unwrap() {
                    "open_tab" => {
                        assert_eq!(r["panel"], "NationScreen");
                        json!({"dispatched":true})
                    }
                    "game_state" => json!({"open_panels":["NationScreen"]}),
                    "ui_find" => find(&els, &r),
                    "ui_press" => {
                        assert_eq!(r["path"], "0/nav/staff");
                        active = true;
                        json!({"pressed":true})
                    }
                    op => panic!("unexpected {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":value}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            assert_eq!(
                national_directory("NationScreen").unwrap().path,
                "0/n/dir/table"
            );
        }
    }

    #[test]
    fn inferred_row_slot_does_not_collapse_homonyms_or_mix_neighbouring_row_numbers() {
        let v = cell("0/2", "View", "", &[CONTRACTS], true);
        let mut names = vec![
            cell(
                "0/2/0/1",
                "primary-text",
                "<link=0>Rui Costa</link>",
                &[],
                true,
            ),
            cell(
                "0/2/10/1",
                "primary-text",
                "<link=0>Rui Costa</link>",
                &[],
                true,
            ),
            cell(
                "0/2/1/1",
                "primary-text",
                "<link=0>Invisible</link>",
                &[],
                false,
            ),
            cell(
                "0/2/0/3",
                "primary-text",
                "<link=0>Portugal</link>",
                &["NationLink"],
                true,
            ),
        ];
        names.retain(|n| name_cell(n, false));
        assert_eq!(names.len(), 2);
        let table = table_view(std::slice::from_ref(&v), &names).unwrap();
        assert_eq!(
            row_path(&names[0], &names, &[], Some(&table), None).as_deref(),
            Some("0/2/0")
        );
        assert_eq!(
            row_path(&names[1], &names, &[], None, Some(&v)).as_deref(),
            Some("0/2/10")
        );
    }

    // Issue #224: exact panel/tab identities and visible search name from the live report.
    // The remaining rows/roles, wrapper paths and timings are generated bridge fixtures,
    // not a capture of the user's career.
    #[test]
    fn confirmed_department_panels_and_search_return_only_their_visible_rows_and_cursor() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        use crate::game::ui::fake;
        use std::sync::Mutex;
        for en in [false, true] {
            for search in [false, true] {
                let panel = if search { SEARCH } else { ALL };
                let screen = if search {
                    "RecruitmentScreen"
                } else {
                    "ClubScreen"
                };
                // A press is acknowledged one bridge tick before the pane becomes visible.
                let state = Mutex::new((0usize, None::<(usize, bool)>));
                let server = ScriptedServer::start(move |line| {
                    let r: Value = serde_json::from_str(line).unwrap();
                    let mut state = state.lock().unwrap();
                    let pending = state.1;
                    if let Some((next, polled)) = pending {
                        let key = [
                            OVERVIEW,
                            "CoachingTeamTabGridCompositionSet",
                            "RecruitmentTeamTabGridCompositionSet",
                        ][next];
                        if r["op"] == "ui_find" && r["name"] == key {
                            if polled {
                                *state = (next, None);
                            } else {
                                state.1 = Some((next, true));
                            }
                        }
                    }
                    let tab = state.0;
                    let content = if search {
                        "0/7/0".to_owned()
                    } else {
                        format!("0/7/0/1/{tab}")
                    };
                    let scroller = format!("{content}/2");
                    let result = match r["op"].as_str().unwrap() {
                        "open_tab" => json!({}),
                        "game_state" => json!({"open_panels":[screen,panel]}),
                        "ui_press" => {
                            assert!(
                                state.1.is_none(),
                                "must wait for the requested pane before the next press"
                            );
                            // The wrapper does nothing live. Prefer the actual navigation
                            // button when it and its title are both exposed.
                            let next = match r["path"].as_str().unwrap() {
                                "0/7/0/0/0/0" => 0,
                                "0/7/0/0/1/0" => 1,
                                "0/7/0/0/2/0/1" => 2, // title-only skin
                                other => {
                                    panic!("pressed a wrapper, hidden tab or wrong child: {other}")
                                }
                            };
                            state.1 = Some((next, false));
                            json!({})
                        }
                        "ui_set_value" => {
                            assert_eq!(r["path"], scroller);
                            let max = if search { 47 } else { 20 * tab };
                            json!({"field":"ScrollView","value":r["value"].as_u64().unwrap().min(max as u64),"max":max})
                        }
                        "ui_find" => {
                            let mut tree =
                                vec![fake::element("0/7/0", Some(panel), "Panel", None, &[])];
                            if !search {
                                tree.push(fake::element(
                                    "0/7/0/0",
                                    Some("TabButtons"),
                                    "TabButtonScrollView",
                                    None,
                                    &[panel],
                                ));
                                tree.push(fake::element(
                                    "0/7/0/1",
                                    Some("TabsContent"),
                                    "FMTabGroup",
                                    None,
                                    &[panel],
                                ));
                                // Outside the active panel: must not short-circuit the empty
                                // overview or be attributed to another department.
                                tree.push(fake::element(
                                    "0/7/0/9",
                                    Some("primary-text"),
                                    "SIText",
                                    Some("<link=0>Unrelated sidebar person</link>"),
                                    &["NonPlayerLink"],
                                ));
                                for (i, (key, label)) in [
                                    (
                                        "OverviewTabGridCompositionSet",
                                        if en { "Overview" } else { "Visão Geral" },
                                    ),
                                    (
                                        "CoachingTeamTabGridCompositionSet",
                                        if en {
                                            "Coaching Team"
                                        } else {
                                            "Equipa de Preparadores"
                                        },
                                    ),
                                    (
                                        "RecruitmentTeamTabGridCompositionSet",
                                        if en {
                                            "Recruitment Team"
                                        } else {
                                            "Equipa de Recrutamento"
                                        },
                                    ),
                                    (
                                        "InternationalCoachingTeamTabGridCompositionSet",
                                        "International",
                                    ),
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let mut wrapper = fake::element(
                                        &format!("0/7/0/0/{i}"),
                                        Some(key),
                                        "TemplateContainer",
                                        None,
                                        &["TabButtons", panel],
                                    );
                                    wrapper["button"] = json!(false);
                                    wrapper["shown"] = json!(i != 3);
                                    tree.push(wrapper);
                                    if i != 2 {
                                        let mut button = fake::element(
                                            &format!("0/7/0/0/{i}/0"),
                                            Some(TAB_BUTTON),
                                            "SIButton",
                                            None,
                                            &[key, "TabButtons", panel],
                                        );
                                        button["shown"] = json!(i != 3);
                                        button["enabled"] = json!(!en || i != tab);
                                        tree.push(button);
                                    }
                                    let mut title = fake::element(
                                        &format!("0/7/0/0/{i}/0/1"),
                                        Some(TAB_TITLE),
                                        "SIText",
                                        Some(label),
                                        &[key, "TabButtons", panel],
                                    );
                                    title["shown"] = json!(i != 3);
                                    title["enabled"] = json!(!en || i != tab);
                                    tree.push(title);
                                    let mut body = fake::element(
                                        &format!("0/7/0/1/{i}"),
                                        Some(key),
                                        "ScalableBindableGridLayoutElement",
                                        None,
                                        &["TabsContent", panel],
                                    );
                                    body["shown"] = json!(i == tab);
                                    tree.push(body);
                                }
                            }
                            if search || tab > 0 {
                                let kind = if en { "ScrollView" } else { "SIScrollView" };
                                tree.push(fake::element(
                                    &scroller,
                                    Some("virtualised-body"),
                                    kind,
                                    None,
                                    &[panel],
                                ));
                                // Another visible scroll control for the header isn't the row scroller.
                                tree.push(fake::element(
                                    &format!("{content}/3"),
                                    Some("header"),
                                    kind,
                                    None,
                                    &["ScrollView_Headers", panel],
                                ));
                                for i in 0..if search { 17 } else { 1 } {
                                    let path = format!("{scroller}/h1/1/{i}");
                                    let n = if i == 0 && (search || tab == 1) {
                                        "Hicham Aaboubou".into()
                                    } else {
                                        format!("Member-{tab}-{i}")
                                    };
                                    let link = format!("<link=0>{n}</link>");
                                    let job =
                                        format!("{} {i}", if en { "Coach" } else { "Preparador" });
                                    if !search {
                                        tree.push(fake::element(
                                            &format!("{path}/0"),
                                            None,
                                            "SelectionCell",
                                            None,
                                            &["StaffList"],
                                        ));
                                    }
                                    tree.extend([
                                        fake::element(
                                            &format!("{path}/1/4"),
                                            Some("primary-text"),
                                            "SIText",
                                            Some(&link),
                                            &["NonPlayerLink"],
                                        ),
                                        fake::element(
                                            &format!("{path}/2/0"),
                                            Some("role"),
                                            "SIText",
                                            Some(&job),
                                            &["StaffList"],
                                        ),
                                        fake::element(
                                            &format!("{path}/3"),
                                            Some("primary-text"),
                                            "SIText",
                                            Some("<link=0>Portugal</link>"),
                                            &["NationLink"],
                                        ),
                                    ]);
                                    let mut hidden = fake::element(
                                        &format!("{path}/4"),
                                        Some("hidden"),
                                        "SIText",
                                        Some("not rendered"),
                                        &[],
                                    );
                                    hidden["shown"] = json!(false);
                                    tree.push(hidden);
                                }
                            }
                            fake::find(&tree, &r)
                        }
                        op => panic!("unexpected {op}"),
                    };
                    json!({"id":r["id"],"ok":true,"result":result}).to_string()
                });
                let _env = BridgeEnv::set(server.addr());
                let v = read(
                    &if search {
                        json!({})
                    } else {
                        json!({"scroll_offset":90})
                    },
                    search,
                )
                .unwrap();
                let rows = v["staff"].as_array().unwrap();
                assert_eq!(v["observed_name_cells"], if search { 17 } else { 2 });
                assert_eq!(rows.len(), if search { 17 } else { 2 });
                assert_eq!(rows[0]["name"], "Hicham Aaboubou");
                for (i, row) in rows.iter().enumerate() {
                    let role = format!(
                        "{} {}",
                        if en { "Coach" } else { "Preparador" },
                        if search { i } else { 0 }
                    );
                    assert_eq!(row["visible_cells"], json!([role, "Portugal"]));
                }
                assert_eq!(
                    v["scroll_max"].as_f64(),
                    Some(if search { 47.0 } else { 40.0 })
                );
                assert_eq!(
                    v["scroll_offset"].as_f64(),
                    Some(if search { 0.0 } else { 40.0 })
                );
                if !search {
                    assert_eq!(
                        rows[0]["department_tab"],
                        "CoachingTeamTabGridCompositionSet"
                    );
                    assert_eq!(
                        rows[1]["department_tab"],
                        "RecruitmentTeamTabGridCompositionSet"
                    );
                    assert_eq!(v["department_pages"][0]["scroll_offset"], 20.0);
                }
            }
        }
    }

    // #233: the live contracts table uses a plain SIText named "text" in each
    // person column; the role, squad and rating are siblings in the same data row.
    #[test]
    fn contracts_table_reads_linked_names_and_siblings_even_for_a_single_visible_row()
    -> Result<(), ToolError> {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        use crate::game::ui::fake;

        const PANEL: &str = "0/7/0/4/1";
        const TABLE: &str = "0/7/0/4/1/0";
        const SCROLLER: &str = "0/7/0/4/1/0/2";
        const VIEW: &str = "0/7/0/4/1/0/2/0/0";
        const WRAPPERS: &[&str] = &[
            "unity-content-container",
            "unity-content-viewport",
            "unity-content-and-vertical-scroll-container",
            CONTRACTS,
        ];
        let key = "CoachingTeamTabGridCompositionSet";

        for count in [1, 2] {
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let result = match r["op"].as_str().unwrap() {
                    "ui_set_value" => {
                        assert_eq!(r["path"], SCROLLER);
                        json!({"value":0,"max":10})
                    }
                    "ui_find" => {
                        let mut tree = vec![
                            fake::element(
                                PANEL,
                                Some(key),
                                "ScalableBindableGridLayoutElement",
                                None,
                                &["TabsContent", ALL],
                            ),
                            fake::element(TABLE, Some(CONTRACTS), "Table", None, &[key]),
                            fake::element(SCROLLER, None, "SIScrollView", None, &[CONTRACTS]),
                            fake::element(VIEW, Some("View"), "VisualElement", None, WRAPPERS),
                        ];
                        let anc = ["View", WRAPPERS[0], WRAPPERS[1], WRAPPERS[2], CONTRACTS];
                        for (i, (person, squad, role, rating)) in [
                            ("Kenny Bundy", "Equipa Sénior", "Adjunto", "Mediano"),
                            ("Paul Caffrey", "Under 21s", "Coach", "Good"),
                        ]
                        .into_iter()
                        .take(count)
                        .enumerate()
                        {
                            let row = format!("{VIEW}/{}", i + 1);
                            let name = format!(
                                r##"<color="#FFFFFF"><link="0"><style="Norml">{person}</style></link></color>"##
                            );
                            tree.extend([
                                fake::element(
                                    &format!("{row}/1/0/2/0/0/0"),
                                    Some("text"),
                                    "SIText",
                                    Some(&name),
                                    &anc,
                                ),
                                fake::element(
                                    &format!("{row}/2/0/0"),
                                    None,
                                    "SIText",
                                    Some(squad),
                                    &anc,
                                ),
                                fake::element(
                                    &format!("{row}/3/0/0"),
                                    None,
                                    "SIText",
                                    Some(role),
                                    &anc,
                                ),
                                fake::element(
                                    &format!("{row}/4/0/0/0/0"),
                                    Some("adjectives-badge"),
                                    "SIText",
                                    Some(rating),
                                    &anc,
                                ),
                            ]);
                        }
                        let link = Some("<link=0>Not a staff name</link>");
                        let mut hidden = fake::element(
                            &format!("{VIEW}/3/1"),
                            Some("text"),
                            "SIText",
                            link,
                            &anc,
                        );
                        hidden["shown"] = json!(false);
                        tree.extend([
                            hidden,
                            fake::element(
                                &format!("{PANEL}/9"),
                                Some("text"),
                                "SIText",
                                link,
                                &[key],
                            ),
                            fake::element(
                                &format!("{VIEW}/0/1"),
                                Some("text"),
                                "SIText",
                                link,
                                &["column-headers", CONTRACTS],
                            ),
                            fake::element(
                                &format!("{VIEW}/0/2"),
                                Some("text"),
                                "SIText",
                                link,
                                &["NationLink", CONTRACTS],
                            ),
                            fake::element(
                                &format!("{VIEW}/0/3"),
                                Some("text"),
                                "OtherWidget",
                                link,
                                &anc,
                            ),
                            fake::element(
                                &format!("{VIEW}/0/4"),
                                Some("text"),
                                "SIText",
                                Some("Unlinked"),
                                &anc,
                            ),
                        ]);
                        fake::find(&tree, &r)
                    }
                    op => panic!("unexpected {op}"),
                };
                json!({"id":r["id"],"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let panel = cell(PANEL, key, "", &["TabsContent", ALL], true);
            let page = read_page(&panel, names(&panel, false)?, &json!({}), false)?;
            assert_eq!(page.observed, count);
            assert_eq!(
                page.staff,
                [
                    json!({"name":"Kenny Bundy", "visible_cells":["Equipa Sénior","Adjunto","Mediano"]}),
                    json!({"name":"Paul Caffrey", "visible_cells":["Under 21s","Coach","Good"]})
                ][..count]
            );
            assert_eq!((page.offset, page.max), (Some(0.0), Some(10.0)));
        }
        Ok(())
    }

    #[test]
    fn acknowledged_press_without_a_shown_matching_content_pane_is_not_a_staff_read() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        use crate::game::ui::fake;
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let key = "CoachingTeamTabGridCompositionSet";
        let presses = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&presses);
        let server = ScriptedServer::start(move |line| {
            let r: Value = serde_json::from_str(line).unwrap();
            let result = match r["op"].as_str().unwrap() {
                "ui_press" => {
                    assert_eq!(r["path"], "0/2/0/0");
                    seen.fetch_add(1, Ordering::SeqCst);
                    json!({})
                }
                "ui_find" => {
                    let mut hidden = fake::element(
                        "0/3/1",
                        Some(key),
                        "ScalableBindableGridLayoutElement",
                        None,
                        &["TabsContent", ALL],
                    );
                    hidden["shown"] = json!(false);
                    let tree = [
                        fake::element(
                            "0/2/0",
                            Some(key),
                            "TemplateContainer",
                            None,
                            &["TabButtons", ALL],
                        ),
                        fake::element(
                            "0/2/0/0",
                            Some(TAB_BUTTON),
                            "SIButton",
                            None,
                            &[key, "TabButtons", ALL],
                        ),
                        fake::element(
                            "0/3/0",
                            Some(OVERVIEW),
                            "ScalableBindableGridLayoutElement",
                            None,
                            &["TabsContent", ALL],
                        ),
                        hidden,
                    ];
                    fake::find(&tree, &r)
                }
                op => panic!("unexpected {op}"),
            };
            json!({"id":r["id"],"ok":true,"result":result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let err = press_tab(&cell("0", ALL, "", &[], true), key).unwrap_err();
        assert!(err.message.contains("TabsContent") && err.message.contains(key));
        assert_eq!(presses.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn both_staff_tools_use_only_the_rendered_table_and_never_request_backing_records() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        use crate::game::ui::fake;
        for (search, role) in [(true, "Scout"), (false, "Preparador")] {
            let panel = if search { SEARCH } else { ALL };
            let screen = if search {
                "RecruitmentScreen"
            } else {
                "ClubScreen"
            };
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let result = match r["op"].as_str().unwrap() {
                    "open_tab" => json!({}),
                    "game_state" => json!({"open_panels":[screen,panel]}),
                    "ui_find" => {
                        let tree = vec![
                            fake::element("0", Some(panel), "Panel", None, &[]),
                            fake::element(
                                "0/2",
                                Some(if search { "table" } else { CONTRACTS }),
                                "Table",
                                None,
                                &[panel],
                            ),
                            fake::element(
                                "0/2/0",
                                Some("View"),
                                "Box",
                                None,
                                &[if search { "table" } else { CONTRACTS }],
                            ),
                            fake::element(
                                "0/2/0/0/0",
                                Some("primary-text"),
                                "SIText",
                                Some("<link=\"0\">Rui Costa</link>"),
                                &["View"],
                            ),
                            fake::element(
                                "0/2/0/0/1",
                                Some("text"),
                                "SIText",
                                Some(role),
                                &["View"],
                            ),
                            fake::element(
                                "0/2/0/0/2",
                                Some("primary-text"),
                                "SIText",
                                Some("<link=\"0\">Portugal</link>"),
                                &["NationLink"],
                            ),
                        ];
                        fake::find(&tree, &r)
                    }
                    op => panic!("a staff read requested unexpected {op}"),
                };
                json!({"id":r["id"],"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let v = read(&json!({"query":role}), search).unwrap();
            assert_eq!(
                v["staff"],
                json!([{"name":"Rui Costa","visible_cells":[role,"Portugal"]}])
            );
        }
    }
}
