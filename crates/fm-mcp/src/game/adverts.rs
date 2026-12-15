use super::{secondary_tabs, ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LIST: &[&str] = &[
    "CurrentAdverts",
    "CurrentAdvertsList",
    "ActiveJobAdverts",
    "JobAdvertsTable",
];
const REMOVE_EVENT: &[&str] = &["EventFmxRemoveJobAdvert"];
const REMOVE_BUTTON: &[&str] = &["RemoveJobAdvertButton"];
const TITLES: &[&str] = &["advert-title", "JobRoleName", "primary-text"];
const COUNTERS: &[&str] = &["advert-count", "AdvertsCount"];

/// Some skins nest a list inside its identically scoped wrapper. Sibling lists are ambiguous.
fn list_root(centre: &ui::Element) -> R<Option<ui::Element>> {
    let mut xs = named(centre, LIST)?;
    xs.sort_by_key(|e| e.path.len());
    let Some(last) = xs.pop() else {
        return Ok(None);
    };
    if xs.iter().all(|e| e.contains(&last)) {
        Ok(Some(last))
    } else {
        Err(unavailable(
            "multiple independent active staff advert lists in the Job Centre",
        ))
    }
}
fn root() -> R<ui::Element> {
    list_root(&panel(&["JobCentreCard"])?)?
        .ok_or_else(|| unavailable("removal needs a uniquely identified active staff adverts list"))
}
fn counts(xs: &[String]) -> BTreeMap<String, usize> {
    let mut result = BTreeMap::new();
    for x in xs {
        *result.entry(x.clone()).or_default() += 1
    }
    result
}
fn removed(before: &[String], after: &[String], role: &str) -> bool {
    let mut b = counts(before);
    b.remove(role) == Some(1) && b == counts(after)
}
fn snapshot(root: &ui::Element) -> R<(Vec<String>, Option<usize>)> {
    let rows = named(root, TITLES)?;
    let mut names = vec![];
    for e in rows {
        if !e.under("column-headers") {
            row_for(root, &e)?;
            if let Some(v) = ui::plain(&e) {
                names.push(v)
            }
        }
    }
    let total = named(root, &["advert-count", "ResultCount", "AdvertsCount"])?;
    let count = if total.len() == 1 {
        ui::plain(&total[0]).and_then(|s| s.parse().ok())
    } else {
        None
    };
    if count.is_some_and(|n: usize| n < names.len()) {
        return Err(unavailable("visible advert rows exceed their counter"));
    }
    if names.is_empty() && count != Some(0) {
        if count.is_some() || named(root, &["EmptyState", "NoResults"])?.is_empty() {
            return Err(unavailable(
                "no rendered adverts or identifiable empty state",
            ));
        }
        // The empty marker belongs to this specifically identified advert list.
        return Ok((names, Some(0)));
    }
    Ok((names, count))
}
/// Outside a named list, a generic result counter or "No results" might belong
/// to the vacancy search or applicants. Accept only the club's own advert counter
/// or an explicit no-adverts statement inside the *visible* Job Centre card.
fn says_no_adverts(text: &str) -> bool {
    super::labels::is_label(
        text.trim_end_matches(['.', '!', ' ']),
        &[
            "You have no active job adverts",
            "You currently have no active job adverts",
            "No adverts currently placed",
            "No adverts placed",
            "No active job adverts",
            "There are no active job adverts",
            "There are currently no active job adverts",
            "Não tem anúncios de emprego ativos",
            "Não tem anúncios ativos",
            "Não existem anúncios de emprego ativos",
            "Não existem anúncios ativos",
            "Sem anúncios de emprego ativos",
            "Sem anúncios colocados",
        ],
    )
}
type Snapshot = (Vec<String>, Option<usize>);

/// The default #296 Job Centre contains vacancies from other clubs, not a
/// receipt that the managed club has zero ads. Recognise its rendered shape
/// without interpreting the translated job names as adverts.
fn vacancy_board(nodes: &[ui::Element]) -> bool {
    let has = |name: &str, owner: &str| {
        nodes
            .iter()
            .any(|e| e.name.as_deref() == Some(name) && e.under(owner) && ui::plain(e).is_some())
    };
    has("CellText", "OpenCardButton")
        && has("text", "TIFO-TableHeaderTemplate")
        && has("primary-text", "NationLink")
        && has("Position", "PositionValid-Switch")
}

/// None is a bound vacancies board, not an empty or complete advert list.
fn read_snapshot(centre: &ui::Element) -> R<Option<Snapshot>> {
    if let Some(list) = list_root(centre)? {
        return snapshot(&list).map(Some);
    }
    // A remove-advert event is evidence of a current advert regardless of the
    // table's template name. Do not equate every generic primary-text with an ad.
    let mut names = vec![];
    let mut row_paths = std::collections::BTreeSet::new();
    for control in controls(centre, REMOVE_EVENT, REMOVE_BUTTON)? {
        let row = row_for(centre, &control)?;
        if row_paths.insert(row.path.clone()) {
            let titles = named(&row, TITLES)?
                .into_iter()
                .filter(|e| !e.under("column-headers"))
                .filter_map(|e| ui::plain(&e))
                .collect();
            names.push(unique(titles, "title in a current advert row")?);
        }
    }
    let counters = named(centre, COUNTERS)?;
    let total: Option<usize> = match counters.as_slice() {
        [] => None,
        [n] => Some(
            ui::plain(n)
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| unavailable("unreadable current-advert count"))?,
        ),
        _ => return Err(unavailable("ambiguous current-advert count")),
    };
    let messages = texts(centre)?;
    let empty = messages
        .iter()
        .filter_map(ui::plain)
        .any(|s| says_no_adverts(&s));
    if total.is_some_and(|n| n < names.len())
        || (empty && (!names.is_empty() || total.is_some_and(|n| n != 0)))
    {
        return Err(unavailable(
            "current-advert rows, count and empty state disagree",
        ));
    }
    if names.is_empty() && !empty && total != Some(0) {
        if total.is_none() && vacancy_board(&messages) {
            return Ok(None);
        }
        return Err(unavailable(
            "JobCentreCard is visible but has no identifiable current-advert rows, advert-specific zero count or explicit no-adverts message; inspect its visible subtree",
        ));
    }
    Ok(Some((names, total.or(empty.then_some(0)))))
}
pub(crate) fn list() -> ToolResult {
    if !ui::panel_open("JobCentreCard")? {
        secondary_tabs::open_by_event("RecruitmentScreen", "JobCentreCard")?;
    }
    let centre = panel(&["JobCentreCard"])?;
    let (ads, count) = match read_snapshot(&centre)? {
        Some(known) => known,
        None => {
            // Vacancy rows can bind before the club's advert widget. Allow
            // late evidence on that same card without opening or placing an ad.
            ui::poll_for(3, || {
                let fresh = panel(&["JobCentreCard"])?;
                if fresh.path != centre.path {
                    return Err(unavailable("Job Centre changed while waiting for adverts"));
                }
                read_snapshot(&fresh)
            })?.ok_or_else(|| unavailable(
                "Job Centre shows vacancies, not a verified list of the managed club's adverts; total unknown"
            ).with_details(json!({"scope":"vacancy_board_only","panel":"JobCentreCard",
                "total":null,"verified":false}))
              .next("Inspect the club's active advert or explicit no-adverts text with game_ui_find. A vacancy list, even when empty, is not that evidence."))?
        }
    };
    Ok(json!({"adverts":ads,"total":count,"scope":"visible_rows"}))
}
pub(crate) fn run(v: &Value) -> ToolResult {
    if v["action"].as_str().unwrap_or("list") == "list" {
        return list();
    }
    let title = required(v, "advert")?;
    let (before, count) = snapshot(&root()?)?;
    if count != Some(before.len()) || before.iter().filter(|x| x.as_str() == title).count() != 1 {
        return Err(unavailable(
            "removal needs a complete counted advert list and one exact advert",
        ));
    }
    checked_click(|| {
        let root = root()?;
        if snapshot(&root)? != (before.clone(), count) {
            return Err(unavailable("advert list changed; removal refused"));
        }
        button(&target(&root, title)?, REMOVE_EVENT, REMOVE_BUTTON)
    })?;
    verified("remove staff advert", || {
        let Some((after, total)) = read_snapshot(&panel(&["JobCentreCard"])?)? else {
            return Ok(None);
        };
        Ok((total == Some(after.len()) && removed(&before, &after, title)).then_some(()))
    })?;
    Ok(json!({"removed":title,"verified":true}))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine,
        game::{
            bridge::tests::{BridgeEnv, ScriptedServer, id_of},
            ui::fake,
        },
    };

    fn list_with(nodes: Vec<Value>, binding: Option<&'static str>) -> ToolResult {
        let centre = fake::element("0", Some("JobCentreCard"), "VisualElement", None, &[]);
        let mut elements = vec![centre];
        elements.extend(nodes);
        let srv = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let reply = match req["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false,"open_panels":["JobCentreCard"]}),
                "ui_find" => fake::find(&elements, &req),
                "ui_bindings" => json!({"items": binding.into_iter().map(|p|
                    json!({"path":p,"events":[{"event_name":"EventFmxRemoveJobAdvert"}]})
                ).collect::<Vec<_>>()}),
                op => panic!("read-only list attempted {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        engine::execute("game_staff_adverts_manage", &json!({}))
    }

    #[test]
    fn list_without_named_wrapper_needs_advert_specific_empty_evidence() {
        for msg in [
            "You currently have no active job adverts.",
            "Não existem anúncios ativos.",
        ] {
            let result = list_with(
                vec![fake::element(
                    "0/2",
                    Some("message"),
                    "SIText",
                    Some(msg),
                    &[],
                )],
                None,
            )
            .unwrap();
            assert_eq!(result["adverts"], json!([]));
            assert_eq!(result["total"], 0);
        }
        assert_eq!(
            list_with(
                vec![fake::element(
                    "0/1",
                    Some("AdvertsCount"),
                    "SIText",
                    Some("0"),
                    &[]
                )],
                None
            )
            .unwrap()["total"],
            0
        );
        for nodes in [
            vec![],
            vec![
                fake::element(
                    "0/1",
                    Some("NoResults"),
                    "SIText",
                    Some("No applicants"),
                    &[],
                ),
                fake::element("0/2", Some("ResultCount"), "SIText", Some("0"), &[]),
                fake::element("10/1", None, "SIText", Some("No adverts placed"), &[]),
            ],
            vec![
                fake::element("0/1", Some("AdvertsCount"), "SIText", Some("1"), &[]),
                fake::element(
                    "0/2",
                    Some("message"),
                    "SIText",
                    Some("No adverts placed"),
                    &[],
                ),
            ],
        ] {
            assert!(list_with(nodes, None).is_err());
        }
    }

    #[test]
    fn unnamed_table_uses_the_bound_remove_event_not_external_vacancy_rows() {
        for role in ["Preparador", "Coach"] {
            let nodes = vec![
                fake::element("0/1/1", Some("row"), "VisualElement", None, &[]),
                fake::element("0/1/1/1", Some("primary-text"), "SIText", Some(role), &[]),
                fake::element("0/1/1/2", Some("action"), "SIButton", None, &[]),
                fake::element("0/2/1", Some("row"), "VisualElement", None, &[]),
                fake::element(
                    "0/2/1/1",
                    Some("primary-text"),
                    "SIText",
                    Some("Other club"),
                    &[],
                ),
                fake::element("0/2/1/2", Some("action"), "SIButton", None, &[]),
            ];
            let result = list_with(nodes, Some("0/1/1/2")).unwrap();
            assert_eq!(result["adverts"], json!([role]));
            assert!(result["total"].is_null());
        }
    }

    #[test]
    fn removal_proves_same_other_adverts_and_refuses_homonyms_in_pt_en() {
        for target in ["Preparador", "Coach"] {
            let a = vec![target.to_string(), "X".into()];
            assert!(removed(&a, &["X".into()], target));
            assert!(!removed(&a, &["Y".into()], target));
            assert!(!removed(&[target.into(), target.into()], &[], target));
        }
    }

    #[test]
    fn public_vacancies_are_not_our_adverts_and_do_not_prove_an_empty_list() {
        for late in [None, Some("0"), Some("1")] {
            let mut reads = 0;
            let srv = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let reply = match req["op"].as_str().unwrap() {
                    "game_state" => json!({"is_live_match":false,"open_panels":["JobCentreCard"]}),
                    "ui_find" => {
                        let mut nodes = vec![
                            fake::element("0", Some("JobCentreCard"), "VisualElement", None, &[]),
                            fake::element(
                                "0/1",
                                Some("CellText"),
                                "SIText",
                                Some("Managerial Vacancies"),
                                &["OpenCardButton", "Header", "Content"],
                            ),
                            fake::element(
                                "0/2",
                                Some("text"),
                                "SIText",
                                Some("Vacancy"),
                                &["TIFO-TableHeaderTemplate"],
                            ),
                            fake::element(
                                "0/3",
                                Some("primary-text"),
                                "SIText",
                                Some("Blackpool U18s"),
                                &["View"],
                            ),
                            fake::element(
                                "0/4",
                                Some("primary-text"),
                                "SIText",
                                Some("ENG"),
                                &["NationLink", "View"],
                            ),
                            fake::element(
                                "0/5",
                                Some("Position"),
                                "SIText",
                                Some("5th"),
                                &["PositionValid-Switch", "View"],
                            ),
                            fake::element(
                                "0/6",
                                None,
                                "SIText",
                                Some("Goalkeeping Coach"),
                                &["View"],
                            ),
                        ];
                        if req["name"] == "JobCentreCard" {
                            reads += 1;
                        }
                        if let Some(total) = late.filter(|_| reads >= 2) {
                            nodes.push(fake::element(
                                "0/7",
                                Some("AdvertsCount"),
                                "SIText",
                                Some(total),
                                &[],
                            ));
                            if total == "1" {
                                nodes.push(fake::element(
                                    "0/8",
                                    Some("row"),
                                    "VisualElement",
                                    None,
                                    &[],
                                ));
                                nodes.push(fake::element(
                                    "0/8/1",
                                    Some("JobRoleName"),
                                    "SIText",
                                    Some("Preparador"),
                                    &[],
                                ));
                                nodes.push(fake::element(
                                    "0/8/2",
                                    Some("RemoveJobAdvertButton"),
                                    "SIButton",
                                    None,
                                    &[],
                                ));
                            }
                        }
                        fake::find(&nodes, &req)
                    }
                    "ui_bindings" => json!({"items":[]}),
                    op => panic!("read-only list attempted {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let got = engine::execute("game_staff_adverts_manage", &json!({}));
            match late {
                None => {
                    let err = got.unwrap_err();
                    let d = err.details.unwrap();
                    assert_eq!(d["scope"], "vacancy_board_only");
                    assert_eq!(d["verified"], false);
                    assert!(d["total"].is_null());
                }
                Some("0") => assert_eq!(got.unwrap()["total"], 0),
                _ => assert_eq!(got.unwrap()["adverts"], json!(["Preparador"])),
            }
        }
    }
}
