//! The transfer offer card's add-on terms: **additional fees** ("Valores adicionais": instalments,
//! appearance, goal and international bonuses) and **additional clauses** ("Cláusulas
//! adicionais": sell-on percentages, buy-back price, wage contribution…).
//!
//! Each section has an add dropdown (`fees-add-dropdown`, `clauses-add-dropdown`) listing the
//! types the game offers for this deal, and a list (`fees-list`, `clauses-list`) with one row
//! (`frames-contract-terms`) per term. A row carries its type (`primary-text`), up to two option
//! dropdowns (under `value-list-visible`, `left-right-list-visible` or
//! `secondary-value-list-visible`, showing their choice as `fixed-text`) and, for a money term, an
//! amount (an `SILongField` whose `si-combobox__preview-element` shows the amount). Seen live
//! 2026-12-03: adding a type sends `EventFmxTransferOfferAddClause`, an option
//! `EventFmxTransferOfferChangeClausePrimaryValue`, an amount `EventFmxValidateCashValue`.
//!
//! The types are matched by the labels the add dropdown lists in the client's language
//! (caller-supplied labels, ADR 0012), never by a literal in this source.
//!
//! The card keeps its edit session between visits: terms left on it come back the next time the
//! card opens, and the next submit would send them. Every edit here is undone with the card's
//! Undo button (`EventFmxUndo`, one edit per press) until the terms read as they did before the
//! call, never with Reverter (`EventFmxRevert`), which would also drop terms that were on the
//! card before.

use serde_json::{Value, json};

use super::*;

/// The two sections of add-on terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Fees,
    Clauses,
}

impl Section {
    pub(crate) const ALL: [Section; 2] = [Section::Fees, Section::Clauses];

    /// The argument and reply key.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Section::Fees => "fees",
            Section::Clauses => "clauses",
        }
    }

    /// The reply key that lists the types the section's add dropdown offers.
    pub(crate) fn types_key(self) -> &'static str {
        match self {
            Section::Fees => "fee_types",
            Section::Clauses => "clause_types",
        }
    }

    fn add_dropdown(self) -> &'static str {
        match self {
            Section::Fees => "fees-add-dropdown",
            Section::Clauses => "clauses-add-dropdown",
        }
    }

    fn list(self) -> &'static str {
        match self {
            Section::Fees => "fees-list",
            Section::Clauses => "clauses-list",
        }
    }
}

const ROW: &str = "frames-contract-terms";
const ROW_TYPE: &str = "primary-text";
const ROW_TYPE_FRAME: &str = "primary-text-visible";
const OPTION_TEXT: &str = "fixed-text";
/// The frames a row's option dropdowns sit in, in screen order.
const OPTION_FRAMES: [&str; 3] = [
    "value-list-visible",
    "left-right-list-visible",
    "secondary-value-list-visible",
];
const AMOUNT_PREVIEW: &str = "si-combobox__preview-element";
/// The card's terms block: base details, fees and clauses.
const TERMS_FRAME: &str = "terms-frame";
/// The Undo button's enable switch; the button itself is the `SIButton` under it.
const UNDO_SWITCH: &str = "undo-enabled";
const UNDO_BUTTON: &str = "button-base-leading-icon-label";
/// A dropdown entry's text in the floating menu.
const MENU_ENTRY: &str = "text";
/// Undo presses at most while restoring the card.
const UNWIND_TRIES: u32 = 40;

/// One add-on term the caller asked for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TermRequest {
    pub(crate) section: Section,
    /// The type, as the section's add dropdown lists it.
    pub(crate) kind: String,
    pub(crate) amount: Option<i64>,
    /// An index into each of the row's option dropdowns, in screen order; `None` keeps it.
    pub(crate) options: Vec<Option<usize>>,
}

