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
//! - some types ("Bónus de Prémios"…) carry a `ChildDropdown` beside their label: pressing the
//!   label leaves the menu open and adds nothing. Hovering the toggle (`bridge::ui_hover`) opens a
//!   second panel (`0/19/1/…`) of choices, and pressing one adds the row, labelled by that choice
//!   ("Prémio após conquistar … (Exclui Época Actual)"). The request's `choice` names the entry;
//!   without it the call is refused and lists the choices, and a read lists them per type;
//! - a type already on the card is listed disabled in its add menu, and so is one a term on the
//!   card excludes (a release clause disables the foreign and domestic release clauses);
//! - the card has no Undo button, so a failed call leaves the edits it made and lists them.
//!
//! Labels and types are the ones the card shows, passed back by the caller (ADR 0012); no label is
//! a literal in this source.

use serde_json::{Value, json};

use super::offer_terms::{
    child_dropdown, close_dropdown, dropdown_options, menu_entries, open_choices,
};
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

/// How a caller identifies an existing row on the card: by label (when unique), by 0-based
/// `occurrence` among duplicate rows sharing that label, or by 0-based `index` into `term_rows`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowRef {
    pub(crate) term: Option<String>,
    pub(crate) index: Option<usize>,
    pub(crate) occurrence: Option<usize>,
}

impl RowRef {
    fn describe(&self) -> String {
        match (&self.term, self.index, self.occurrence) {
            (Some(term), Some(index), _) => format!("{term} [index {index}]"),
            (Some(term), None, Some(occ)) => format!("{term} [occurrence {occ}]"),
            (Some(term), None, None) => term.clone(),
            (None, Some(index), _) => format!("index {index}"),
            (None, None, Some(occ)) => format!("occurrence {occ}"),
            (None, None, None) => String::new(),
        }
    }

    fn conflicts_with(&self, other: &Self) -> bool {
        if self.index.is_some() && other.index.is_some() {
            return self.index == other.index;
        }
        match (&self.term, &other.term) {
            (Some(a), Some(b)) if same_label(a, b) => match (self.occurrence, other.occurrence) {
                (Some(oa), Some(ob)) => oa == ob,
                _ => self.index.is_none() && other.index.is_none(),
            },
            _ => false,
        }
    }
}

/// One edit, in the order they run: every add, then every set, then every removal.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Edit {
    /// Add a row of `kind` from `menu`, then give it `value`.
    Add {
        menu: AddMenu,
        kind: String,
        /// The entry of the type's own submenu, for a type that asks a further choice
        /// ("Bónus de Prémios" asks which award).
        choice: Option<String>,
        /// The entries of the deeper submenus `choice` opens, in order, for a choice that asks
        /// one more ("Bónus Competição" → "UEFA Champions League" → its stage, #187). Passed as
        /// the rest of a `choice` array.
        further: Vec<String>,
        value: Option<TermValue>,
    },
    /// Give the row identified by `target` a new value.
    Set { target: RowRef, value: TermValue },
    /// Remove the row identified by `target`.
    Remove { target: RowRef },
}

impl Edit {
    fn describe(&self) -> String {
        match self {
            Edit::Add {
                kind,
                choice,
                further,
                ..
            } => std::iter::once(kind)
                .chain(choice)
                .chain(further)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" / "),
            Edit::Set { target, .. } | Edit::Remove { target } => target.describe(),
        }
    }

    fn conflicts_with(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Edit::Add {
                    kind: a,
                    choice: ca,
                    further: fa,
                    ..
                },
                Edit::Add {
                    kind: b,
                    choice: cb,
                    further: fb,
                    ..
                },
            ) => {
                same_label(a, b)
                    && match (ca, cb) {
                        (Some(ca), Some(cb)) => same_label(ca, cb),
                        (None, None) => true,
                        _ => false,
                    }
                    && fa.len() == fb.len()
                    && fa.iter().zip(fb).all(|(a, b)| same_label(a, b))
            }
            (Edit::Add { kind, .. }, Edit::Set { target, .. } | Edit::Remove { target })
            | (Edit::Set { target, .. } | Edit::Remove { target }, Edit::Add { kind, .. }) => {
                target.index.is_none()
                    && target.occurrence.is_none()
                    && target
                        .term
                        .as_deref()
                        .is_some_and(|label| same_label(label, kind))
            }
            (
                Edit::Set { target: a, .. } | Edit::Remove { target: a },
                Edit::Set { target: b, .. } | Edit::Remove { target: b },
            ) => a.conflicts_with(b),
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

fn optional_usize(key: &str, field: &str, item: &Value) -> Result<Option<usize>, ToolError> {
    match item.get(field).filter(|value| !value.is_null()) {
        None => Ok(None),
        Some(value) => value.as_u64().map(|n| Some(n as usize)).ok_or_else(|| {
            ToolError::invalid(
                format!("{key}: {field} must be a non-negative integer"),
                format!("Pass {field} as a 0-based integer from term_rows."),
            )
        }),
    }
}

