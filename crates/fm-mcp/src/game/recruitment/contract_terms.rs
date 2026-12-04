//! The contract negotiation card's **contract terms**, one row each: the main terms (wage, loyalty
//! bonus, agent fee, contract length, each in a `*-term` container) and the **contract bonuses** and
//! **contract clauses** added to them (rows of `add-on-list`, added from `add-bonus-dropdown` and
//! `add-clause-dropdown`). At a player's promises stage the same list holds the **promises**,
//! added from `add-bonus-dropdown` while the card shows no clause menu.
//!
//! A row carries its label (`primary-text`) and one value: an amount (an `SILongField` drawn hidden
//! behind its preview, `si-combobox__preview-element`) or a choice (an `SIDropdown`
//! `inputs-combobox-default-default` whose `text` shows the chosen option, such as "5%",
//! "20 jogos" or "2 anos (Dez 2029 - Jun 2031)"). Every row also holds a delete button
//! (`buttons-controls-pc-default`), shown and enabled only on a row that can be removed; it is the
//! anchor that tells one row from the next. Seen live 2026-12-03 on a player's renewal:
//! - pressing an add-on's delete button removes the row at once, with no question;
//! - some types ("Bónus Competição", "Bónus de Prémios", "Cláusula de Igualdade Com o Mais Bem
//!   Pago") leave their menu open and add nothing: they need a further choice this module does not
//!   drive, and are refused when the row does not appear;
//! - a type already on the card is listed disabled in its add menu, and so is one a term on the
//!   card excludes (a release clause disables the foreign and domestic release clauses);
//! - the card has no Undo button, so a failed call leaves the edits it made and lists them.
//!
//! Labels and types are the ones the card shows, passed back by the caller (ADR 0012); no label is
//! a literal in this source.

use serde_json::{Value, json};

use super::offer_terms::{close_dropdown, dropdown_options, menu_entries};
use super::*;

const ADD_ON_LIST: &str = "add-on-list";
/// At the promises stage, the playing-time promises for later seasons ("Tempo de jogo no
/// 2030/31."): added from the promises menu, but listed apart from the other promises.
const PLAYING_TIME_LIST: &str = "future-playing-times-list";
/// The suffix of a main term's container name: `wage-term`, `contract-length-term`…
const TERM_SUFFIX: &str = "-term";
const DELETE_BUTTON: &str = "buttons-controls-pc-default";
const VALUE_DROPDOWN: &str = "inputs-combobox-default-default";
const VALUE_TEXT: &str = "text";
const AMOUNT_PREVIEW: &str = "si-combobox__preview-element";
const ADD_BONUS: &str = "add-bonus-dropdown";
const ADD_CLAUSE: &str = "add-clause-dropdown";
/// Elements read under one row: a row holds about a hundred.
const ROW_LIMIT: i64 = 400;
const STEP: &str = "contract terms";

/// The add menus. At the promises stage the card shows one, `add-bonus-dropdown`, listing
/// promises ("Tempo de jogo no 2030/31", "Será nomeado(a) capitã(ã)"…); at the contract stage the
/// same dropdown lists bonuses and `add-clause-dropdown` clauses (seen live 2026-12-03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AddMenu {
    Promises,
    Bonuses,
    Clauses,
}

impl AddMenu {
    const ALL: [AddMenu; 3] = [AddMenu::Promises, AddMenu::Bonuses, AddMenu::Clauses];

    /// The menus a stage shows.
    fn of_stage(promises: bool) -> &'static [AddMenu] {
        if promises {
            &[AddMenu::Promises]
        } else {
            &[AddMenu::Bonuses, AddMenu::Clauses]
        }
    }

    /// The argument key.
    pub(crate) fn key(self) -> &'static str {
        match self {
            AddMenu::Promises => "promises",
            AddMenu::Bonuses => "bonuses",
            AddMenu::Clauses => "clauses",
        }
    }

    /// The reply key that lists the menu's types.
    pub(crate) fn types_key(self) -> &'static str {
        match self {
            AddMenu::Promises => "promise_types",
            AddMenu::Bonuses => "bonus_types",
            AddMenu::Clauses => "clause_types",
        }
    }

    fn dropdown(self) -> &'static str {
        match self {
            AddMenu::Promises | AddMenu::Bonuses => ADD_BONUS,
            AddMenu::Clauses => ADD_CLAUSE,
        }
    }
}