fn same_label(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The `fees` and `clauses` arguments: `[{type, amount?, option?, options?}]`. A type may appear
/// once per section, since a row is found again by its type.
pub(crate) fn parse_requests(arguments: &Value) -> Result<Vec<TermRequest>, ToolError> {
    let mut requests = Vec::new();
    for section in Section::ALL {
        let key = section.key();
        let Some(items) = arguments.get(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let items = items.as_array().ok_or_else(|| {
            ToolError::invalid(
                format!("{key} must be an array"),
                format!("Pass {key} as [{{\"type\": …, \"amount\": …, \"option\": …}}]."),
            )
        })?;
        for item in items {
            let kind = item
                .get("type")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|kind| !kind.is_empty())
                .ok_or_else(|| {
                    ToolError::invalid(
                        format!("every {key} entry needs a type"),
                        format!(
                            "Pass type exactly as the card lists it in {} (call with submit false to read them).",
                            section.types_key()
                        ),
                    )
                })?
                .to_string();
            if requests.iter().any(|other: &TermRequest| {
                other.section == section && same_label(&other.kind, &kind)
            }) {
                return Err(ToolError::invalid(
                    format!("{key} names {kind:?} twice"),
                    "Pass each type once; one row per type is set.",
                ));
            }
            let amount = match item.get("amount").filter(|value| !value.is_null()) {
                None => None,
                Some(amount) => Some(amount.as_i64().filter(|euros| *euros >= 0).ok_or_else(
                    || {
                        ToolError::invalid(
                            format!("{key} {kind:?}: amount must be a whole number of euros, not negative"),
                            "Pass the amount in euros.",
                        )
                    },
                )?),
            };
            let index = |value: &Value| -> Result<Option<usize>, ToolError> {
                if value.is_null() {
                    return Ok(None);
                }
                value
                    .as_u64()
                    .map(|index| Some(index as usize))
                    .ok_or_else(|| {
                        ToolError::invalid(
                            format!("{key} {kind:?}: an option is an index from 0"),
                            "Pass the option's index in the row's options (listed in the reply).",
                        )
                    })
            };
            let options = match (item.get("option"), item.get("options")) {
                (Some(_), Some(_)) => {
                    return Err(ToolError::invalid(
                        format!("{key} {kind:?}: option and options exclude each other"),
                        "Pass option for the row's first dropdown, or options for each of them.",
                    ));
                }
                (Some(option), None) => vec![index(option)?],
                (None, Some(options)) => options
                    .as_array()
                    .ok_or_else(|| {
                        ToolError::invalid(
                            format!("{key} {kind:?}: options must be an array"),
                            "Pass one index (or null) per dropdown, in screen order.",
                        )
                    })?
                    .iter()
                    .map(index)
                    .collect::<Result<_, _>>()?,
                (None, None) => Vec::new(),
            };
            requests.push(TermRequest {
                section,
                kind,
                amount,
                options,
            });
        }
    }
    Ok(requests)
}

/// One row's reading from its texts: `{type, chosen: [label per option], amount: {euros, text}}`.
pub(crate) fn parse_row(texts: &[Element]) -> Value {
    let kind = texts
        .iter()
        .filter(|text| named(text, ROW_TYPE) && text.under(ROW_TYPE_FRAME))
        .find_map(plain);
    let chosen: Vec<String> = texts
        .iter()
        .filter(|text| {
            named(text, OPTION_TEXT) && OPTION_FRAMES.iter().any(|frame| text.under(frame))
        })
        .filter_map(plain)
        .collect();
    let amount = texts
        .iter()
        .filter(|text| text.classes.iter().any(|class| class == AMOUNT_PREVIEW))
        .find_map(plain)
        .map(|text| json!({ "euros": parse_money(&text), "text": text }));
    json!({ "type": kind, "chosen": chosen, "amount": amount })
}

/// Where `kind` sits among the types an add dropdown lists.
pub(crate) fn type_position(types: &[String], kind: &str) -> Option<usize> {
    types.iter().position(|listed| same_label(listed, kind))
}

/// One row on the card: the row element and its reading.
struct Row {
    element: Element,
    reading: Value,
}

impl Row {
    fn kind(&self) -> Option<&str> {
        self.reading["type"].as_str()
    }
}

fn list_of(section: Section) -> Result<Element, ToolError> {
    element_named(section.list())?.ok_or_else(|| {
        not_confirmed(
            "offer terms",
            format!("the offer card shows no {}", section.list()),
        )
    })
}

fn rows(section: Section) -> Result<Vec<Row>, ToolError> {
    let list = list_of(section)?;
    let mut rows = Vec::new();
    for element in shown(json!({ "name": ROW, "under": list.path }))? {
        if !named(&element, ROW) {
            continue;
        }
        let texts = texts_under(&element.path)?;
        rows.push(Row {
            reading: parse_row(&texts),
            element,
        });
    }
    Ok(rows)
}

/// The rows of `section` whose type is `kind`.
fn rows_of(section: Section, kind: &str) -> Result<Vec<Row>, ToolError> {
    Ok(rows(section)?
        .into_iter()
        .filter(|row| row.kind().is_some_and(|listed| same_label(listed, kind)))
        .collect())
}

/// The entries of the menu a dropdown just opened, once it shows them.
pub(super) fn menu_entries(step: &str) -> Result<Vec<Element>, ToolError> {
    wait_for(step, "the dropdown opening", || {
        let Some(menu) = element_named(MENU)? else {
            return Ok(None);
        };
        let entries: Vec<Element> = texts_under(&menu.path)?
            .into_iter()
            .filter(|text| named(text, MENU_ENTRY))
            .collect();
        Ok((!entries.is_empty()).then_some(entries))
    })
}

/// Close the dropdown `opener` opened: a second press hides it (`SIDropdown.HideDropdown`).
pub(super) fn close_dropdown(step: &str, opener: &Element) -> Result<(), ToolError> {
    press(opener)?;
    wait_for(step, "the dropdown closing", || {
        let open = match element_named(MENU)? {
            Some(menu) => texts_under(&menu.path)?
                .iter()
                .any(|text| named(text, MENU_ENTRY)),
            None => false,
        };
        Ok((!open).then_some(()))
    })
}

/// Open the dropdown whose shown text is `opener`, read its entries and close it again.
pub(super) fn dropdown_options(step: &str, opener: &Element) -> Result<Vec<String>, ToolError> {
    press(opener)?;
    let entries = menu_entries(step)?;
    let labels = entries.iter().filter_map(plain).collect();
    close_dropdown(step, opener)?;
    Ok(labels)
}

/// The text that opens a section's add dropdown.
/// The text that opens a section's add dropdown, or `None` when the dropdown is disabled: the card
/// shows an offer already sent (its only action is to leave), so no term can be added.
fn add_opener(section: Section) -> Result<Option<Element>, ToolError> {
    let dropdown = element_named(section.add_dropdown())?.ok_or_else(|| {
        not_confirmed(
            "offer terms",
            format!("the offer card shows no {}", section.add_dropdown()),
        )
    })?;
    if !dropdown.enabled {
        return Ok(None);
    }
    texts_under(&dropdown.path)?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(
                "offer terms",
                format!("{} shows no text to press", section.add_dropdown()),
            )
        })
        .map(Some)
}

