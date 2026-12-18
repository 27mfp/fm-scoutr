//! Live FM27 menus (#270). A label can only disambiguate rows of a menu we opened
//! from the right SIDropdown. Never search the entire screen for Save or Clear.
use super::*;
use crate::game::bridge;

const MANAGE_LINE: &[&str] = &[
    "Manage Team Line-up",
    "Manage Team Starting XI",
    "Gerir formação inicial da equipa",
    "Gerir alinhamento da equipa",
    "Gerir onze da equipa",
    "Gerir equipa inicial",
];
const SAVE_XI: &[&str] = &[
    "Save Team Selection",
    "Gravar Selecção da Equipa",
    "Guardar seleção de equipa",
    "Guardar selecção da equipa",
    "Guardar seleção da equipa",
];
const MANAGE_XI: &[&str] = &["Manage Selection", "Gerir seleção", "Gerir selecção"];
const SAVE: &[&str] = &["Save", "Guardar", "Gravar"];
const CANCEL: &[&str] = &["Cancel", "Cancelar"];
const OK_LABEL: &[&str] = &["Ok", "OK"];
const RENAME_BUTTON: &[&str] = &["Rename", "Renomear"];
const RENAME_MODAL_TITLE: &[&str] = &[
    "Rename Team Selection",
    "Renomear selecção da equipa",
    "Renomear seleção da equipa",
];
const USE_SELECTION_PREFIXES: &[&str] = &["Use Selection ", "Usar selecção ", "Usar seleção "];

struct ClearModalLocale {
    title: &'static str,
    description: &'static str,
    confirm: &'static str,
    cancel: &'static str,
}

const CLEAR_MODAL_LOCALES: [ClearModalLocale; 2] = [
    ClearModalLocale {
        title: "Are you sure you want to delete this tactic?",
        description: "Deleting a tactic is irreversible.",
        confirm: "Confirm",
        cancel: "Cancel",
    },
    ClearModalLocale {
        title: "Tem a certeza que quer eliminar esta táctica?",
        description: "Não pode anular a acção de eliminação de uma táctica.",
        confirm: "Confirmar",
        cancel: "Cancelar",
    },
];

fn clear_modal_locale(modal: &ui::Element) -> R<Option<&'static ClearModalLocale>> {
    let titles = named(modal, &["dialog-title"])?;
    let descs = named(modal, &["dialog-description"])?;
    if titles.len() != 1 || descs.len() != 1 {
        return Ok(None);
    }
    let Some(title) = ui::plain(&titles[0]) else {
        return Ok(None);
    };
    let Some(desc) = ui::plain(&descs[0]) else {
        return Ok(None);
    };
    Ok(CLEAR_MODAL_LOCALES
        .iter()
        .find(|loc| loc.title == title && loc.description == desc))
}

pub(super) fn is_clear_slot_modal(modal: &ui::Element) -> R<bool> {
    Ok(clear_modal_locale(modal)?.is_some())
}

pub(super) fn confirm_clear_slot_modal(
    modal: &ui::Element,
    owner: &ui::Element,
    before: &Value,
) -> R<()> {
    let resolve = || -> R<ui::Element> {
        let current = maybe_panel(&["GenericModalDialog"])?
            .filter(|m| m.path == modal.path)
            .ok_or_else(|| unavailable("unknown confirmation left untouched"))?;
        let Some(locale) = clear_modal_locale(&current)? else {
            return Err(unavailable("unknown confirmation left untouched"));
        };
        if current_slot(owner)?.as_ref() != Some(before) {
            return Err(unavailable(
                "cannot verify the tactic and picker in this delete dialog",
            ));
        }
        let primary_boxes = named(&current, &["si-visible-primary"])?;
        let mut primaries = Vec::new();
        for b in modal_buttons(&current, "buttons-button-primary-default")? {
            if b.enabled
                && primary_boxes.iter().any(|c| c.contains(&b))
                && caption(&b, &[locale.confirm])?
            {
                primaries.push(b);
            }
        }
        let primary = unique(primaries, "Confirm button on Clear Slot modal")
            .map_err(|_| unavailable("unknown confirmation left untouched"))?;
        let cancel = unique(
            modal_buttons(&current, "buttons-button-secondary-default")?,
            "Cancel button on Clear Slot modal",
        )
        .map_err(|_| unavailable("unknown confirmation left untouched"))?;
        if !caption(&cancel, &[locale.cancel])? {
            return Err(unavailable("unknown confirmation left untouched"));
        }
        Ok(primary)
    };
    let first = resolve()?;
    let second = resolve()?;
    if first != second {
        return Err(unavailable(
            "Clear Slot confirmation button changed; nothing confirmed",
        ));
    }
    let guard = json!({
        "path": second.path,
        "expect": "buttons-button-primary-default",
        "expect_type": "SIButton",
        "under_named": "si-visible-primary",
    });
    bridge::request("ui_press", guard.as_object().unwrap().clone())?;
    Ok(())
}

pub(super) fn slot_opener(picker: &ui::Element, action: &str) -> R<ui::Element> {
    let dropdowns = visible(json!({"under":picker.path, "type":"SIDropdown"}))?;
    let found = dropdowns
        .into_iter()
        .filter(|n| {
            n.enabled
                && match action {
                    "duplicate" => {
                        n.name.as_deref() == Some("dropdown-base-no-background")
                            && n.under("dropdown")
                            && !n.under("tactics-picker-focusser")
                            && !n.under("active")
                    }
                    _ => {
                        n.name.as_deref() == Some("dropdown")
                            && n.under("tactics-picker-focusser")
                            && n.under("active")
                    }
                }
        })
        .collect::<Vec<_>>();
    if found.is_empty() {
        // Older skins expose a directly actionable button, not the focus wrapper.
        return unique(
            visible(
                json!({"under":picker.path,"type":"SIButton","name":"tactics-picker-focusser"}),
            )?,
            "tactic menu opener",
        );
    }
    unique(found, "slot-owned tactic dropdown")
}

