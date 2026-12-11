//! The national-team tab of Advanced Setup (#266). Identify controls by their measured
//! bindings; the caller supplies the visible nation/continent labels in the game's language.
use super::*;
use crate::game::visible_actions::visible;

const STEP: &str = "national_team";
const VARIABLES: &str = "ContinentVariables";

fn only<T>(mut rows: Vec<T>, what: &str) -> Result<Option<T>, ToolError> {
    match rows.len() {
        0 => Ok(None),
        1 => Ok(rows.pop()),
        count => Err(not_confirmed(
            STEP,
            format!("{count} visible {what}; refusing to guess"),
        )),
    }
}

fn one<T>(rows: Vec<T>, what: &str) -> Result<T, ToolError> {
    only(rows, what)?.ok_or_else(|| not_confirmed(STEP, format!("no visible {what}")))
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn variables() -> Result<Option<Element>, ToolError> {
    only(
        shown(json!({"name": VARIABLES}))?
            .into_iter()
            .filter(|e| e.under("AdvancedSNationContent") || e.under("NationContent"))
            .collect(),
        "national-team continent controls",
    )
}

fn continent(root: &Element) -> Result<Option<String>, ToolError> {
    Ok(only(
        shown(json!({"type":"SIText","name":"Continent","under":root.path}))?
            .into_iter()
            .filter(|e| e.under("SelectionField"))
            .collect(),
        "continent label",
    )?
    .and_then(|e| plain(&e)))
}

fn open_nation_tab() -> Result<Element, ToolError> {
    if let Some(root) = variables()? {
        return Ok(root);
    }
    let tab = one(
        shown(json!({"name":"NationTabButton"}))?
            .into_iter()
            .filter(|e| e.enabled && e.under("TabButtons") && e.under("NationVisible"))
            .collect(),
        "Nation tab",
    )?;
    // The named tab may be the button itself or the wrapper of its unique button.
    let button = one(
        shown(json!({"type":"SIButton","under":tab.path}))?
            .into_iter()
            .filter(|e| e.enabled)
            .collect(),
        "button on the Nation tab",
    )?;
    press(&button)?;
    wait_for(STEP, "the national-team tab to bind", variables)
}

fn set_continent(root: &Element, want: &str) -> Result<(), ToolError> {
    if continent(root)?.is_some_and(|s| same(&s, want)) {
        return Ok(());
    }
    let dd = one(
        shown(json!({"type":"SIDropdown","under":root.path}))?
            .into_iter()
            .filter(|e| e.enabled && e.under("SelectedleagueDropdown"))
            .collect(),
        "continent dropdown",
    )?;
    let list = open_list(STEP, || press(&dd))?;
    let rows = visible(json!({"type":"DropdownRow","under":list}))?;
    let texts = visible(json!({"type":"SIText","under":list}))?;
    let row = one(
        rows.into_iter()
            .filter(|row| row.enabled && parent(&row.path) == list)
            .filter(|row| {
                texts.iter().any(|text| {
                    row.contains(text) && plain(text).is_some_and(|label| same(&label, want))
                })
            })
            .collect(),
        &format!("continent option {want:?}"),
    )?;
    // The popup is a separate tree. The DropdownRow can receive a navigation submit
    // without activating the inner SIButton. Press the option's own control, not its
    // text, a neighbouring row, or a button on the underlying screen.
    let buttons = visible(json!({"type":"SIButton","under":row.path}))?;
    let control = match only(buttons, "buttons in the requested continent option")? {
        Some(button) if button.enabled && !button.under(CHILD_DROPDOWN) => button,
        Some(_) => {
            return Err(not_confirmed(
                STEP,
                "continent option is not a selectable leaf",
            ));
        }
        None => row, // Flat popups handle submission on the row itself.
    };
    press(&control)?;
    wait_for(STEP, "the chosen continent in the dropdown", || {
        let Some(root) = variables()? else {
            return Ok(None);
        };
        Ok(continent(&root)?.filter(|s| same(s, want)))
    })?;
    Ok(())
}

fn nation_table() -> Result<Option<Element>, ToolError> {
    let Some(root) = variables()? else {
        return Ok(None);
    };
    only(
        shown(json!({"type":"StreamedTable","under":root.path}))?,
        "national-team table",
    )
}

// A unique visible name is not enough: select only a radio owned by that very row.
// The SelectionCell's parent is the streamed row (as in the fixture and save lists).
// In layouts with an extra cell wrapper, use the direct child of the list content
// container that contains the name; never use the nearest radio in the entire table.
fn target(table: &Element, want: &str) -> Result<Option<Element>, ToolError> {
    let names = visible(json!({"name":"text","type":"SIText","under":table.path}))?
        .into_iter()
        .filter(|e| e.under("Nation"))
        .collect::<Vec<_>>();
    let Some(name) = only(
        names
            .iter()
            .filter(|e| plain(e).is_some_and(|s| same(&s, want)))
            .collect(),
        &format!("rows for {want:?}"),
    )?
    else {
        return Ok(None);
    };
    let cells = visible(json!({"type":"SelectionCell","under":table.path}))?;
    let contains = |row: &str, e: &Element| e.path.starts_with(&format!("{row}/"));
    let valid_row = |row: &str| {
        row != table.path
            && names.iter().filter(|n| contains(row, n)).count() == 1
            && cells.iter().filter(|c| contains(row, c)).count() == 1
    };
    let direct = cells.iter().find(|c| {
        let row = parent(&c.path);
        contains(row, name) && valid_row(row)
    });
    let cell = if let Some(cell) = direct {
        cell
    } else {
        let roots = visible(json!({"name":"unity-content-container","under":table.path}))?;
        let row = roots
            .iter()
            .filter_map(|root| {
                let below = name
                    .path
                    .strip_prefix(root.path.as_str())?
                    .strip_prefix('/')?;
                let first = below.split_once('/')?.0;
                let row = format!("{}/{first}", root.path);
                valid_row(&row).then_some(row)
            })
            .max_by_key(String::len);
        let Some(row) = row else {
            return Err(not_confirmed(
                STEP,
                "no unique row-owned selection cell for the requested nation",
            ));
        };
        one(
            cells.iter().filter(|e| contains(&row, e)).collect(),
            "row selection cell",
        )?
    };
    one(
        visible(json!({"type":"ExpandedToggle","under":cell.path}))?,
        "radio in the requested nation's row",
    )
    .map(Some)
}

fn selected() -> Result<Option<String>, ToolError> {
    Ok(only(
        shown(json!({"name":"NationName","type":"SIText"}))?
            .into_iter()
            .filter(|e| e.under("NationIconAndName") && e.under("NameAndRankContent"))
            .collect(),
        "selected national-team header",
    )?
    .and_then(|e| plain(&e)))
}

pub(super) fn run(args: &Value) -> ToolResult {
    let want = text_arg(args, "nation").ok_or_else(|| {
        ToolError::invalid(
            "national-team selection requires a nonempty nation",
            "Pass the country's exact displayed name.",
        )
    })?;
    if ["club", "league", "gender", "seed"]
        .iter()
        .any(|k| args.get(k).is_some())
        || ["random_nation", "random_league"]
            .iter()
            .any(|k| args[k].as_bool() == Some(true))
    {
        return Err(ToolError::invalid(
            "club, league, gender and random choices do not select a national team",
            "Pass team_type: nation, nation and optionally continent.",
        ));
    }
    let root = open_nation_tab()?;
    if let Some(want) = text_arg(args, "continent") {
        set_continent(&root, want)?;
    }
    let table = wait_for(STEP, "the national-team table to bind", nation_table)?;
    wait_for(STEP, "visible nation rows to bind", || {
        let any = shown(json!({"type":"SIText","name":"text","under":table.path}))?
            .iter()
            .any(|e| e.under("Nation") && plain(e).is_some());
        Ok(any.then_some(()))
    })?;
    let read = || target(&table, want);
    let mut found = read()?;
    if found.is_none() {
        let scrolls = shown(json!({"type":"SIScrollView","under":table.path}))?;
        if let Some(scroll) = only(scrolls, "national-team table scroll view")? {
            found = scan_list(&scroll.path, LIST_STEP, LIST_VIEWS, read)?;
        }
    }
    let radio = found.ok_or_else(|| {
        not_confirmed(
            STEP,
            format!("no visible row for {want:?}; pass the continent and nation as displayed"),
        )
    })?;
    // Re-resolve the pair immediately before the single write: virtualised rows may rebind.
    let current = target(&table, want)?
        .filter(|e| e.path == radio.path)
        .ok_or_else(|| {
            not_confirmed(
                STEP,
                "the requested national-team row changed before selection",
            )
        })?;
    if current.value.as_deref() != Some("true") {
        if !current.enabled {
            return Err(not_confirmed(
                STEP,
                "the requested national-team row is disabled",
            ));
        }
        press(&current)?;
    }
    let chosen = wait_for(STEP, "the requested nation in NationIconAndName", || {
        let Some(view) = nation_table()? else {
            return Ok(None);
        };
        let checked = target(&view, want)?.is_some_and(|e| e.value.as_deref() == Some("true"));
        Ok(selected()?.filter(|s| checked && same(s, want)))
    })?;
    let active_continent = variables()?
        .map(|root| continent(&root))
        .transpose()?
        .flatten();
    let start_world = args["start_world"].as_bool().unwrap_or(false);
    let (screen, profile, next_step) = if start_world {
        let next = one(
            shown(json!({"type":"SIButton","name":"buttons-button-primary-default"}))?
                .into_iter()
                .filter(|e| e.enabled && e.under("NationNext"))
                .collect(),
            "enabled NationNext button",
        )?;
        press(&next)?;
        wait_for_panel("profile", PROFILES)?;
        let profile = selected_profile(&shown(json!({"name":PROFILE_FIRST_NAME}))?)?;
        press(&start_game_button(true)?)?;
        wait_for_panel_tries("world", WORLD_CREATION, DATABASE_TRIES)?;
        (
            WORLD_CREATION,
            profile,
            "The world is being created; call game_new_career_begin when ready.",
        )
    } else {
        (
            ADVANCED_CHOOSE_TEAM,
            None,
            "The nation is selected. Review it in the game or repeat with start_world: true and apply: true.",
        )
    };
    Ok(
        json!({"team_type":"nation","nation":{"nation":chosen,"continent":active_continent},
        "verified":true,"screen":screen,"profile":profile,"next_step":next_step}),
    )
}

#[cfg(test)]
mod tests;