/// The types each section's add dropdown lists: `{fees: [...], clauses: [...]}`, each empty when
/// the dropdown is disabled.
pub(crate) fn types() -> Result<Value, ToolError> {
    let mut types = serde_json::Map::new();
    for section in Section::ALL {
        let listed = match add_opener(section)? {
            Some(opener) => dropdown_options(section.key(), &opener)?,
            None => Vec::new(),
        };
        types.insert(section.key().into(), json!(listed));
    }
    Ok(Value::Object(types))
}

/// The option dropdowns' shown texts in one row, in screen order.
fn option_openers(row: &Element) -> Result<Vec<Element>, ToolError> {
    Ok(texts_under(&row.path)?
        .into_iter()
        .filter(|text| {
            named(text, OPTION_TEXT) && OPTION_FRAMES.iter().any(|frame| text.under(frame))
        })
        .collect())
}

/// Every row of both sections, each with the options of its dropdowns:
/// `{fees: [{type, chosen, options, amount}], clauses: [...]}`.
pub(crate) fn read_all() -> Result<Value, ToolError> {
    let mut sections = serde_json::Map::new();
    for section in Section::ALL {
        let mut read = Vec::new();
        for row in rows(section)? {
            let mut reading = row.reading.clone();
            let mut options = Vec::new();
            for opener in option_openers(&row.element)? {
                options.push(dropdown_options(section.key(), &opener)?);
            }
            reading["options"] = json!(options);
            read.push(reading);
        }
        sections.insert(section.key().into(), json!(read));
    }
    Ok(Value::Object(sections))
}

