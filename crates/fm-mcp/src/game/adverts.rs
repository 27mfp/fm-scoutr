use super::{secondary_tabs, ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};
use std::collections::BTreeMap;

mod job_board;
#[cfg(test)]
mod list_hydration_tests;
#[cfg(test)]
mod list_lineage_tests;
#[cfg(test)]
mod list_modal_tests;
#[cfg(test)]
mod removal_tests;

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

/// A visited club's Job Centre may still be open. Gate the common root,
/// including removal rechecks and read-back, before enumerating any adverts.
/// A detached overlay is not evidence that the national manager owns it.
fn guard_advert_owner(centre: &ui::Element) -> R<()> {
    let nav = visible(json!({"name":"NationalPoolButton"}))?;
    let mut national = nav.iter().filter(|e| {
        e.name.as_deref() == Some("NationalPoolButton") && e.under("ManagingNationButtons")
    });
    let Some(button) = national.next() else {
        return Ok(());
    };
    let panels = ui::open_panels()?;
    if !button.enabled
        || national.next().is_some()
        || !panels.iter().any(|p| p == "NationalPoolScreen")
        || !panels.iter().any(|p| p == "JobCentreCard")
        || panels
            .iter()
            .any(|p| p == "RecruitmentScreen" || p == "ClubScreen")
        || !centre.under("NationalPoolScreen")
        || centre.under("RecruitmentScreen")
        || centre.under("ClubScreen")
    {
        return Err(unavailable(
            "Cannot verify JobCentreCard in the active national-team navigation; no club advert list was substituted.",
        ));
    }
    Ok(())
}