struct Row {
    label: String,
    row: ui::Element,
    child: Option<ui::Element>,
    typed_row: bool,
}
fn level(menu: &ui::Element, depth: u8) -> R<Vec<Row>> {
    let prefix = format!("{}/{}/", menu.path, depth);
    let mut entries = vec![];
    // Query below the existing host, not a possibly absent /1 path while
    // Unity is binding the submenu. Child indexes are local to this host.
    let rendered = visible(json!({"under":menu.path,"type":"DropdownRow"}))?;
    let typed: Vec<_> = rendered
        .iter()
        .filter(|row| row.path.starts_with(&prefix))
        .collect();
    if typed.is_empty() {
        // Some skins expose only the text entries (the same path used by
        // game_quick_pick). Still restrict both level and entry identity.
        for cell in visible(json!({"under":menu.path,"type":"SIText","name":"text"}))?
            .into_iter()
            .filter(|e| e.path.starts_with(&prefix) && !e.under("TooltipLabel"))
        {
            if let Some(label) = ui::plain(&cell) {
                entries.push(Row {
                    label,
                    row: cell,
                    child: None,
                    typed_row: false,
                })
            }
        }
    } else {
        for row in typed {
            let labels = texts(row)?
                .into_iter()
                .filter(|n| {
                    n.name.as_deref() != Some("TooltipLabel")
                        && !n.under("TooltipLabel")
                        && ui::plain(n).is_some()
                })
                .collect::<Vec<_>>();
            // Dividers and just-mounted rows can have no text. They are not
            // actions; let the enclosing wait poll for a bound option.
            if labels.is_empty() {
                continue;
            }
            let cell = unique(labels, "label in one dropdown row")?;
            let mut children = named(row, &["ChildDropdown"])?;
            if children.len() > 1 {
                return Err(unavailable("ambiguous dropdown row opener"));
            }
            entries.push(Row {
                label: ui::plain(&cell).unwrap(),
                row: cell,
                child: children.pop(),
                typed_row: true,
            });
        }
    }
    Ok(entries)
}
/// The bridge rechecks the full visible caption on the game thread. A recycled
/// option path cannot run the entry that replaced it between lookup and press.
pub(super) fn press_item(find: impl Fn() -> R<ui::Element>) -> R<()> {
    let a = find()?;
    let b = find()?;
    if a != b || !b.enabled {
        return Err(unavailable("dropdown item moved or was disabled"));
    }
    if b.text.is_some()
        && !matches!(
            b.name.as_deref(),
            Some(
                "ChildDropdown"
                    | "RenameTacticButton"
                    | "DuplicateTacticButton"
                    | "DeleteTacticButton"
            )
        )
    {
        let q = json!({"path":b.path,"exact_text":b.text,"expect_type":"SIText","under_named":"FloatingElement"});
        bridge::request("ui_press", q.as_object().unwrap().clone())?;
        Ok(())
    } else {
        click(&b)
    }
}
fn one<'a>(rows: &'a [Row], labels: &[&str]) -> R<Option<&'a Row>> {
    let xs = rows
        .iter()
        .filter(|r| ui::matches_any(&r.label, labels))
        .collect::<Vec<_>>();
    if xs.is_empty() {
        Ok(None)
    } else {
        unique(xs, "matching menu entry").map(Some)
    }
}
const CREATE_TACTIC: &[&str] = &[
    "Create New Tactic",
    "Criar Nova Táctica",
    "Criar Nova Tática",
];
const LOAD_TACTIC: &[&str] = &["Load Tactic", "Carregar Táctica", "Carregar Tática"];
const COPY_TACTIC: &[&str] = &["Copy Tactic", "Copiar Táctica", "Copiar Tática"];

#[derive(Debug, PartialEq)]
pub(super) struct CopySource {
    pub(super) row: ui::Element,
    pub(super) label: ui::Element,
    hidden_template: Option<ui::Element>,
    submenu: Vec<(ui::Element, ui::Element)>,
    view: String,
}

impl CopySource {
    pub(super) fn two_sources(&self) -> bool {
        self.submenu.len() == 2
    }
}

const COPY_SOURCE_OP: &str = "ui_press_copy_tactic_source";
const COPY_SOURCE_CAPABILITY: &str = "copy-tactic-source-v1";

pub(super) fn require_two_source_copy_capability() -> R<()> {
    let absent = || {
        unavailable(
            "two occupied slots require the guarded Copy Tactic bridge; rebuild and load the matching FmAgent.dll before opening the menu",
        )
    };
    let probe = bridge::request(
        COPY_SOURCE_OP,
        json!({"probe":true}).as_object().unwrap().clone(),
    )
    .map_err(|_| absent())?;
    if probe["supported"] != true || probe["capability"] != COPY_SOURCE_CAPABILITY {
        return Err(absent());
    }
    Ok(())
}

fn outside_main(menu: &ui::Element, node: &ui::Element) -> bool {
    menu.contains(node) && !node.path.starts_with(&format!("{}/0/", menu.path))
}

pub(super) fn require_unexpanded_copy_menu(menu: &ui::Element) -> R<()> {
    for kind in ["DropdownRow", "SIText"] {
        if visible(json!({"under":menu.path,"type":kind}))?
            .iter()
            .any(|n| outside_main(menu, n) && !n.under("TooltipLabel"))
        {
            return Err(unavailable("Copy Tactic submenu is already open"));
        }
    }
    Ok(())
}