/// Whether the card can be edited, from [`types`]: an enabled add dropdown always lists types, so
/// both lists empty means both dropdowns are disabled.
pub(crate) fn editable(types: &Value) -> bool {
    Section::ALL.iter().any(|section| {
        types[section.key()]
            .as_array()
            .is_some_and(|listed| !listed.is_empty())
    })
}

/// A section whose add dropdown is disabled, as on a card that shows an offer already made.
fn locked(section: Section) -> ToolError {
    ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        format!(
            "the offer card's {} add dropdown is disabled, so no term can be added",
            section.key()
        ),
        "Read the card with submit false: it may show a previous offer, with leaving as its only action; it opened this way after an offer for the player was withdrawn.",
    )
}

/// Check every request against the types the card lists and the rows it holds, before any edit.
pub(crate) fn validate(requests: &[TermRequest], types: &Value) -> Result<(), ToolError> {
    for request in requests {
        let key = request.section.key();
        let listed: Vec<String> = types[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|kind| kind.as_str().map(str::to_string))
            .collect();
        if listed.is_empty() {
            return Err(locked(request.section));
        }
        if type_position(&listed, &request.kind).is_none() {
            return Err(ToolError::invalid(
                format!("the card lists no {key} type {:?}", request.kind),
                format!(
                    "Pass type exactly as one of {}, listed in details.",
                    request.section.types_key()
                ),
            )
            .with_details(json!({ "types": listed })));
        }
        let held = rows_of(request.section, &request.kind)?.len();
        if held > 1 {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "the card already holds {held} {key} rows of type {:?}; which one to set is ambiguous",
                    request.kind
                ),
                "Leave this type out, or remove the extra rows on the card first.",
            ));
        }
    }
    Ok(())
}

/// The row of `kind`, when the card shows exactly one.
fn one_row(section: Section, kind: &str) -> Result<Option<Row>, ToolError> {
    let mut found = rows_of(section, kind)?;
    Ok((found.len() == 1).then(|| found.remove(0)))
}

/// The one row of `kind` once the card shows it.
fn wait_for_row(section: Section, kind: &str) -> Result<Row, ToolError> {
    wait_tries(section.key(), "the row showing", READ_BACK_TRIES, || {
        one_row(section, kind)
    })
}