/// The value a caller asks a row to take.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TermValue {
    Amount(i64),
    /// An index into the row's options, as a read lists them.
    Option(usize),
}

/// One edit, in the order they run: every add, then every set, then every removal.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Edit {
    /// Add a row of `kind` from `menu`, then give it `value`.
    Add {
        menu: AddMenu,
        kind: String,
        value: Option<TermValue>,
    },
    /// Give the row labelled `term` a new value.
    Set { term: String, value: TermValue },
    /// Remove the row labelled `term`.
    Remove { term: String },
}

impl Edit {
    fn term(&self) -> &str {
        match self {
            Edit::Add { kind, .. } => kind,
            Edit::Set { term, .. } | Edit::Remove { term } => term,
        }
    }

    fn step(&self) -> &'static str {
        match self {
            Edit::Add { menu, .. } => menu.key(),
            Edit::Set { .. } => "set",
            Edit::Remove { .. } => "remove",
        }
    }
}

fn same_label(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// `amount` or `option` of one entry; `None` when it has neither.
fn value_of(key: &str, label: &str, item: &Value) -> Result<Option<TermValue>, ToolError> {
    let amount = item.get("amount").filter(|value| !value.is_null());
    let option = item.get("option").filter(|value| !value.is_null());
    match (amount, option) {
        (Some(_), Some(_)) => Err(ToolError::invalid(
            format!("{key} {label:?}: amount and option exclude each other"),
            "A row holds one value: pass amount for an amount, option for a choice.",
        )),
        (Some(amount), None) => amount
            .as_i64()
            .filter(|euros| *euros >= 0)
            .map(|euros| Some(TermValue::Amount(euros)))
            .ok_or_else(|| {
                ToolError::invalid(
                    format!(
                        "{key} {label:?}: amount must be a whole number of euros, not negative"
                    ),
                    "Pass the amount in euros.",
                )
            }),
        (None, Some(option)) => option
            .as_u64()
            .map(|index| Some(TermValue::Option(index as usize)))
            .ok_or_else(|| {
                ToolError::invalid(
                    format!("{key} {label:?}: an option is an index from 0"),
                    "Pass the index of one of the row's options, as a read lists them.",
                )
            }),
        (None, None) => Ok(None),
    }
}

fn label_of(key: &str, field: &str, item: &Value) -> Result<String, ToolError> {
    item.get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            ToolError::invalid(
                format!("every {key} entry needs a {field}"),
                format!("Pass {field} exactly as the card shows it (read the card first)."),
            )
        })
}

fn array_of<'a>(arguments: &'a Value, key: &str, shape: &str) -> Result<&'a [Value], ToolError> {
    match arguments.get(key).filter(|value| !value.is_null()) {
        None => Ok(&[]),
        Some(items) => items.as_array().map(Vec::as_slice).ok_or_else(|| {
            ToolError::invalid(
                format!("{key} must be an array"),
                format!("Pass {key} as {shape}."),
            )
        }),
    }
}