/// Resolve the exact active name in the captured Copy Tactic child list;
/// visual order is not authority, and every occupied slot needs one row.
pub(super) fn copy_source(
    menu: &ui::Element,
    source: &str,
    occupied: usize,
) -> R<Option<CopySource>> {
    let labels: Vec<_> = texts(menu)?
        .into_iter()
        .filter(|n| outside_main(menu, n) && !n.under("TooltipLabel") && ui::plain(n).is_some())
        .collect();
    let mut rows: Vec<_> = visible(json!({"under":menu.path,"type":"DropdownRow"}))?
        .into_iter()
        .filter(|n| outside_main(menu, n))
        .collect();
    if rows.is_empty() && labels.is_empty() {
        return Ok(None);
    }
    let parent = level(menu, 0)?;
    if !(1..=2).contains(&occupied)
        || parent.len() != 3
        || one(&parent, CREATE_TACTIC)?.is_none()
        || one(&parent, LOAD_TACTIC)?.is_none()
        || one(&parent, COPY_TACTIC)?.is_none()
        || rows.len() != occupied
        || labels.len() != occupied
    {
        return Err(unavailable(
            "Copy Tactic source submenu is incomplete or ambiguous",
        ));
    }
    let child = format!("{}/1/", menu.path);
    let expected_chain = [
        "View",
        "unity-content-container",
        "unity-content-viewport",
        "unity-content-and-vertical-scroll-container",
        "floating-element-root",
        "FloatingElement",
    ];
    rows.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    let view = rows[0]
        .path
        .rsplit_once('/')
        .map(|(p, _)| p.to_owned())
        .unwrap_or_default();
    let mut matches = Vec::new();
    let mut submenu = Vec::new();
    for row in rows {
        if !row.path.starts_with(&child)
            || row.path.rsplit_once('/').map(|(parent, _)| parent) != Some(view.as_str())
            || !row.enabled
            || !row
                .ancestors
                .iter()
                .map(String::as_str)
                .take(expected_chain.len())
                .eq(expected_chain)
        {
            return Err(unavailable(
                "Copy Tactic source is not in the same captured child list",
            ));
        }
        let label = unique(
            labels.iter().filter(|n| row.contains(n)).collect(),
            "one exact label per Copy Tactic row",
        )?;
        if !label.enabled
            || label.name.as_deref() != Some("text")
            || !label.path.starts_with(&child)
            || (occupied == 2 && label.path != format!("{}/1/0/0/0/0/1", row.path))
        {
            return Err(unavailable("Copy Tactic row label changed or is disabled"));
        }
        if ui::plain(label).as_deref() == Some(source) {
            matches.push((row.clone(), label.clone()));
        }
        submenu.push((row, label.clone()));
    }
    let (row, label) = unique(matches, "unique Copy Tactic row matching the active name")?;
    let q = json!({"under":row.path,"limit":ui::FIND_LIMIT});
    let tree = bridge::ui_find(q.as_object().unwrap().clone())?;
    let nodes = tree["matches"]
        .as_array()
        .filter(|_| tree["complete"] == true)
        .ok_or_else(|| unavailable("Copy Tactic row inspection is incomplete"))?;
    // FM's five-child source row keeps an inert ChildDropdown template at
    // /3 even for a leaf. It is not the Copy Tactic submenu opener: the
    // complete captured row shows it hidden, and dispatch targets the row
    // itself. Do not ignore a different, visible or ambiguous control.
    let captured_template = row.name.is_none()
        && row.children == 5
        && row
            .classes
            .iter()
            .any(|c| c == "sub-dropdown-content-container")
        && row.classes.iter().any(|c| c == "streamed-list-view-item");
    let placeholder_path = format!("{}/3", row.path);
    let mut at_placeholder = nodes.iter().filter(|n| n["path"] == placeholder_path);
    let node_at_placeholder = at_placeholder.next();
    let placeholder = node_at_placeholder.filter(|n| {
        captured_template
            && at_placeholder.next().is_none()
            && n["name"] == "ChildDropdown"
            && n["type"] == "SIDropdown"
            && n["shown"] == false
            && n["button"] == false
            && n["enabled"] == true
            && n["ancestors"] == json!(row.ancestors)
    });
    if captured_template && node_at_placeholder.is_some() && placeholder.is_none() {
        return Err(unavailable("Copy Tactic source row's hidden child changed"));
    }
    let visible_equal = |node: &Value, expected: &ui::Element, kind: &str| {
        node["type"] == kind && &ui::Element::parse(node) == expected
    };
    if nodes
        .iter()
        .filter(|n| visible_equal(n, &row, "DropdownRow"))
        .count()
        != 1
        || nodes
            .iter()
            .filter(|n| visible_equal(n, &label, "SIText"))
            .count()
            != 1
        || nodes.iter().any(|n| {
            let path = n["path"].as_str().unwrap_or_default();
            path.starts_with(&format!("{}/", row.path))
                && Some(n) != placeholder
                && (n["button"] == true
                    || n["name"] == "ChildDropdown"
                    || matches!(
                        n["type"].as_str(),
                        Some(
                            "SIDropdown"
                                | "DropdownRow"
                                | "EntryElement"
                                | "NavigableLink"
                                | "SelectionCell"
                                | "SIRadioButton"
                                | "SICheckBox"
                        )
                    ))
        })
    {
        return Err(unavailable(
            "Copy Tactic source row changed or has competing controls",
        ));
    }
    Ok(Some(CopySource {
        row,
        label,
        hidden_template: placeholder.map(ui::Element::parse),
        submenu,
        view,
    }))
}

pub(super) fn press_copy_source(
    source: &CopySource,
    picker: &ui::Element,
    menu: &ui::Element,
    before: &Value,
) -> R<()> {
    if source.two_sources() {
        let rows: Vec<_> = source.submenu.iter().map(|(row, label)| {
            json!({"path":row.path, "label_path":label.path, "caption":label.text})
        }).collect();
        let q = json!({"picker_path":picker.path, "menu_path":menu.path, "view_path":source.view,
            "source":before["tactic"], "active_slot":before["slot"], "slots":before["slots"], "rows":rows});
        let pressed = bridge::request(COPY_SOURCE_OP, q.as_object().unwrap().clone())?;
        if pressed["capability"] != COPY_SOURCE_CAPABILITY
            || pressed["row_path"] != source.row.path
            || pressed["control"] != "self"
            || !matches!(
                pressed["via"].as_str(),
                Some("NavigatableVisualElement.Submit" | "NavigationSubmitEvent")
            )
        {
            return Err(unavailable(
                "guarded Copy Tactic dispatch did not verify the exact native row",
            ));
        }
        return Ok(());
    }
    // The existing one-source path uses the original DLL's native row press.
    // Caption and owner were re-read above this dispatch. On the game
    // thread recheck the typed row/visibility; do not press a descendant or
    // force a fallback submit on an element with no native row control.
    let q = json!({"path":source.row.path,"expect_type":"DropdownRow",
        "under_named":"floating-element-root"});
    let pressed = bridge::request("ui_press", q.as_object().unwrap().clone())?;
    if pressed["control"] != "self"
        || !matches!(
            pressed["via"].as_str(),
            Some("NavigatableVisualElement.Submit" | "NavigationSubmitEvent")
        )
    {
        return Err(unavailable(
            "Copy Tactic source press did not identify its dropdown row",
        ));
    }
    Ok(())
}