/// Add or update the row a request names, then read it back. Returns `{type, added, chosen,
/// amount, options}` as the card then shows it.
pub(crate) fn apply(request: &TermRequest) -> Result<Value, ToolError> {
    let section = request.section;
    let key = section.key();
    let existing = rows_of(section, &request.kind)?;
    let added = existing.is_empty();
    if added {
        let opener = add_opener(section)?.ok_or_else(|| locked(section))?;
        press(&opener)?;
        let entries = menu_entries(key)?;
        let labels: Vec<String> = entries.iter().filter_map(plain).collect();
        let Some(at) = type_position(&labels, &request.kind) else {
            close_dropdown(key, &opener)?;
            return Err(invalid_choice(key, &request.kind, &labels));
        };
        press(&entries[at])?;
    }
    let mut row = wait_for_row(section, &request.kind).map_err(|error| {
        error.next(format!(
            "The {key} type {:?} did not show as one row: it may open its own screen, which this tool does not drive.",
            request.kind
        ))
    })?;
    if let Some(euros) = request.amount {
        // The field draws hidden behind its preview, so it is found without the shown filter.
        let field = find(json!({ "type": MONEY_FIELD, "under": row.element.path }))?
            .into_iter()
            .next()
            .ok_or_else(|| {
                ToolError::invalid(
                    format!("the {key} row {:?} takes no amount", request.kind),
                    "Leave amount out for this type.",
                )
            })?;
        bridge::ui_set_value(&field.path, json!(euros))?;
        row = wait_tries(
            key,
            "the amount showing on the row",
            READ_BACK_TRIES,
            || {
                Ok(one_row(section, &request.kind)?.filter(|row| {
                    row.reading["amount"]["euros"]
                        .as_i64()
                        .is_some_and(|shown| close_to(shown, euros))
                }))
            },
        )?;
    }
    for (n, wanted) in request.options.iter().enumerate() {
        let Some(wanted) = *wanted else { continue };
        let openers = option_openers(&row.element)?;
        let opener = openers.get(n).ok_or_else(|| {
            ToolError::invalid(
                format!(
                    "the {key} row {:?} has {} option dropdowns, not {}",
                    request.kind,
                    openers.len(),
                    n + 1
                ),
                "Pass one option per dropdown the row shows.",
            )
        })?;
        press(opener)?;
        let entries = menu_entries(key)?;
        let labels: Vec<String> = entries.iter().filter_map(plain).collect();
        let Some(entry) = entries.get(wanted) else {
            close_dropdown(key, opener)?;
            return Err(ToolError::invalid(
                format!(
                    "the {key} row {:?} offers {} options, so index {wanted} is out of range",
                    request.kind,
                    labels.len()
                ),
                "Pass the index of one of the options listed in details.",
            )
            .with_details(json!({ "options": labels })));
        };
        let label = plain(entry).unwrap_or_default();
        press(entry)?;
        row = wait_tries(
            key,
            "the chosen option showing on the row",
            READ_BACK_TRIES,
            || {
                Ok(one_row(section, &request.kind)?
                    .filter(|row| row.reading["chosen"][n].as_str() == Some(label.as_str())))
            },
        )?;
    }
    let mut reading = row.reading.clone();
    reading["added"] = json!(added);
    Ok(reading)
}

/// What the card's terms read as: every text in the terms block, and whether Undo is enabled.
/// Two snapshots are equal when the card holds the same terms.
pub(crate) fn snapshot() -> Result<Value, ToolError> {
    let frame = element_named(TERMS_FRAME)?
        .ok_or_else(|| not_confirmed("offer terms", "the offer card shows no terms block"))?;
    let texts: Vec<String> = texts_under(&frame.path)?.iter().filter_map(plain).collect();
    Ok(json!({ "texts": texts, "undo": undo_enabled()? }))
}

fn undo_switch() -> Result<Element, ToolError> {
    element_named(UNDO_SWITCH)?
        .ok_or_else(|| not_confirmed("offer terms", "the offer card shows no Undo button"))
}

fn undo_enabled() -> Result<bool, ToolError> {
    Ok(undo_switch()?.enabled)
}

/// Undo the card's edits, one press at a time, until its terms read as `before`. Fails when the
/// Undo button runs out first, leaving the card as it then is.
pub(crate) fn restore(before: &Value) -> Result<u32, ToolError> {
    let mut presses = 0;
    loop {
        let now = snapshot()?;
        if now["texts"] == before["texts"] {
            return Ok(presses);
        }
        let switch = undo_switch()?;
        if !switch.enabled || presses >= UNWIND_TRIES {
            return Err(ToolError::new(
                Code::NotConfirmed,
                Backend::GameBridge,
                "the offer card's terms could not be undone to what they were",
                "The card still holds edited terms, which its next submit would send: open it (game_transfer_offer with submit false) and check its terms before sending.",
            )
            .with_details(json!({ "before": before["texts"], "now": now["texts"], "undone": presses })));
        }
        let button = find(json!({ "name": UNDO_BUTTON, "under": switch.path }))?
            .into_iter()
            .next()
            .ok_or_else(|| not_confirmed("offer terms", "the Undo switch holds no button"))?;
        press(&button)?;
        presses += 1;
        pause();
    }
}
