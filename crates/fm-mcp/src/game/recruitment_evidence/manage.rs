//! Create and delete named shortlists on RecruitmentShortlistTool (#164).
//! Both operations require RecruitmentShortlistTool open and unobscured, verify
//! every modal/button before dispatch, and confirm the resulting shortlist list
//! across independent stable read-backs.
use super::super::{bridge, ui, visible_actions::*};
use super::{
    DROPDOWN_ROW, FLOATING_LAYER, GENERIC_MODAL, MODAL_LAYER, SHORTLIST, active_title, known,
    lists, require_unobscured_shortlist, same_source, select,
};
use crate::reply::ToolResult;
use serde_json::{Value, json};

const TITLE_AND_OPTIONS: &str = "shortlist-title-and-options";
const CREATE_BUTTON: &str = "create-shortlist-button";
const CREATE_DIALOG: &str = "CreateShortlistDialog";
const OPTIONS_DROPDOWN: &str = "shortlist-options-dropdown";
const CREATE_CONFIRM_BTN: &str = "button-primary-label";
const CREATE_CANCEL_BTN: &str = "button-secondary-label";
const DELETE_CONFIRM_BTN: &str = "buttons-button-primary-default";
const DELETE_LABELS: &[&str] = &["Delete Shortlist", "Apagar Lista Preferencial"];

fn is_delete_label(text: &str) -> bool {
    let trimmed = text.trim();
    DELETE_LABELS
        .iter()
        .any(|label| trimmed.eq_ignore_ascii_case(label))
}

fn same_multiset(mut a: Vec<String>, mut b: Vec<String>) -> bool {
    a.sort();
    b.sort();
    a == b
}

fn read_lists_snapshot() -> R<(String, Vec<String>)> {
    let snap = lists(&json!({}))?;
    let active = snap["active"]
        .as_str()
        .ok_or_else(|| unavailable("shortlists_list returned no active shortlist"))?
        .to_string();
    let selectable = snap["selectable"]
        .as_array()
        .ok_or_else(|| unavailable("shortlists_list returned no selectable list"))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| unavailable("shortlists_list returned a non-string entry"))
        })
        .collect::<R<Vec<_>>>()?;
    Ok((active, selectable))
}

fn find_create_button(root: &ui::Element) -> R<ui::Element> {
    let header = unique(
        named(root, &[TITLE_AND_OPTIONS])?,
        "shortlist header container",
    )?;
    let button = unique(
        visible(json!({"under": header.path, "name": CREATE_BUTTON, "type": "SIButton"}))?
            .into_iter()
            .filter(|el| root.contains(el) && header.contains(el))
            .collect(),
        "create shortlist button",
    )?;
    if !button.enabled {
        return Err(unavailable("create shortlist button is disabled"));
    }
    Ok(button)
}

fn find_options_dropdown(root: &ui::Element) -> R<ui::Element> {
    let header = unique(
        named(root, &[TITLE_AND_OPTIONS])?,
        "shortlist header container",
    )?;
    let container = unique(
        named(&header, &[OPTIONS_DROPDOWN])?
            .into_iter()
            .filter(|el| root.contains(el) && header.contains(el))
            .collect(),
        "shortlist options dropdown container",
    )?;
    let dropdown = unique(
        visible(json!({"under": container.path, "type": "SIDropdown"}))?
            .into_iter()
            .filter(|el| root.contains(el) && container.contains(el))
            .collect(),
        "shortlist options dropdown",
    )?;
    if !dropdown.enabled {
        return Err(unavailable("shortlist options dropdown is disabled"));
    }
    Ok(dropdown)
}

fn visible_dropdown_rows() -> R<Vec<ui::Element>> {
    visible(json!({"type": DROPDOWN_ROW}))
}

fn close_options_dropdown(dropdown: &ui::Element) -> R<()> {
    if visible_dropdown_rows()?.is_empty() {
        return Ok(());
    }
    click(dropdown)?;
    ui::poll_for(ui::READ_BACK_TRIES, || {
        Ok(visible_dropdown_rows()?.is_empty().then_some(()))
    })?
    .ok_or_else(|| unavailable("shortlist options dropdown did not close"))
}