pub(super) fn slot_choices(
    menu: &ui::Element,
    events: &[&str],
    ids: &[&str],
    action: &str,
) -> R<Vec<ui::Element>> {
    let bound = controls(menu, events, &[])?;
    if !bound.is_empty() {
        return Ok(bound);
    }
    let rows = level(menu, 0)?;
    if rows.is_empty() {
        return controls(menu, events, ids);
    }
    // A named entry in the wrong dropdown must never get a write. In particular
    // Save / Load are tactic-file actions, not a way to rename the active slot.
    let target = match action {
        "duplicate"
            if one(&rows, CREATE_TACTIC)?.is_some() && one(&rows, LOAD_TACTIC)?.is_some() =>
        {
            one(&rows, COPY_TACTIC)?
        }
        "delete"
            if one(&rows, SAVE)?.is_some()
                && one(&rows, &["Load...", "Load…", "Carregar...", "Carregar…"])?.is_some() =>
        {
            one(
                &rows,
                &[
                    "Clear Slot",
                    "Limpar espaço",
                    "Limpar posição",
                    "Limpar vaga",
                ],
            )?
        }
        "rename" => {
            let bound = controls(menu, events, ids)?;
            if bound.is_empty() && one(&rows, SAVE)?.is_some() {
                return Err(unavailable(
                    "the active tactic dropdown offers file Save/Load, not Rename; no file or tactic was changed",
                ));
            }
            return Ok(bound);
        }
        _ => None,
    };
    Ok(target
        .filter(|r| r.row.enabled)
        .map(|r| r.row.clone())
        .into_iter()
        .collect())
}
pub(super) fn quick_pick(sheet: &ui::Element) -> R<Option<ui::Element>> {
    let found: Vec<_> = visible(
        json!({"under":sheet.path,"name":"dropdown-base-no-background","type":"SIDropdown"}),
    )?
    .into_iter()
    .filter(|n| {
        n.enabled
            && n.under("SpeakToActionsVisible-QuickPick")
            && n.under("DropdownMode")
            && n.under("dropdown")
    })
    .collect();
    if found.is_empty() {
        Ok(None)
    } else {
        unique(found, "Quick Pick dropdown (not Quick Pick itself)").map(Some)
    }
}
fn require_sheet(sheet: &ui::Element) -> R<()> {
    if panel(TEAM_SHEET)?.path != sheet.path {
        return Err(unavailable("team sheet changed; no action dispatched"));
    }
    Ok(())
}
fn current_menu(menu: &ui::Element) -> R<ui::Element> {
    floating_menu()?
        .filter(|m| m.path == menu.path)
        .ok_or_else(|| unavailable("team selection menu changed before dispatch"))
}
fn submenu(sheet: &ui::Element, opener: &ui::Element) -> R<ui::Element> {
    checked_click(|| {
        require_sheet(sheet)?;
        if floating_menu()?.is_some()
            || maybe_panel(&["GenericModalDialog"])?.is_some()
            || captured_manager()?.is_some()
            || quick_pick(sheet)?.as_ref() != Some(opener)
        {
            return Err(unavailable(
                "another menu/dialog is open or the Quick Pick dropdown moved",
            ));
        }
        Ok(opener.clone())
    })?;
    let menu = verified("Quick Pick menu", || {
        let Some(m) = floating_menu()? else {
            return Ok(None);
        };
        Ok(one(&level(&m, 0)?, MANAGE_LINE)?.is_some().then_some(m))
    })?;
    press_item(|| {
        require_sheet(sheet)?;
        let rows = level(&current_menu(&menu)?, 0)?;
        let row =
            one(&rows, MANAGE_LINE)?.ok_or_else(|| unavailable("Manage Team Line-up missing"))?;
        Ok(row.child.as_ref().unwrap_or(&row.row).clone())
    })?;
    verified("Manage Team Line-up submenu", || {
        let rows = level(&current_menu(&menu)?, 1)?;
        Ok((one(&rows, SAVE_XI)?.is_some() && one(&rows, MANAGE_XI)?.is_some()).then_some(()))
    })?;
    Ok(menu)
}
// Observed EN/PT captions in the Quick Pick -> Manage Team Line-up submenu.
// Its suffix is game data, not a locator or evidence of an action binding.
// Never infer that a name is unused: UI traversal covers rendered entries only.
fn refuse_visible_duplicate(rows: &[Row], name: &str) -> R<()> {
    let exists = rows.iter().any(|r| {
        r.label.eq_ignore_ascii_case(name)
            || (r.typed_row
                && r.row.name.as_deref() == Some("text")
                && ["Use Selection ", "Usar selecção "]
                    .into_iter()
                    .filter_map(|prefix| r.label.strip_prefix(prefix))
                    .any(|visible_name| visible_name.eq_ignore_ascii_case(name)))
    });
    if exists {
        return Err(unavailable(
            "that preset name is already in the menu; overwrite refused",
        ));
    }
    Ok(())
}

fn choose(
    sheet: &ui::Element,
    menu: &ui::Element,
    labels: &[&str],
    check_rows: impl Fn(&[Row]) -> R<()>,
) -> R<String> {
    let lookup = || -> R<(String, ui::Element)> {
        require_sheet(sheet)?;
        let rows = level(&current_menu(menu)?, 1)?;
        check_rows(&rows)?;
        let r = one(&rows, labels)?.ok_or_else(|| unavailable("team-selection submenu changed"))?;
        Ok((r.label.clone(), r.child.as_ref().unwrap_or(&r.row).clone()))
    };
    let (label, target) = lookup()?;
    press_item(|| {
        let (new, n) = lookup()?;
        if label != new || target != n {
            return Err(unavailable("team selection action changed"));
        }
        Ok(n)
    })?;
    Ok(label)
}
fn titled(root: &ui::Element, title: &str) -> R<bool> {
    let ts = named(root, &["dialog-title"])?;
    Ok(ts.len() == 1 && ui::plain(&ts[0]).as_deref() == Some(title))
}
fn save_form(title: &str) -> R<Option<(ui::Element, ui::Element)>> {
    let Some(root) = maybe_panel(&["GenericModalDialog"])? else {
        return Ok(None);
    };
    if named(&root, &["dialog-title"])?.is_empty() {
        return Ok(None);
    }
    if !titled(&root, title)? {
        return Err(unavailable("a different modal is open; not confirming"));
    }
    let editors = visible(json!({"under":root.path,"type":"BindableTextEditBox"}))?;
    let fields: Vec<_> = visible(json!({"under":root.path,"type":"TextField"}))?
        .into_iter()
        .filter(|n| {
            n.enabled && (n.under("BindableTextEditBox") || editors.iter().any(|e| e.contains(n)))
        })
        .collect();
    if fields.is_empty() {
        return Ok(None);
    }
    let field = unique(fields, "save selection BindableTextEditBox/TextField")?;
    Ok(Some((root, field)))
}
fn caption(button: &ui::Element, labels: &[&str]) -> R<bool> {
    let mut ss = texts(button)?
        .iter()
        .filter(|e| e.name.as_deref() != Some("TooltipLabel") && !e.under("TooltipLabel"))
        .filter_map(ui::plain)
        .collect::<Vec<_>>();
    ss.extend(ui::plain(button));
    Ok(!ss.is_empty() && ss.iter().all(|s| ui::matches_any(s, labels)))
}
// FM names both the VisualElement wrapper and its child SIButton after the
// template. Count actual buttons below this dialog, never the wrappers.
fn modal_buttons(root: &ui::Element, name: &str) -> R<Vec<ui::Element>> {
    visible(json!({"under":root.path, "type":"SIButton", "name":name}))
}
// Only the primary *button in this modal's visible primary branch* can save.
// A reusable primary template and other Save labels also exist in the sheet.
fn modal_save(root: &ui::Element) -> R<Option<ui::Element>> {
    let containers = named(root, &["si-visible-primary"])?;
    let mut matches = Vec::new();
    for b in modal_buttons(root, "buttons-button-primary-default")? {
        if b.enabled && containers.iter().any(|c| c.contains(&b)) && caption(&b, SAVE)? {
            matches.push(b);
        }
    }
    if matches.is_empty() {
        Ok(None)
    } else {
        unique(
            matches,
            "Save button inside this modal's visible primary branch",
        )
        .map(Some)
    }
}
// A single request for one SIButton must describe that button only. A
// supported bridge can return zero events (the scoped form is then the
// locator); an opaque, extra or mixed event is NOT absence of a binding.
fn save_binding(primary: &ui::Element) -> R<Option<Value>> {
    let Some(reply) = bridge::ui_bindings(std::slice::from_ref(&primary.path), false)? else {
        return Ok(None); // Older bridge; retain the exact typed form checks.
    };
    let invalid = || unavailable("ambiguous or unexpected Save binding; nothing confirmed");
    let [item] = reply["items"].as_array().ok_or_else(invalid)?.as_slice() else {
        return Err(invalid());
    };
    if item["path"] != primary.path {
        return Err(invalid());
    }
    let events = &item["events"];
    match events.as_array().ok_or_else(invalid)?.as_slice() {
        [] => {}
        [event] if event["event_name"] == "EventFmxSaveTeamSelectionConfirm" => {}
        _ => return Err(invalid()),
    }
    Ok(Some(events.clone()))
}
const CAPTURED_MANAGER: &str = "TacticsManageTeamSelection";
const MANAGER_SCROLL: &[&str] = &[
    "unity-content-container",
    "unity-content-viewport",
    "unity-content-and-vertical-scroll-container",
];

