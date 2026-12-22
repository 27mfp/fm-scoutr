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
fn fm_menu_button() -> Result<Option<Element>, ToolError> {
    one(
        shown(json!({"type":"SIDropdown"}))?
            .into_iter()
            .filter(|e| e.enabled && e.under(MENU))
            .collect(),
        "FM menu",
    )
}
fn menu_rows() -> Result<Vec<Element>, ToolError> {
    shown(json!({"name":ROW,"limit":40}))
}
fn entry_in(rows: Vec<Element>) -> Result<Option<Element>, ToolError> {
    let mut texts = vec![];
    for row in rows {
        texts.extend(shown(json!({"under":row.path,"type":"SIText","limit":8}))?);
    }
    preferences_row(texts)
}
fn press_entry(entry: &Element) -> Result<(), ToolError> {
    let expect = visible_text(entry)
        .ok_or_else(|| not_confirmed(CARD, "the preference row lost its label"))?;
    press_expected(entry, &expect)
}
fn open() -> Result<Element, ToolError> {
    let menu = wait_for(CARD, "the FM menu dropdown", fm_menu_button)?;
    bridge::ui_press(&menu.path, menu.name.as_deref(), false)?;
    let entry = wait_for(
        CARD,
        "the Preferences action inside the open FM menu",
        || entry_in(menu_rows()?),
    )?;
    press_entry(&entry)?;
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
            .filter(|e| e.enabled && visible_text(e).is_some_and(|s| same(&s, want)))
            .collect(),
        "exact language option",
    )
}
/// FM displays the native endonym even in an English client (#236). An unknown
/// label is still accepted verbatim, but never by a prefix or accent folding.
fn language_key(label: &str) -> String {
    let key = labels::norm(label);
    let native = match key.as_str() {
        "danish" => "dansk",
        "german" => "deutsch",
        "british english" | "uk english" | "english (uk)" => "english",
        "american english" | "us english" => "english (us)",
        "spanish" => "español",
        "latin american spanish" | "spanish (latin america)" => "español latinoamericano",
        "french" => "français",
        "italian" => "italiano",
        "dutch" => "nederlands",
        "norwegian" => "norsk",
        "polish" => "polski",
        "portuguese" => "português",
        "swedish" => "svenska",
        "turkish" => "türkçe",
        "greek" => "ελληνικά",
        "russian" => "русский",
        "arabic" => "اَلْعَرَبِيَّةُ",
        "korean" => "한국어",
        "japanese" => "日本語",
        "simplified chinese" | "chinese (simplified)" => "简体中文",
        _ => return key,
    };
    native.to_owned()
}
fn same(actual: &str, want: &str) -> bool {
    language_key(actual) == language_key(want)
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
    // Unedited FM27 Preferences cards disable CancelButton and close via close-button or BackButton.
    for btn_name in ["CancelButton", "close-button", "BackButton"] {
        if let Some(el) = named(btn_name, Some(&root.path))? {
            if el.enabled {
                press_expected(&el, btn_name)?;
                wait_for_panel_closed(CARD, CARD)?;
                return Ok(true);
            }
            if let Some(inner) = shown(json!({"under": el.path, "type": "SIButton", "limit": 5}))?
                .into_iter()
                .find(|b| b.enabled)
            {
                bridge::ui_press(&inner.path, inner.name.as_deref(), false)?;
                wait_for_panel_closed(CARD, CARD)?;
                return Ok(true);
            }
        }
    }
    // Fallback: top-level close-button on the card's header outside the named subtree if any.
    if let Some(el) = shown(json!({"name": "close-button", "limit": 5}))?
        .into_iter()
        .find(|b| b.enabled && (root.contains(b) || b.under(CARD)))
    {
        press_expected(&el, "close-button")?;
        wait_for_panel_closed(CARD, CARD)?;
        return Ok(true);
    }
    Ok(false)
}
/// Confirmation may tear down the localized menu (even after a press was sent).
/// Re-observe the current tree every time. Only menu navigation may be repeated;
/// never a language selection or confirmation. One shared budget covers closing,
/// reopening and binding, instead of restarting open()'s full waits on each retry.
fn reopen_after_confirmation() -> Result<Element, ToolError> {
    use crate::game::ui::pause;
    use crate::reply::Code;
    use std::time::{Duration, Instant};

    const NAV_SETTLE_POLLS: u8 = 3;
    let start = Instant::now();
    let mut last_bridge_error = None;
    let mut saw_close = false;
    let mut requested_card = false;
    let mut settling = 0;
    for _ in 0..WAIT_TRIES {
        if start.elapsed() >= Duration::from_secs(16) {
            break;
        }
        let step = (|| {
            if panel_open(CARD)? {
                if !saw_close {
                    return Ok(None); // This could still be the original, staged card.
                }
                if !requested_card {
                    return Err(not_confirmed(
                        CARD,
                        "Preferences reopened independently after confirmation; inspect it before retrying",
                    ));
                }
                return named(CARD, None);
            }
            saw_close = true;
            if settling > 0 {
                settling -= 1;
                return Ok(None);
            }
            let rows = menu_rows()?;
            if !rows.is_empty() {
                if let Some(entry) = entry_in(rows)? {
                    settling = NAV_SETTLE_POLLS;
                    requested_card = true;
                    press_entry(&entry)?;
                }
            } else if let Some(menu) = fm_menu_button()? {
                settling = NAV_SETTLE_POLLS; // Give a dispatched navigation time to bind before trying again.
                bridge::ui_press(&menu.path, menu.name.as_deref(), false)?;
            }
            Ok(None)
        })();
        match step {
            Ok(Some(fresh)) => return Ok(fresh),
            Ok(None) => {}
            // The outgoing tree can also refuse a still-valid lookup while
            // rebuilding. Only re-observe navigation; no settings write is retried.
            Err(e)
                if matches!(
                    e.code,
                    Code::BackendUnavailable | Code::Timeout | Code::BackendError
                ) =>
            {
                last_bridge_error = Some(e.message);
            }
            Err(e) => {
                return Err(
                    e.next("Confirmation was already sent. Inspect the language before retrying.")
                );
            }
        }
        pause();
    }
    let mut message = String::from(
        "confirmation was sent but Preferences could not be reopened for verification",
    );
    if let Some(reason) = last_bridge_error {
        message.push_str(": ");
        message.push_str(&reason);
    }
    Err(not_confirmed(CARD, message).next("Inspect the language before retrying."))
}
/// Language-neutral FM27 `FormatsPreferencesBlock` container names (#405, ADR 0012).
/// Each block owns a single enabled `SelectionField` (`SIDropdown`).
const FORMAT_BLOCKS: [(&str, &str); 12] = [
    ("currency", "CurrencyPreferencesBlock"),
    ("wages", "WagesPreferencesBlock"),
    ("temperature", "TemperaturePreferencesBlock"),
    ("height", "HeightPreferencesBlock"),
    ("short_distance", "ShortDistancePreferencesBlock"),
    ("long_distance", "LongDistancePreferencesBlock"),
    ("date_format", "FormatPreferencesBlock"),
    ("date_separator", "SeparatorPreferencesBlock"),
    ("decimal_symbol", "DecimalSymbolPreferencesBlock"),
    (
        "digit_grouping_symbol",
        "DigitGroupingSymbolPreferencesBlock",
    ),
    ("positive_finance", "PositivePreferencesBlock"),
    ("negative_finance", "NegativePreferencesBlock"),
];