fn row_ref_of(key: &str, item: &Value) -> Result<RowRef, ToolError> {
    let term = match item.get("term").filter(|value| !value.is_null()) {
        None => None,
        Some(value) => {
            let Some(label) = value
                .as_str()
                .map(str::trim)
                .filter(|label| !label.is_empty())
            else {
                return Err(ToolError::invalid(
                    format!("{key}: term must be a non-empty string"),
                    "Pass term exactly as the card shows it (read the card first).",
                ));
            };
            Some(label.to_string())
        }
    };
    let index = optional_usize(key, "index", item)?;
    let occurrence = optional_usize(key, "occurrence", item)?;
    if term.is_none() && index.is_none() {
        return Err(ToolError::invalid(
            format!("every {key} entry needs a term or an index"),
            "Pass term (as term_rows shows it) and optionally occurrence, or pass index (0-based from term_rows).",
        ));
    }
    if occurrence.is_some() && term.is_none() {
        return Err(ToolError::invalid(
            format!("{key}: occurrence requires term"),
            "Pass term alongside occurrence, or pass index alone.",
        ));
    }
    Ok(RowRef {
        term,
        index,
        occurrence,
    })
}

/// An add item's `choice`: one submenu entry (a string), or the entries of each submenu level in
/// turn (an array, for a choice that opens a further level, #187). Empty when absent.
fn choice_path(key: &str, kind: &str, item: &Value) -> Result<Vec<String>, ToolError> {
    let bad = || {
        ToolError::invalid(
            format!(
                "{key} {kind:?}: choice must be the label of a submenu entry, or an array of labels, one per submenu level"
            ),
            "Pass choice exactly as the type's submenu lists it (read lists them under the type), or [choice, further choice] for a choice that opens a further level.",
        )
    };
    let label = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_string)
            .ok_or_else(bad)
    };
    match item.get("choice").filter(|choice| !choice.is_null()) {
        None => Ok(Vec::new()),
        Some(Value::Array(levels)) if !levels.is_empty() => levels.iter().map(label).collect(),
        Some(Value::Array(_)) => Err(bad()),
        Some(choice) => Ok(vec![label(choice)?]),
    }
}