/// The `bonuses`, `clauses`, `set_terms` and `remove_terms` arguments as edits, adds first. A label
/// may be named once in all of them, since a row is found again by its label.
pub(crate) fn parse_edits(arguments: &Value) -> Result<Vec<Edit>, ToolError> {
    let mut edits = Vec::new();
    for menu in AddMenu::ALL {
        let key = menu.key();
        for item in array_of(arguments, key, "[{\"type\": …, \"amount\": …}]")? {
            let kind = label_of(key, "type", item)?;
            let value = value_of(key, &kind, item)?;
            edits.push(Edit::Add { menu, kind, value });
        }
    }
    for item in array_of(
        arguments,
        "set_terms",
        "[{\"term\": …, \"amount\": … or \"option\": …}]",
    )? {
        let term = label_of("set_terms", "term", item)?;
        let value = value_of("set_terms", &term, item)?.ok_or_else(|| {
            ToolError::invalid(
                format!("set_terms {term:?} needs an amount or an option"),
                "Pass amount for an amount, option for a choice.",
            )
        })?;
        edits.push(Edit::Set { term, value });
    }
    for item in array_of(arguments, "remove_terms", "[\"term\", …]")? {
        let term = item
            .as_str()
            .map(str::trim)
            .filter(|term| !term.is_empty())
            .ok_or_else(|| {
                ToolError::invalid(
                    "remove_terms lists labels",
                    "Pass each row's label as the card shows it.",
                )
            })?;
        edits.push(Edit::Remove {
            term: term.to_string(),
        });
    }
    for (n, edit) in edits.iter().enumerate() {
        if edits[..n]
            .iter()
            .any(|earlier| same_label(earlier.term(), edit.term()))
        {
            return Err(ToolError::invalid(
                format!("{:?} is named twice", edit.term()),
                "Name each term once: an added row takes its amount or option in the same entry.",
            ));
        }
    }
    Ok(edits)
}

/// Which part of the card a label belongs to, from its ancestors: a main term, an add-on, or
/// neither (a header tile's text also bears the name).
fn section(label: &Element) -> Option<&'static str> {
    if label.under(ADD_ON_LIST) || label.under(PLAYING_TIME_LIST) {
        Some("add_on")
    } else if label
        .ancestors
        .iter()
        .any(|name| name.ends_with(TERM_SUFFIX))
    {
        Some("main")
    } else {
        None
    }
}

fn depth(path: &str) -> usize {
    path.split('/').count()
}

/// Each label's row: the path it shares with its nearest delete button, kept only when no other
/// label sits under it. Returns `(label index, row path)`.
pub(crate) fn row_paths(labels: &[Element], deletes: &[Element]) -> Vec<(usize, String)> {
    let mut rows = Vec::new();
    for (n, label) in labels.iter().enumerate() {
        let Some(row) = deletes
            .iter()
            .map(|delete| common_prefix([label.path.as_str(), delete.path.as_str()].into_iter()))
            .max_by_key(|prefix| depth(prefix))
        else {
            continue;
        };
        let inside = format!("{row}/");
        let alone = labels
            .iter()
            .filter(|other| other.path.starts_with(&inside))
            .count()
            == 1;
        if alone && label.path.starts_with(&inside) {
            rows.push((n, row));
        }
    }
    rows
}

/// One row on the card.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub(crate) path: String,
    pub(crate) label: String,
    pub(crate) section: &'static str,
    pub(crate) elements: Vec<Element>,
}

impl Row {
    fn value_dropdown(&self) -> Option<&Element> {
        self.elements
            .iter()
            .find(|element| named(element, VALUE_DROPDOWN) && element.shown)
    }

    fn chosen(&self) -> Option<String> {
        let dropdown = self.value_dropdown()?;
        let inside = format!("{}/", dropdown.path);
        self.elements
            .iter()
            .filter(|element| {
                named(element, VALUE_TEXT) && element.shown && element.path.starts_with(&inside)
            })
            .find_map(plain)
    }

    fn amount(&self) -> Option<String> {
        self.elements
            .iter()
            .filter(|element| {
                element.shown && element.classes.iter().any(|class| class == AMOUNT_PREVIEW)
            })
            .find_map(plain)
    }

    fn removable(&self) -> Option<&Element> {
        self.elements
            .iter()
            .find(|element| named(element, DELETE_BUTTON) && element.shown && element.enabled)
    }

    /// `{term, section, value, euros, choice, removable, notes}`: `value` is what the row shows,
    /// `euros` its amount when it holds one, `notes` any other text (a release clause's expiry).
    pub(crate) fn reading(&self) -> Value {
        let amount = self.amount();
        let chosen = self.chosen();
        let notes: Vec<String> = self
            .elements
            .iter()
            .filter(|element| {
                element.shown
                    && !named(element, TERM_LABEL)
                    && !element.classes.iter().any(|class| class == AMOUNT_PREVIEW)
                    && !named(element, VALUE_TEXT)
            })
            .filter_map(plain)
            .filter(|text| !text.trim().is_empty() && !matches!(text.trim(), "-" | "+"))
            .collect();
        json!({
            "term": self.label,
            "section": self.section,
            "value": chosen.clone().or_else(|| amount.clone()),
            "euros": amount.as_deref().and_then(parse_money),
            "choice": chosen.is_some(),
            "removable": self.removable().is_some(),
            "notes": notes,
        })
    }
}