fn block_name_for(setting: &str) -> Option<&'static str> {
    FORMAT_BLOCKS
        .iter()
        .find(|(key, _)| *key == setting)
        .map(|(_, block)| *block)
}

fn format_block_field(root: &Element, block_name: &str) -> Result<Option<Element>, ToolError> {
    let mut fields = Vec::new();
    for block in crate::game::ui::find(json!({"under": root.path, "name": block_name}))? {
        fields.extend(
            shown(json!({"under": block.path, "name": "SelectionField"}))?
                .into_iter()
                .filter(|f| f.enabled),
        );
    }
    one(fields, block_name)
}

fn read_field_labeled(f: &Element, setting: &str) -> Result<String, ToolError> {
    let mut values: Vec<String> = shown(json!({"under": f.path, "type": "SIText", "limit": 16}))?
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
            format!("the {setting} SelectionField has no unique visible value"),
        ))
    }
}

fn same_setting(setting: &str, actual: &str, want: &str) -> bool {
    if setting == "language" {
        same(actual, want)
    } else {
        labels::norm(actual) == labels::norm(want)
    }
}

fn setting_option(
    setting: &str,
    els: Vec<Element>,
    want: &str,
) -> Result<Option<Element>, ToolError> {
    if setting == "language" {
        return option(els, want);
    }
    one(
        els.into_iter()
            .filter(|e| {
                e.enabled && visible_text(e).is_some_and(|s| same_setting(setting, &s, want))
            })
            .collect(),
        setting,
    )
}