pub(super) fn captured_manager() -> R<Option<ui::Element>> {
    let found = visible(json!({"name":CAPTURED_MANAGER}))?;
    if found.is_empty() {
        return Ok(None);
    }
    let root = unique(found, "TacticsManageTeamSelection panel")?;
    if maybe_panel(PRESETS)?.is_some()
        || maybe_panel(&["GenericModalDialog"])?
            .is_some_and(|other| !other.contains(&root) && other.path != root.path)
    {
        return Err(unavailable("another preset panel or dialog is visible"));
    }
    Ok(Some(root))
}

fn captured_view(root: &ui::Element) -> R<Option<ui::Element>> {
    let candidates = named(root, &["View"])?
        .into_iter()
        .filter(|node| {
            node.ancestors
                .iter()
                .map(String::as_str)
                .take(MANAGER_SCROLL.len())
                .eq(MANAGER_SCROLL.iter().copied())
        })
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        Ok(None)
    } else {
        unique(candidates, "TacticsManageTeamSelection preset list").map(Some)
    }
}

fn captured_header(root: &ui::Element) -> R<Option<String>> {
    if !visible(json!({"under":root.path, "type":"TextField"}))?.is_empty() {
        return Err(unavailable(
            "a selection editor is open in TacticsManageTeamSelection",
        ));
    }
    let titles = texts(root)?
        .iter()
        .filter(|n| {
            root.contains(n)
                && !n.under("View")
                && !n.under("TooltipLabel")
                && n.name.as_deref() != Some("TooltipLabel")
        })
        .filter_map(|node| {
            let title = ui::plain(node)?;
            // The captured EN panel heading differs from the Manage Selection menu row.
            (matches!(
                title.as_str(),
                "Gerir selecção da equipa" | "Manage Selection"
            ) || (node.name.as_deref() == Some("text") && title == "Manage Team Selection"))
                .then_some(title)
        })
        .collect::<Vec<_>>();
    if titles.is_empty() {
        Ok(None)
    } else {
        unique(titles, "TacticsManageTeamSelection heading").map(Some)
    }
}