/// Some skins nest a list inside its identically scoped wrapper. Sibling lists are ambiguous.
fn list_root(centre: &ui::Element) -> R<Option<ui::Element>> {
    guard_advert_owner(centre)?;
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
/// A list-mode fallback elsewhere on the card is not a removal receipt.
/// Pin both roots and their navigation context, not a row count or a child
/// index that can legitimately change when the last advert disappears.
struct RemovalScope {
    panels: Vec<String>,
    centre: ui::Element,
    list: ui::Element,
}

impl RemovalScope {
    fn capture() -> R<Self> {
        let mut panels = ui::open_panels()?;
        panels.sort_unstable();
        if panels.iter().filter(|p| *p == "JobCentreCard").count() != 1
            || panels.iter().any(|p| p == "GenericModalDialog")
            || maybe_panel(&["GenericModalDialog"])?.is_some()
        {
            return Err(unavailable("removal needs an unobscured Job Centre"));
        }
        let centre = panel(&["JobCentreCard"])?;
        let list = list_root(&centre)?.ok_or_else(|| {
            unavailable("removal needs a uniquely identified active staff adverts list")
        })?;
        Ok(Self {
            panels,
            centre,
            list,
        })
    }

    fn current_list(&self) -> R<ui::Element> {
        let now = Self::capture()?;
        let same = |a: &ui::Element, b: &ui::Element| {
            a.path == b.path && a.name == b.name && a.ancestors == b.ancestors
        };
        if self.panels != now.panels
            || !same(&self.centre, &now.centre)
            || !same(&self.list, &now.list)
        {
            return Err(unavailable("Job Centre or active advert list changed"));
        }
        Ok(now.list)
    }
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
fn advertised_count(nodes: &[ui::Element]) -> R<Option<usize>> {
    match nodes {
        [] => Ok(None),
        [n] => ui::plain(n)
            .and_then(|v| v.parse().ok())
            .map(Some)
            .ok_or_else(|| unavailable("unreadable current-advert count")),
        _ => Err(unavailable("ambiguous current-advert count")),
    }
}

fn snapshot(root: &ui::Element) -> R<Snapshot> {
    let rows = named(root, TITLES)?;
    let mut names = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for e in rows {
        if e.under("column-headers") || e.under("NationLink") {
            continue;
        }
        let row = row_for(root, &e)?;
        if !seen.insert(row.path) {
            return Err(unavailable("ambiguous titles in a current advert row"));
        }
        names.push(ui::plain(&e).ok_or_else(|| unavailable("unbound current advert title"))?);
    }
    let counters = named(root, &["advert-count", "ResultCount", "AdvertsCount"])?;
    let count = advertised_count(&counters)?;
    let exact_zero = count == Some(0)
        && matches!(counters.as_slice(), [counter] if counter.name.as_deref() != Some("ResultCount"));
    let marker = !named(root, &["EmptyState", "NoResults"])?.is_empty();
    let messages = texts(root)?;
    let explicit = messages
        .iter()
        .filter_map(ui::plain)
        .any(|s| says_no_adverts(&s));
    // A named wrapper does not make conflicting signals reliable. Never turn
    // an unreadable/duplicate count into an absent count, especially on removal.
    if count.is_some_and(|n| n < names.len())
        || ((marker || explicit) && (!names.is_empty() || count.is_some_and(|n| n != 0)))
        || vacancy_board(&messages)
    {
        return Err(unavailable(
            "inconsistent evidence in the active staff adverts list",
        ));
    }
    if !names.is_empty() {
        return Ok((names, count));
    }
    if exact_zero || (marker && explicit) {
        return Ok((names, Some(0)));
    }
    Err(unavailable(
        "no rendered adverts or identifiable empty state",
    ))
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListPhase {
    Initial,
    FreshShell,
    VacancyBoard,
}

enum ListSnapshot {
    Adverts(Snapshot),
    VacancyBoard,
    UnboundShell,
}

fn unbound_adverts() -> crate::reply::ToolError {
    unavailable(
        "JobCentreCard is visible but has no identifiable current-advert rows, advert-specific zero count or explicit no-adverts message; inspect its visible subtree",
    )
}

/// A complete tree with no advert evidence and at most the known filter
/// chrome is an unbound shell, not a row, empty-list message or public board.
fn shell_only(centre: &ui::Element, texts: &[ui::Element]) -> bool {
    match texts {
        [] => true,
        [filter] => {
            centre.contains(filter)
                && filter.under("job-centre-filter")
                && ui::plain(filter)
                    .is_some_and(|text| super::labels::is_label(&text, &["Filter", "Filtrar"]))
        }
        _ => false,
    }
}

fn read_snapshot(centre: &ui::Element, phase: ListPhase) -> R<ListSnapshot> {
    if let Some(list) = list_root(centre)? {
        return snapshot(&list).map(ListSnapshot::Adverts);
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
    let messages = texts(centre)?;
    // Public vacancies do not bind the club's zero count or empty message.
    // Once seen, keep this distinction even if vacancy rows unbind on a poll.
    if names.is_empty() && (phase == ListPhase::VacancyBoard || vacancy_board(&messages)) {
        return Ok(ListSnapshot::VacancyBoard);
    }
    let total = advertised_count(&named(centre, COUNTERS)?)?;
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
        if total.is_none() && shell_only(centre, &messages) {
            return Ok(ListSnapshot::UnboundShell);
        }
        return Err(unbound_adverts());
    }
    // A cold shell may bind unrelated counters or text before any stable
    // scope appears. Do not promote that evidence on the new retry path.
    if phase == ListPhase::FreshShell {
        return Err(unbound_adverts());
    }
    Ok(ListSnapshot::Adverts((names, total.or(empty.then_some(0)))))
}
fn require_unobscured_list(panels: &[String]) -> R<()> {
    const MODAL: &str = "GenericModalDialog";
    if panels.iter().any(|p| p == MODAL) || maybe_panel(&[MODAL])?.is_some() {
        return Err(unavailable("a modal obscures the staff advert list")
            .with_details(json!({"blocking_dialog":MODAL}))
            .next("Inspect the dialog in FM. Only retry after it is closed."));
    }
    Ok(())
}

fn require_current_unobscured_list() -> R<()> {
    require_unobscured_list(&ui::open_panels()?)
}

/// UI paths can be recycled under a different host. Match the visible
/// container's lineage, not its contents or the club's identity.
fn same_job_centre_lineage(a: &ui::Element, b: &ui::Element) -> bool {
    a.path == b.path && a.name == b.name && a.ancestors == b.ancestors
}

fn read_unobscured_snapshot(centre: &ui::Element, phase: ListPhase) -> R<ListSnapshot> {
    require_current_unobscured_list()?;
    let snapshot = read_snapshot(centre, phase)?;
    let accepting = matches!(snapshot, ListSnapshot::Adverts(_))
        || (phase == ListPhase::FreshShell && matches!(snapshot, ListSnapshot::VacancyBoard));
    if accepting && !same_job_centre_lineage(centre, &panel(&["JobCentreCard"])?) {
        return Err(unavailable("Job Centre changed while reading adverts"));
    }
    require_current_unobscured_list()?;
    Ok(snapshot)
}

fn list_response((ads, count): Snapshot) -> Value {
    json!({"adverts":ads,"total":count,"scope":"visible_rows"})
}

/// Read active club adverts directly from `HumanJobCentreCurrentAdverts` filtered by the
/// managed club (`staff_adverts_list`), cross-checking against `HumanJobCentreCreatedAdvertsCount`.
/// Returns `Ok(None)` on an older plugin so callers fall back cleanly to `vacancy_board_only`.
fn native_list(centre: &ui::Element) -> R<Option<Value>> {
    let Some(data) = super::bridge::staff_adverts_list()? else {
        return Ok(None);
    };
    if !same_job_centre_lineage(centre, &panel(&["JobCentreCard"])?) {
        return Err(unavailable(
            "Job Centre changed while reading native adverts",
        ));
    }
    require_current_unobscured_list()?;
    let complete = data["complete"].as_bool().unwrap_or(false);
    let unresolved = data["unresolved_rows"].as_u64().unwrap_or(u64::MAX);
    let owner = data["human_club_id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let created = data["created_count"].as_u64();
    let current = data["current_count"].as_u64();
    let observed = data["observed_rows"].as_u64();
    let own_rows = data["own_adverts"].as_array();
    let (Some(_owner), Some(created), Some(current), Some(observed), Some(own_rows)) =
        (owner, created, current, observed, own_rows)
    else {
        return Err(unavailable(
            "native staff adverts response was incomplete or lacked a verified club owner",
        )
        .with_details(json!({
            "scope": "native_job_centre",
            "panel": "JobCentreCard",
            "total": null,
            "verified": false
        })));
    };
    if !complete
        || unresolved != 0
        || observed != current
        || created > current
        || own_rows.len() as u64 != created
    {
        return Err(
            unavailable("native staff adverts rows and created count did not agree").with_details(
                json!({
                    "scope": "native_job_centre",
                    "panel": "JobCentreCard",
                    "complete": complete,
                    "unresolved_rows": unresolved,
                    "created_count": created,
                    "current_count": current,
                    "observed_rows": observed,
                    "matched_own_rows": own_rows.len(),
                    "total": null,
                    "verified": false
                }),
            ),
        );
    }
    let mut adverts = Vec::with_capacity(own_rows.len());
    for row in own_rows {
        let role = row["role"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                unavailable("native staff advert row had no readable role title").with_details(
                    json!({
                        "scope": "native_job_centre",
                        "panel": "JobCentreCard",
                        "total": null,
                        "verified": false
                    }),
                )
            })?;
        adverts.push(role.to_string());
    }
    Ok(Some(json!({
        "adverts": adverts,
        "total": created,
        "verified": true,
        "scope": "native_job_centre",
        "panel": "JobCentreCard",
        "summary": {
            "created": created,
            "total_listings": current,
            "owner_verified": true
        }
    })))
}

pub(crate) fn list() -> ToolResult {
    let panels = ui::open_panels()?;
    require_unobscured_list(&panels)?;
    let opened = if panels.iter().any(|name| name == "JobCentreCard") {
        false
    } else {
        if let Some(summary) = job_board::read_visible(&panels)? {
            require_current_unobscured_list()?;
            return Ok(summary);
        }
        secondary_tabs::open_by_event_guarded(
            "RecruitmentScreen",
            "JobCentreCard",
            require_current_unobscured_list,
        )? == secondary_tabs::SecondaryOpen::Opened
    };
    let centre = panel(&["JobCentreCard"])?;
    let mut phase = match read_unobscured_snapshot(&centre, ListPhase::Initial)? {
        ListSnapshot::Adverts(known) => return Ok(list_response(known)),
        ListSnapshot::VacancyBoard => ListPhase::VacancyBoard,
        ListSnapshot::UnboundShell if opened => ListPhase::FreshShell,
        ListSnapshot::UnboundShell => return Err(unbound_adverts()),
    };
    // Vacancy rows and advert widgets may bind after navigation is verified.
    // Share one read-only budget; do not re-open the card between probes.
    let known = ui::poll_for(3, || {
        let fresh = panel(&["JobCentreCard"])?;
        if !same_job_centre_lineage(&centre, &fresh) {
            return Err(unavailable("Job Centre changed while waiting for adverts"));
        }
        match read_unobscured_snapshot(&fresh, phase)? {
            ListSnapshot::Adverts(known) => Ok(Some(known)),
            ListSnapshot::VacancyBoard => {
                phase = ListPhase::VacancyBoard;
                Ok(None)
            }
            ListSnapshot::UnboundShell => Ok(None),
        }
    })?;
    if let Some(known) = known {
        return Ok(list_response(known));
    }
    if phase != ListPhase::VacancyBoard {
        return Err(unbound_adverts());
    }
    if let Some(native) = native_list(&centre)? {
        return Ok(native);
    }
    Err(unavailable(
        "Job Centre shows vacancies, not a verified list of the managed club's adverts; total unknown",
    )
    .with_details(json!({"scope":"vacancy_board_only","panel":"JobCentreCard",
        "total":null,"verified":false}))
    .next("Inspect the club's active advert or explicit no-adverts text with game_ui_find. A vacancy list, even when empty, is not that evidence."))
}
/// Removing an advert is destructive. A matching event somewhere among several
/// events is not a unique binding. Re-read the event, not just the button path.
fn removal_control(row: &ui::Element) -> R<(ui::Element, Option<Value>)> {
    let bad = || unavailable("ambiguous or conflicting remove-advert binding");
    let mut candidates = vec![];
    let buttons = visible(json!({"under":row.path,"type":"SIButton"}))?;
    if buttons.iter().any(|b| !row.contains(b)) {
        return Err(bad());
    }
    for chunk in buttons.chunks(64) {
        let paths: Vec<_> = chunk.iter().map(|n| n.path.clone()).collect();
        let reply = super::bridge::ui_bindings(&paths, false)?;
        let items = match &reply {
            Some(data) => data["items"].as_array().ok_or_else(bad)?.as_slice(),
            None => &[],
        };
        if items
            .iter()
            .any(|it| !paths.iter().any(|p| it["path"] == *p))
        {
            return Err(bad());
        }
        for n in chunk.iter().filter(|n| n.enabled) {
            let named = n
                .name
                .as_deref()
                .is_some_and(|id| REMOVE_BUTTON.contains(&id));
            let mut matching = items.iter().filter(|i| i["path"] == n.path);
            let item = matching.next();
            if matching.next().is_some() || (item.is_none() && !items.is_empty()) {
                return Err(bad());
            }
            // With no binding data, retain only the exact SIButton name.
            let events = match item {
                Some(it) => it["events"].as_array().ok_or_else(bad)?.as_slice(),
                None => &[],
            };
            let event = match events {
                [] if named => None,
                [event] if event["event_name"] == REMOVE_EVENT[0] => Some(event.clone()),
                _ if named || item.is_some_and(|it| matches_event(it, REMOVE_EVENT)) => {
                    return Err(bad());
                }
                _ => continue,
            };
            candidates.push((n.clone(), event));
        }
    }
    unique(candidates, "enabled removal for the target advert")
}
pub(crate) fn run(v: &Value) -> ToolResult {
    if v["action"].as_str().unwrap_or("list") == "list" {
        return list();
    }
    let title = required(v, "advert")?;
    let scope = RemovalScope::capture()?;
    let (before, count) = snapshot(&scope.list)?;
    if count != Some(before.len()) || before.iter().filter(|x| x.as_str() == title).count() != 1 {
        return Err(unavailable(
            "removal needs a complete counted advert list and one exact advert",
        ));
    }
    let resolve = || {
        let root = scope.current_list()?;
        if snapshot(&root)? != (before.clone(), count) {
            return Err(unavailable("advert list changed; removal refused"));
        }
        removal_control(&target(&root, title)?)
    };
    let first = resolve()?;
    let second = resolve()?;
    if first != second {
        return Err(unavailable(
            "advert removal binding changed before dispatch",
        ));
    }
    // Reading the bindings and the row count takes several bridge calls.
    // Recheck the scope after resolving the target and on both sides of each
    // read-back, even when the last zero looks like a successful removal.
    scope.current_list()?;
    click(&second.0)?;
    const INSPECT: &str =
        "Do not repeat removal. Inspect the active advert list and any dialog with game_ui_find.";
    let mut previous = None;
    verified("remove staff advert", || {
        let receipt = snapshot(&scope.current_list()?)?;
        scope.current_list()?;
        let (after, total) = &receipt;
        let matches = *total == Some(after.len()) && removed(&before, after, title);
        let stable = matches && previous.as_ref() == Some(&receipt);
        previous = matches.then_some(receipt);
        Ok(stable.then_some(()))
    })
    .map_err(|e| e.next(INSPECT))?;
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

    fn on_card(nodes: Vec<Value>, binding: Option<&'static str>, args: Value) -> ToolResult {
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
                op => panic!("unexpected dispatch: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let got = engine::execute("game_staff_adverts_manage", &args);
        assert!(srv.requests().iter().all(|q| q["op"] != "ui_press"));
        got
    }

    fn list_with(nodes: Vec<Value>, binding: Option<&'static str>) -> ToolResult {
        on_card(nodes, binding, json!({}))
    }

    #[test]
    fn national_adverts_require_an_owned_job_centre_before_list_or_remove() {
        for title in ["Treinador", "Coach"] {
            for (owner, simultaneous, allow) in [
                ("RecruitmentScreen", false, false),
                ("ClubScreen", false, false),
                ("Overlay", false, false),
                ("NationalPoolScreen", true, false),
                ("NationalPoolScreen", false, true),
            ] {
                let srv = ScriptedServer::start(move |line| {
                    let req: Value = serde_json::from_str(line).unwrap();
                    let elem =
                        |path, name, kind, value| fake::element(path, Some(name), kind, value, &[]);
                    let reply = match req["op"].as_str().unwrap() {
                        "game_state" => {
                            let mut panels = vec!["NationalPoolScreen", "JobCentreCard"];
                            if simultaneous {
                                panels.push("RecruitmentScreen");
                            }
                            json!({"is_live_match":false,"open_panels":panels})
                        }
                        "ui_find" => fake::find(
                            &[
                                fake::element(
                                    "1",
                                    Some("NationalPoolButton"),
                                    "SIButton",
                                    None,
                                    &["ManagingNationButtons"],
                                ),
                                fake::element(
                                    "0",
                                    Some("JobCentreCard"),
                                    "VisualElement",
                                    None,
                                    &[owner],
                                ),
                                elem("0/0", "CurrentAdvertsList", "VisualElement", None),
                                elem("0/0/1", "ResultCount", "SIText", Some("1")),
                                elem("0/0/2", "AdvertRow", "VisualElement", None),
                                elem("0/0/2/1", "advert-title", "SIText", Some(title)),
                                elem("0/0/2/2", "RemoveJobAdvertButton", "SIButton", None),
                            ],
                            &req,
                        ),
                        "ui_bindings" => json!({"items":[]}),
                        "ui_press" => json!({}),
                        op => panic!("unexpected dispatch: {op}"),
                    };
                    json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
                });
                let _env = BridgeEnv::set(srv.addr());
                let listed = engine::execute("game_staff_adverts_manage", &json!({}));
                if allow {
                    assert_eq!(listed.unwrap()["adverts"], json!([title]));
                } else {
                    let removed = engine::execute(
                        "game_staff_adverts_manage",
                        &json!({"action":"remove","advert":title,"apply":true}),
                    );
                    assert!(
                        srv.requests().iter().all(|q| q["op"] != "ui_press"),
                        "foreign advert dispatched: {owner}"
                    );
                    for result in [listed, removed] {
                        assert!(result.unwrap_err().message.contains("national-team"));
                    }
                }
            }
        }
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
        #[derive(Clone, Copy, Debug)]
        enum Evidence {
            VacanciesOnly,
            DetachedZero,
            DetachedEmpty(&'static str),
            DetachedBoth,
            VacancyShapeLost,
            NamedListZero,
            BoundAdvert,
        }
        use Evidence::*;
        for late in [
            VacanciesOnly,
            DetachedZero,
            DetachedEmpty("No active job adverts"),
            DetachedEmpty("Não existem anúncios ativos."),
            DetachedBoth,
            VacancyShapeLost,
            NamedListZero,
            BoundAdvert,
        ] {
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
                        if reads >= 2 && matches!(late, VacancyShapeLost) {
                            // Vacancy rows can unbind between reads on the same card.
                            nodes.retain(|node| node["path"] != "0/4" && node["path"] != "0/5");
                        }
                        if reads >= 2 || matches!(late, DetachedBoth) {
                            match late {
                                VacanciesOnly => {}
                                DetachedZero => nodes.push(field("0/7", "AdvertsCount", "0")),
                                DetachedEmpty(text) => nodes.push(field("0/7", "message", text)),
                                DetachedBoth | VacancyShapeLost => nodes.extend([
                                    field("0/7", "AdvertsCount", "0"),
                                    field("0/8", "message", "No active job adverts"),
                                ]),
                                NamedListZero => nodes.extend([
                                    fake::element(
                                        "0/7",
                                        Some("CurrentAdvertsList"),
                                        "VisualElement",
                                        None,
                                        &[],
                                    ),
                                    field("0/7/0", "AdvertsCount", "0"),
                                ]),
                                BoundAdvert => nodes.extend([
                                    field("0/7", "AdvertsCount", "1"),
                                    fake::element("0/8", Some("row"), "VisualElement", None, &[]),
                                    field("0/8/1", "JobRoleName", "Preparador"),
                                    fake::element(
                                        "0/8/2",
                                        Some("RemoveJobAdvertButton"),
                                        "SIButton",
                                        None,
                                        &[],
                                    ),
                                ]),
                            }
                        }
                        fake::find(&nodes, &req)
                    }
                    "ui_bindings" => json!({"items":[]}),
                    "staff_adverts_list" => {
                        return json!({
                            "id": id_of(line),
                            "ok": false,
                            "error": "NotSupportedException: unknown op 'staff_adverts_list'"
                        })
                        .to_string();
                    }
                    op => panic!("read-only list attempted {op}"),
                };
                json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let got = engine::execute("game_staff_adverts_manage", &json!({}));
            match late {
                NamedListZero => assert_eq!(
                    got.unwrap(),
                    json!({"adverts":[],"total":0,"scope":"visible_rows"})
                ),
                BoundAdvert => assert_eq!(
                    got.unwrap(),
                    json!({"adverts":["Preparador"],"total":1,"scope":"visible_rows"})
                ),
                _ => {
                    let err = got.expect_err(&format!("{late:?} must not prove an empty list"));
                    assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
                    assert!(!err.retryable);
                    let d = err.details.unwrap();
                    assert_eq!(d["scope"], "vacancy_board_only");
                    assert_eq!(d["verified"], false);
                    assert!(d["total"].is_null());
                }
            }
        }
    }

    fn field(path: &str, name: &str, text: &str) -> Value {
        fake::element(path, Some(name), "SIText", Some(text), &[])
    }

    #[test]
    fn named_list_never_authorizes_a_mutation_from_contradictory_evidence() {
        for (role, empty) in [
            ("Preparador", "Não existem anúncios ativos."),
            ("Coach", "No active job adverts."),
        ] {
            for conflict in ["empty", "marker", "two_titles", "unreadable", "two_counts"] {
                let mut nodes = vec![
                    fake::element(
                        "0/1",
                        Some("CurrentAdvertsList"),
                        "VisualElement",
                        None,
                        &[],
                    ),
                    fake::element("0/1/1", Some("AdvertRow"), "VisualElement", None, &[]),
                    field("0/1/1/1", "advert-title", role),
                    fake::element(
                        "0/1/1/2",
                        Some("RemoveJobAdvertButton"),
                        "SIButton",
                        None,
                        &[],
                    ),
                ];
                let count = match conflict {
                    "two_titles" => "2",
                    "unreadable" => "…",
                    _ => "1",
                };
                nodes.push(field("0/1/0", "AdvertsCount", count));
                nodes.push(match conflict {
                    "two_titles" => field("0/1/1/3", "primary-text", "Other"),
                    "two_counts" => field("0/1/2", "ResultCount", "0"),
                    "marker" => {
                        fake::element("0/1/2", Some("EmptyState"), "VisualElement", None, &[])
                    }
                    "empty" => field("0/1/2", "message", empty),
                    _ => field("0/1/2", "Header", "…"),
                });
                for args in [
                    json!({}),
                    json!({"action":"remove","advert":role,"apply":true}),
                ] {
                    let err = on_card(nodes.clone(), None, args).expect_err(conflict);
                    assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
                }
            }
        }
    }

    #[test]
    fn named_list_requires_consistent_advert_specific_empty_evidence() {
        for msg in ["No active job adverts.", "Não existem anúncios ativos."] {
            let nodes = vec![
                fake::element(
                    "0/1",
                    Some("CurrentAdvertsList"),
                    "VisualElement",
                    None,
                    &[],
                ),
                field("0/1/1", "EmptyState", msg),
            ];
            assert_eq!(list_with(nodes, None).unwrap()["total"], 0);
        }
        let nodes = vec![
            fake::element(
                "0/1",
                Some("CurrentAdvertsList"),
                "VisualElement",
                None,
                &[],
            ),
            field("0/1/1", "AdvertsCount", "1"),
            field("0/1/2", "ResultCount", "0"),
            fake::element("0/1/3", Some("NoResults"), "VisualElement", None, &[]),
        ];
        assert!(list_with(nodes, None).is_err());
        let mut unrelated = vec![
            fake::element("0/1", Some("JobAdvertsTable"), "VisualElement", None, &[]),
            field("0/1/1", "NoResults", "No applicants"),
        ];
        assert!(list_with(unrelated.clone(), None).is_err());
        unrelated.push(field("0/1/2", "ResultCount", "0"));
        assert!(list_with(unrelated, None).is_err());
    }
    #[test]
    fn ambiguous_removal_binding_never_dispatches_and_one_removal_proves_zero() {
        for role in ["Preparador", "Coach"] {
            for mode in ["mixed", "duplicate", "changed", "outside", "sole"] {
                let mut reads = 0;
                let mut sent = false;
                let srv = ScriptedServer::start(move |line| {
                    let req: Value = serde_json::from_str(line).unwrap();
                    let reply = match req["op"].as_str().unwrap() {
                        "game_state" => {
                            json!({"is_live_match":false,"open_panels":["JobCentreCard"]})
                        }
                        "ui_find" => {
                            let mut nodes = vec![
                                fake::element(
                                    "0",
                                    Some("JobCentreCard"),
                                    "VisualElement",
                                    None,
                                    &[],
                                ),
                                fake::element(
                                    "0/1",
                                    Some("CurrentAdvertsList"),
                                    "VisualElement",
                                    None,
                                    &[],
                                ),
                                field("0/1/0", "AdvertsCount", if sent { "0" } else { "1" }),
                            ];
                            if !sent {
                                nodes.extend([
                                    fake::element(
                                        "0/1/1",
                                        Some("AdvertRow"),
                                        "VisualElement",
                                        None,
                                        &[],
                                    ),
                                    field("0/1/1/1", "advert-title", role),
                                    fake::element(
                                        "0/1/1/2",
                                        Some("RemoveJobAdvertButton"),
                                        "SIButton",
                                        None,
                                        &[],
                                    ),
                                ]);
                            }
                            let mut result = fake::find(&nodes, &req);
                            if mode == "outside" && req["type"] == "SIButton" {
                                result["matches"][0]["path"] = json!("0/1/10/2");
                            }
                            result
                        }
                        "ui_bindings" => {
                            reads += 1;
                            let event = json!({"event_name":"EventFmxRemoveJobAdvert","event_id":if mode == "changed" && reads > 1 { 2 } else { 1 }});
                            let other = json!({"event_name":"OtherEvent"});
                            let item = json!({"path":req["paths"][0],"events":[event]});
                            match mode {
                                "mixed" => {
                                    json!({"items":[{"path":"0/1/1/2","events":[event,other]}]})
                                }
                                "duplicate" => {
                                    json!({"items":[item,{"path":"0/1/1/2","events":[other]}]})
                                }
                                _ => json!({"items":[item]}),
                            }
                        }
                        "ui_press" => {
                            assert!(!sent);
                            assert_eq!(req["path"], "0/1/1/2");
                            sent = true;
                            json!({})
                        }
                        op => panic!("unexpected dispatch: {op}"),
                    };
                    json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
                });
                let _env = BridgeEnv::set(srv.addr());
                let result = engine::execute(
                    "game_staff_adverts_manage",
                    &json!({"action":"remove","advert":role,"apply":true}),
                );
                let presses = srv
                    .requests()
                    .iter()
                    .filter(|q| q["op"] == "ui_press")
                    .count();
                assert_eq!(presses, usize::from(mode == "sole"), "{role}: {mode}");
                if mode == "sole" {
                    assert_eq!(result.unwrap()["verified"], true);
                } else {
                    assert!(result.is_err());
                }
            }
        }
    }

    #[test]
    fn native_staff_adverts_list_verifies_zero_and_active_club_adverts_and_refuses_mismatches() {
        let vacancy_nodes = || {
            vec![
                fake::element("0", Some("JobCentreCard"), "VisualElement", None, &[]),
                fake::element(
                    "0/0",
                    Some("CellText"),
                    "SIText",
                    Some("Managerial Vacancies"),
                    &["OpenCardButton"],
                ),
                fake::element(
                    "0/1",
                    Some("text"),
                    "SIText",
                    Some("Team"),
                    &["TIFO-TableHeaderTemplate"],
                ),
                fake::element(
                    "0/2",
                    Some("primary-text"),
                    "SIText",
                    Some("ENG"),
                    &["NationLink"],
                ),
                fake::element(
                    "0/3",
                    Some("Position"),
                    "SIText",
                    Some("11th"),
                    &["PositionValid-Switch"],
                ),
            ]
        };
        for (case, payload, expected_ads, expected_total) in [
            (
                "zero_verified",
                json!({
                    "complete": true,
                    "human_club_id": "club:50331973",
                    "human_team_id": "team:402653640",
                    "created_count": 0,
                    "current_count": 13,
                    "observed_rows": 13,
                    "unresolved_rows": 0,
                    "own_adverts": []
                }),
                Some(json!([])),
                Some(0),
            ),
            (
                "one_active_scout",
                json!({
                    "complete": true,
                    "human_club_id": "club:50331973",
                    "human_team_id": "team:402653640",
                    "created_count": 1,
                    "current_count": 14,
                    "observed_rows": 14,
                    "unresolved_rows": 0,
                    "own_adverts": [{"role": "Scout", "team": "Arsenal", "job_type": 14}]
                }),
                Some(json!(["Scout"])),
                Some(1),
            ),
            (
                "count_mismatch_refused",
                json!({
                    "complete": true,
                    "human_club_id": "club:50331973",
                    "created_count": 1,
                    "current_count": 14,
                    "observed_rows": 14,
                    "unresolved_rows": 0,
                    "own_adverts": []
                }),
                None,
                None,
            ),
            (
                "created_gt_current_refused",
                json!({
                    "complete": true,
                    "human_club_id": "club:50331973",
                    "created_count": 2,
                    "current_count": 1,
                    "observed_rows": 1,
                    "unresolved_rows": 0,
                    "own_adverts": [
                        {"role": "Scout", "team": "Arsenal", "job_type": 14},
                        {"role": "Coach", "team": "Arsenal", "job_type": 3}
                    ]
                }),
                None,
                None,
            ),
            (
                "observed_rows_mismatch_refused",
                json!({
                    "complete": true,
                    "human_club_id": "club:50331973",
                    "created_count": 0,
                    "current_count": 14,
                    "observed_rows": 13,
                    "unresolved_rows": 0,
                    "own_adverts": []
                }),
                None,
                None,
            ),
            (
                "empty_role_refused",
                json!({
                    "complete": true,
                    "human_club_id": "club:50331973",
                    "created_count": 1,
                    "current_count": 14,
                    "observed_rows": 14,
                    "unresolved_rows": 0,
                    "own_adverts": [{"role": "   ", "team": "Arsenal", "job_type": 14}]
                }),
                None,
                None,
            ),
            (
                "incomplete_refused",
                json!({
                    "complete": false,
                    "human_club_id": "club:50331973",
                    "created_count": 0,
                    "current_count": 300,
                    "observed_rows": 300,
                    "unresolved_rows": 0,
                    "own_adverts": []
                }),
                None,
                None,
            ),
            (
                "unresolved_rows_refused",
                json!({
                    "complete": true,
                    "human_club_id": "club:50331973",
                    "created_count": 0,
                    "current_count": 14,
                    "observed_rows": 14,
                    "unresolved_rows": 1,
                    "own_adverts": []
                }),
                None,
                None,
            ),
            (
                "missing_club_owner_refused",
                json!({
                    "complete": true,
                    "human_club_id": null,
                    "created_count": 0,
                    "current_count": 14,
                    "observed_rows": 14,
                    "unresolved_rows": 0,
                    "own_adverts": []
                }),
                None,
                None,
            ),
        ] {
            let nodes = vacancy_nodes();
            let payload = payload.clone();
            let srv = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let reply = match req["op"].as_str().unwrap() {
                    "game_state" => {
                        json!({"is_live_match": false, "open_panels": ["RecruitmentScreen", "JobCentreCard"]})
                    }
                    "ui_find" => fake::find(&nodes, &req),
                    "ui_bindings" => json!({"items": []}),
                    "staff_adverts_list" => payload.clone(),
                    op => panic!("{case}: unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": reply}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let got = engine::execute("game_staff_adverts_manage", &json!({}));
            match (expected_ads, expected_total) {
                (Some(ads), Some(total)) => {
                    let val = got.expect(case);
                    crate::tools::assert_reply_declared("game_staff_adverts_manage", &val);
                    assert_eq!(val["adverts"], ads, "{case}");
                    assert_eq!(val["total"], total, "{case}");
                    assert_eq!(val["verified"], true, "{case}");
                    assert_eq!(val["scope"], "native_job_centre", "{case}");
                    assert_eq!(val["summary"]["owner_verified"], true, "{case}");
                }
                _ => assert!(got.is_err(), "{case} should fail closed"),
            }
        }

        // Mid-call GenericModalDialog and JobCentreCard lineage change must both fail closed.
        for mode in ["modal_mid_call", "lineage_changed_mid_call"] {
            let after_native = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = after_native.clone();
            let base_nodes = vacancy_nodes();
            let moved_nodes = vec![fake::element(
                "9/0",
                Some("JobCentreCard"),
                "VisualElement",
                None,
                &[],
            )];
            let srv = ScriptedServer::start(move |line| {
                let req: Value = serde_json::from_str(line).unwrap();
                let changed = flag.load(std::sync::atomic::Ordering::SeqCst);
                let reply = match req["op"].as_str().unwrap() {
                    "game_state" => {
                        let panels = if mode == "modal_mid_call" && changed {
                            json!(["RecruitmentScreen", "JobCentreCard", "GenericModalDialog"])
                        } else {
                            json!(["RecruitmentScreen", "JobCentreCard"])
                        };
                        json!({"is_live_match": false, "open_panels": panels})
                    }
                    "ui_find" => {
                        if mode == "lineage_changed_mid_call" && changed {
                            fake::find(&moved_nodes, &req)
                        } else {
                            fake::find(&base_nodes, &req)
                        }
                    }
                    "ui_bindings" => json!({"items": []}),
                    "staff_adverts_list" => {
                        flag.store(true, std::sync::atomic::Ordering::SeqCst);
                        json!({
                            "complete": true,
                            "human_club_id": "club:50331973",
                            "created_count": 0,
                            "current_count": 13,
                            "observed_rows": 13,
                            "unresolved_rows": 0,
                            "own_adverts": []
                        })
                    }
                    op => panic!("{mode}: unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": reply}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let got = engine::execute("game_staff_adverts_manage", &json!({}));
            assert!(got.is_err(), "{mode} must fail closed");
        }
    }
}
