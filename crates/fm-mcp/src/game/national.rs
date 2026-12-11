//! The national manager's rendered player rows, not a club's Internationals report.
use super::{bridge, recruitment::first_link, ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Pool,
    Squad,
}

impl View {
    fn screen(self) -> &'static str {
        match self {
            Self::Pool => "NationalPoolScreen",
            Self::Squad => "InternationalSquadScreen",
        }
    }
    fn table(self) -> &'static str {
        match self {
            Self::Pool => "table",
            Self::Squad => "playertable",
        }
    }
    fn template(self) -> &'static str {
        match self {
            Self::Pool => "player-name-nation-shortlisted-button-template",
            Self::Squad => "player-name-button-template",
        }
    }
    fn legacy(self) -> &'static [&'static str] {
        match self {
            Self::Pool => &[
                "NationalPoolTool",
                "NationalPoolReport",
                "NationalPoolTable",
            ],
            Self::Squad => &[
                "NationalSquadTool",
                "NationalTeamSquadReport",
                "NationalSquadTable",
            ],
        }
    }
    fn table_context(self, el: &ui::Element) -> bool {
        match self {
            Self::Pool => {
                el.under("ListViewFrame")
                    || el.under("NationalTeam")
                    || el.under("VisualElement-NationalTeam")
            }
            Self::Squad => el.under("FirstTeamOverview"),
        }
    }
    fn other(self) -> Self {
        if self == Self::Pool {
            Self::Squad
        } else {
            Self::Pool
        }
    }
}
struct Table {
    root: ui::Element,
    real: bool,
}
fn table(view: View) -> R<Table> {
    table_on(view, &ui::open_panels()?)
}
fn table_on(view: View, open: &[String]) -> R<Table> {
    if open.iter().any(|p| p == view.screen()) {
        if open.iter().any(|p| p == view.other().screen()) {
            return Err(unavailable(
                "both national screens are open; close the background screen",
            ));
        }
        // open_panels names the screen; it need not be an element.name in the UI tree.
        let matches = visible(json!({"type":"StreamedTable","name":view.table()}))?
            .into_iter()
            .filter(|e| view.table_context(e))
            .collect();
        return Ok(Table {
            root: unique(matches, "national screen's rendered player table")?,
            real: true,
        });
    }
    if open.iter().any(|p| p == view.other().screen()) {
        return Err(unavailable(format!("open {} first", view.screen())));
    }
    Ok(Table {
        root: panel(view.legacy())?,
        real: false,
    })
}
fn rows(t: &Table, view: View) -> R<Vec<(String, ui::Element)>> {
    // Asking for all SIText often hits the bridge limit before the last player. Restrict the
    // traversal at source and never require an invented PlayerRow around column-major tables.
    let nodes = if t.real {
        visible(json!({"under":t.root.path,"type":"SIText","name":"primary-text"}))?
    } else {
        texts(&t.root)?
    };
    let mut out = Vec::new();
    for e in nodes.into_iter().filter(|e| {
        t.root.contains(e)
            && !["NationLink", "ClubLink", "column-headers"]
                .iter()
                .any(|x| e.under(x))
            && e.text.as_deref().is_some_and(|s| first_link(s).is_some())
            && if t.real {
                e.under(view.template())
            } else {
                e.name.as_deref() == Some("primary-text")
                    || e.under("PersonLink")
                    || e.under("PlayerLink")
            }
    }) {
        if let Some(name) = ui::plain(&e) {
            out.push((name, e));
        }
    }
    if out.is_empty() && named(&t.root, &["EmptyState", "NoResults"])?.is_empty() {
        return Err(unavailable(
            "national table is visible, but has no bound player cells or explicit empty state",
        ));
    }
    Ok(out)
}
fn selected(cells: NamedCells, player: &str) -> R<ui::Element> {
    unique(
        cells
            .into_iter()
            .filter(|(n, _)| n == player)
            .map(|(_, e)| e)
            .collect(),
        "player (exact visible name)",
    )
}
// A bound national list can live beneath a different subtab/table name. Use evidence from
// BOTH sides: a national owner plus rendered, linked player-name cells in its own list. The
// active screen alone does not establish ownership (other UIDocuments can still be shown).
const POOL_OWNERS: &[&str] = &[
    "VisualElement-NationalTeam",
    "NationalTeam",
    "NationalPoolTool",
    "NationalPoolTable",
    "NationalPoolScreen",
    "NationalShortlistTool",
];

type NamedCells = Vec<(String, ui::Element)>;

fn pool_list_cells(root: &ui::Element, shortlist: bool) -> R<NamedCells> {
    let templates = [View::Pool.template(), View::Squad.template()];
    let templates = if shortlist {
        &templates[..]
    } else {
        &templates[..1]
    };
    let excluded = |el: &ui::Element| {
        ["NationLink", "ClubLink", "column-headers"]
            .iter()
            .any(|id| el.under(id))
    };
    // Ask for one bounded set per list, not one bridge round trip per player. Paths prove
    // ownership even when the bridge's short ancestor-name window ends before the template.
    let markers = named(root, templates)?
        .into_iter()
        .filter(|m| !excluded(m))
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    let mut bound = std::collections::HashSet::new();
    for cell in visible(json!({"under":root.path,"type":"SIText","name":"primary-text"}))? {
        if !root.contains(&cell)
            || excluded(&cell)
            || !cell
                .text
                .as_deref()
                .is_some_and(|s| first_link(s).is_some())
        {
            continue;
        }
        let mut parents = markers.iter().filter(|m| m.contains(&cell));
        if let Some(marker) = parents.next() {
            if parents.next().is_some() || !bound.insert(marker.path.as_str()) {
                return Err(unavailable(
                    "a national player-name template has ambiguous linked names",
                ));
            }
        } else if !templates.iter().any(|id| cell.under(id)) {
            continue;
        }
        if let Some(name) = ui::plain(&cell) {
            out.push((name, cell));
        }
    }
    Ok(out)
}

