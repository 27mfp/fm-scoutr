//! Change the client language through the Preferences UI. Never touch the settings file.
use crate::game::ui::{
    Element, WAIT_TRIES, not_confirmed, panel_open, plain, poll_for, shown, wait_for,
    wait_for_panel, wait_for_panel_closed,
};
use crate::game::{bridge, labels};
use crate::reply::{ToolError, ToolResult};
use serde_json::{Value, json};

const CARD: &str = "PreferencesFMMenuCard";
const DETAILED_TAB: &str = "AllPreferencesOverviewPreferencesFMMenuCardGridCompositionSet";
const TAB_BUTTON: &str = "navigation-tab-default-default";
const MENU: &str = "FMMenuDropdown";
const ROW: &str = "FMMenuDropdownRowBody";

fn one(mut els: Vec<Element>, what: &str) -> Result<Option<Element>, ToolError> {
    match els.len() {
        0 => Ok(None),
        1 => Ok(els.pop()),
        _ => Err(not_confirmed(
            CARD,
            format!("ambiguous {what}; no control was chosen"),
        )),
    }
}
fn named(name: &str, under: Option<&str>) -> Result<Option<Element>, ToolError> {
    let mut q = json!({"name":name});
    if let Some(root) = under {
        q["under"] = json!(root);
    }
    one(shown(q)?, name)
}
fn named_wait(name: &str, under: Option<&str>) -> Result<Element, ToolError> {
    wait_for(CARD, name, || named(name, under))
}
fn press_expected(el: &Element, expected: &str) -> Result<(), ToolError> {
    bridge::ui_press(&el.path, Some(expected), false).map(|_| ())
}
fn visible_text(e: &Element) -> Option<String> {
    e.shown
        .then(|| plain(e))
        .flatten()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}
fn preferences_row(els: Vec<Element>) -> Result<Option<Element>, ToolError> {
    // The FM menu renders each action in the same row template. No unique action id
    // or preference-row slot was recorded; use only the two observed labels in that row.
    one(
        els.into_iter()
            .filter(|e| {
                e.enabled
                    && e.under(ROW)
                    && visible_text(e)
                        .is_some_and(|s| labels::is_label(&s, &["Preferências", "Preferences"]))
            })
            .collect(),
        "Preferences menu row",
    )
}
fn open() -> Result<Element, ToolError> {
    let menu = wait_for(CARD, "the FM menu dropdown", || {
        one(
            shown(json!({"type":"SIDropdown"}))?
                .into_iter()
                .filter(|e| e.enabled && e.under(MENU))
                .collect(),
            "FM menu",
        )
    })?;
    bridge::ui_press(&menu.path, menu.name.as_deref(), false)?;
    let entry = wait_for(
        CARD,
        "the Preferences action inside the open FM menu",
        || {
            let mut texts = vec![];
            for row in shown(json!({"name":ROW,"limit":40}))? {
                texts.extend(shown(json!({"under":row.path,"type":"SIText","limit":8}))?);
            }
            preferences_row(texts)
        },
    )?;
    let expect = visible_text(&entry)
        .ok_or_else(|| not_confirmed(CARD, "the preference row lost its label"))?;
    press_expected(&entry, &expect)?;
    wait_for_panel(CARD, CARD)?;
    named_wait(CARD, None)
}
// In build 27154886 all General preferences reuse Dropdown and SelectionField.
// Match the title in its template, then join title and field by the nearest
// actual Dropdown path, not by their order, partial path or displayed value.
fn formats_language_field(root: &Element) -> Result<Option<Element>, ToolError> {
    let mut fields = Vec::new();
    for block in
        crate::game::ui::find(json!({"under":root.path, "name":"FormatsPreferencesBlock"}))?
    {
        let titles = shown(json!({"under":block.path, "name":"title", "type":"SIText"}))?;
        let title = one(
            titles
                .into_iter()
                .filter(|t| {
                    t.ancestors.iter().map(String::as_str).take(4).eq([
                        "Dropdown",
                        "TemplateContainer",
                        "General",
                        "FormatsPreferencesBlock",
                    ]) && visible_text(t).is_some_and(|s| {
                        labels::is_label(&s, &["Idioma do Jogo", "Language", "Game Language"])
                    })
                })
                .collect(),
            "Game Language title in Formats / General",
        )?;
        let Some(title) = title else { continue };
        // Structural containers can have zero bounds while their children are
        // visible. The title and the enabled field, not the wrapper, must show.
        let rows = crate::game::ui::find(json!({"under":block.path, "name":"Dropdown"}))?;
        let Some(row) = rows
            .iter()
            .filter(|r| r.contains(&title))
            .max_by_key(|r| r.path.len())
        else {
            continue;
        };
        fields.extend(
            shown(json!({"under":row.path, "name":"SelectionField"}))?
                .into_iter()
                .filter(|f| {
                    f.enabled
                        && !rows
                            .iter()
                            .any(|nested| row.contains(nested) && nested.contains(f))
                }),
        );
    }
    one(fields, "Game Language SelectionField in Formats / General")
}