/// Every row the card shows, in screen order.
pub(crate) fn rows(root: &str) -> Result<Vec<Row>, ToolError> {
    let labels: Vec<Element> = shown(json!({ "name": TERM_LABEL, "under": root }))?
        .into_iter()
        .filter(|label| named(label, TERM_LABEL) && section(label).is_some())
        .collect();
    let deletes: Vec<Element> = find(json!({ "name": DELETE_BUTTON, "under": root }))?
        .into_iter()
        .filter(|delete| named(delete, DELETE_BUTTON))
        .collect();
    let mut rows = Vec::new();
    for (n, path) in row_paths(&labels, &deletes) {
        let label = &labels[n];
        rows.push(Row {
            elements: find(json!({ "under": path, "limit": ROW_LIMIT }))?,
            path,
            label: plain(label).unwrap_or_default(),
            section: section(label).unwrap_or("main"),
        });
    }
    Ok(rows)
}

/// The row at `path` read again, when it still bears `label`.
fn reread(path: &str, label: &str) -> Result<Option<Row>, ToolError> {
    let elements = find(json!({ "under": path, "limit": ROW_LIMIT }))?;
    let shows = elements
        .iter()
        .filter(|element| named(element, TERM_LABEL) && element.shown)
        .find_map(plain);
    Ok(shows
        .filter(|shows| same_label(shows, label))
        .map(|shows| Row {
            path: path.to_string(),
            label: shows,
            section: "",
            elements,
        }))
}

fn rows_labelled<'a>(rows: &'a [Row], term: &str) -> Vec<&'a Row> {
    rows.iter()
        .filter(|row| same_label(&row.label, term))
        .collect()
}

/// The text that opens an add menu, or `None` when the card shows no such menu or it is disabled
/// (the promises stage, a staff contract).
fn add_opener(menu: AddMenu) -> Result<Option<Element>, ToolError> {
    let Some(dropdown) = element_named(menu.dropdown())? else {
        return Ok(None);
    };
    if !dropdown.enabled {
        return Ok(None);
    }
    Ok(texts_under(&dropdown.path)?.into_iter().next())
}

/// An add menu's types with whether each can be added (a type already on the card is disabled).
fn menu_types(menu: AddMenu) -> Result<Vec<(String, bool)>, ToolError> {
    let Some(opener) = add_opener(menu)? else {
        return Ok(Vec::new());
    };
    press(&opener)?;
    let entries = menu_entries(menu.key())?;
    let types = entries
        .iter()
        .filter_map(|entry| plain(entry).map(|label| (label, entry.enabled)))
        .collect();
    close_dropdown(menu.key(), &opener)?;
    Ok(types)
}

/// Whether the card is at the promises stage: it shows the add-on list but no clause menu.
fn promises_stage() -> Result<bool, ToolError> {
    Ok(element_named(ADD_CLAUSE)?.is_none())
}

/// Whether a player's card is at the promises stage: the add-on list shows and the clause menu
/// does not. False on a staff card, which has neither.
pub(crate) fn on_promises_stage() -> Result<bool, ToolError> {
    Ok(element_named(ADD_ON_LIST)?.is_some() && promises_stage()?)
}