fn rendered_pool() -> R<(NamedCells, &'static str)> {
    let mut owners = vec![];
    for &id in POOL_OWNERS {
        owners.extend(visible(json!({"name":id}))?);
    }
    let mut candidates = Vec::new();
    for kind in [
        "StreamedTable",
        "ListView",
        "MultiColumnListView",
        "SIScrollView",
        "ScrollView",
    ] {
        candidates.extend(visible(json!({"type":kind}))?);
    }
    for name in [
        "ListViewFrame",
        "BindableSwitchElement_ListView",
        "NationalPoolTable",
    ] {
        candidates.extend(visible(json!({"name":name}))?);
    }
    candidates.sort_by(|a, b| {
        b.path
            .len()
            .cmp(&a.path.len())
            .then_with(|| a.path.cmp(&b.path))
    });
    candidates.dedup_by(|a, b| a.path == b.path);
    let mut hits: Vec<(ui::Element, NamedCells, &'static str)> = vec![];
    for candidate in candidates {
        let owned_by = |id: &str| {
            candidate.name.as_deref() == Some(id)
                || candidate.under(id)
                || owners
                    .iter()
                    .any(|o| o.name.as_deref() == Some(id) && o.contains(&candidate))
        };
        let national = POOL_OWNERS.iter().any(|id| owned_by(id));
        let shortlist = owned_by("NationalShortlistTool");
        if !national {
            continue;
        }
        // A wrapper is not a second list. Only independently qualified innermost lists count.
        if hits.iter().any(|(child, ..)| candidate.contains(child)) {
            continue;
        }
        let cells = pool_list_cells(&candidate, shortlist)?;
        let canonical_empty = candidate.name.as_deref() == Some("NationalPoolTable")
            || (candidate.name.as_deref() == Some("table")
                && ["VisualElement-NationalTeam", "NationalTeam"]
                    .iter()
                    .any(|id| owned_by(id))
                && candidate.under("ListViewFrame"));
        let explicit_empty = cells.is_empty()
            && canonical_empty
            && !named(&candidate, &["EmptyState", "NoResults"])?.is_empty();
        if !cells.is_empty() || explicit_empty {
            hits.push((
                candidate,
                cells,
                if shortlist {
                    "national_shortlist"
                } else {
                    "national_player_list"
                },
            ));
        }
    }
    if hits.is_empty() {
        return Err(unavailable(
            "NationalPoolScreen has no identifiable rendered national player list on this subtab. Show its player list, not a scout report or dashboard tile. No players or empty result were inferred.",
        ));
    }
    let (_, cells, source) = unique(hits, "bound national player list on the current subtab")?;
    Ok((cells, source))
}

struct NationalList {
    cells: NamedCells,
    panel: Option<String>,
    source: &'static str,
    on_screen: bool,
}

// Reads and squad actions must resolve the same active list (including National Shortlist).
fn national_list(view: View) -> R<NationalList> {
    let open = ui::open_panels()?;
    if view == View::Pool && open.iter().any(|p| p == view.screen()) {
        if open.iter().any(|p| p == view.other().screen()) {
            return Err(unavailable(
                "both national screens are open; close the background screen",
            ));
        }
        let (cells, source) = rendered_pool()?;
        return Ok(NationalList {
            cells,
            panel: Some(view.screen().to_owned()),
            source,
            on_screen: true,
        });
    }
    let t = table_on(view, &open)?;
    Ok(NationalList {
        cells: rows(&t, view)?,
        panel: if t.real {
            Some(view.screen().to_owned())
        } else {
            t.root.name
        },
        source: "rendered_player_list",
        on_screen: t.real,
    })
}

pub(crate) fn pool(v: &Value) -> ToolResult {
    let view = if v["view"] == "squad" {
        View::Squad
    } else {
        View::Pool
    };
    let list = national_list(view)?;
    let players = list
        .cells
        .into_iter()
        .map(|(name, _)| json!({"name":name}))
        .collect::<Vec<_>>();
    Ok(
        json!({"view":if view==View::Squad{"squad"}else{"pool"},"count":players.len(),"players":players,
            "scope":"visible_rows","list_source":list.source,"panel":list.panel}),
    )
}

const CALL: &[&str] = &["EventFmxCallUpToNationalSquad", "EventFmxCallUpPlayer"];
const REMOVE: &[&str] = &[
    "EventFmxRemoveFromNationalSquad",
    "EventFmxWithdrawNationalCallUp",
];

fn legacy_actions(row: &ui::Element, call: bool) -> R<Vec<ui::Element>> {
    if call {
        controls(row, CALL, &["CallUpToNationalSquadButton"])
    } else {
        controls(row, REMOVE, &["RemoveFromNationalSquadButton"])
    }
}
fn legacy_manage(view: View, player: &str, call: bool) -> R<()> {
    let get = || {
        let t = table(view)?;
        if t.real {
            return Err(unavailable("national screen changed before dispatch"));
        }
        let row = row_for(&t.root, &selected(rows(&t, view)?, player)?)?;
        if !legacy_actions(&row, !call)?.is_empty() {
            return Err(unavailable("membership is ambiguous"));
        }
        unique(legacy_actions(&row, call)?, "legacy player-row action")
    };
    checked_click(get)?;
    verified("national squad", || {
        for dest in [View::Squad, View::Pool] {
            if let Some(root) = maybe_panel(dest.legacy())? {
                let t = Table { root, real: false };
                let xs = rows(&t, dest)?
                    .into_iter()
                    .filter(|(name, _)| name == player)
                    .collect::<Vec<_>>();
                if xs.len() > 1 {
                    return Err(unavailable("duplicate player after dispatch"));
                }
                if let Some((_, cell)) = xs.first()
                    && ((call && dest == View::Squad)
                        || legacy_actions(&row_for(&t.root, cell)?, !call)?.len() == 1)
                {
                    return Ok(Some(()));
                }
            }
        }
        Ok(None)
    })
}

// #261 recorded the player Actions menu, not a row button or an EventFmxDoAction payload.
// Use the game's own entry interaction, never synthesize the mutation or a record.
fn open_profile(view: View, player: &str, list: NationalList) -> R<()> {
    if ui::panel_open("PlayerReport")? || !menus()?.is_empty() {
        return Err(unavailable(
            "close the open player report or actions menu before selecting a national row",
        ));
    }
    let a = selected(list.cells, player)?;
    let fresh = national_list(view)?;
    if !fresh.on_screen || list.source != fresh.source {
        return Err(unavailable("national screen or list changed"));
    }
    let b = selected(fresh.cells, player)?;
    if a != b || !b.enabled {
        return Err(unavailable("national row was disabled or recycled"));
    }
    let raw = b.text.as_deref().unwrap_or_default();
    let link = first_link(raw)
        .filter(|_| raw.matches("<link=").count() == 1)
        .ok_or_else(|| unavailable("ambiguous name link"))?;
    bridge::ui_follow_link(&b.path, Some(raw), link)?;
    // Opening this report only navigates. The toolbar can show initials; the full identity
    // for a squad mutation is proved separately by the player Actions menu title.
    ui::wait_for(
        "national player",
        "the selected row opening a player report",
        || Ok(ui::panel_open("PlayerReport")?.then_some(())),
    )
}
struct Entry {
    label: String,
    row: ui::Element,
    text: ui::Element,
}
fn entries(host: &ui::Element, depth: usize) -> R<Vec<Entry>> {
    if host.children <= depth {
        return Ok(Vec::new());
    }
    let mut out = vec![];
    for row in visible(json!({"under":format!("{}/{depth}",host.path),"type":"EntryElement"}))? {
        let mut labels = texts(&row)?.into_iter().filter(|e| {
            row.contains(e) && e.name.as_deref() != Some("TooltipLabel") && ui::plain(e).is_some()
        });
        if let (Some(text), None) = (labels.next(), labels.next()) {
            out.push(Entry {
                label: ui::plain(&text).unwrap(),
                row,
                text,
            });
        }
    }
    Ok(out)
}
fn menus() -> R<Vec<ui::Element>> {
    let mut out = vec![];
    for h in visible(json!({"name":"FloatingElement"}))? {
        if !entries(&h, 0)?.is_empty() {
            out.push(h)
        }
    }
    Ok(out)
}
fn named_menu(player: &str) -> R<ui::Element> {
    if !ui::panel_open("PlayerReport")? || ui::panel_open(super::club::MODAL_DIALOG)? {
        return Err(unavailable("expected the player report without a dialog"));
    }
    let host = unique(menus()?, "open player actions menu")?;
    let top = entries(&host, 0)?;
    if top.first().is_none_or(|e| e.label != player)
        || top.iter().filter(|e| e.label == player).count() != 1
    {
        return Err(unavailable(
            "the Actions menu title does not identify the selected player",
        ));
    }
    Ok(host)
}
fn show_national_menu(player: &str) -> R<()> {
    if !ui::panel_open("PlayerReport")? || ui::panel_open(super::club::MODAL_DIALOG)? {
        return Err(unavailable(
            "expected the player's report without a confirmation dialog",
        ));
    }
    if menus()?.is_empty() {
        let frame = panel(&["FrameActions"])?;
        let action = unique(
            texts(&frame)?
                .into_iter()
                .filter(|e| e.enabled && frame.contains(e))
                .collect(),
            "profile actions button",
        )?;
        bridge::ui_press(&action.path, action.text.as_deref(), false)?;
        ui::wait_for("national menu", "the player's Actions menu", || {
            Ok((!menus()?.is_empty()).then_some(()))
        })?;
    }
    let h = named_menu(player)?;
    let folder = unique(
        entries(&h, 0)?
            .into_iter()
            .filter(|e| {
                e.row.enabled
                    && super::labels::is_label(
                        &e.label,
                        &[
                            "National Team",
                            "Seleção Nacional",
                            "Selecção Nacional",
                            "Seleção",
                            "Selecção",
                            "Equipa Nacional",
                        ],
                    )
            })
            .collect(),
        "National Team folder",
    )?;
    // A pre-opened second level could belong to another folder. The caller starts with a
    // closed menu; never reuse a different submenu on a mutation.
    if h.children > 1 {
        return Err(unavailable("another Actions submenu is already open"));
    }
    bridge::ui_hover(&folder.row.path, None)?;
    ui::wait_for("national menu", "National Team actions after hover", || {
        Ok((!entries(&named_menu(player)?, 1)?.is_empty()).then_some(()))
    })
}
/// The game interpolates the nation in the action label. Match the entire senior squad
/// operation; do not confuse shortlists, squad planners or youth call-ups with senior selection.
fn squad_label(label: &str) -> Option<(bool, String)> {
    let label = super::labels::norm(label);
    for (call, prefix, suffix) in [
        (true, "call up to ", " squad"),
        (false, "remove from ", " squad"),
        (true, "convocar para a seleção de ", ""),
        (true, "convocar para a selecção de ", ""),
        (true, "convocar para a seleção nacional de ", ""),
        (true, "convocar para a selecção nacional de ", ""),
        (false, "retirar da seleção de ", ""),
        (false, "retirar da selecção de ", ""),
        (false, "retirar da seleção nacional de ", ""),
        (false, "retirar da selecção nacional de ", ""),
    ] {
        let Some(nation) = label
            .strip_prefix(prefix)
            .and_then(|s| s.strip_suffix(suffix))
        else {
            continue;
        };
        if !nation.is_empty()
            && nation.len() <= 100
            && nation
                .chars()
                .all(|c| c.is_alphabetic() || " -.’'".contains(c))
            && !nation.split([' ', '-']).any(|w| {
                matches!(
                    w,
                    "b" | "u"
                        | "sub"
                        | "youth"
                        | "olympic"
                        | "olímpica"
                        | "national"
                        | "shortlist"
                        | "planner"
                        | "reserve"
                        | "reserves"
                )
            })
        {
            return Some((call, nation.to_owned()));
        }
    }
    None
}
// PT can describe the senior squad as an equipa, plantel or seleção. For these
// aliases the country is *not* inferred from a free-form suffix: require the visible
// name inside ManagingNationButtons/NationButton and match the entire destination.
fn portuguese_senior_action(label: &str, nation: &str) -> Option<bool> {
    let label = super::labels::norm(label);
    let nation = super::labels::norm(nation);
    if nation.is_empty() {
        return None;
    }
    // FM 27.2 PT (#306): whole senior call-up action, not the shortlist entry
    // beside it. The caller supplies the name from the manager's own NationButton.
    if label.strip_prefix("chamar ao plantel de ") == Some(nation.as_str()) {
        return Some(true);
    }
    let (call, dest) = [
        (true, "convocar para "),
        (true, "chamar para "),
        (false, "retirar "),
        (false, "remover "),
        (false, "dispensar "),
    ]
    .into_iter()
    .find_map(|(call, verb)| Some((call, label.strip_prefix(verb)?)))?;
    if call && dest == nation {
        return Some(true);
    }
    // Require word boundaries, not a trailing substring (e.g. Guiné vs. Guiné-Bissau).
    let noun_and_prep = dest.strip_suffix(&nation)?.strip_suffix(' ')?;
    let (noun, prep) = noun_and_prep.rsplit_once(' ')?;
    if !matches!(prep, "de" | "do" | "da" | "dos" | "das") {
        return None;
    }
    [
        ("a equipa", "da equipa"),
        ("a equipa nacional", "da equipa nacional"),
        ("a seleção", "da seleção"),
        ("a selecção", "da selecção"),
        ("a seleção nacional", "da seleção nacional"),
        ("a selecção nacional", "da selecção nacional"),
        ("o plantel", "do plantel"),
        ("a convocatória", "da convocatória"),
    ]
    .into_iter()
    .any(|(to, from)| noun == if call { to } else { from })
    .then_some(call)
}

fn leaf(player: &str, call: bool) -> R<(String, ui::Element)> {
    let h = named_menu(player)?;
    if h.children != 2 {
        return Err(unavailable("expected the National Team menu only"));
    }
    let mut xs = vec![];
    let entries = entries(&h, 1)?;
    let country = std::cell::OnceCell::new();
    for entry in &entries {
        if !entry.row.enabled || !entry.text.enabled {
            continue;
        }
        let label = super::labels::norm(&entry.label);
        let action = squad_label(&label).or_else(|| {
            if !["convocar ", "chamar ", "retirar ", "remover ", "dispensar "]
                .iter()
                .any(|v| label.starts_with(v))
            {
                return None;
            }
            let name = country
                .get_or_init(super::match_day::managed_nation_name)
                .as_ref()?;
            Some((
                portuguese_senior_action(&label, name)?,
                super::labels::norm(name),
            ))
        });
        if let Some((d, nation)) = action {
            if d != call {
                return Err(unavailable(
                    "the opposite national squad action is available",
                ));
            }
            xs.push((nation, entry.text.clone()));
        }
    }
    if xs.is_empty() {
        let labels: Vec<String> = entries
            .iter()
            .take(12)
            .map(|e| e.label.chars().take(80).collect())
            .collect();
        return Err(unavailable(format!(
            "no exact enabled senior squad action for the player and nation; National Team menu: {labels:?}"
        )));
    }
    unique(xs, "enabled senior national squad action for one nation")
}
// A Yes button alone is not consent. Bind this optional second dispatch to the senior
// call-up that FM just reported handling, the same full player and the same nation.
fn callup_confirmation(player: &str, nation: &str, action: &str) -> R<ui::Element> {
    use super::labels::norm;
    let modal = super::club::MODAL_DIALOG;
    if !ui::panel_open(modal)? {
        return Err(unavailable("call-up confirmation is no longer open"));
    }
    let root = unique(visible(json!({"name":modal}))?, "active call-up dialog")?;
    let field = |key| -> R<String> {
        let field = unique(
            visible(json!({"under":root.path,"type":"SIText","name":key}))?,
            key,
        )?;
        ui::plain(&field)
            .filter(|_| root.contains(&field))
            .ok_or_else(|| unavailable("missing call-up dialog text"))
    };
    let title = norm(&field("dialog-title")?);
    let question = norm(&field("dialog-description")?);
    let player = norm(player);
    if title != norm(action)
        || !(squad_label(&title) == Some((true, nation.to_owned()))
            || portuguese_senior_action(&title, nation) == Some(true))
    {
        return Err(unavailable(
            "not the dispatched senior national call-up dialog",
        ));
    }
    let (yes, no) = if title.starts_with("call up to ")
        && question == format!("do you want to call up {player} to the {nation} squad?")
    {
        ("yes", "no")
    } else if portuguese_senior_action(&title, nation) == Some(true)
        && ["pretende", "deseja", "quer"].iter().any(|verb| {
            question
                .strip_prefix(&format!("{verb} convocar {player} "))
                .and_then(|q| q.strip_suffix('?'))
                .is_some_and(|dest| {
                    portuguese_senior_action(&format!("convocar {dest}"), nation) == Some(true)
                })
        })
    {
        ("sim", "não")
    } else {
        return Err(unavailable(
            "unexpected player, nation or question in call-up dialog",
        ));
    };
    let choice = |name, expected: &str| -> R<ui::Element> {
        let b = unique(
            visible(json!({"under":root.path,"type":"SIButton","name":name}))?,
            name,
        )?;
        if !root.contains(&b) || !b.enabled {
            return Err(unavailable(
                "call-up dialog button is disabled or unrelated",
            ));
        }
        let mut captions = texts(&b)?
            .iter()
            .filter(|t| b.contains(t))
            .filter_map(ui::plain)
            .chain(ui::plain(&b))
            .map(|s| norm(&s))
            .collect::<Vec<_>>();
        captions.sort();
        captions.dedup();
        if captions != [expected] {
            return Err(unavailable("unexpected call-up dialog button label"));
        }
        Ok(b)
    };
    choice("buttons-button-secondary-default", no)?;
    choice("buttons-button-primary-default", yes)
}
fn real_manage(view: View, player: &str, call: bool, list: NationalList) -> R<()> {
    open_profile(view, player, list)?;
    show_national_menu(player)?;
    let (nation, button) = leaf(player, call)?;
    if leaf(player, call)? != (nation.clone(), button.clone()) {
        return Err(unavailable("player action changed before dispatch"));
    }
    let action = ui::plain(&button).ok_or_else(|| unavailable("missing national action label"))?;
    let response = bridge::ui_press(&button.path, button.text.as_deref(), false)?;
    if response["via"] != "MenuEntry.HandleInteraction" {
        return Err(ui::not_confirmed(
            "national squad",
            "the menu did not report running this action; inspect before retrying",
        ));
    }
    // Never treat a disappeared row as proof, or blindly accept a subsequent question. Refresh
    // the same player's visible menu once when FM closes it and require the inverse for the
    // same country. An unknown dialog or delayed state is explicitly unconfirmed.
    let mut opened = false;
    let mut confirmed = false;
    verified("national squad", || {
        if ui::panel_open(super::club::MODAL_DIALOG)? {
            if call && !confirmed {
                checked_click(|| callup_confirmation(player, &nation, &action))?;
                confirmed = true;
                opened = false;
            }
            // Never press again on a lingering/replaced dialog. Closing it is not read-back.
            return Ok(None);
        }
        if !ui::panel_open("PlayerReport")? {
            return Ok(None);
        }
        let hosts = menus()?;
        if (hosts.is_empty() || (hosts.len() == 1 && hosts[0].children == 1)) && !opened {
            opened = true;
            show_national_menu(player)?;
        }
        Ok(leaf(player, !call)
            .ok()
            .filter(|(other, _)| *other == nation)
            .map(|_| ()))
    })
}
pub(crate) fn manage(v: &Value) -> ToolResult {
    let player = required(v, "player")?;
    let (view, call) = match required(v, "action")? {
        "call_up" => (View::Pool, true),
        "remove" => (View::Squad, false),
        _ => return Err(unavailable("unknown squad action")),
    };
    let list = national_list(view)?;
    if list.on_screen {
        real_manage(view, player, call, list)?
    } else {
        legacy_manage(view, player, call)?
    }
    Ok(json!({"player":player,"action":v["action"],"verified":true}))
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
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    fn cell(path: &str, name: &str, ancestors: &[&str]) -> Value {
        fake::element(
            path,
            Some("primary-text"),
            "SIText",
            Some(&format!(
                "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">{name}</style></link></color>"
            )),
            ancestors,
        )
    }
    fn fixture(view: View, player: &str) -> Vec<Value> {
        let chain: &[&str] = if view == View::Pool {
            &[
                "NationalTeam",
                "IsClub",
                "main-container",
                "main-block-container",
                "BindableSwitchElement_ListView",
                "ListViewFrame",
            ]
        } else {
            &["FirstTeamOverview"]
        };
        let mut hidden = cell("0/table/4", "Hidden", &[view.template()]);
        hidden["shown"] = json!(false);
        vec![
            fake::element("0/table", Some(view.table()), "StreamedTable", None, chain),
            cell("0/table/0", player, &[view.template()]),
            cell("0/table/1", "Portugal", &["NationLink", view.template()]),
            cell("0/table/2", "Header", &["column-headers", view.template()]),
            cell("0/table/3", "Other tab", &[view.other().template()]),
            hidden,
            fake::element(
                "9/table",
                Some(view.table()),
                "StreamedTable",
                None,
                &["ClubInternationals"],
            ),
            cell("9/table/0", "Off screen", &[view.template()]),
        ]
    }
    fn srv(mut f: impl FnMut(&Value) -> Value + Send + 'static) -> ScriptedServer {
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            json!({"id":id_of(line),"ok":true,"result":f(&q)}).to_string()
        })
    }
    #[test]
    fn real_national_screens_read_scoped_names_without_inline_rows_in_pt_and_en() {
        for (view, player) in [
            (View::Pool, "Mateus Mané"),
            (View::Pool, "Geovany Quenda"),
            (View::Squad, "Diogo Costa"),
            (View::Squad, "Ben White"),
        ] {
            let server = srv(move |q| match q["op"].as_str().unwrap() {
                "game_state" => {
                    json!({"is_live_match":false,"open_panels":[view.screen(),"OverviewTitleBar"]})
                }
                "ui_find" => fake::find(&fixture(view, player), q),
                x => panic!("{x}"),
            });
            let _env = BridgeEnv::set(server.addr());
            let key = if view == View::Pool { "pool" } else { "squad" };
            let got = engine::execute("game_national_pool_read", &json!({"view":key})).unwrap();
            assert_eq!(got["players"], json!([{"name":player}]));
            assert_eq!(got["panel"], view.screen());
            assert!(server.requests().iter().all(|r| r["op"] != "ui_press"));
        }
    }
    #[test]
    fn pool_subtabs_discover_a_renamed_or_deep_list_only_under_its_national_owner() {
        for (subtab, owner, kind, kind_name, template, player) in [
            (
                "Overview",
                "VisualElement-NationalTeam",
                "VisualElement",
                "ListViewFrame",
                View::Pool.template(),
                "Mateus Mané",
            ),
            (
                "Relatórios de observação",
                "NationalPoolScreen",
                "SIScrollView",
                "renamed",
                View::Pool.template(),
                "João Silva",
            ),
            (
                "National Shortlist",
                "NationalShortlistTool",
                "ListView",
                "list",
                View::Squad.template(),
                "Ben White",
            ),
        ] {
            let server = srv(move |q| match q["op"].as_str().unwrap() {
                "game_state" => {
                    json!({"open_panels":[View::Pool.screen(),subtab],"is_live_match":false})
                }
                "ui_find" => {
                    let mut hidden = cell("0/p/list/hidden/name", "Hidden", &[template]);
                    hidden["shown"] = false.into();
                    fake::find(
                        &[
                            fake::element("0/p", Some(owner), "VisualElement", None, &[]),
                            // No name=table and no national owner in the truncated ancestors.
                            fake::element(
                                "0/p/list",
                                Some(kind_name),
                                kind,
                                None,
                                &["Clip", "View"],
                            ),
                            fake::element(
                                "0/p/list/row",
                                Some(template),
                                "TemplateContainer",
                                None,
                                &["View"],
                            ),
                            cell(
                                "0/p/list/row/name",
                                player,
                                &["BindingExpect", "TemplateContainer"],
                            ), // deep
                            cell("0/p/list/row/nation", "Portugal", &["NationLink"]),
                            hidden,
                            fake::element(
                                "9/list",
                                Some("table"),
                                "StreamedTable",
                                None,
                                &["ListViewFrame"],
                            ),
                            cell("9/list/0", "Other tab", &[template]),
                        ],
                        q,
                    )
                }
                x => panic!("unexpected {x}"),
            });
            let _env = BridgeEnv::set(server.addr());
            let got = pool(&json!({"view":"pool"})).unwrap();
            assert_eq!(got["players"], json!([{"name":player}]));
            assert_eq!(
                got["list_source"],
                if owner == "NationalShortlistTool" {
                    "national_shortlist"
                } else {
                    "national_player_list"
                }
            );
            assert_eq!(got["scope"], "visible_rows");
            assert!(server.requests().iter().all(|q| q["op"] != "ui_press"));
        }
    }

    #[test]
    fn unrelated_report_empty_placeholder_unbound_and_competing_lists_do_not_read_as_the_pool() {
        for case in ["generic", "empty", "unbound", "two", "valid_empty"] {
            let server = srv(move |q| match q["op"].as_str().unwrap() {
                "game_state" => json!({"open_panels":[View::Pool.screen()]}),
                "ui_find" => {
                    let canonical = case == "valid_empty";
                    let mut xs = vec![
                        fake::element(
                            "0/root",
                            Some(if canonical {
                                "NationalTeam"
                            } else {
                                "NationalPoolScreen"
                            }),
                            "VisualElement",
                            None,
                            &[],
                        ),
                        fake::element(
                            "0/root/list",
                            Some("table"),
                            "StreamedTable",
                            None,
                            if canonical { &["ListViewFrame"] } else { &[] },
                        ),
                    ];
                    match case {
                        "generic" => xs.push(cell(
                            "0/root/list/1",
                            "Player from unrelated scout report",
                            &[View::Squad.template()],
                        )),
                        "two" => xs.extend([
                            cell("0/root/list/1", "A", &[View::Pool.template()]),
                            fake::element("0/root/another", Some("renamed"), "ListView", None, &[]),
                            cell("0/root/another/2", "B", &[View::Pool.template()]),
                        ]),
                        "unbound" => xs.push(fake::element(
                            "0/root/list/1",
                            Some("primary-text"),
                            "SIText",
                            Some("João"),
                            &[View::Pool.template()],
                        )),
                        _ => xs.push(fake::element(
                            "0/root/list/empty",
                            Some("NoResults"),
                            "VisualElement",
                            None,
                            &[],
                        )),
                    }
                    fake::find(&xs, q)
                }
                x => panic!("unexpected {x}"),
            });
            let _env = BridgeEnv::set(server.addr());
            let result = pool(&json!({"view":"pool"}));
            if case == "valid_empty" {
                assert_eq!(result.unwrap()["count"], 0)
            } else {
                assert!(result.is_err(), "{case}")
            }
        }
    }

    #[test]
    fn wrong_view_and_duplicate_names_do_not_open_any_player() {
        for duplicate in [true, false] {
            let server = srv(move |q| match q["op"].as_str().unwrap() {
                "game_state" => {
                    json!({"is_live_match":false,"open_panels":[if duplicate {View::Pool.screen()}else{View::Squad.screen()}]})
                }
                "ui_find" => {
                    let mut xs = fixture(View::Pool, "João Silva");
                    xs.push(cell("0/table/5", "João Silva", &[View::Pool.template()]));
                    fake::find(&xs, q)
                }
                x => panic!("unexpected {x}"),
            });
            let _env = BridgeEnv::set(server.addr());
            let err = engine::execute(
                "game_national_squad_manage",
                &json!({"player":"João Silva","action":"call_up","apply":true}),
            )
            .unwrap_err();
            assert!(
                err.message.contains(if duplicate {
                    "found 2"
                } else {
                    "open NationalPoolScreen"
                }),
                "{err}"
            );
            assert!(server.requests().iter().all(|r| r["op"] != "ui_press"));
        }
    }

    #[test]
    fn action_labels_reject_planner_shortlist_youth_and_non_exact_matches() {
        for label in [
            "National Report",
            "Remove from National Shortlist",
            "Add To National Squad Planner",
            "Call Up To Portugal U21 Squad",
            "Remove From Portugal B Squad",
            "Call Up To Portugal Squad Later",
            "Convocar para a seleção de Portugal Sub-21",
        ] {
            assert_eq!(squad_label(label), None, "{label}");
        }
        assert_eq!(
            squad_label("Call Up To Portugal Squad"),
            Some((true, "portugal".into()))
        );
        assert_eq!(
            squad_label("Remove From Portugal Squad"),
            Some((false, "portugal".into()))
        );
    }

    #[test]
    fn portuguese_senior_aliases_match_only_the_full_action_and_independently_named_country() {
        for label in [
            "Convocar para Portugal",
            "Convocar para a equipa de Portugal",
            "Convocar para o plantel de Portugal",
            "Chamar ao Plantel de Portugal",
        ] {
            assert_eq!(portuguese_senior_action(label, "Portugal"), Some(true));
        }
        assert_eq!(
            portuguese_senior_action("Dispensar do plantel do Brasil", "Brasil"),
            Some(false)
        );
        for label in [
            "Convocar",
            "Chamar ao Plantel de Portugal Sub-21",
            "Chamar ao Plantel de Portugal B",
            "Chamar ao Plantel de Portugal depois",
            "Remover da lista preferencial nacional",
            "Convocar para a equipa sub-21 de Portugal",
            "Convocar para França",
            "Convocar para a equipa de Portugal B",
            "Remover da lista preferencial de Portugal",
        ] {
            assert_eq!(portuguese_senior_action(label, "Portugal"), None);
        }
    }

    // Model the #261 NationalPoolScreen → National Shortlist case with a list (not name=table), normal
    // player-name links instead of pool-only templates, and a separate national owner.
    fn shortlist(player: &str) -> Vec<Value> {
        let mut xs = vec![
            fake::element(
                "0/nat",
                Some("NationalShortlistTool"),
                "VisualElement",
                None,
                &[],
            ),
            fake::element("0/nat/list", Some("list"), "ListView", None, &[]),
            fake::element(
                "0/nat/list/8",
                Some(View::Squad.template()),
                "TemplateContainer",
                None,
                &[],
            ),
            cell("0/nat/list/8/name", player, &["BindingExpect"]),
            cell("0/nat/list/8/nation", player, &["NationLink"]),
            fake::element(
                "9/list",
                Some("table"),
                "StreamedTable",
                None,
                &["ClubInternationals"],
            ),
            cell("9/list/0", player, &[View::Pool.template()]),
        ];
        for i in (0..16).filter(|i| *i != 8) {
            xs.push(cell(
                &format!("0/nat/list/{i}/name"),
                &format!("Player {i}"),
                &[View::Squad.template()],
            ));
        }
        xs
    }

    #[test]
    fn shortlist_recycled_player_row_is_not_clicked() {
        let mut snapshot = 0;
        let server = srv(move |q| match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false,"open_panels":["NationalPoolScreen"]}),
            "ui_find" => {
                if q["name"] == "NationalShortlistTool" {
                    snapshot += 1;
                }
                let xs = shortlist(if snapshot < 2 {
                    "Gonçalo Guedes"
                } else {
                    "Outro"
                });
                fake::find(&xs, q)
            }
            x => panic!("unexpected write {x}"),
        });
        let _env = BridgeEnv::set(server.addr());
        let err = engine::execute(
            "game_national_squad_manage",
            &json!({"action":"call_up","player":"Gonçalo Guedes","apply":true}),
        )
        .unwrap_err();
        assert!(err.message.contains("found 0"), "{err}");
        assert!(server.requests().iter().all(|q| q["op"] != "ui_press"));
    }

    fn dialog(pt: bool, player: &str, action: &str, scenario: &str) -> Vec<Value> {
        let subject = if scenario == "confirm wrong player" {
            "João Silva"
        } else {
            player
        };
        let country = if scenario == "confirm wrong nation" {
            "France"
        } else {
            "Portugal"
        };
        let question = if pt {
            format!("Pretende convocar {subject} para a seleção de {country}?")
        } else {
            format!("Do you want to call up {subject} to the {country} squad?")
        };
        let mut xs = vec![
            fake::element(
                "3",
                Some(super::super::club::MODAL_DIALOG),
                "VisualElement",
                None,
                &[],
            ),
            fake::element("3/0", Some("dialog-title"), "SIText", Some(action), &[]),
            fake::element(
                "3/1",
                Some("dialog-description"),
                "SIText",
                Some(&question),
                &[],
            ),
            fake::element(
                "3/2",
                Some("buttons-button-primary-default"),
                "SIButton",
                None,
                &[],
            ),
            fake::element(
                "3/2/0",
                Some("text"),
                "SIText",
                Some(if pt { "Sim" } else { "Yes" }),
                &[],
            ),
            fake::element(
                "3/3",
                Some("buttons-button-secondary-default"),
                "SIButton",
                Some(if pt { "Não" } else { "No" }),
                &[],
            ),
        ];
        match scenario {
            "confirm ambiguous" => xs.push(xs[3].clone()),
            "confirm wrong action" => xs[1]["text"] = "Clear Squad".into(),
            "confirm wrong buttons" => xs[4]["text"] = "No".into(),
            _ => {}
        }
        xs
    }

    #[test]
    fn actions_menu_dispatches_once_and_requires_inverse_on_same_player_and_country() {
        for (call, pt, after) in [
            (true, false, "inverse"),
            (false, false, "inverse"),
            (true, true, "inverse"),
            (false, true, "inverse"),
            (true, false, "canonical inverse"),
            (true, false, "confirm"),
            (true, true, "confirm"),
            (true, true, "confirm PT alias"),
            (true, true, "wrong navigation nation"),
            (true, false, "confirm wrong player"),
            (true, true, "confirm wrong nation"),
            (true, false, "confirm wrong action"),
            (true, false, "confirm wrong buttons"),
            (true, false, "confirm ambiguous"),
            (true, false, "confirm persists"),
            (true, false, "confirm no inverse"),
            (false, false, "confirm"),
            (true, false, "unchanged"),
            (false, false, "wrong country"),
            (true, true, "modal"),
            (true, false, "ambiguous"),
            (true, false, "wrong player"),
        ] {
            let view = if call { View::Pool } else { View::Squad };
            let use_shortlist = call && matches!(after, "inverse" | "confirm" | "confirm PT alias");
            let player = if use_shortlist {
                "Gonçalo Guedes"
            } else if call {
                "Geovany Quenda"
            } else {
                "Diogo Costa"
            };
            let group = if pt {
                "Seleção Nacional"
            } else {
                "National Team"
            };
            let noun = |call, country: &str| {
                if matches!(after, "confirm PT alias" | "wrong navigation nation") {
                    format!(
                        "{} {country}",
                        if call {
                            "Chamar ao Plantel de"
                        } else {
                            "Dispensar do plantel de"
                        }
                    )
                } else if pt {
                    format!(
                        "{} da seleção de {country}",
                        if call { "Convocar" } else { "Retirar" }
                    )
                    .replace("Convocar da", "Convocar para a")
                } else {
                    format!(
                        "{} {country} Squad",
                        if call { "Call Up To" } else { "Remove From" }
                    )
                }
            };
            let (before, inverse, wrong) = (
                noun(call, "Portugal"),
                noun(!call, "Portugal"),
                noun(!call, "França"),
            );
            let name_path = if use_shortlist {
                "0/nat/list/8/name"
            } else {
                "0/table/0"
            };
            let writes = Arc::new(AtomicUsize::new(0));
            let count = writes.clone();
            let accepts = Arc::new(AtomicUsize::new(0));
            let yes_presses = accepts.clone();
            let mut profile = false;
            let mut depth = 0;
            let server = srv(move |q| {
                let sent = count.load(Ordering::SeqCst) > 0;
                let pending = sent
                    && after.starts_with("confirm")
                    && (yes_presses.load(Ordering::SeqCst) == 0 || after == "confirm persists");
                let active =
                    if !sent || pending || matches!(after, "unchanged" | "confirm no inverse") {
                        &before
                    } else if after == "wrong country" {
                        &wrong
                    } else {
                        &inverse
                    };
                match q["op"].as_str().unwrap() {
                    "game_state" => {
                        let mut panels = vec![view.screen()];
                        if profile {
                            panels.push("PlayerReport");
                        }
                        if (sent && after == "modal") || pending {
                            panels.push(super::super::club::MODAL_DIALOG);
                        }
                        json!({"is_live_match":false,"open_panels":panels})
                    }
                    "ui_find" => {
                        let mut xs = if use_shortlist {
                            shortlist(player)
                        } else {
                            fixture(view, player)
                        };
                        if profile {
                            let node = |p: &str, n: Option<&str>, t: &str, s: Option<&str>| {
                                fake::element(p, n, t, s, &[])
                            };
                            if matches!(after, "confirm PT alias" | "wrong navigation nation") {
                                xs.push(fake::element(
                                    "0/menu/nation",
                                    Some("NationButton"),
                                    "SIButton",
                                    None,
                                    &["ManagingNationButtons"],
                                ));
                                xs.push(node(
                                    "0/menu/nation/name",
                                    Some("NationName"),
                                    "SIText",
                                    Some(if after == "wrong navigation nation" {
                                        "França"
                                    } else {
                                        "Portugal"
                                    }),
                                ));
                                xs.push(node(
                                    "0/foreign/name",
                                    Some("NationName"),
                                    "SIText",
                                    Some("Portugal"),
                                ));
                            }
                            xs.push(node(
                                "1/0",
                                Some("PlayerName"),
                                "SIText",
                                Some(if use_shortlist { "G. Guedes" } else { player }),
                            ));
                            xs.push(node("1/1", Some("FrameActions"), "VisualElement", None));
                            xs.push(node("1/1/0", None, "SIText", Some("Actions")));
                            if depth > 0 {
                                let mut host =
                                    node("2", Some("FloatingElement"), "VisualElement", None);
                                host["children"] = json!(depth);
                                xs.push(host);
                                let mut entry = |p: &str, title: &str| {
                                    xs.push(node(p, None, "EntryElement", None));
                                    xs.push(node(&format!("{p}/0"), None, "SIText", Some(title)));
                                };
                                entry(
                                    "2/0/0",
                                    if after == "wrong player" {
                                        "Rui Silva"
                                    } else {
                                        player
                                    },
                                );
                                entry("2/0/1", group);
                                if after == "wrong player" {
                                    // A different entry bearing the exact name cannot establish identity.
                                    entry("2/0/2", player);
                                }
                                if depth == 2 {
                                    entry("2/1/0", active);
                                    entry(
                                        "2/1/1",
                                        if pt {
                                            "Remover da lista preferencial nacional"
                                        } else {
                                            "Remove from National Shortlist"
                                        },
                                    );
                                    entry("2/1/2", "Add To National Squad Planner");
                                    if after == "ambiguous" {
                                        entry("2/1/3", "Call Up To France Squad");
                                    }
                                }
                            }
                        }
                        if pending {
                            xs.extend(dialog(pt, player, &before, after));
                        }
                        fake::find(&xs, q)
                    }
                    "ui_hover" => {
                        assert_eq!(q["path"], "2/0/1");
                        assert_eq!(depth, 1);
                        depth = 2;
                        json!({})
                    }
                    "ui_press" => match q["path"].as_str().unwrap() {
                        "3/2" => {
                            assert!(pending && call);
                            assert_eq!(q["expect"], "buttons-button-primary-default");
                            assert_eq!(yes_presses.fetch_add(1, Ordering::SeqCst), 0);
                            json!({})
                        }
                        path if path == name_path => {
                            assert_eq!(q["link"], 0);
                            assert!(q["expect"].as_str().unwrap().contains(player));
                            profile = true;
                            json!({})
                        }
                        "1/1/0" => {
                            assert!(profile);
                            assert_eq!(depth, 0);
                            depth = 1;
                            json!({})
                        }
                        "2/1/0/0" => {
                            assert_eq!(depth, 2);
                            assert_eq!(&q["expect"], active);
                            depth = 0;
                            assert_eq!(count.fetch_add(1, Ordering::SeqCst), 0);
                            json!({"via":"MenuEntry.HandleInteraction"})
                        }
                        x => panic!("unexpected path {x}"),
                    },
                    x => panic!("unexpected {x}"),
                }
            });
            let _env = BridgeEnv::set(server.addr());
            if use_shortlist {
                let read =
                    engine::execute("game_national_pool_read", &json!({"view":"pool"})).unwrap();
                assert_eq!(read["list_source"], "national_shortlist");
                assert_eq!(read["count"], 16);
                assert!(
                    read["players"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|p| p["name"] == player)
                );
            }
            let mut args = json!({"action":if call{"call_up"}else{"remove"},"player":player});
            assert_eq!(
                engine::execute("game_national_squad_manage", &args).unwrap()["dry_run"],
                true
            );
            assert!(server.requests().iter().all(|r| r["op"] != "ui_press"));
            args["apply"] = json!(true);
            let res = engine::execute("game_national_squad_manage", &args);
            if matches!(after, "inverse" | "canonical inverse")
                || (matches!(after, "confirm" | "confirm PT alias") && call)
            {
                assert_eq!(res.unwrap()["verified"], true)
            } else {
                assert!(res.is_err())
            }
            assert_eq!(
                writes.load(Ordering::SeqCst),
                usize::from(!matches!(
                    after,
                    "ambiguous" | "wrong player" | "wrong navigation nation"
                ))
            );
            assert_eq!(
                accepts.load(Ordering::SeqCst),
                usize::from(
                    call && matches!(
                        after,
                        "confirm" | "confirm PT alias" | "confirm persists" | "confirm no inverse"
                    )
                )
            );
        }
    }
}