fn setting_field(root: &Element, setting: &str) -> Result<Element, ToolError> {
    if setting == "language" {
        return field(root);
    }
    // Ensure Detailed -> Formats is active before looking up the named block.
    let _ = field(root)?;
    let block_name = block_name_for(setting).ok_or_else(|| {
        ToolError::invalid(
            format!("unknown preference {setting:?}"),
            "Pass language or a supported Formats preference.",
        )
    })?;
    wait_for(CARD, block_name, || format_block_field(root, block_name))
}

/// Read the client's current Preferences -> Detailed -> Formats settings without mutating anything
/// (#405). Closes the card via CancelButton if this call opened it.
pub fn preferences_read(_args: &Value) -> ToolResult {
    let already_open = panel_open(CARD)?;
    let card = if already_open {
        named_wait(CARD, None)?
    } else {
        open()?
    };
    let lang_el = field(&card)?;
    let language = read_field(&lang_el)?;
    let mut formats = serde_json::Map::new();
    formats.insert("language".into(), json!(language));
    for (key, block_name) in FORMAT_BLOCKS {
        if let Some(el) = format_block_field(&card, block_name)? {
            if let Ok(val) = read_field_labeled(&el, key) {
                formats.insert(key.into(), json!(val));
            }
        }
    }
    let closed = if already_open {
        false
    } else {
        close_readback_if_possible(&card)?
    };
    Ok(json!({
        "language": language,
        "formats": Value::Object(formats),
        "preferences_left_open": if already_open { true } else { !closed },
    }))
}

fn requested_settings(args: &Value) -> Result<Vec<(&'static str, String)>, ToolError> {
    let mut wanted = Vec::new();
    if let Some(lang) = args["language"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        wanted.push(("language", lang.to_owned()));
    }
    for (key, _) in FORMAT_BLOCKS {
        if let Some(val) = args[key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            wanted.push((key, val.to_owned()));
        }
    }
    if wanted.is_empty() {
        return Err(ToolError::invalid(
            "at least one preference setting is required",
            "Pass language, currency, wages, temperature, height, short_distance, long_distance, date_format, date_separator, decimal_symbol, digit_grouping_symbol, positive_finance, or negative_finance.",
        ));
    }
    Ok(wanted)
}

fn stage_setting(card: &Element, setting: &str, want: &str) -> Result<(), ToolError> {
    let current = setting_field(card, setting)?;
    let before: Vec<_> = shown(json!({"name":"FloatingElement","limit":20}))?
        .into_iter()
        .filter(|e| e.children > 0)
        .map(|e| e.path)
        .collect();
    press_expected(&current, "SelectionField")?;
    let menu = wait_for(
        CARD,
        &format!("the {setting} field opening its menu"),
        || options_after(&before),
    )?;
    let entry = wait_for(
        CARD,
        &format!("the requested exact {setting} option in the selection menu"),
        || {
            setting_option(
                setting,
                shown(json!({"under":menu.path,"type":"SIText","limit":200}))?,
                want,
            )
        },
    )?;
    let expect = visible_text(&entry)
        .ok_or_else(|| not_confirmed(CARD, "selected option lost its label"))?;
    press_expected(&entry, &expect)?;
    // Reacquire the field: the dropdown press can rebuild it.
    let f = setting_field(card, setting)?;
    wait_for(
        CARD,
        &format!("the requested {setting} staged in its field"),
        || {
            let observed = read_field_labeled(&f, setting)?;
            Ok(same_setting(setting, &observed, want).then_some(()))
        },
    )?;
    Ok(())
}