/// The rows, and on `full` each choice row's options and the stage's add menus' types:
/// `{rows: [...], promise_types}` or `{rows: [...], bonus_types, clause_types}`. A card without
/// the add-on list (a staff contract) lists no types and opens no dropdown.
pub(crate) fn read(root: &str, full: bool) -> Result<Value, ToolError> {
    let rows = rows(root)?;
    let mut read: Vec<Value> = rows.iter().map(Row::reading).collect();
    let mut reply = json!({});
    let player_card = element_named(ADD_ON_LIST)?.is_some();
    if full && player_card {
        for (row, reading) in rows.iter().zip(read.iter_mut()) {
            if let Some(dropdown) = row.value_dropdown().filter(|dropdown| dropdown.enabled) {
                reading["options"] = json!(dropdown_options(STEP, dropdown)?);
            }
        }
        for menu in AddMenu::of_stage(promises_stage()?) {
            let types: Vec<Value> = menu_types(*menu)?
                .into_iter()
                .map(|(label, enabled)| json!({ "type": label, "available": enabled }))
                .collect();
            reply[menu.types_key()] = json!(types);
        }
    }
    reply["rows"] = json!(read);
    Ok(reply)
}

/// Check every edit against the card before the first one runs: each label names one row, each
/// value fits its row, each type is listed and not yet on the card.
pub(crate) fn validate(root: &str, edits: &[Edit]) -> Result<(), ToolError> {
    let rows = rows(root)?;
    let labels: Vec<String> = rows.iter().map(|row| row.label.clone()).collect();
    let mut menus: Vec<(AddMenu, Vec<(String, bool)>)> = Vec::new();
    let stage = AddMenu::of_stage(promises_stage()?);
    for edit in edits {
        match edit {
            // A value is checked once the row shows: its kind is not known before.
            Edit::Add { menu, kind, .. } => {
                if !stage.contains(menu) {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!("this stage of the negotiation takes no {}", menu.key()),
                        "Promises are added at the promises stage (before Finalizar Promessas), bonuses and clauses at the contract stage: read the card to see which it shows.",
                    ));
                }
                if !menus.iter().any(|(listed, _)| listed == menu) {
                    menus.push((*menu, menu_types(*menu)?));
                }
                let types = &menus.iter().find(|(listed, _)| listed == menu).unwrap().1;
                let Some((_, available)) = types.iter().find(|(label, _)| same_label(label, kind))
                else {
                    let listed: Vec<&String> = types.iter().map(|(label, _)| label).collect();
                    return Err(ToolError::invalid(
                        format!("the card lists no {} type {kind:?}", menu.key()),
                        format!(
                            "Pass type exactly as one of {}, listed in details (an empty list: this card takes none).",
                            menu.types_key()
                        ),
                    )
                    .with_details(json!({ "types": listed })));
                };
                if !available {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "the add menu lists {kind:?} disabled: it is on the card already, or a term on the card excludes it"
                        ),
                        "Change its row with set_terms if the card shows it; otherwise remove the term that excludes it first.",
                    ));
                }
            }
            Edit::Set { term, value } => {
                let row = one_row(&rows, term, &labels)?;
                match value {
                    TermValue::Amount(_) => {
                        if row.amount().is_none() {
                            return Err(ToolError::invalid(
                                format!("the row {term:?} holds no amount"),
                                "Pass option for a row that shows a choice.",
                            ));
                        }
                    }
                    TermValue::Option(index) => {
                        let dropdown = row
                            .value_dropdown()
                            .filter(|dropdown| dropdown.enabled)
                            .ok_or_else(|| {
                                ToolError::invalid(
                                    format!("the row {term:?} shows no choice to change"),
                                    "Pass amount for a row that shows an amount.",
                                )
                            })?;
                        let options = dropdown_options(STEP, dropdown)?;
                        if *index >= options.len() {
                            return Err(out_of_range(term, *index, &options));
                        }
                    }
                }
            }
            Edit::Remove { term } => {
                let row = one_row(&rows, term, &labels)?;
                if row.removable().is_none() {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!("the row {term:?} cannot be removed"),
                        "Its delete button is hidden or disabled: the main terms and the terms the person insists on stay.",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn one_row<'a>(rows: &'a [Row], term: &str, labels: &[String]) -> Result<&'a Row, ToolError> {
    let found = rows_labelled(rows, term);
    match found.len() {
        1 => Ok(found[0]),
        0 => Err(ToolError::invalid(
            format!("the card shows no term {term:?}"),
            "Pass term exactly as one of the rows the card shows, listed in details.",
        )
        .with_details(json!({ "terms": labels }))),
        n => Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the card shows {n} rows labelled {term:?}; which one to change is ambiguous"),
            "Leave this term out.",
        )),
    }
}