fn language_field(root: &Element) -> Result<Option<Element>, ToolError> {
    if let Some(field) = formats_language_field(root)? {
        return Ok(Some(field));
    }
    // Older layouts give the setting itself a stable name.
    let Some(region) = named("RegionPreferences", Some(&root.path))? else {
        return Ok(None);
    };
    let Some(setting) = named("LanguageSetting", Some(&region.path))? else {
        return Ok(None);
    };
    Ok(named("SelectionField", Some(&setting.path))?.filter(|field| field.enabled))
}

fn detailed_tab(root: &Element) -> Result<Option<Element>, ToolError> {
    // Quick and Detailed reuse the same tab-button name. Only press the button
    // under the Detailed composition in this card's tab bar, never a translated
    // label, a content-pane template, or a button on another Preferences panel.
    one(
        shown(json!({"under":root.path,"name":TAB_BUTTON}))?
            .into_iter()
            .filter(|e| e.enabled && e.under(DETAILED_TAB) && e.under("TabButtons"))
            .collect(),
        "Detailed preferences tab",
    )
}

const SECTION_BUTTON: &str = "DetailedPreferencesTabButton";
const FORMATS: &str = "FormatsTabButton";
const ALL: &str = "AllPreferencesTabButton";

/// Pick a visible button in the nested tab strip by its nearest named ancestors.
/// A label, content pane or another tab group can carry the same section name.
fn region_tab(
    root: &Element,
    sections: &[&'static str],
) -> Result<Option<(&'static str, Element)>, ToolError> {
    let buttons = shown(json!({"under":root.path, "name":SECTION_BUTTON}))?;
    for &section in sections {
        let matches = buttons.iter().filter(|e| {
            e.enabled
                && e.ancestors.iter().map(String::as_str).take(3).eq([
                    section,
                    "TabButtons",
                    "FMTabGroup",
                ])
        });
        if let Some(tab) = one(matches.cloned().collect(), section)? {
            return Ok(Some((section, tab)));
        }
    }
    Ok(None)
}

enum LanguageLocation {
    Setting(Element),
    Section(&'static str, Element),
}

fn field(root: &Element) -> Result<Element, ToolError> {
    let mut switched = false;
    let location = wait_for(
        CARD,
        "the language setting or a Detailed preferences section",
        || {
            if let Some(lang) = language_field(root)? {
                return Ok(Some(LanguageLocation::Setting(lang)));
            }
            // Detailed opens on Display in FM27. Only the inner strip proves it has
            // bound, even though the outer Detailed button is still on the screen.
            if let Some((section, tab)) = region_tab(root, &[FORMATS, ALL])? {
                return Ok(Some(LanguageLocation::Section(section, tab)));
            }
            if !switched && let Some(tab) = detailed_tab(root)? {
                press_expected(&tab, TAB_BUTTON)?;
                switched = true;
            }
            Ok(None)
        },
    )?;
    Ok(match location {
        LanguageLocation::Setting(lang) => lang,
        LanguageLocation::Section(section, tab) => {
            press_expected(&tab, SECTION_BUTTON)?;
            if let Some(lang) = poll_for(WAIT_TRIES, || language_field(root))? {
                lang
            } else if section == FORMATS
                && let Some((_, all)) = region_tab(root, &[ALL])?
            {
                // Some layouts may expose the setting only under All. Give
                // Formats time to bind first, then press a fresh All button once.
                press_expected(&all, SECTION_BUTTON)?;
                wait_for(
                    CARD,
                    "the Game Language field on the All preferences tab",
                    || language_field(root),
                )?
            } else {
                return Err(not_confirmed(
                    CARD,
                    format!("the Game Language field did not appear under {section}"),
                ));
            }
        }
    })
}
fn read_field(f: &Element) -> Result<String, ToolError> {
    // The selection's rendered text, not the surrounding Dropdown caption or
    // a selected option still visible in the (uncommitted) FloatingElement.
    let mut values: Vec<String> = shown(json!({"under":f.path,"type":"SIText","limit":16}))?
        .iter()
        .filter_map(visible_text)
        .collect();
    if let Some(s) = visible_text(f) {
        values.push(s);
    }
    values.sort();
    values.dedup();
    if values.len() == 1 {
        Ok(values.remove(0))
    } else {
        Err(not_confirmed(
            CARD,
            "the Game Language SelectionField has no unique visible value",
        ))
    }
}
fn option(els: Vec<Element>, want: &str) -> Result<Option<Element>, ToolError> {
    one(
        els.into_iter()
            .filter(|e| {
                e.enabled && visible_text(e).is_some_and(|s| labels::norm(&s) == labels::norm(want))
            })
            .collect(),
        "exact language option",
    )
}
fn same(actual: &str, want: &str) -> bool {
    labels::norm(actual) == labels::norm(want)
}
fn options_after(before: &[String]) -> Result<Option<Element>, ToolError> {
    one(
        shown(json!({"name":"FloatingElement","limit":20}))?
            .into_iter()
            .filter(|e| e.children > 0 && !before.contains(&e.path))
            .collect(),
        "new language menu",
    )
}
fn close_readback_if_possible(root: &Element) -> Result<bool, ToolError> {
    // Only the fresh inspection card; never confirm a second time to dismiss it.
    if let Some(cancel) = named("CancelButton", Some(&root.path))?
        && cancel.enabled
    {
        press_expected(&cancel, "CancelButton")?;
        wait_for_panel_closed(CARD, CARD)?;
        return Ok(true);
    }
    Ok(false)
}
pub fn preferences_set(args: &Value) -> ToolResult {
    let want = args["language"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "language is required",
                "Pass the exact display-language label from the selector, e.g. English.",
            )
        })?;
    // The common guard normally returns the preview without even requesting game_state.
    if args["apply"].as_bool() != Some(true) {
        return Ok(json!({"applied":false,"dry_run":true,"planned":{"language":want}}));
    }
    if panel_open(CARD)? {
        return Err(not_confirmed(
            CARD,
            "Preferences is already open; finish or cancel any unsaved edits before calling apply",
        ));
    }
    let card = open()?;
    let current = field(&card)?;
    let previous = read_field(&current)?;
    if same(&previous, want) {
        let closed = close_readback_if_possible(&card)?;
        return Ok(
            json!({"applied":false,"changed":false,"verified":true,"previous":previous,"language":previous,"preferences_left_open":!closed}),
        );
    }
    let before: Vec<_> = shown(json!({"name":"FloatingElement","limit":20}))?
        .into_iter()
        .filter(|e| e.children > 0)
        .map(|e| e.path)
        .collect();
    press_expected(&current, "SelectionField")?;
    let menu = wait_for(CARD, "the language field opening its menu", || {
        options_after(&before)
    })?;
    let entry = wait_for(
        CARD,
        "the requested exact language in the selection menu",
        || {
            option(
                shown(json!({"under":menu.path,"type":"SIText","limit":200}))?,
                want,
            )
        },
    )?;
    let expect = visible_text(&entry)
        .ok_or_else(|| not_confirmed(CARD, "selected option lost its label"))?;
    press_expected(&entry, &expect)?;
    // Reacquire the field: the dropdown press can rebuild it. Never confirm a
    // partially matched language or a form that did not actually take the selection.
    let f = field(&card)?;
    wait_for(CARD, "the requested language staged in its field", || {
        let observed = read_field(&f)?;
        Ok(same(&observed, want).then_some(()))
    })?;
    let confirm = named_wait("ConfirmButton", Some(&card.path))?;
    if !confirm.enabled {
        return Err(not_confirmed(
            CARD,
            "the Preferences confirmation button is disabled",
        ));
    }
    press_expected(&confirm, "ConfirmButton")?;
    wait_for_panel_closed(CARD, CARD)?;
    // Require a new Preferences card, not the staged value on the previous card.
    let fresh=open().map_err(|_|not_confirmed(CARD,"confirmation was sent but Preferences could not be reopened; inspect the language before retrying"))?;
    let actual = read_field(&field(&fresh)?)?;
    if !same(&actual, want) {
        return Err(not_confirmed(
            CARD,
            format!("requested {want:?}; the reopened Preferences shows {actual:?}"),
        ));
    }
    let closed = close_readback_if_possible(&fresh)?;
    Ok(
        json!({"applied":true,"changed":true,"verified":true,"previous":previous,"language":actual,"preferences_left_open":!closed}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn e(text: &str, path: &str, shown: bool, anc: &[&str]) -> Element {
        Element::parse(&json!({"text":text,"path":path,"shown":shown,"ancestors":anc}))
    }
    #[test]
    fn only_open_menu_rows_and_exact_language_options() {
        for language in ["Preferências", "Preferences"] {
            let row = preferences_row(vec![
                e(language, "0", true, &[]),
                e(language, "1", false, &[ROW]),
                e(language, "2", true, &[ROW]),
            ])
            .unwrap()
            .unwrap();
            assert_eq!(row.path, "2");
        }
        let choices = vec![
            e("English (US)", "a", true, &[]),
            e("English", "b", true, &[]),
            e("English", "c", false, &[]),
        ];
        assert_eq!(
            option(choices.clone(), "english").unwrap().unwrap().path,
            "b"
        );
        assert!(option(choices, "Eng").unwrap().is_none());
        assert!(
            option(
                vec![e("English", "a", true, &[]), e("English", "b", true, &[])],
                "English"
            )
            .is_err()
        );
    }
    #[test]
    fn dry_run_never_requires_a_bridge_or_reports_an_applied_change() {
        let preview = preferences_set(&json!({"language":"English","apply":false})).unwrap();
        assert_eq!(preview["dry_run"], true);
        assert_eq!(preview["applied"], false);
    }

    const FORMATS_BLOCK_PATH: &str = "0/2/2/1/0";
    const FORMATS_ROW: &str = "0/2/2/1/0/0/0/0/1/0";
    const FORMATS_FIELD: &str = "0/2/2/1/0/0/0/0/1/0/1/0/0/0/0/0/0";

    /// The title and the value are not parent and child. The live title is two
    /// path segments below Dropdown; six named ancestors on the value don't
    /// even reach that Dropdown. Their shared path identifies the owning row.
    fn formats_rows(caption: &str, staged: &str) -> Vec<Value> {
        use crate::game::ui::fake::element;
        let mut tree = vec![element(
            FORMATS_BLOCK_PATH,
            Some("FormatsPreferencesBlock"),
            "Box",
            None,
            &[CARD],
        )];
        for (row, group, title, value, shown) in [
            (
                "0/2/2/1/0/0/0/0/0/0",
                "General",
                "Date Format",
                "English",
                true,
            ),
            ("0/2/2/1/0/0/0/0/1/10", "General", caption, "hidden", false),
            ("0/2/2/1/0/0/0/1/0/0", "Currency", caption, "Euro", true),
            (FORMATS_ROW, "General", caption, staged, true),
        ] {
            let field = format!("{row}/1/0/0/0/0/0/0");
            for mut el in [
                element(
                    row,
                    Some("Dropdown"),
                    "TemplateContainer",
                    None,
                    &["TemplateContainer", group, "FormatsPreferencesBlock"],
                ),
                element(
                    &format!("{row}/0/0"),
                    Some("title"),
                    "SIText",
                    Some(title),
                    &[
                        "Dropdown",
                        "TemplateContainer",
                        group,
                        "FormatsPreferencesBlock",
                        "unity-content-container",
                        "unity-content-viewport",
                    ],
                ),
                element(
                    &field,
                    Some("SelectionField"),
                    "SIDropdown",
                    None,
                    &[
                        "dropdown-base-regular-trailing-icon-label",
                        "DropdownChevron",
                        "TemplateContainer",
                        "RightFrame",
                    ],
                ),
                element(
                    &format!("{field}/0/0/1"),
                    Some("text"),
                    "SIText",
                    Some(value),
                    &[
                        "BindingExpect",
                        "SelectionField",
                        "dropdown-base-regular-trailing-icon-label",
                        "DropdownChevron",
                        "TemplateContainer",
                        "RightFrame",
                    ],
                ),
            ] {
                el["shown"] = json!(shown);
                tree.push(el);
            }
        }
        tree
    }

    #[test]
    fn formats_never_borrows_a_neighbouring_or_nested_selection_field() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        use crate::game::ui::fake;
        let mut tree = formats_rows("Idioma do Jogo", "Português");
        tree.retain(|el| el["path"].as_str() != Some(FORMATS_FIELD));
        let nested = format!("{FORMATS_ROW}/1/2");
        tree.push(fake::element(
            &nested,
            Some("Dropdown"),
            "Box",
            None,
            &["RightFrame", "Dropdown"],
        ));
        tree.push(fake::element(
            &format!("{nested}/1"),
            Some("SelectionField"),
            "SIDropdown",
            None,
            &["Dropdown"],
        ));
        let server = ScriptedServer::start(move |line| {
            let r: Value = serde_json::from_str(line).unwrap();
            assert_eq!(r["op"], "ui_find");
            json!({"id":r["id"], "ok":true, "result":fake::find(&tree,&r)}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        assert!(
            formats_language_field(&e("", "0/2", true, &[]))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn apply_reopens_preferences_to_read_back_and_refuses_a_reverted_value() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        use crate::game::ui::fake;
        // Some skins open on the region already; the live #228 tree instead
        // starts on Quick, then Detailed -> Display, including after reopening.
        for (quick, persist, route) in [
            (true, true, "live-pt"),
            (true, true, "live-en"),
            (true, false, "live-pt"),
            (true, true, "formats"),
            (true, false, "formats"),
            (true, true, "all-only"),
            (true, true, "formats-then-all"),
            (false, true, "formats"),
            (false, true, "direct"),
        ] {
            let mut menu = false;
            let mut card = false;
            let mut dropdown = false;
            let mut detailed = false;
            let mut section = "DisplayTabButton";
            let mut region_reads_before_binding = 0u8;
            let live = route.starts_with("live-");
            let (initial, want) = if route == "live-en" {
                ("English", "Português")
            } else {
                ("Português", "English")
            };
            let mut saved = initial;
            let mut staged = saved;
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let result = match r["op"].as_str().unwrap() {
                    "game_state" => json!({"open_panels":if card{vec![CARD]}else{vec![]}}),
                    "ui_find" => {
                        let mut tree = vec![fake::element(
                            "0/0",
                            Some("Dropdown"),
                            "SIDropdown",
                            None,
                            &[MENU],
                        )];
                        if menu {
                            tree.push(fake::element("0/1", Some(ROW), "Box", None, &[]));
                            tree.push(fake::element(
                                "0/1/0",
                                None,
                                "SIText",
                                Some(if saved == "English" {
                                    "Preferences"
                                } else {
                                    "Preferências"
                                }),
                                &[ROW],
                            ));
                        }
                        if card {
                            for (path, name) in [
                                ("0/2", CARD),
                                ("0/2/3", "ConfirmButton"),
                                ("0/2/4", "CancelButton"),
                                ("0/2/5", "TabButtons"),
                            ] {
                                tree.push(fake::element(path, Some(name), "Box", None, &[]));
                            }
                            let overview = "OverviewPreferencesFMMenuCardGridCompositionSet";
                            for (i, composition, caption) in [
                                (
                                    0,
                                    overview,
                                    if saved == "English" {
                                        "Quick"
                                    } else {
                                        "Rápido"
                                    },
                                ),
                                (
                                    1,
                                    DETAILED_TAB,
                                    if saved == "English" {
                                        "Detailed"
                                    } else {
                                        "Detalhado"
                                    },
                                ),
                            ] {
                                let path = format!("0/2/5/{i}");
                                tree.push(fake::element(
                                    &path,
                                    Some(composition),
                                    "Box",
                                    None,
                                    &["TabButtons", CARD],
                                ));
                                tree.push(fake::element(
                                    &format!("{path}/0"),
                                    Some(TAB_BUTTON),
                                    "SIButton",
                                    None,
                                    &[composition, "TabButtons", CARD],
                                ));
                                tree.push(fake::element(
                                    &format!("{path}/0/0"),
                                    None,
                                    "SIText",
                                    Some(caption),
                                    &[TAB_BUTTON, composition, "TabButtons", CARD],
                                ));
                            }
                            // The control name is shared outside the card tab bar as well.
                            tree.push(fake::element(
                                "0/2/6",
                                Some(TAB_BUTTON),
                                "SIButton",
                                None,
                                &[DETAILED_TAB, "SettingsContent"],
                            ));
                            if !detailed {
                                tree.push(fake::element(
                                    "0/2/7",
                                    Some("QuickPreferencesBlockFM"),
                                    "Box",
                                    None,
                                    &[overview, CARD],
                                ));
                            } else if route != "direct" {
                                for (i, composition, caption) in [
                                    (
                                        0,
                                        "DisplayTabButton",
                                        if saved == "English" {
                                            "Display"
                                        } else {
                                            "Ecrã"
                                        },
                                    ),
                                    (
                                        1,
                                        "FormatsTabButton",
                                        if saved == "English" {
                                            "Formats"
                                        } else {
                                            "Formatos"
                                        },
                                    ),
                                    (
                                        2,
                                        "AllPreferencesTabButton",
                                        if saved == "English" { "All" } else { "Tudo" },
                                    ),
                                ] {
                                    let path = format!("0/2/8/0/{i}");
                                    let visible =
                                        composition != "FormatsTabButton" || route != "all-only";
                                    let mut button = fake::element(
                                        &format!("{path}/0"),
                                        Some("DetailedPreferencesTabButton"),
                                        "SIButton",
                                        None,
                                        &[composition, "TabButtons", "FMTabGroup", CARD],
                                    );
                                    button["shown"] = json!(visible);
                                    tree.push(button);
                                    let mut label = fake::element(
                                        &format!("{path}/0/0"),
                                        None,
                                        "SIText",
                                        Some(caption),
                                        &[
                                            "DetailedPreferencesTabButton",
                                            composition,
                                            "TabButtons",
                                            "FMTabGroup",
                                        ],
                                    );
                                    label["shown"] = json!(visible);
                                    tree.push(label);
                                }
                                // A reused template outside the inner tab bar is not a valid match.
                                tree.push(fake::element(
                                    "0/2/6/0",
                                    Some("DetailedPreferencesTabButton"),
                                    "Box",
                                    None,
                                    &["FormatsTabButton", "TabsContent", CARD],
                                ));
                                if section == "DisplayTabButton" {
                                    tree.push(fake::element(
                                        "0/2/9/0",
                                        Some("AudioVisualPreferencesBlock"),
                                        "Box",
                                        None,
                                        &[CARD],
                                    ));
                                }
                            }
                            if detailed
                                && (route == "direct"
                                    || section == "AllPreferencesTabButton"
                                    || section == "FormatsTabButton" && route != "formats-then-all")
                                && region_reads_before_binding == 0
                            {
                                if live {
                                    let caption = match (saved, route) {
                                        ("English", "live-en") => "Language",
                                        ("English", _) => "Game Language",
                                        _ => "Idioma do Jogo",
                                    };
                                    tree.extend(formats_rows(caption, staged));
                                } else {
                                    for (path, name) in [
                                        ("0/2/0", "RegionPreferences"),
                                        ("0/2/0/0", "LanguageSetting"),
                                        ("0/2/0/0/0", "SelectionField"),
                                    ] {
                                        tree.push(fake::element(
                                            path,
                                            Some(name),
                                            "Box",
                                            None,
                                            &[],
                                        ));
                                    }
                                    tree.push(fake::element(
                                        "0/2/0/0/0/0",
                                        None,
                                        "SIText",
                                        Some(staged),
                                        &["SelectionField"],
                                    ));
                                }
                            } else if region_reads_before_binding > 0
                                && r["name"] == "RegionPreferences"
                            {
                                region_reads_before_binding -= 1;
                            }
                            if dropdown {
                                let mut f =
                                    fake::element("0/5", Some("FloatingElement"), "Box", None, &[]);
                                f["children"] = json!(1);
                                tree.push(f);
                                tree.push(fake::element(
                                    "0/5/0",
                                    None,
                                    "SIText",
                                    Some(want),
                                    &["FloatingElement"],
                                ));
                            }
                        }
                        fake::find(&tree, &r)
                    }
                    "ui_press" => {
                        match r["path"].as_str().unwrap() {
                            "0/0" => menu = true,
                            "0/1/0" => {
                                menu = false;
                                card = true;
                                detailed = !quick;
                                section = "DisplayTabButton";
                                region_reads_before_binding = 0;
                                staged = saved;
                            }
                            "0/2/5/1/0" => {
                                assert!(!detailed, "do not re-press a tab while it binds");
                                assert_eq!(r["expect"], TAB_BUTTON);
                                detailed = true;
                                region_reads_before_binding = 2;
                            }
                            "0/2/8/0/1/0" | "0/2/8/0/2/0" => {
                                assert!(detailed);
                                assert_eq!(r["expect"], "DetailedPreferencesTabButton");
                                let formats = r["path"] == "0/2/8/0/1/0";
                                assert_eq!(
                                    (section, formats),
                                    match route {
                                        "all-only" => ("DisplayTabButton", false),
                                        "formats-then-all" if section == "FormatsTabButton" =>
                                            ("FormatsTabButton", false),
                                        "formats" | "formats-then-all" | "live-pt" | "live-en" =>
                                            ("DisplayTabButton", true),
                                        _ => panic!("a visible language field needs no tab press"),
                                    }
                                );
                                section = if formats {
                                    "FormatsTabButton"
                                } else {
                                    "AllPreferencesTabButton"
                                };
                                region_reads_before_binding = 2;
                            }
                            "0/2/0/0/0" if !live => dropdown = true,
                            FORMATS_FIELD if live => {
                                assert_eq!(r["expect"], "SelectionField");
                                dropdown = true;
                            }
                            "0/5/0" => {
                                staged = want;
                                dropdown = false;
                            }
                            "0/2/3" => {
                                if persist {
                                    saved = staged
                                };
                                card = false;
                            }
                            "0/2/4" => card = false,
                            p => panic!("unexpected press {p}"),
                        };
                        json!({})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id":r["id"],"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let result = preferences_set(&json!({"language":want,"apply":true}));
            if persist {
                let v = result.unwrap();
                assert_eq!(v["language"], want);
                assert_eq!(v["previous"], initial);
                assert_eq!(v["verified"], true);
            } else {
                assert!(result.unwrap_err().message.contains("reopened Preferences"));
            }
            let requests = server.requests();
            for (p, expected) in [
                (FORMATS_FIELD, usize::from(live)),
                (
                    "0/2/8/0/1/0",
                    usize::from(live || matches!(route, "formats" | "formats-then-all")) * 2,
                ),
                (
                    "0/2/8/0/2/0",
                    usize::from(matches!(route, "all-only" | "formats-then-all")) * 2,
                ),
            ] {
                assert_eq!(
                    requests
                        .iter()
                        .filter(|r| r["op"] == "ui_press" && r["path"] == p)
                        .count(),
                    expected
                );
            }
            // Fresh Preferences cards may open on Quick again after confirmation.
            assert_eq!(
                requests
                    .iter()
                    .filter(|r| r["op"] == "ui_press" && r["path"] == "0/2/5/1/0")
                    .count(),
                if quick { 2 } else { 0 }
            );
            assert_eq!(
                requests
                    .iter()
                    .filter(|r| r["op"] == "ui_press" && r["path"] == "0/2/3")
                    .count(),
                1
            );
            assert_eq!(
                requests
                    .iter()
                    .filter(|r| r["op"] == "ui_press" && r["path"] == "0/1/0")
                    .count(),
                2
            );
        }
    }
}