pub fn preferences_set(args: &Value) -> ToolResult {
    let wanted = requested_settings(args)?;
    let mut planned = serde_json::Map::new();
    for (k, v) in &wanted {
        planned.insert((*k).into(), json!(v));
    }
    // The common guard normally returns the preview without even requesting game_state.
    if args["apply"].as_bool() != Some(true) {
        return Ok(json!({"applied":false,"dry_run":true,"planned":Value::Object(planned)}));
    }
    if panel_open(CARD)? {
        return Err(not_confirmed(
            CARD,
            "Preferences is already open; finish or cancel any unsaved edits before calling apply",
        ));
    }
    let card = open()?;
    let mut previous_values = Vec::new();
    let mut to_change = Vec::new();
    for (setting, want) in &wanted {
        let current = setting_field(&card, setting)?;
        let prev = read_field_labeled(&current, setting)?;
        if !same_setting(setting, &prev, want) {
            to_change.push((*setting, want.clone(), prev.clone()));
        }
        previous_values.push((*setting, prev));
    }
    if to_change.is_empty() {
        let closed = close_readback_if_possible(&card)?;
        let mut updated = serde_json::Map::new();
        for (setting, prev) in &previous_values {
            updated.insert((*setting).into(), json!({"previous": prev, "value": prev}));
        }
        let mut reply = serde_json::Map::new();
        reply.insert("applied".into(), json!(false));
        reply.insert("changed".into(), json!(false));
        reply.insert("verified".into(), json!(true));
        reply.insert("updated".into(), Value::Object(updated));
        reply.insert("preferences_left_open".into(), json!(!closed));
        if let Some((_, prev_lang)) = previous_values.iter().find(|(k, _)| *k == "language") {
            reply.insert("previous".into(), json!(prev_lang));
            reply.insert("language".into(), json!(prev_lang));
        }
        return Ok(Value::Object(reply));
    }
    for (setting, want, _) in &to_change {
        stage_setting(&card, setting, want)?;
    }
    let confirm = named_wait("ConfirmButton", Some(&card.path))?;
    if !confirm.enabled {
        return Err(not_confirmed(
            CARD,
            "the Preferences confirmation button is disabled",
        ));
    }
    press_expected(&confirm, "ConfirmButton")?;
    let fresh = reopen_after_confirmation()?;
    let mut updated = serde_json::Map::new();
    let mut actual_lang: Option<String> = None;
    for (setting, want) in &wanted {
        let actual = read_field_labeled(&setting_field(&fresh, setting)?, setting)?;
        if !same_setting(setting, &actual, want) {
            return Err(not_confirmed(
                CARD,
                format!("requested {setting}={want:?}; the reopened Preferences shows {actual:?}"),
            ));
        }
        let prev = previous_values
            .iter()
            .find(|(k, _)| k == setting)
            .map(|(_, p)| p.clone())
            .unwrap_or_default();
        if *setting == "language" {
            actual_lang = Some(actual.clone());
        }
        updated.insert(
            (*setting).into(),
            json!({"previous": prev, "value": actual}),
        );
    }
    let closed = close_readback_if_possible(&fresh)?;
    let mut reply = serde_json::Map::new();
    reply.insert("applied".into(), json!(true));
    reply.insert("changed".into(), json!(true));
    reply.insert("verified".into(), json!(true));
    reply.insert("updated".into(), Value::Object(updated));
    reply.insert("preferences_left_open".into(), json!(!closed));
    if let Some(actual) = actual_lang {
        let prev_lang = previous_values
            .iter()
            .find(|(k, _)| *k == "language")
            .map(|(_, p)| p.clone())
            .unwrap_or_default();
        reply.insert("previous".into(), json!(prev_lang));
        reply.insert("language".into(), json!(actual));
    }
    Ok(Value::Object(reply))
}
#[cfg(test)]
mod tests {
    mod bug_history;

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
    fn aliases_match_the_endonym_for_selection_and_readback_but_not_its_variants() {
        let options: Vec<_> = [
            "English (US)",
            "Español latinoamericano",
            "Português",
            "English",
            "Español",
            "Français",
        ]
        .iter()
        .map(|name| e(name, name, true, &[]))
        .collect();
        for (alias, label) in [
            (" pOrTuGuEsE ", "Português"),
            ("Português", "Português"),
            ("english", "English"),
            ("US English", "English (US)"),
            ("spanish", "Español"),
            ("Latin American Spanish", "Español latinoamericano"),
            ("french", "Français"),
        ] {
            assert_eq!(option(options.clone(), alias).unwrap().unwrap().path, label);
            assert!(same(label, alias));
        }
        assert!(!same("English (US)", "English"));
        assert!(!same("Español latinoamericano", "spanish"));
        assert!(option(options, "Port").unwrap().is_none());
        assert!(same("Another Locale", " another locale "));
    }