fn out_of_range(term: &str, index: usize, options: &[String]) -> ToolError {
    ToolError::invalid(
        format!(
            "the row {term:?} offers {} options, so index {index} is out of range",
            options.len()
        ),
        "Pass the index of one of the options listed in details.",
    )
    .with_details(json!({ "options": options }))
}

/// Give a row a value and read it back: the row as it then shows.
fn set_value(row: &Row, value: &TermValue) -> Result<Row, ToolError> {
    match value {
        TermValue::Amount(euros) => {
            // The field draws hidden behind its preview, so it is found without the shown filter.
            let field = find(json!({ "type": MONEY_FIELD, "under": row.path }))?
                .into_iter()
                .next()
                .filter(|field| field.enabled)
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("the row {:?} takes no amount", row.label),
                        "Pass option for a row that shows a choice.",
                    )
                })?;
            let before: Vec<i64> = row
                .amount()
                .as_deref()
                .and_then(parse_money)
                .into_iter()
                .collect();
            bridge::ui_set_value(&field.path, json!(euros))?;
            wait_tries(
                STEP,
                "the amount showing on the row",
                READ_BACK_TRIES,
                || {
                    Ok(reread(&row.path, &row.label)?.filter(|row| {
                        row.amount()
                            .as_deref()
                            .and_then(parse_money)
                            .is_some_and(|shown| shows_set(shown, *euros, &before))
                    }))
                },
            )
        }
        TermValue::Option(index) => {
            let dropdown = row
                .value_dropdown()
                .filter(|dropdown| dropdown.enabled)
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("the row {:?} shows no choice to change", row.label),
                        "Pass amount for a row that shows an amount.",
                    )
                })?
                .clone();
            press(&dropdown)?;
            let entries = menu_entries(STEP)?;
            let options: Vec<String> = entries.iter().filter_map(plain).collect();
            let Some(entry) = entries.get(*index) else {
                close_dropdown(STEP, &dropdown)?;
                return Err(out_of_range(&row.label, *index, &options));
            };
            let label = plain(entry).unwrap_or_default();
            press(entry)?;
            wait_tries(
                STEP,
                "the chosen option showing on the row",
                READ_BACK_TRIES,
                || {
                    Ok(reread(&row.path, &row.label)?.filter(|row| {
                        row.chosen()
                            .is_some_and(|chosen| same_label(&chosen, &label))
                    }))
                },
            )
        }
    }
}

/// Whether a dropdown menu shows entries: a shown `FloatingElement` alone may be another panel.
fn menu_open() -> Result<bool, ToolError> {
    Ok(match element_named(MENU)? {
        Some(menu) => texts_under(&menu.path)?
            .iter()
            .any(|text| named(text, VALUE_TEXT)),
        None => false,
    })
}

/// Labels as a multiset: how many rows bear each.
fn counts(rows: &[Row]) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for row in rows {
        match counts
            .iter_mut()
            .find(|(label, _)| same_label(label, &row.label))
        {
            Some((_, count)) => *count += 1,
            None => counts.push((row.label.clone(), 1)),
        }
    }
    counts
}

/// The rows of `after` that `before` did not have.
pub(crate) fn new_labels(before: &[(String, usize)], after: &[(String, usize)]) -> Vec<String> {
    after
        .iter()
        .filter(|(label, count)| {
            let had = before
                .iter()
                .find(|(old, _)| same_label(old, label))
                .map_or(0, |(_, count)| *count);
            *count > had
        })
        .map(|(label, _)| label.clone())
        .collect()
}