fn find_create_dialog() -> R<Option<ui::Element>> {
    let mut dialogs = Vec::new();
    for layer in visible(json!({"name": MODAL_LAYER}))? {
        dialogs.extend(
            visible(json!({"under": layer.path, "name": CREATE_DIALOG}))?
                .into_iter()
                .filter(|el| layer.contains(el)),
        );
    }
    if dialogs.is_empty() {
        return Ok(None);
    }
    Ok(Some(unique(dialogs, "CreateShortlistDialog")?))
}

fn cancel_create_dialog(dialog: &ui::Element) {
    if let Ok(cancel) = dialog_button(dialog, CREATE_CANCEL_BTN, "create shortlist cancel")
        && click(&cancel).is_ok()
    {
        let _ = ui::poll_for(ui::READ_BACK_TRIES, || {
            Ok(find_create_dialog()?.is_none().then_some(()))
        });
    }
}

fn dialog_button(dialog: &ui::Element, name: &str, label: &str) -> R<ui::Element> {
    let btn = unique(
        visible(json!({"under": dialog.path, "name": name, "type": "SIButton"}))?
            .into_iter()
            .filter(|el| dialog.contains(el))
            .collect(),
        label,
    )?;
    if !btn.enabled {
        return Err(unavailable(format!("{label} is disabled")));
    }
    Ok(btn)
}

fn create(name: &str) -> ToolResult {
    require_unobscured_shortlist()?;
    if !visible_dropdown_rows()?.is_empty() {
        return Err(unavailable(
            "another dropdown menu is already open on RecruitmentShortlistTool",
        ));
    }
    let root = panel(SHORTLIST)?;
    let (before_active, before_selectable) = read_lists_snapshot()?;
    if before_selectable
        .iter()
        .any(|existing| existing.to_lowercase() == name.to_lowercase())
    {
        return Err(unavailable(format!(
            "a shortlist named {name:?} already exists"
        )));
    }

    // Re-resolve panel, title and create button across two stable reads before pressing.
    let resolve_create = || -> R<ui::Element> {
        require_unobscured_shortlist()?;
        if !visible_dropdown_rows()?.is_empty() {
            return Err(unavailable(
                "another dropdown menu opened on RecruitmentShortlistTool before create",
            ));
        }
        let now = panel(SHORTLIST)?;
        let (cur, _) = active_title(&now)?;
        if !same_source(&root, &now) || cur != before_active {
            return Err(unavailable("shortlist panel changed before create"));
        }
        find_create_button(&now)
    };
    let first = resolve_create()?;
    let second = resolve_create()?;
    if !same_source(&first, &second) {
        return Err(unavailable("create shortlist button moved before press"));
    }
    click(&second)?;

    let dialog = ui::poll_for(ui::READ_BACK_TRIES, find_create_dialog)?
        .ok_or_else(|| unavailable("CreateShortlistDialog did not open"))?;

    let get_field = || -> R<ui::Element> {
        let field = unique(
            visible(json!({"under": dialog.path, "type": "TextField"}))?
                .into_iter()
                .filter(|el| dialog.contains(el))
                .collect(),
            "CreateShortlistDialog name field",
        )?;
        if !field.enabled {
            return Err(unavailable("CreateShortlistDialog name field is disabled"));
        }
        Ok(field)
    };
    let confirm_btn = (|| -> R<ui::Element> {
        let field = get_field()?;
        bridge::ui_set_value(&field.path, json!(name))?;
        let bound = get_field()?;
        if bound.path != field.path || bound.value.as_deref() != Some(name) {
            return Err(unavailable(
                "CreateShortlistDialog name field did not confirm the requested name; cancelled",
            ));
        }
        let ok_a = dialog_button(&dialog, CREATE_CONFIRM_BTN, "create shortlist confirm")?;
        let ok_b = dialog_button(&dialog, CREATE_CONFIRM_BTN, "create shortlist confirm")?;
        if !same_source(&ok_a, &ok_b) {
            return Err(unavailable(
                "create shortlist confirm button moved before press",
            ));
        }
        Ok(ok_b)
    })();
    let ok_b = match confirm_btn {
        Ok(btn) => btn,
        Err(err) => {
            cancel_create_dialog(&dialog);
            return Err(err);
        }
    };
    click(&ok_b)?;

    let mut previous = None;
    verified("create named shortlist", || {
        if find_create_dialog()?.is_some() {
            previous = None;
            return Ok(None);
        }
        require_unobscured_shortlist()?;
        let now = panel(SHORTLIST)?;
        if !same_source(&root, &now) {
            return Err(unavailable(
                "shortlist panel changed during create read-back",
            ));
        }
        let (cur, _) = active_title(&now)?;
        let matched = (cur == name).then_some(cur);
        let stable = matched.is_some() && previous == matched;
        previous = matched;
        Ok(stable.then_some(()))
    })?;

    let (after_active, after_selectable) = read_lists_snapshot()?;
    let mut expected = before_selectable;
    expected.push(name.to_string());
    if after_active != name || !same_multiset(expected, after_selectable.clone()) {
        return Err(ui::not_confirmed(
            "create named shortlist",
            format!(
                "created shortlist {name:?} was not confirmed in the resulting list (active={after_active:?})"
            ),
        ));
    }

    Ok(json!({
        "action": "create",
        "name": name,
        "previous": before_active,
        "active": after_active,
        "selectable": after_selectable,
        "changed": true,
        "verified": true,
        "scope": "recruitment_shortlist_tool"
    }))
}