fn manager(
    menu: &ui::Element,
    sheet: &ui::Element,
    for_save_receipt: bool,
) -> R<(ui::Element, Option<String>)> {
    let title = choose(sheet, menu, MANAGE_XI, |_| Ok(()))?;
    verified("Manage Selection panel", || {
        require_sheet(sheet)?;
        if let Some(root) = captured_manager()? {
            if !for_save_receipt {
                return Err(unavailable(
                    "TacticsManageTeamSelection only has a proven save read-back; load and rename are not bound here",
                ));
            }
            return Ok(captured_header(&root)?.map(|title| (root, Some(title))));
        }
        if let Some(root) = maybe_panel(PRESETS)? {
            return Ok(Some((root, None)));
        }
        let Some(root) = maybe_panel(&["GenericModalDialog"])? else {
            return Ok(None);
        };
        if !titled(&root, &title)? {
            return Err(unavailable("unexpected dialog after Manage Selection"));
        }
        Ok(Some((root, Some(title.clone()))))
    })
}
/// Read names from the captured list after Save, or from the already-supported
/// managers. In GenericModalDialog only a row bound to Select is a preset.
pub(super) fn manager_names(root: &ui::Element) -> R<Vec<String>> {
    if root.name.as_deref() == Some(CAPTURED_MANAGER) {
        let Some(view) = captured_view(root)? else {
            return Ok(Vec::new());
        };
        return Ok(texts(root)?
            .iter()
            .filter(|n| {
                view.contains(n)
                    && n.ancestors
                        .iter()
                        .map(String::as_str)
                        .take(MANAGER_SCROLL.len() + 1)
                        .eq(std::iter::once("View").chain(MANAGER_SCROLL.iter().copied()))
                    && n.name.as_deref() != Some("TooltipLabel")
            })
            .filter_map(ui::plain)
            .collect());
    }
    let names = named_presets(root)?;
    if !names.is_empty() || root.name.as_deref() != Some("GenericModalDialog") {
        return Ok(names);
    }
    controls(root, &["EventFmxSelectTeamSelection"], &[])?
        .iter()
        .map(|b| {
            let row = row_for(root, b)?;
            let names = texts(&row)?
                .iter()
                .filter(|e| e.name.as_deref() != Some("TooltipLabel") && !e.under("TooltipLabel"))
                .filter_map(ui::plain)
                .collect();
            unique(names, "one visible name on each bound preset row")
        })
        .collect()
}
pub(super) fn manager_title(root: &ui::Element) -> R<Option<String>> {
    if root.name.as_deref() != Some("GenericModalDialog") {
        return Ok(None);
    }
    let t = unique(named(root, &["dialog-title"])?, "manager title")?;
    ui::plain(&t)
        .filter(|s| ui::matches_any(s, MANAGE_XI))
        .map(Some)
        .ok_or_else(|| unavailable("dialog is not Manage Selection"))
}
pub(super) fn current_manager(root: &ui::Element, title: Option<&str>) -> R<Option<ui::Element>> {
    if root.name.as_deref() == Some(CAPTURED_MANAGER) {
        let Some(now) = captured_manager()? else {
            return Ok(None);
        };
        if now.path != root.path {
            return Err(unavailable(
                "TacticsManageTeamSelection changed before read-back",
            ));
        }
        return Ok((captured_header(&now)?.as_deref() == title).then_some(now));
    }
    let Some(now) = maybe_panel(&[root
        .name
        .as_deref()
        .ok_or_else(|| unavailable("manager has no panel identity"))?])?
    else {
        return Ok(None);
    };
    if root.path != now.path {
        return Err(unavailable("preset manager replaced"));
    }
    if let Some(t) = title
        && !titled(&now, t)?
    {
        return Ok(None);
    }
    Ok(Some(now))
}
pub(super) fn preset_from_sheet(
    sheet: &ui::Element,
    opener: &ui::Element,
    args: &Value,
    action: &str,
    name: &str,
) -> ToolResult {
    if let Some(dialog) = maybe_panel(&["GenericModalDialog"])? {
        // The post-save inspection can legitimately leave Manage Selection
        // open. Never open a dropdown behind that (or any unrelated) modal.
        if action == "save" {
            return Err(unavailable(
                "close the open manager/dialog before saving a selection",
            ));
        }
        manager_title(&dialog)?;
        return named_preset(args, action, name, &dialog);
    }
    let menu = submenu(sheet, opener)?;
    let rows = level(&menu, 1)?;
    if action == "load" {
        if let Some(target) = use_selection_row(&rows, name)? {
            return load_from_submenu(sheet, &menu, target, name);
        }
        let (root, _) = manager(&menu, sheet, false)?;
        return named_preset(args, action, name, &root);
    }
    if action == "rename" {
        let new_name = required(args, "new_name")?;
        let (root, title) = manager(&menu, sheet, true)?;
        if root.name.as_deref() == Some(CAPTURED_MANAGER) {
            return rename_in_captured_manager(sheet, &root, title.as_deref(), name, new_name);
        }
        return named_preset(args, action, name, &root);
    }
    refuse_visible_duplicate(&rows, name)?;
    let title = choose(sheet, &menu, SAVE_XI, |latest| {
        refuse_visible_duplicate(latest, name)
    })?;
    let (root, field) = verified("Save Team Selection editor", || save_form(&title))?;
    bridge::ui_set_value(&field.path, json!(name))?;
    verified("bind the requested selection name and enable Save", || {
        let Some((r, f)) = save_form(&title)? else {
            return Ok(None);
        };
        if r.path != root.path || f.path != field.path {
            return Err(unavailable("save form replaced"));
        }
        Ok((f.value.as_deref() == Some(name) && modal_save(&r)?.is_some()).then_some(()))
    })?;
    let resolve_save = || {
        require_sheet(sheet)?;
        if captured_manager()?.is_some() {
            return Err(unavailable(
                "another preset manager is open; nothing confirmed",
            ));
        }
        let (r, f) = save_form(&title)?.ok_or_else(|| unavailable("save editor closed"))?;
        if r.path != root.path || f.path != field.path || f.value.as_deref() != Some(name) {
            return Err(unavailable("saved name not bound to the same editor"));
        }
        let primary =
            modal_save(&r)?.ok_or_else(|| unavailable("no enabled primary Save in this form"))?;
        let cancel = unique(
            modal_buttons(&r, "buttons-button-secondary-default")?,
            "Cancel button on the Save Team Selection modal",
        )?;
        let binding = save_binding(&primary)?;
        if !caption(&cancel, CANCEL)? {
            return Err(unavailable(
                "not the Save/Cancel form; no overwrite or generic confirm allowed",
            ));
        }
        Ok((primary, binding))
    };
    let resolved = resolve_save()?;
    if resolve_save()? != resolved {
        return Err(unavailable(
            "the primary Save button or binding changed; nothing confirmed",
        ));
    }
    let saved_once = |mut err: crate::reply::ToolError| {
        err.retryable = false;
        err.next("Do not send Save again. Inspect the visible Manage Selection list for the requested name.")
    };
    let (primary, _) = resolved;
    let guard = json!({"path":primary.path, "expect":"buttons-button-primary-default", "expect_type":"SIButton", "under_named":"si-visible-primary"});
    bridge::request("ui_press", guard.as_object().unwrap().clone()).map_err(saved_once)?;
    verified(
        "close save form (never confirm an overwrite)",
        || match maybe_panel(&["GenericModalDialog"])? {
            None => Ok(Some(())),
            Some(r) if titled(&r, &title)? => Ok(None),
            Some(_) => Err(unavailable(
                "another confirmation is open; no overwrite was authorized",
            )),
        },
    )
    .map_err(saved_once)?;
    let receipt_menu = submenu(sheet, opener).map_err(saved_once)?;
    let entries = level(&receipt_menu, 1).map_err(saved_once)?;
    if !unique_label(
        &entries.iter().map(|r| r.label.clone()).collect::<Vec<_>>(),
        name,
    ) {
        let (r, owner_title) = manager(&receipt_menu, sheet, true).map_err(saved_once)?;
        verified("saved name in Manage Selection", || {
            require_sheet(sheet)?;
            let Some(current) = current_manager(&r, owner_title.as_deref())? else {
                return Ok(None);
            };
            Ok(unique_label(&manager_names(&current)?, name).then_some(()))
        })
        .map_err(saved_once)?;
        let closed = close_captured_manager(sheet, &r, owner_title.as_deref());
        return Ok(json!({
            "action": "save",
            "name": name,
            "verified": true,
            "changed": true,
            "left_open": if closed { Value::Null } else { json!("Manage Selection") },
            "manager_closed": closed
        }));
    }
    // Restore the sheet after inspecting the submenu; never toggle a replacement
    // popup. The save is already independently verified if cleanup is unavailable.
    let closed = checked_click(|| {
        require_sheet(sheet)?;
        let rows = level(&current_menu(&receipt_menu)?, 1)?;
        if one(&rows, MANAGE_XI)?.is_none() || quick_pick(sheet)?.as_ref() != Some(opener) {
            return Err(unavailable("menu changed before closing"));
        }
        Ok(opener.clone())
    })
    .is_ok()
        && verified("close preset menu", || {
            Ok(floating_menu()?.is_none().then_some(()))
        })
        .is_ok();
    Ok(json!({"action":"save","name":name,"verified":true,"changed":true,"menu_closed":closed}))
}