/// The `bonuses`, `clauses`, `set_terms` and `remove_terms` arguments as edits, adds first. Each
/// target row may be named once (duplicate labels on the card may be disambiguated with `index`
/// or `occurrence`).
pub(crate) fn parse_edits(arguments: &Value) -> Result<Vec<Edit>, ToolError> {
    let mut edits = Vec::new();
    for menu in AddMenu::ALL {
        let key = menu.key();
        for item in array_of(arguments, key, "[{\"type\": …, \"amount\": …}]")? {
            let kind = label_of(key, "type", item)?;
            let value = value_of(key, &kind, item)?;
            let mut path = choice_path(key, &kind, item)?.into_iter();
            let choice = path.next();
            let further: Vec<String> = path.collect();
            edits.push(Edit::Add {
                menu,
                kind,
                choice,
                further,
                value,
            });
        }
    }
    for item in array_of(
        arguments,
        "set_terms",
        "[{\"term\": … or \"index\": …, \"amount\": … or \"option\": …}]",
    )? {
        let target = row_ref_of("set_terms", item)?;
        let label = target.describe();
        let value = value_of("set_terms", &label, item)?.ok_or_else(|| {
            ToolError::invalid(
                format!("set_terms {label:?} needs an amount or an option"),
                "Pass amount for an amount, option for a choice.",
            )
        })?;
        edits.push(Edit::Set { target, value });
    }
    for item in array_of(
        arguments,
        "remove_terms",
        "[\"term\", {\"term\": …, \"occurrence\": 0}, {\"index\": 7}, or 7]",
    )? {
        let target = if let Some(term) = item.as_str() {
            let trimmed = term.trim();
            if trimmed.is_empty() {
                return Err(ToolError::invalid(
                    "remove_terms lists labels, row indices, or {term, occurrence/index} objects",
                    "Pass each row's label or index as term_rows shows it.",
                ));
            }
            RowRef {
                term: Some(trimmed.to_string()),
                index: None,
                occurrence: None,
            }
        } else if let Some(index) = item.as_u64() {
            RowRef {
                term: None,
                index: Some(index as usize),
                occurrence: None,
            }
        } else if item.is_object() {
            row_ref_of("remove_terms", item)?
        } else {
            return Err(ToolError::invalid(
                "remove_terms lists labels, row indices, or {term, occurrence/index} objects",
                "Pass each row's label, 0-based index, or {term, occurrence/index} from term_rows.",
            ));
        };
        edits.push(Edit::Remove { target });
    }
    for (n, edit) in edits.iter().enumerate() {
        if edits[..n]
            .iter()
            .any(|earlier| earlier.conflicts_with(edit))
        {
            return Err(ToolError::invalid(
                format!("{:?} is named twice", edit.describe()),
                "Name each target row once: pass distinct index or occurrence values to edit duplicate rows.",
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
        let mut dropdowns = self
            .elements
            .iter()
            .filter(|element| named(element, VALUE_DROPDOWN) && element.shown);
        let first = dropdowns.next()?;
        dropdowns.next().is_none().then_some(first)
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
        if self.section == "main" {
            return None;
        }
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

/// A named main-term container is the row, whether or not its template draws a delete button.
/// Do not borrow the nearest button from a different term, or infer a row from screen order.
fn main_container(label: &Element) -> Option<&str> {
    (section(label) == Some("main"))
        .then(|| {
            label
                .ancestors
                .iter()
                .find(|ancestor| ancestor.ends_with(TERM_SUFFIX))
                .map(String::as_str)
        })
        .flatten()
}

fn main_row_path<'a>(
    label: &Element,
    labels: &[Element],
    containers: &'a [Element],
) -> Option<&'a str> {
    let identity = main_container(label)?;
    let mut matching = containers.iter().filter(|container| {
        container.shown
            && named(container, identity)
            && container.contains(label)
            && labels
                .iter()
                .filter(|other| container.contains(other))
                .count()
                == 1
    });
    let row = matching.next()?;
    matching.next().is_none().then_some(row.path.as_str())
}

/// A truncated label/control scan would renumber all subsequent rows. Check each scoped
/// query separately; even a complete query only covers what the game has rendered.
fn term_elements(root: &str, name: Option<&str>) -> Result<Vec<Element>, ToolError> {
    let limit = if name.is_some() {
        FIND_LIMIT
    } else {
        ROW_LIMIT
    };
    let mut query = serde_json::Map::from_iter([
        ("under".into(), json!(root)),
        ("limit".into(), json!(limit)),
    ]);
    if let Some(name) = name {
        query.insert("name".into(), json!(name));
    }
    let reply = bridge::ui_find(query)?;
    let matches = reply["matches"]
        .as_array()
        .filter(|_| reply["complete"] == true)
        .ok_or_else(|| not_confirmed(STEP, "incomplete contract term scan"))?;
    let inside = format!("{root}/");
    Ok(matches
        .iter()
        .map(Element::parse)
        .filter(|el| el.path.starts_with(&inside) && name.is_none_or(|name| named(el, name)))
        .collect())
}

/// Every row the card shows, in screen order. Never compact a partial scan into editable indices.
pub(crate) fn rows(root: &str) -> Result<Vec<Row>, ToolError> {
    bound_rows(root)?
        .ok_or_else(|| not_confirmed(STEP, "contract rows changed or are still binding"))
}

fn bound_rows(root: &str) -> Result<Option<Vec<Row>>, ToolError> {
    let labels: Vec<Element> = term_elements(root, Some(TERM_LABEL))?
        .into_iter()
        .filter(|label| label.shown && section(label).is_some())
        .collect();
    let deletes = term_elements(root, Some(DELETE_BUTTON))?;
    let mut anchored = row_paths(&labels, &deletes);
    // Keep an existing narrow anchor when its delete control really belongs to this main
    // term. A single main label next to a different row's delete otherwise "matches" the card.
    anchored.retain(|(n, path)| {
        let Some(name) = main_container(&labels[*n]) else {
            return true;
        };
        let prefix = format!("{path}/");
        deletes.iter().any(|d| {
            d.path.starts_with(&prefix)
                && d.under(name)
                && common_prefix([d.path.as_str(), labels[*n].path.as_str()].into_iter()) == *path
        })
    });
    let missing: BTreeSet<_> = labels
        .iter()
        .enumerate()
        .filter(|(n, _)| !anchored.iter().any(|(i, _)| i == n))
        .filter_map(|(_, label)| main_container(label))
        .collect();
    let mut containers = Vec::new();
    for name in missing {
        containers.extend(term_elements(root, Some(name))?);
    }
    let mut rows = Vec::new();
    for (n, label) in labels.iter().enumerate() {
        let path = anchored
            .iter()
            .find(|(i, _)| *i == n)
            .map(|(_, p)| p.as_str())
            .or_else(|| main_row_path(label, &labels, &containers));
        let Some(path) = path else {
            return Ok(None);
        };
        let label_text = plain(label).unwrap_or_default();
        if label_text.trim().is_empty() {
            return Ok(None);
        }
        let elements = term_elements(path, None)?;
        // Card refresh between queries: never offer the controls of a replacement row.
        let mut current = elements
            .iter()
            .filter(|element| named(element, TERM_LABEL) && element.shown);
        if !current.next().is_some_and(|el| {
            el.path == label.path && plain(el).is_some_and(|t| same_label(&t, &label_text))
        }) || current.next().is_some()
        {
            return Ok(None);
        }
        rows.push(Row {
            elements,
            path: path.into(),
            label: label_text,
            section: section(label).unwrap_or("main"),
        });
    }
    Ok(Some(rows))
}

/// The row at `path` read again, when it still bears `label`.
fn reread(path: &str, label: &str) -> Result<Option<Row>, ToolError> {
    let elements = term_elements(path, None)?;
    let mut current = elements
        .iter()
        .filter(|el| named(el, TERM_LABEL) && el.shown);
    let shows = current.next().and_then(plain);
    if current.next().is_some() {
        return Ok(None);
    }
    Ok(shows
        .filter(|shows| same_label(shows, label))
        .map(|shows| Row {
            path: path.to_string(),
            label: shows,
            section: "",
            elements,
        }))
}

/// Background cards may have an add-on list or menus even when this staff card does not.
fn on_card(root: &str, name: &str) -> Result<Option<Element>, ToolError> {
    let mut visible = term_elements(root, Some(name))?
        .into_iter()
        .filter(|el| el.shown);
    let first = visible.next();
    if visible.next().is_some() {
        return Err(not_confirmed(
            STEP,
            format!("multiple visible {name} controls on the contract card"),
        ));
    }
    Ok(first)
}

/// The text that opens an add menu, or `None` when the card shows no such menu or it is disabled
/// (the promises stage, a staff contract).
fn add_opener(root: &str, menu: AddMenu) -> Result<Option<Element>, ToolError> {
    let Some(dropdown) = on_card(root, menu.dropdown())? else {
        return Ok(None);
    };
    if !dropdown.enabled {
        return Ok(None);
    }
    Ok(texts_under(&dropdown.path)?.into_iter().next())
}

/// An add menu's types with whether each can be added (a type already on the card is disabled).
fn menu_types(root: &str, menu: AddMenu) -> Result<Vec<(String, bool)>, ToolError> {
    Ok(menu_types_with_choices(root, menu, false)?
        .into_iter()
        .map(|(label, enabled, _)| (label, enabled))
        .collect())
}

/// One add-menu type as a read lists it: its label, whether it can be added, and, for a type
/// with a submenu, its choices with the further choices of each choice that opens one more level.
pub(crate) type MenuType = (String, bool, Option<TypeChoices>);

/// A type's submenu: its entries, and per entry that opens a further level, that level's entries.
pub(crate) type TypeChoices = (Vec<String>, Vec<(String, Vec<String>)>);

/// [`menu_types`], and on `choices` the entries of the submenu of each enabled type that has one
/// (`None` for a type that adds a row at once). Each type's own panel is read (#187): a panel an
/// earlier hover opened may still show. A type whose submenu does not open is read once more on
/// a freshly opened menu.
fn menu_types_with_choices(
    root: &str,
    menu: AddMenu,
    choices: bool,
) -> Result<Vec<MenuType>, ToolError> {
    let Some(opener) = add_opener(root, menu)? else {
        return Ok(Vec::new());
    };
    press(&opener)?;
    let mut entries = menu_entries(menu.key())?;
    let labels: Vec<Option<String>> = entries.iter().map(plain).collect();
    let mut types = Vec::new();
    for (at, label) in labels.into_iter().enumerate() {
        let Some(label) = label else {
            continue;
        };
        let enabled = entries[at].enabled;
        let submenu = if choices && enabled && child_dropdown(&entries[at])?.is_some() {
            match type_tree(menu, &opener, &entries[at]) {
                Ok(tree) => tree,
                Err(error) if error.code == Code::NotConfirmed => {
                    // The submenu showed the same panel as the type before it: start over on a
                    // fresh menu, where any panel is this type's.
                    close_dropdown(menu.key(), &opener)?;
                    press(&opener)?;
                    entries = menu_entries(menu.key())?;
                    let entry = entries
                        .iter()
                        .find(|entry| plain(entry).is_some_and(|shown| same_label(&shown, &label)))
                        .ok_or(error)?
                        .clone();
                    type_tree(menu, &opener, &entry)?
                }
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        types.push((label, enabled, submenu));
    }
    close_dropdown(menu.key(), &opener)?;
    Ok(types)
}

/// The submenu of the type `entry`, with each of its entries' own further level.
///
/// A disabled entry (a competition already on the card) is listed but not hovered: it opens no
/// further level. An entry whose further level never shows as new (an earlier sibling's panel
/// may sit at the same path with the same entries) is read once more on a freshly opened menu,
/// with no sibling hovered before it.
fn type_tree(
    menu: AddMenu,
    opener: &Element,
    entry: &Element,
) -> Result<Option<TypeChoices>, ToolError> {
    let Some(toggle) = child_dropdown(entry)? else {
        return Ok(None);
    };
    let kind = plain(entry).unwrap_or_default();
    let level = open_choices(STEP, entry, &toggle)?;
    let mut nested = Vec::new();
    for choice in &level {
        let Some(label) = plain(choice) else {
            continue;
        };
        if !choice.enabled {
            continue;
        }
        let Some(toggle) = child_dropdown(choice)?.filter(|toggle| toggle.enabled) else {
            continue;
        };
        let further = match open_choices(STEP, choice, &toggle) {
            Ok(further) => further,
            Err(error) if error.code == Code::NotConfirmed => {
                further_on_fresh_menu(menu, opener, &kind, &label)?
            }
            Err(error) => return Err(error),
        };
        nested.push((label, further.iter().filter_map(plain).collect()));
    }
    Ok(Some((level.iter().filter_map(plain).collect(), nested)))
}

/// The further level of `choice` in the submenu of the type `kind`, read on a freshly opened
/// menu where only that type and that choice are hovered, so any new panel is the choice's own.
fn further_on_fresh_menu(
    menu: AddMenu,
    opener: &Element,
    kind: &str,
    choice: &str,
) -> Result<Vec<Element>, ToolError> {
    let find = |entries: &[Element], want: &str| {
        entries
            .iter()
            .find(|entry| plain(entry).is_some_and(|shown| same_label(&shown, want)))
            .cloned()
            .ok_or_else(|| {
                not_confirmed(
                    STEP,
                    format!("{want:?} is not in the {} menu once reopened", menu.key()),
                )
            })
    };
    let toggle_of = |entry: &Element| {
        child_dropdown(entry)?.ok_or_else(|| {
            not_confirmed(
                STEP,
                format!(
                    "{:?} shows no submenu toggle once reopened",
                    plain(entry).unwrap_or_default()
                ),
            )
        })
    };
    close_dropdown(menu.key(), opener)?;
    press(opener)?;
    let entry = find(&menu_entries(menu.key())?, kind)?;
    let level = open_choices(STEP, &entry, &toggle_of(&entry)?)?;
    let choice = find(&level, choice)?;
    open_choices(STEP, &choice, &toggle_of(&choice)?)
}

/// From the type `entry` of an open add menu, hover down the submenus `path` names, one level per
/// label, and press the last entry when `press_leaf`. A path that names an entry a level does not
/// list, stops on an entry that opens a further level, or goes past a leaf is refused with the
/// level's choices in details: a further level is never left for the game to guess (#187).
fn walk_choices(
    menu: AddMenu,
    kind: &str,
    entry: &Element,
    path: &[String],
    press_leaf: bool,
) -> Result<(), ToolError> {
    let Some(toggle) = child_dropdown(entry)? else {
        if let Some(choice) = path.first() {
            return Err(ToolError::invalid(
                format!("{kind:?} takes no choice, so {choice:?} has no submenu to pick from"),
                "Leave choice out for a type that adds its row at once.",
            ));
        }
        if press_leaf {
            press(entry)?;
        }
        return Ok(());
    };
    let mut level = open_choices(STEP, entry, &toggle)?;
    let mut walked: Vec<String> = Vec::new();
    let further_choice = |walked: &[String], choices: Vec<String>| {
        let named = std::iter::once(kind.to_string())
            .chain(walked.iter().cloned())
            .collect::<Vec<_>>()
            .join(" / ");
        ToolError::invalid(
            format!("{named:?} asks a further choice in its submenu"),
            if walked.is_empty() {
                "Pass choice exactly as one of the entries listed in details.choices (read lists them under the type)."
            } else {
                "Pass choice as an array: the entries of details.choice_path, then one of details.choices."
            },
        )
        .with_details(json!({ "type": kind, "choice_path": walked, "choices": choices }))
    };
    if path.is_empty() {
        return Err(further_choice(
            &[],
            level.iter().filter_map(plain).collect(),
        ));
    }
    for (depth, want) in path.iter().enumerate() {
        let labels: Vec<String> = level.iter().filter_map(plain).collect();
        let Some(picked) = level
            .iter()
            .find(|option| plain(option).is_some_and(|label| same_label(&label, want)))
            .cloned()
        else {
            return Err(invalid_choice(menu.key(), want, &labels));
        };
        walked.push(plain(&picked).unwrap_or_default());
        let last = depth + 1 == path.len();
        match (child_dropdown(&picked)?, last) {
            (None, true) => {
                if press_leaf {
                    press(&picked)?;
                }
                return Ok(());
            }
            (None, false) => {
                return Err(ToolError::invalid(
                    format!(
                        "{:?} takes no further choice, so {:?} has no submenu to pick from",
                        walked.join(" / "),
                        path[depth + 1]
                    ),
                    "Leave the later entries out of choice.",
                ));
            }
            (Some(toggle), false) => level = open_choices(STEP, &picked, &toggle)?,
            (Some(toggle), true) => {
                let next = open_choices(STEP, &picked, &toggle)?;
                return Err(further_choice(
                    &walked,
                    next.iter().filter_map(plain).collect(),
                ));
            }
        }
    }
    Ok(())
}

/// A type that opens a submenu needs `choice`, one of its entries (and one entry per further level
/// that entry opens); any other takes none. Checked on the menu, which is closed again.
fn check_choice(root: &str, menu: AddMenu, kind: &str, path: &[String]) -> Result<(), ToolError> {
    let Some(opener) = add_opener(root, menu)? else {
        return Ok(());
    };
    press(&opener)?;
    let entries = menu_entries(menu.key())?;
    let checked = match entries
        .iter()
        .find(|entry| plain(entry).is_some_and(|label| same_label(&label, kind)))
    {
        Some(entry) => walk_choices(menu, kind, entry, path, false),
        None => Ok(()),
    };
    close_dropdown(menu.key(), &opener)?;
    checked
}

/// Staff cards have no add-on list. Only a player card without a clause menu is on promises.
fn stage_menus(root: &str) -> Result<&'static [AddMenu], ToolError> {
    if on_card(root, ADD_ON_LIST)?.is_none() {
        return Ok(&[]);
    }
    Ok(AddMenu::of_stage(on_card(root, ADD_CLAUSE)?.is_none()))
}

pub(crate) fn on_promises_stage(root: &str) -> Result<bool, ToolError> {
    Ok(stage_menus(root)?.contains(&AddMenu::Promises))
}

/// The rows, and on `full` each choice row's options and the stage's add menus' types:
/// `{rows: [...], promise_types}` or `{rows: [...], bonus_types, clause_types}`. A card without
/// the add-on list (a staff contract) lists no types and opens no dropdown.
pub(crate) fn read(root: &str, full: bool) -> Result<Value, ToolError> {
    let rows = rows(root)?;
    let mut seen_counts: Vec<(String, usize)> = Vec::new();
    let mut read: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let occurrence = match seen_counts
                .iter_mut()
                .find(|(label, _)| same_label(label, &row.label))
            {
                Some((_, count)) => {
                    let occ = *count;
                    *count += 1;
                    occ
                }
                None => {
                    seen_counts.push((row.label.clone(), 1));
                    0
                }
            };
            let mut reading = row.reading();
            reading["index"] = json!(index);
            reading["occurrence"] = json!(occurrence);
            reading
        })
        .collect();
    let mut reply = json!({});
    let menus = if full { stage_menus(root)? } else { &[] };
    if !menus.is_empty() {
        for (row, reading) in rows.iter().zip(read.iter_mut()) {
            if let Some(dropdown) = row.value_dropdown().filter(|dropdown| dropdown.enabled) {
                reading["options"] = json!(dropdown_options(STEP, dropdown)?);
            }
        }
        for menu in menus {
            let types: Vec<Value> = menu_types_with_choices(root, *menu, true)?
                .into_iter()
                .map(|(label, enabled, choices)| match choices {
                    Some((choices, nested)) if nested.is_empty() => {
                        json!({ "type": label, "available": enabled, "choices": choices })
                    }
                    // A choice that opens one more level: pass choice as [choice, further].
                    Some((choices, nested)) => json!({
                        "type": label,
                        "available": enabled,
                        "choices": choices,
                        "further_choices": nested
                            .into_iter()
                            .map(|(choice, further)| json!({ "choice": choice, "choices": further }))
                            .collect::<Vec<_>>(),
                    }),
                    None => json!({ "type": label, "available": enabled }),
                })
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
    let stage = stage_menus(root)?;
    for edit in edits {
        match edit {
            // A value is checked once the row shows: its kind is not known before.
            Edit::Add {
                menu,
                kind,
                choice,
                further,
                ..
            } => {
                if !stage.contains(menu) {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!("this stage of the negotiation takes no {}", menu.key()),
                        "Promises are added at the promises stage (before Finalizar Promessas), bonuses and clauses at the contract stage: read the card to see which it shows.",
                    ));
                }
                if !menus.iter().any(|(listed, _)| listed == menu) {
                    menus.push((*menu, menu_types(root, *menu)?));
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
                let path: Vec<String> = choice.iter().chain(further).cloned().collect();
                check_choice(root, *menu, kind, &path)?;
            }
            Edit::Set { target, value } => {
                let (_, row) = resolve_row(&rows, target, &labels)?;
                let desc = target.describe();
                match value {
                    TermValue::Amount(_) => {
                        if row.amount().is_none() {
                            return Err(ToolError::invalid(
                                format!("the row {desc:?} holds no amount"),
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
                                    format!("the row {desc:?} shows no choice to change"),
                                    "Pass amount for a row that shows an amount.",
                                )
                            })?;
                        let options = dropdown_options(STEP, dropdown)?;
                        if *index >= options.len() {
                            return Err(out_of_range(&desc, *index, &options));
                        }
                    }
                }
            }
            Edit::Remove { target } => {
                let (_, row) = resolve_row(&rows, target, &labels)?;
                let desc = target.describe();
                if row.removable().is_none() {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!("the row {desc:?} cannot be removed"),
                        "Its delete button is hidden or disabled: the main terms and the terms the person insists on stay.",
                    ));
                }
            }
        }
    }
    // Check that no two edits resolve to the same physical row index (e.g. an index and a label
    // that point at the same row).
    let mut resolved_indices: Vec<(usize, String)> = Vec::new();
    for edit in edits {
        let target = match edit {
            Edit::Set { target, .. } | Edit::Remove { target } => target,
            Edit::Add { .. } => continue,
        };
        let (idx, _) = resolve_row(&rows, target, &labels)?;
        if let Some((_, prev)) = resolved_indices.iter().find(|(seen, _)| *seen == idx) {
            return Err(ToolError::invalid(
                format!(
                    "{:?} and {:?} both refer to row index {idx}",
                    prev,
                    target.describe()
                ),
                "Target each row at most once per call.",
            ));
        }
        resolved_indices.push((idx, target.describe()));
    }
    Ok(())
}

/// Resolve a `RowRef` to `(row_index, &Row)`, supporting exact `index`, `term` + `occurrence`,
/// or a unique `term` label.
pub(crate) fn resolve_row<'a>(
    rows: &'a [Row],
    target: &RowRef,
    labels: &[String],
) -> Result<(usize, &'a Row), ToolError> {
    if let Some(idx) = target.index {
        let Some(row) = rows.get(idx) else {
            return Err(ToolError::invalid(
                format!(
                    "the card shows {} rows, so index {idx} is out of range",
                    rows.len()
                ),
                "Pass index from 0..term_rows.len() (read the card first).",
            )
            .with_details(json!({ "terms": labels })));
        };
        if let Some(ref want) = target.term
            && !same_label(&row.label, want)
        {
            return Err(ToolError::invalid(
                format!("row index {idx} is {:?}, not {:?}", row.label, want),
                "Re-read the card to get current row indices.",
            )
            .with_details(json!({ "index": idx, "actual": row.label, "terms": labels })));
        }
        return Ok((idx, row));
    }
    let term = target.term.as_deref().unwrap_or_default();
    let found: Vec<(usize, &Row)> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| same_label(&row.label, term))
        .collect();
    if let Some(occ) = target.occurrence {
        return found.get(occ).copied().ok_or_else(|| {
            ToolError::invalid(
                format!(
                    "the card shows {} row(s) labelled {term:?}, so occurrence {occ} is out of range",
                    found.len()
                ),
                "Pass occurrence from 0 to matches.len()-1 (see term_rows).",
            )
            .with_details(json!({
                "matches": found.iter().enumerate().map(|(o, (idx, row))| {
                    let mut r = row.reading();
                    r["index"] = json!(idx);
                    r["occurrence"] = json!(o);
                    r
                }).collect::<Vec<_>>()
            }))
        });
    }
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
            "Pass index or occurrence (listed in details.matches or term_rows) to target a specific duplicate row.",
        )
        .with_details(json!({
            "matches": found.iter().enumerate().map(|(o, (idx, row))| {
                let mut r = row.reading();
                r["index"] = json!(idx);
                r["occurrence"] = json!(o);
                r
            }).collect::<Vec<_>>()
        }))),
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
pub(crate) fn set_value(row: &Row, value: &TermValue) -> Result<Row, ToolError> {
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
            let shown_amount = |row: &Row| row.amount().as_deref().and_then(parse_money);
            // The amount the row shows before the write. A row just added may not show its
            // amount yet: it is read once more, so a default that binds in later is not taken
            // for a value the game kept from this write.
            let before: Vec<i64> = match shown_amount(row) {
                Some(amount) => vec![amount],
                None => reread(&row.path, &row.label)?
                    .as_ref()
                    .and_then(shown_amount)
                    .into_iter()
                    .collect(),
            };
            bridge::ui_set_value(&field.path, json!(euros))?;
            let (set, last) = read_until(
                READ_BACK_TRIES,
                || reread(&row.path, &row.label),
                |read| {
                    read.as_ref()
                        .and_then(shown_amount)
                        .is_some_and(|shown| shows_set(shown, *euros, &before))
                },
            )?;
            match last {
                Some(read) if set => Ok(read),
                // The game took a value, but not the one asked: it clamps or steps some
                // amounts to its own range (#187). The row shows what it kept. Only an amount
                // that moved away from a known one counts: with no amount before the write, an
                // ignored write and a clamped one look the same, and neither is confirmed.
                Some(read)
                    if !before.is_empty()
                        && shown_amount(&read).is_some_and(|shown| !before.contains(&shown)) =>
                {
                    Ok(read)
                }
                last => Err(
                    not_confirmed(STEP, "the amount showing on the row did not happen")
                        .with_details(json!({
                            "asked": euros,
                            "shows": last.as_ref().and_then(|read| read.amount()),
                            "before": before,
                        })),
                ),
            }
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
            let Some(label) =
                plain(entry).filter(|label| !label.trim().is_empty() && entry.enabled)
            else {
                close_dropdown(STEP, &dropdown)?;
                return Err(ToolError::invalid(
                    "the chosen option is disabled or not bound",
                    "Read the row's available options again.",
                ));
            };
            press(entry)?;
            let read = wait_tries(
                STEP,
                "the chosen option showing on the row",
                READ_BACK_TRIES,
                || {
                    Ok(reread(&row.path, &row.label)?.filter(|row| {
                        row.chosen()
                            .is_some_and(|chosen| same_label(&chosen, &label))
                    }))
                },
            );
            // The game leaves the choice menu open after a pick; close it so the next read can
            // open the dropdown again (live 2026-12-24: the read after set_terms failed with
            // "the dropdown opening did not happen").
            if menu_open()? {
                close_dropdown(STEP, &dropdown)?;
            }
            read
        }
    }
}