fn find_delete_option_row() -> R<Option<ui::Element>> {
    let rows = visible_dropdown_rows()?;
    if rows.is_empty() {
        return Err(unavailable(
            "shortlist options dropdown has no visible rows",
        ));
    }
    let mut matches = Vec::new();
    for row in rows {
        if !row.under(FLOATING_LAYER) {
            return Err(unavailable("options dropdown row outside floating layer"));
        }
        let row_texts: Vec<String> = texts(&row)?
            .into_iter()
            .filter(|el| row.contains(el))
            .filter_map(|el| known(&el))
            .collect();
        if row_texts.iter().any(|t| is_delete_label(t)) {
            if !row.enabled {
                return Err(unavailable("Delete Shortlist option is disabled"));
            }
            matches.push(row);
        }
    }
    match matches.len() {
        0 => Ok(None),
        1 => Ok(matches.pop()),
        n => Err(unavailable(format!(
            "expected one visible Delete Shortlist option; found {n}"
        ))),
    }
}

fn delete(name: &str, confirm_delete: bool) -> ToolResult {
    if !confirm_delete {
        return Err(unavailable(
            "confirm_delete:true required to delete a named shortlist",
        ));
    }
    require_unobscured_shortlist()?;
    let root = panel(SHORTLIST)?;
    let (before_active, before_selectable) = read_lists_snapshot()?;
    let matching_count = before_selectable
        .iter()
        .filter(|s| s.as_str() == name)
        .count();
    if matching_count != 1 {
        return Err(unavailable(format!(
            "expected one named shortlist matching {name:?}; found {matching_count}"
        )));
    }
    let switched = before_active != name;
    if switched {
        select(&json!({"name": name}))?;
    }
    let restore_if_switched = || {
        if switched {
            let _ = select(&json!({"name": before_active}));
        }
    };

    // Re-verify active shortlist is the target and no floating menu is already open.
    let dropdown = match (|| -> R<ui::Element> {
        require_unobscured_shortlist()?;
        let now = panel(SHORTLIST)?;
        let (cur_active, _) = active_title(&now)?;
        if !same_source(&root, &now) || cur_active != name {
            return Err(unavailable(
                "target shortlist was not confirmed active before delete",
            ));
        }
        if !visible_dropdown_rows()?.is_empty() {
            return Err(unavailable(
                "another dropdown menu is already open on RecruitmentShortlistTool",
            ));
        }
        find_options_dropdown(&now)
    })() {
        Ok(dd) => dd,
        Err(err) => {
            restore_if_switched();
            return Err(err);
        }
    };
    click(&dropdown)?;

    let opened = ui::poll_for(ui::READ_BACK_TRIES, || {
        require_unobscured_shortlist()?;
        let rows = visible_dropdown_rows()?;
        Ok((!rows.is_empty()).then_some(()))
    })?;
    if opened.is_none() {
        let _ = close_options_dropdown(&dropdown);
        restore_if_switched();
        return Err(unavailable("shortlist options dropdown did not open"));
    }

    let resolve_delete_row = || -> R<Option<ui::Element>> {
        require_unobscured_shortlist()?;
        let p = panel(SHORTLIST)?;
        let (active_now, _) = active_title(&p)?;
        if !same_source(&root, &p) || active_now != name {
            return Err(unavailable("active shortlist changed before delete"));
        }
        find_delete_option_row()
    };
    let cleanup_pre_click = || {
        let _ = close_options_dropdown(&dropdown);
        restore_if_switched();
    };
    let del_first = match resolve_delete_row() {
        Ok(row) => row,
        Err(err) => {
            cleanup_pre_click();
            return Err(err);
        }
    };
    let Some(row_a) = del_first else {
        cleanup_pre_click();
        return Err(unavailable(
            "cannot delete this shortlist: Delete Shortlist option is not offered (default shortlists cannot be deleted)",
        ));
    };
    let row_b = match resolve_delete_row() {
        Ok(Some(row)) => row,
        Ok(None) => {
            cleanup_pre_click();
            return Err(unavailable(
                "Delete Shortlist option disappeared before press",
            ));
        }
        Err(err) => {
            cleanup_pre_click();
            return Err(err);
        }
    };
    if !same_source(&row_a, &row_b) {
        cleanup_pre_click();
        return Err(unavailable("Delete Shortlist option moved before press"));
    }
    click(&row_b)?;

    let modal = wait_panel(&[GENERIC_MODAL])?;
    let titles: Vec<String> = named(&modal, &["dialog-title"])?
        .into_iter()
        .filter(|el| modal.contains(el))
        .filter_map(|el| known(&el))
        .collect();
    if titles.len() != 1 || !is_delete_label(&titles[0]) {
        return Err(unavailable(format!(
            "unexpected confirmation dialog after Delete Shortlist ({titles:?}); refusing to confirm"
        )));
    }
    let yes_a = dialog_button(&modal, DELETE_CONFIRM_BTN, "delete shortlist confirm")?;
    let yes_b = dialog_button(&modal, DELETE_CONFIRM_BTN, "delete shortlist confirm")?;
    if !same_source(&yes_a, &yes_b) {
        return Err(unavailable(
            "delete shortlist confirm button moved before press",
        ));
    }
    click(&yes_b)?;

    let mut previous = None;
    verified("delete named shortlist", || {
        if maybe_panel(&[GENERIC_MODAL])?.is_some() {
            previous = None;
            return Ok(None);
        }
        require_unobscured_shortlist()?;
        let p = panel(SHORTLIST)?;
        if !same_source(&root, &p) {
            return Err(unavailable(
                "shortlist panel changed during delete read-back",
            ));
        }
        let (cur, _) = active_title(&p)?;
        let matched = (cur != name).then_some(cur);
        let stable = matched.is_some() && previous == matched;
        previous = matched;
        Ok(stable.then_some(()))
    })?;

    let (after_active, after_selectable) = read_lists_snapshot()?;
    let expected_remaining: Vec<String> = before_selectable
        .into_iter()
        .filter(|old| old != name)
        .collect();
    if after_active == name || !same_multiset(expected_remaining, after_selectable.clone()) {
        return Err(ui::not_confirmed(
            "delete named shortlist",
            format!(
                "deletion of shortlist {name:?} was not confirmed in the resulting list (active={after_active:?})"
            ),
        ));
    }

    Ok(json!({
        "action": "delete",
        "name": name,
        "previous": before_active,
        "active": after_active,
        "selectable": after_selectable,
        "changed": true,
        "verified": true,
        "scope": "recruitment_shortlist_tool"
    }))
}

pub(crate) fn run(v: &Value) -> ToolResult {
    let action = required(v, "action")?;
    let name = required(v, "name")?;
    match action {
        "create" => create(name),
        "delete" => delete(name, v["confirm_delete"].as_bool().unwrap_or(false)),
        _ => Err(unavailable(format!("unknown shortlist action {action:?}"))),
    }
}

#[cfg(test)]
mod tests;