/// Add a row from its menu, give it its value and return its reading. A row whose value cannot be
/// set is removed again; a type that opens a further choice leaves the card as it was.
fn add(
    root: &str,
    menu: AddMenu,
    kind: &str,
    value: Option<&TermValue>,
) -> Result<Value, ToolError> {
    let before = counts(&rows(root)?);
    let opener = add_opener(menu)?.ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the card shows no enabled {}", menu.dropdown()),
            "Read the card: the promises stage and a staff contract take no bonus or clause.",
        )
    })?;
    press(&opener)?;
    let entries = menu_entries(menu.key())?;
    let labels: Vec<String> = entries.iter().filter_map(plain).collect();
    let Some(at) = labels.iter().position(|label| same_label(label, kind)) else {
        close_dropdown(menu.key(), &opener)?;
        return Err(invalid_choice(menu.key(), kind, &labels));
    };
    press(&entries[at])?;
    let added = wait_tries(menu.key(), "the added row showing", READ_BACK_TRIES, || {
        let now = rows(root)?;
        let fresh = new_labels(&before, &counts(&now));
        Ok(match fresh.as_slice() {
            [label] => now
                .into_iter()
                .rev()
                .find(|row| same_label(&row.label, label)),
            _ => None,
        })
    });
    let row = match added {
        Ok(row) => row,
        Err(error) => {
            let open = menu_open()?;
            if open {
                close_dropdown(menu.key(), &opener)?;
            }
            return Err(ToolError::new(
                Code::NotConfirmed,
                Backend::GameBridge,
                format!("{kind:?} added no row"),
                if open {
                    "This type asks a further choice in its menu, which this tool does not drive: leave it out."
                } else {
                    "Read the card to see whether the row came; it may show under another label."
                },
            )
            .with_details(json!({ "menu_open": open, "cause": error.message })));
        }
    };
    let row = match value {
        None => row,
        Some(value) => match set_value(&row, value) {
            Ok(row) => row,
            Err(error) => {
                let removed = match row.removable() {
                    Some(delete) => press(delete).is_ok(),
                    None => false,
                };
                return Err(error.with_details(json!({
                    "step": menu.key(),
                    "added": row.label,
                    "removed_again": removed,
                })));
            }
        },
    };
    let mut reading = row.reading();
    reading["section"] = json!("add_on");
    reading["added"] = json!(true);
    Ok(reading)
}

fn remove(root: &str, term: &str) -> Result<Value, ToolError> {
    let before = rows(root)?;
    let held = rows_labelled(&before, term).len();
    let row = rows_labelled(&before, term)
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("remove", format!("the card no longer shows {term:?}")))?;
    let delete = row
        .removable()
        .ok_or_else(|| not_confirmed("remove", format!("the row {term:?} cannot be removed")))?;
    press(delete)?;
    wait_tries("remove", "the row going", READ_BACK_TRIES, || {
        Ok((rows_labelled(&rows(root)?, term).len() < held).then_some(()))
    })?;
    Ok(json!({ "term": term, "removed": true }))
}

/// Run the edits, checked first with [`validate`], and return what each did. An edit that fails
/// after others ran says, in `details.done`, which ones changed the card: it has no Undo, so they
/// stay.
pub(crate) fn apply(root: &str, edits: &[Edit]) -> Result<Vec<Value>, ToolError> {
    let mut done = Vec::new();
    for edit in edits {
        let result = match edit {
            Edit::Add { menu, kind, value } => add(root, *menu, kind, value.as_ref()),
            Edit::Set { term, value } => {
                let rows = rows(root)?;
                let labels: Vec<String> = rows.iter().map(|row| row.label.clone()).collect();
                one_row(&rows, term, &labels)
                    .and_then(|row| set_value(row, value))
                    .map(|row| {
                        let mut reading = row.reading();
                        reading["section"] = json!(rows_labelled(&rows, term)[0].section);
                        reading
                    })
            }
            Edit::Remove { term } => remove(root, term),
        };
        match result {
            Ok(reading) => done.push(reading),
            Err(error) => {
                let mut details = error
                    .details
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                details["failed"] = json!({ "step": edit.step(), "term": edit.term() });
                details["done"] = json!(done);
                let next = if done.is_empty() {
                    error.next_step.clone()
                } else {
                    format!(
                        "{} The card keeps the edits listed in details.done (it has no Undo): read it, then sign, change them back, or cancel.",
                        error.next_step
                    )
                };
                return Err(error.next(next).with_details(details));
            }
        }
    }
    Ok(done)
}