fn use_selection_row<'a>(rows: &'a [Row], name: &str) -> R<Option<&'a Row>> {
    let matches: Vec<&Row> = rows
        .iter()
        .filter(|r| {
            r.typed_row
                && r.row.name.as_deref() == Some("text")
                && USE_SELECTION_PREFIXES
                    .iter()
                    .filter_map(|prefix| r.label.strip_prefix(prefix))
                    .any(|visible_name| visible_name.eq_ignore_ascii_case(name))
        })
        .collect();
    if matches.is_empty() {
        Ok(None)
    } else {
        unique(matches, "unique Use Selection preset row").map(Some)
    }
}

fn squad_selection_snapshot() -> R<Vec<(i64, String)>> {
    let data = bridge::request("squad_read", Default::default())?;
    let people = data["people"]
        .as_array()
        .ok_or_else(|| unavailable("squad_read returned no people array"))?;
    let mut slots: Vec<(i64, String)> = people
        .iter()
        .filter_map(|p| {
            let idx = p["selection_index"].as_i64()?;
            let id = p["person"].as_str()?.trim();
            (!id.is_empty()).then(|| (idx, id.to_owned()))
        })
        .collect();
    slots.sort_unstable();
    Ok(slots)
}

fn load_from_submenu(
    sheet: &ui::Element,
    menu: &ui::Element,
    initial: &Row,
    name: &str,
) -> ToolResult {
    let before = squad_selection_snapshot()?;
    let expected_label = initial.label.clone();
    press_item(|| {
        require_sheet(sheet)?;
        let rows = level(&current_menu(menu)?, 1)?;
        let row = use_selection_row(&rows, name)?
            .ok_or_else(|| unavailable("Use Selection preset row disappeared before load"))?;
        if row.label != expected_label {
            return Err(unavailable("Use Selection preset row changed before load"));
        }
        Ok(row.row.clone())
    })?;
    let loaded_once = |mut err: crate::reply::ToolError| {
        err.retryable = false;
        err.next("Do not repeat preset load. Inspect FullScreenTeamSelection with game_team_sheet or game_lineup_read.")
    };
    verified("close Quick Pick menu after Use Selection", || {
        require_sheet(sheet)?;
        if maybe_panel(&["GenericModalDialog"])?.is_some() || captured_manager()?.is_some() {
            return Err(unavailable(
                "unexpected dialog opened while loading team selection preset",
            ));
        }
        Ok(floating_menu()?.is_none().then_some(()))
    })
    .map_err(loaded_once)?;
    let mut previous: Option<Vec<(i64, String)>> = None;
    let after = verified("read back stable lineup after Use Selection", || {
        require_sheet(sheet)?;
        let now = squad_selection_snapshot()?;
        if previous.as_ref() == Some(&now) {
            Ok(Some(now))
        } else {
            previous = Some(now);
            Ok(None)
        }
    })
    .map_err(loaded_once)?;
    let pitch_filled = after
        .iter()
        .filter(|(idx, _)| (0..11).contains(idx))
        .count();
    let bench_filled = after.iter().filter(|(idx, _)| *idx >= 11).count();
    let lineup_changed = before != after;
    Ok(json!({
        "action": "load",
        "name": name,
        "verified": true,
        "changed": lineup_changed,
        "lineup_changed": lineup_changed,
        "pitch_filled": pitch_filled,
        "bench_filled": bench_filled,
        "verification_scope": "submenu_dispatch_and_squad_read"
    }))
}

fn captured_manager_button(
    root: &ui::Element,
    name: &str,
    labels: &[&str],
) -> R<Option<ui::Element>> {
    let mut found = Vec::new();
    for b in visible(json!({"under": root.path, "type": "SIButton", "name": name}))? {
        if root.contains(&b) && caption(&b, labels)? {
            found.push(b);
        }
    }
    if found.is_empty() {
        Ok(None)
    } else {
        unique(found, "TacticsManageTeamSelection action button").map(Some)
    }
}

fn close_captured_manager(sheet: &ui::Element, root: &ui::Element, title: Option<&str>) -> bool {
    let Ok(Some(current)) = current_manager(root, title) else {
        return false;
    };
    let Ok(Some(ok_btn)) = captured_manager_button(&current, "button-primary-label", OK_LABEL)
    else {
        return false;
    };
    if !ok_btn.enabled {
        return false;
    }
    let guard = json!({
        "path": ok_btn.path,
        "expect": "button-primary-label",
        "expect_type": "SIButton",
    });
    if bridge::request("ui_press", guard.as_object().unwrap().clone()).is_err() {
        return false;
    }
    verified("close TacticsManageTeamSelection", || {
        require_sheet(sheet)?;
        Ok(captured_manager()?.is_none().then_some(()))
    })
    .is_ok()
}

fn captured_row_label(root: &ui::Element, name: &str) -> R<ui::Element> {
    let view = captured_view(root)?
        .ok_or_else(|| unavailable("TacticsManageTeamSelection preset list missing"))?;
    let matches: Vec<ui::Element> = texts(root)?
        .into_iter()
        .filter(|n| {
            view.contains(n)
                && n.ancestors
                    .iter()
                    .map(String::as_str)
                    .take(MANAGER_SCROLL.len() + 1)
                    .eq(std::iter::once("View").chain(MANAGER_SCROLL.iter().copied()))
                && n.name.as_deref() != Some("TooltipLabel")
                && ui::plain(n).as_deref() == Some(name)
        })
        .collect();
    unique(matches, "exact preset row in TacticsManageTeamSelection")
}

fn rename_form() -> R<Option<(ui::Element, ui::Element)>> {
    let Some(root) = maybe_panel(&["GenericModalDialog"])? else {
        return Ok(None);
    };
    let titles = named(&root, &["dialog-title"])?;
    if titles.is_empty() {
        return Ok(None);
    }
    if titles.len() != 1
        || !ui::plain(&titles[0]).is_some_and(|t| ui::matches_any(&t, RENAME_MODAL_TITLE))
    {
        return Err(unavailable("a different modal is open; not confirming"));
    }
    let editors = visible(json!({"under": root.path, "type": "BindableTextEditBox"}))?;
    let fields: Vec<_> = visible(json!({"under": root.path, "type": "TextField"}))?
        .into_iter()
        .filter(|n| {
            n.enabled && (n.under("BindableTextEditBox") || editors.iter().any(|e| e.contains(n)))
        })
        .collect();
    if fields.is_empty() {
        return Ok(None);
    }
    let field = unique(fields, "rename selection BindableTextEditBox/TextField")?;
    Ok(Some((root, field)))
}

