//! Read only the staff rows FM renders. No save data, backing records or people lookup.
use crate::game::ui::{
    Element, MENU_TRIES, not_confirmed, panel_open, pause, plain, press, scroll_of, shown,
    wait_for, wait_for_panel,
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
    let root = wait_for(panel, "a visible staff panel", || {
        unique(shown(json!({"name":panel}))?, panel)
    })?;
    if panel == ALL && shown(json!({"name":CONTRACTS,"under":root.path}))?.is_empty() {
        let tab = wait_for(ALL, "the all-staff directory tab", || {
            unique(
                shown(json!({"name":"navigation-tab-title-text","under":root.path}))?
                    .into_iter()
                    .filter(|e| {
                        plain(e).is_some_and(|s| {
                            labels::is_label(&s, &["todos os funcionários", "All Staff"])
                        })
                    })
                    .collect(),
                ALL,
            )
        })?;
        press(&tab)?;
    }
    if panel == ALL {
        wait_for(ALL, "the rendered staff contracts table", || {
            unique(shown(json!({"name":CONTRACTS,"under":root.path}))?, ALL)
        })
    } else {
        Ok(root)
    }
}

fn name_cell(el: &Element) -> bool {
    el.shown
        && el.name.as_deref() == Some("primary-text")
        && el.text.as_deref().is_some_and(|s| s.contains("<link="))
        && !["ClubLink", "NationLink", "TeamLink", "PlayerLink"]
            .iter()
            .any(|a| el.under(a))
}