/// On a reading after an amount was set, say when the row shows another amount than the one
/// asked: the game kept the value within its own range (#187).
fn note_clamped(reading: &mut Value, value: Option<&TermValue>) {
    let Some(TermValue::Amount(asked)) = value else {
        return;
    };
    if reading["euros"]
        .as_i64()
        .is_some_and(|shown| !shows_set(shown, *asked, &[]))
    {
        reading["asked"] = json!(asked);
        reading["clamped"] = json!(true);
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

/// The rows of `after` that `before` did not have. A row without a label yet is still binding
/// and is not one of them: taken for the added row, its amount was never read back (#187).
pub(crate) fn new_labels(before: &[(String, usize)], after: &[(String, usize)]) -> Vec<String> {
    after
        .iter()
        .filter(|(label, _)| !label.trim().is_empty())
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
    path: &[String],
    value: Option<&TermValue>,
) -> Result<Value, ToolError> {
    let before = counts(&rows(root)?);
    let opener = add_opener(root, menu)?.ok_or_else(|| {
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
    if let Err(error) = walk_choices(menu, kind, &entries[at], path, true) {
        close_dropdown(menu.key(), &opener)?;
        return Err(error);
    }
    let added = wait_tries(menu.key(), "the added row showing", READ_BACK_TRIES, || {
        let Some(now) = bound_rows(root)? else {
            return Ok(None);
        };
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
                    "The menu stayed open on the pressed entry: read the card, and if the type lists further_choices, pass choice as an array, one entry per level."
                } else {
                    "Read the card to see whether the row came; it may show under another label."
                },
            )
            .with_details(json!({ "menu_open": open, "cause": error.message })));
        }
    };
    // A submenu may stay open after its entry is chosen.
    if menu_open()? {
        close_dropdown(menu.key(), &opener)?;
    }
    let row = match value {
        None => row,
        Some(value) => match set_value(&row, value) {
            Ok(row) => row,
            Err(error) => {
                let removed = match row.removable() {
                    Some(delete) => press(delete).is_ok(),
                    None => false,
                };
                // Keep what set_value said ({asked, shows, before}) beside where it happened.
                let mut details = match error.details.as_deref() {
                    Some(Value::Object(details)) => details.clone(),
                    _ => serde_json::Map::new(),
                };
                details.insert("step".into(), json!(menu.key()));
                details.insert("added".into(), json!(row.label));
                details.insert("removed_again".into(), json!(removed));
                return Err(error.with_details(Value::Object(details)));
            }
        },
    };
    let mut reading = row.reading();
    reading["section"] = json!("add_on");
    reading["added"] = json!(true);
    note_clamped(&mut reading, value);
    Ok(reading)
}

fn remove_at(root: &str, index: usize, label: &str) -> Result<Value, ToolError> {
    let before = rows(root)?;
    let before_total = before.len();
    let row = before.get(index).ok_or_else(|| {
        not_confirmed(
            "remove",
            format!("the card no longer shows {label:?} at index {index}"),
        )
    })?;
    let term = row.label.clone();
    let delete = row
        .removable()
        .ok_or_else(|| not_confirmed("remove", format!("the row {term:?} cannot be removed")))?;
    press(delete)?;
    wait_tries("remove", "the row going", READ_BACK_TRIES, || {
        Ok((rows(root)?.len() < before_total).then_some(()))
    })?;
    Ok(json!({ "term": term, "index": index, "removed": true }))
}

/// Run the edits, checked first with [`validate`], and return what each did. An edit that fails
/// after others ran says, in `details.done`, which ones changed the card: it has no Undo, so they
/// stay.
pub(crate) fn apply(root: &str, edits: &[Edit]) -> Result<Vec<Value>, ToolError> {
    let mut done = Vec::new();
    // Phase 1 & 2: Adds and Sets in order.
    let mut pending_removes: Vec<&RowRef> = Vec::new();
    for edit in edits {
        match edit {
            Edit::Remove { target } => {
                pending_removes.push(target);
                continue;
            }
            Edit::Add {
                menu,
                kind,
                choice,
                further,
                value,
            } => match add(
                root,
                *menu,
                kind,
                &choice.iter().chain(further).cloned().collect::<Vec<_>>(),
                value.as_ref(),
            ) {
                Ok(reading) => done.push(reading),
                Err(error) => return Err(annotate_failure(error, edit, &done)),
            },
            Edit::Set { target, value } => {
                let current = rows(root)?;
                let labels: Vec<String> = current.iter().map(|row| row.label.clone()).collect();
                let result = resolve_row(&current, target, &labels).and_then(|(idx, row)| {
                    let section = row.section;
                    set_value(row, value).map(|updated| {
                        let mut reading = updated.reading();
                        reading["section"] = json!(section);
                        reading["index"] = json!(idx);
                        note_clamped(&mut reading, Some(value));
                        reading
                    })
                });
                match result {
                    Ok(reading) => done.push(reading),
                    Err(error) => return Err(annotate_failure(error, edit, &done)),
                }
            }
        }
    }
    // Phase 3: Resolve all removals against the current card and execute from highest index to
    // lowest so removing a row never shifts the indices/occurrences of rows above it (#132).
    if !pending_removes.is_empty() {
        let current = rows(root)?;
        let labels: Vec<String> = current.iter().map(|row| row.label.clone()).collect();
        let mut resolved: Vec<(usize, String, &RowRef)> = Vec::new();
        for target in pending_removes {
            match resolve_row(&current, target, &labels) {
                Ok((idx, row)) => resolved.push((idx, row.label.clone(), target)),
                Err(error) => {
                    let fake = Edit::Remove {
                        target: target.clone(),
                    };
                    return Err(annotate_failure(error, &fake, &done));
                }
            }
        }
        resolved.sort_by(|a, b| b.0.cmp(&a.0));
        for (idx, label, target) in resolved {
            match remove_at(root, idx, &label) {
                Ok(reading) => done.push(reading),
                Err(error) => {
                    let fake = Edit::Remove {
                        target: target.clone(),
                    };
                    return Err(annotate_failure(error, &fake, &done));
                }
            }
        }
    }
    Ok(done)
}

fn annotate_failure(error: ToolError, edit: &Edit, done: &[Value]) -> ToolError {
    let mut details = error
        .details
        .as_deref()
        .cloned()
        .unwrap_or_else(|| json!({}));
    details["failed"] = json!({ "step": edit.step(), "term": edit.describe() });
    details["done"] = json!(done);
    let next = if done.is_empty() {
        error.next_step.clone()
    } else {
        format!(
            "{} The card keeps the edits listed in details.done (it has no Undo): read it, then sign, change them back, or cancel.",
            error.next_step
        )
    };
    error.next(next).with_details(details)
}