fn modal_ok(root: &ui::Element) -> R<Option<ui::Element>> {
    let containers = named(root, &["si-visible-primary"])?;
    let mut matches = Vec::new();
    for b in modal_buttons(root, "buttons-button-primary-default")? {
        if b.enabled && containers.iter().any(|c| c.contains(&b)) && caption(&b, OK_LABEL)? {
            matches.push(b);
        }
    }
    if matches.is_empty() {
        Ok(None)
    } else {
        unique(
            matches,
            "Ok button inside this modal's visible primary branch",
        )
        .map(Some)
    }
}

fn rename_in_captured_manager(
    sheet: &ui::Element,
    root: &ui::Element,
    title: Option<&str>,
    name: &str,
    new_name: &str,
) -> ToolResult {
    let before = manager_names(root)?;
    if before.iter().any(|n| n.eq_ignore_ascii_case(new_name)) {
        close_captured_manager(sheet, root, title);
        return Err(unavailable("the requested new name is in use"));
    }
    if !unique_label(&before, name) {
        close_captured_manager(sheet, root, title);
        return Err(unavailable("preset missing or ambiguous"));
    }
    // Select the target row in TacticsManageTeamSelection.
    let row = captured_row_label(root, name)?;
    let select_req = json!({
        "path": row.path,
        "exact_text": row.text,
        "expect_type": "SIText",
    });
    bridge::request("ui_press", select_req.as_object().unwrap().clone())?;

    // Wait for Rename button to become enabled, then double-check and press it once.
    let rename_btn = verified("enable Rename button in TacticsManageTeamSelection", || {
        require_sheet(sheet)?;
        let Some(cur) = current_manager(root, title)? else {
            return Err(unavailable(
                "TacticsManageTeamSelection closed before rename",
            ));
        };
        if manager_names(&cur)? != before {
            return Err(unavailable("preset list changed before rename"));
        }
        Ok(
            captured_manager_button(&cur, "button-secondary-leading-icon-label", RENAME_BUTTON)?
                .filter(|b| b.enabled),
        )
    })?;
    let resolve_rename = || -> R<ui::Element> {
        require_sheet(sheet)?;
        let cur = current_manager(root, title)?
            .ok_or_else(|| unavailable("TacticsManageTeamSelection closed before rename"))?;
        if manager_names(&cur)? != before {
            return Err(unavailable("preset list changed before rename"));
        }
        captured_manager_button(&cur, "button-secondary-leading-icon-label", RENAME_BUTTON)?
            .filter(|b| b.enabled && b.path == rename_btn.path)
            .ok_or_else(|| unavailable("Rename button changed or disabled"))
    };
    let r1 = resolve_rename()?;
    let r2 = resolve_rename()?;
    if r1 != r2 {
        return Err(unavailable("Rename button changed before dispatch"));
    }
    bridge::request(
        "ui_press",
        json!({
            "path": r2.path,
            "expect": "button-secondary-leading-icon-label",
            "expect_type": "SIButton",
        })
        .as_object()
        .unwrap()
        .clone(),
    )?;

    // Fill Rename Team Selection modal.
    let (modal, field) = verified("Rename Team Selection editor", rename_form)?;
    bridge::ui_set_value(&field.path, json!(new_name))?;
    verified("bind new preset name and enable Ok", || {
        let Some((m, f)) = rename_form()? else {
            return Ok(None);
        };
        if m.path != modal.path || f.path != field.path {
            return Err(unavailable("rename form replaced"));
        }
        Ok((f.value.as_deref() == Some(new_name) && modal_ok(&m)?.is_some()).then_some(()))
    })?;
    let resolve_ok = || -> R<ui::Element> {
        require_sheet(sheet)?;
        let (m, f) = rename_form()?.ok_or_else(|| unavailable("rename editor closed"))?;
        if m.path != modal.path || f.path != field.path || f.value.as_deref() != Some(new_name) {
            return Err(unavailable("renamed value not bound to the same editor"));
        }
        let primary =
            modal_ok(&m)?.ok_or_else(|| unavailable("no enabled primary Ok in rename modal"))?;
        let cancel = unique(
            modal_buttons(&m, "buttons-button-secondary-default")?,
            "Cancel button on the Rename Team Selection modal",
        )?;
        if !caption(&cancel, CANCEL)? {
            return Err(unavailable(
                "not the Rename Ok/Cancel form; nothing confirmed",
            ));
        }
        Ok(primary)
    };
    let ok1 = resolve_ok()?;
    let ok2 = resolve_ok()?;
    if ok1 != ok2 {
        return Err(unavailable("primary Ok button changed; nothing confirmed"));
    }
    let renamed_once = |mut err: crate::reply::ToolError| {
        err.retryable = false;
        err.next(
            "Do not send Rename again. Inspect TacticsManageTeamSelection for the updated name.",
        )
    };
    bridge::request(
        "ui_press",
        json!({
            "path": ok2.path,
            "expect": "buttons-button-primary-default",
            "expect_type": "SIButton",
            "under_named": "si-visible-primary",
        })
        .as_object()
        .unwrap()
        .clone(),
    )
    .map_err(renamed_once)?;

    // Wait for modal close and two stable reads of TacticsManageTeamSelection with exact updated multiset.
    let mut expected = before;
    expected.retain(|n| n != name);
    expected.push(new_name.to_owned());
    expected.sort_unstable();
    let mut stable = false;
    verified("renamed preset in TacticsManageTeamSelection", || {
        require_sheet(sheet)?;
        if maybe_panel(&["GenericModalDialog"])?.is_some() {
            stable = false;
            return Ok(None);
        }
        let Some(cur) = current_manager(root, title)? else {
            return Err(unavailable(
                "TacticsManageTeamSelection closed before read-back",
            ));
        };
        let mut xs = manager_names(&cur)?;
        xs.sort_unstable();
        if xs == expected {
            if stable {
                return Ok(Some(()));
            }
            stable = true;
            return Ok(None);
        }
        stable = false;
        Ok(None)
    })
    .map_err(renamed_once)?;
    let closed = close_captured_manager(sheet, root, title);
    Ok(json!({
        "action": "rename",
        "previous": name,
        "name": new_name,
        "verified": true,
        "changed": true,
        "manager_closed": closed
    }))
}

#[cfg(test)]
mod tests;