fn table_view(views: &[Element], names: &[Element]) -> Option<Element> {
    // FM's table widget binds rows immediately under its named View; an inner View used
    // to draw a cell must not be interpreted as the table or mix cells from different rows.
    let mut candidates = views.iter().filter(|v| {
        v.shown
            && v.ancestors
                .first()
                .is_some_and(|n| n.to_ascii_lowercase().contains("table"))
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

fn displayed_rows(
    names: &[Element],
    texts: &[Element],
    view: Option<&Element>,
    q: &str,
) -> Vec<Value> {
    names
        .iter()
        .filter(|e| name_cell(e))
        .filter_map(|cell| {
            let name = plain(cell)?;
            // Read cells only where the row boundary is established from the table widget.
            let row = view.and_then(|v| row_root(v, cell));
            let cells: Vec<_> = row
                .as_ref()
                .map(|r| {
                    let prefix = format!("{r}/");
                    texts
                        .iter()
                        .filter(|e| e.shown && e.path != cell.path && e.path.starts_with(&prefix))
                        .filter_map(plain)
                        .collect()
                })
                .unwrap_or_default();
            let q = labels::norm(q);
            (q.is_empty()
                || labels::norm(&name).contains(&q)
                || cells.iter().any(|c| labels::norm(c).contains(&q)))
            .then(|| json!({"name":name,"visible_cells":cells}))
        })
        .collect()
}

fn read(args: &Value, search: bool) -> ToolResult {
    let panel = if search { SEARCH } else { ALL };
    let root = open(
        if search {
            "RecruitmentScreen"
        } else {
            "ClubScreen"
        },
        panel,
    )?;
    if search
        && let Some(name) = args["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        recruitment::apply_name_search(name)?;
    }
    // A rebind can momentarily expose no cells. Do not equate that to an empty career.
    let names = || -> Result<Vec<Element>, ToolError> {
        Ok(
            shown(json!({"name":"primary-text","under":root.path,"limit":200}))?
                .into_iter()
                .filter(name_cell)
                .collect(),
        )
    };
    let mut current = Vec::new();
    for _ in 0..MENU_TRIES {
        pause();
        current = names()?;
        if !current.is_empty() {
            break;
        }
    }
    let mut offset = None;
    let mut max = None;
    if let Some(want) = args["scroll_offset"].as_u64() {
        let scroll = match current.first() {
            Some(c) => scroll_of(c)?,
            None => None,
        };
        if let Some(scroll) = scroll {
            let reply = bridge::ui_set_value(&scroll, json!(want))?;
            max = reply["max"].as_f64();
            offset = max.map(|m| (want as f64).min(m));
            pause();
            current = names()?;
        } else if want != 0 {
            return Err(not_confirmed(
                panel,
                "no visible staff list can be scrolled",
            ));
        }
    }
    let views = shown(json!({"name":"View","under":root.path,"limit":200}))?;
    let view = table_view(&views, &current);
    let mut texts = Vec::new();
    if let Some(ref view) = view {
        // Per-row reads avoid the bridge's 200-element cap starving the final visible rows.
        let mut rows = std::collections::BTreeSet::new();
        for cell in &current {
            if let Some(row) = row_root(view, cell)
                && rows.insert(row.clone())
            {
                texts.extend(shown(json!({"type":"SIText","under":row,"limit":200}))?);
            }
        }
    }
    if !panel_open(panel)? {
        return Err(not_confirmed(panel, "staff panel closed during the read"));
    }
    let q = args["query"].as_str().unwrap_or("");
    let mut rows = displayed_rows(&current, &texts, view.as_ref(), q);
    // A previous search can remain bound briefly. Never return it as a new name match.
    if search
        && let Some(n) = args["name"]
            .as_str()
            .map(labels::norm)
            .filter(|n| !n.is_empty())
    {
        rows.retain(|row| {
            row["name"]
                .as_str()
                .is_some_and(|s| labels::norm(s).contains(&n))
        });
    }
    Ok(
        json!({"panel":panel,"staff":rows,"scope":"rendered_rows","observed_name_cells":current.len(),
       "scroll_offset":offset,"scroll_max":max,
       "note": if current.is_empty() {"No staff name cells are currently visible. This does not establish that the club or database is empty."}
       else {"Only names and cell text currently rendered by FM are returned; this is not the whole staff database."}}),
    )
}

pub fn staff_read(args: &Value) -> ToolResult {
    read(args, false)
}
pub fn staff_search(args: &Value) -> ToolResult {
    read(args, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cell(path: &str, name: &str, text: &str, anc: &[&str], shown: bool) -> Element {
        Element::parse(&json!({"path":path,"name":name,"text":text,"shown":shown,"ancestors":anc}))
    }
    #[test]
    fn only_visible_people_and_their_own_rendered_cells_in_both_locales() {
        for job in ["Preparador Físico", "Fitness Coach"] {
            let v = cell("0/2", "View", "", &[CONTRACTS], true);
            let one = cell(
                "0/2/0/1",
                "primary-text",
                "<link=\"0\">Rui Costa</link>",
                &[],
                true,
            );
            let two = cell(
                "0/2/10/1",
                "primary-text",
                "<link=\"0\">Rui Costa</link>",
                &[],
                true,
            );
            let hidden = cell(
                "0/2/1/1",
                "primary-text",
                "<link=\"0\">Invisible</link>",
                &[],
                false,
            );
            let nation = cell(
                "0/2/0/3",
                "primary-text",
                "<link=\"0\">Portugal</link>",
                &["NationLink"],
                true,
            );
            let texts = vec![
                cell("0/2/0/2", "text", job, &[], true),
                cell("0/2/10/2", "text", "Scout", &[], true),
                cell("0/2/0/4", "text", "hidden salary", &[], false),
            ];
            let names = vec![one, two, hidden, nation];
            assert_eq!(
                table_view(std::slice::from_ref(&v), &names).unwrap().path,
                "0/2"
            );
            assert_eq!(
                displayed_rows(&names, &texts, Some(&v), ""),
                vec![
                    json!({"name":"Rui Costa","visible_cells":[job]}),
                    json!({"name":"Rui Costa","visible_cells":["Scout"]})
                ]
            );
            assert_eq!(displayed_rows(&names, &texts, Some(&v), job).len(), 1);
            assert!(displayed_rows(&names, &texts, None, "Scout").is_empty());
        }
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