    #[test]
    fn readback_expires_without_accepting_the_old_card_or_sending_a_write() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        for never_closed in [true, false] {
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let result = match r["op"].as_str().unwrap() {
                    "game_state" => {
                        json!({"open_panels": if never_closed {vec![CARD]} else {vec![]}})
                    }
                    "ui_find" => json!({"matches":[]}),
                    other => panic!("readback tried to mutate an unavailable screen: {other}"),
                };
                json!({"id":r["id"], "ok":true, "result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let err = reopen_after_confirmation().unwrap_err();
            assert!(err.message.contains("confirmation was sent"));
            assert!(
                server
                    .requests()
                    .iter()
                    .filter(|r| r["op"] == "game_state")
                    .count()
                    <= WAIT_TRIES as usize
            );
        }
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
            let request = if route == "live-en" {
                "portuguese"
            } else {
                "english"
            };
            let mut reload_reads = 0;
            let mut swallow_menu_press = false;
            let mut lose_entry_ack = false;
            let mut saved = initial;
            let mut staged = saved;
            let server = ScriptedServer::start(move |line| {
                let r: Value = serde_json::from_str(line).unwrap();
                let result = match r["op"].as_str().unwrap() {
                    "game_state" => json!({"open_panels":if card{vec![CARD]}else{vec![]}}),
                    "ui_find" => {
                        if reload_reads > 0 && r["type"] == "SIDropdown" {
                            reload_reads -= 1;
                            if reload_reads == 1 {
                                return json!({"id":r["id"], "ok":false, "error":"the localized UI is being rebuilt"}).to_string();
                            }
                            return json!({"id":r["id"], "ok":true, "result":{"matches":[]}})
                                .to_string();
                        }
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
                            "0/0" if swallow_menu_press => swallow_menu_press = false,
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
                                // The localized UI disappears and the first menu press
                                // can land on the outgoing tree without opening a row.
                                lose_entry_ack = route == "live-en";
                                if route == "live-pt" {
                                    reload_reads = 2;
                                    swallow_menu_press = true;
                                }
                                if persist {
                                    saved = staged
                                };
                                card = false;
                            }
                            "0/2/4" => card = false,
                            p => panic!("unexpected press {p}"),
                        };
                        if r["path"] == "0/1/0" && lose_entry_ack {
                            lose_entry_ack = false;
                            // The card opened, even though its old row became stale
                            // before the navigation response was delivered.
                            return json!({"id":r["id"], "ok":false, "error":"path no longer resolves; call ui_find again"}).to_string();
                        }
                        json!({})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id":r["id"],"ok":true,"result":result}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let result = preferences_set(&json!({"language":request,"apply":true}));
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
                ("0/0", if route == "live-pt" { 3 } else { 2 }),
                ("0/5/0", 1),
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

    #[test]
    fn preferences_read_and_set_cover_formats_blocks_dry_run_and_readback() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
        use crate::game::ui::fake;

        // Dry run accepts non-language settings and rejects empty input.
        assert!(preferences_set(&json!({"apply": false})).is_err());
        let dry =
            preferences_set(&json!({"currency": "Euro", "wages": "Per Year", "apply": false}))
                .unwrap();
        assert_eq!(dry["dry_run"], json!(true));
        assert_eq!(dry["planned"]["currency"], json!("Euro"));
        assert_eq!(dry["planned"]["wages"], json!("Per Year"));

        let mut menu = false;
        let mut card = false;
        let mut dropdown: Option<&str> = None;
        let mut saved_wages = "Per Week";
        let mut staged_wages = saved_wages;
        let server = ScriptedServer::start(move |line| {
            let r: Value = serde_json::from_str(line).unwrap();
            let result = match r["op"].as_str().unwrap() {
                "game_state" => json!({"open_panels": if card { vec![CARD] } else { vec![] }}),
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
                            Some("Preferences"),
                            &[ROW],
                        ));
                    }
                    if card {
                        for (path, name) in [
                            ("0/2", CARD),
                            ("0/2/3", "ConfirmButton"),
                            ("0/2/4", "CancelButton"),
                        ] {
                            tree.push(fake::element(path, Some(name), "Box", None, &[]));
                        }
                        tree.extend(formats_rows("Game Language", "English"));
                        // Add CurrencyPreferencesBlock & WagesPreferencesBlock
                        for (idx, block, val) in [
                            (10, "CurrencyPreferencesBlock", "Euro"),
                            (11, "WagesPreferencesBlock", staged_wages),
                        ] {
                            let bp = format!("0/2/2/1/0/{idx}");
                            let fp = format!("{bp}/0");
                            tree.push(fake::element(&bp, Some(block), "Box", None, &[CARD]));
                            tree.push(fake::element(
                                &fp,
                                Some("SelectionField"),
                                "SIDropdown",
                                None,
                                &[block],
                            ));
                            tree.push(fake::element(
                                &format!("{fp}/0"),
                                Some("text"),
                                "SIText",
                                Some(val),
                                &["SelectionField", block],
                            ));
                        }
                        if dropdown == Some("wages") {
                            let mut f =
                                fake::element("0/5", Some("FloatingElement"), "Box", None, &[]);
                            f["children"] = json!(1);
                            tree.push(f);
                            tree.push(fake::element(
                                "0/5/0",
                                None,
                                "SIText",
                                Some("Per Year"),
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
                            staged_wages = saved_wages;
                        }
                        "0/2/2/1/0/11/0" => dropdown = Some("wages"),
                        "0/5/0" => {
                            staged_wages = "Per Year";
                            dropdown = None;
                        }
                        "0/2/3" => {
                            saved_wages = staged_wages;
                            card = false;
                        }
                        "0/2/4" => card = false,
                        p => panic!("unexpected press {p}"),
                    }
                    json!({})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": r["id"], "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        let read = preferences_read(&json!({})).unwrap();
        assert_eq!(read["language"], json!("English"));
        assert_eq!(read["formats"]["currency"], json!("Euro"));
        assert_eq!(read["formats"]["wages"], json!("Per Week"));
        assert_eq!(read["preferences_left_open"], json!(false));

        let set = preferences_set(&json!({"wages": "Per Year", "apply": true})).unwrap();
        assert_eq!(set["applied"], json!(true));
        assert_eq!(set["changed"], json!(true));
        assert_eq!(set["verified"], json!(true));
        assert_eq!(set["updated"]["wages"]["previous"], json!("Per Week"));
        assert_eq!(set["updated"]["wages"]["value"], json!("Per Year"));
        assert_eq!(set["preferences_left_open"], json!(false));
    }
}
