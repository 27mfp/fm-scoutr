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
//!
//! A loan offer ("Proposta de empréstimo") shows the same rows in other places, all under
//! `loan-offer-scroll` (seen live 2026-12-04): the **loan terms** first (monthly fees for a
//! player used and not used, the wage share for each and the duration), which are only updated;
//! then **loan clauses** ("Cláusulas de Empréstimo", `loan-clauses-template`: agreed playing time,
//! preferred positions and roles, plus what its add dropdown offers) and **loan options**
//! ("Opções de empréstimo", `loan-options-template`: cup games, recall, no early termination…),
//! each with its own add dropdown under `Frame_AddDropdown`. An option row is removed with the
//! button on its row. Undo takes back each of these edits, the press on the loan button included.

use serde_json::{Value, json};

use super::*;

/// The sections of add-on terms: a transfer's fees and clauses, a loan's terms, clauses and
/// options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Fees,
    Clauses,
    LoanTerms,
    LoanClauses,
    LoanOptions,
}

impl Section {
    pub(crate) const TRANSFER: [Section; 2] = [Section::Fees, Section::Clauses];
    pub(crate) const LOAN: [Section; 3] = [
        Section::LoanTerms,
        Section::LoanClauses,
        Section::LoanOptions,
    ];

    /// The argument and reply key.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Section::Fees => "fees",
            Section::Clauses | Section::LoanClauses => "clauses",
            Section::LoanTerms => "loan_terms",
            Section::LoanOptions => "loan_options",
        }
    }

    /// The reply key that lists the types the section's add dropdown offers; the loan terms have
    /// no add dropdown, and their rows are named in `loan_terms`.
    pub(crate) fn types_key(self) -> &'static str {
        match self {
            Section::Fees => "fee_types",
            Section::Clauses | Section::LoanClauses => "clause_types",
            Section::LoanTerms => "loan_terms",
            Section::LoanOptions => "option_types",
        }
    }

    fn loan(self) -> bool {
        matches!(
            self,
            Section::LoanTerms | Section::LoanClauses | Section::LoanOptions
        )
    }

    /// The element that holds the section's rows.
    fn container(self) -> &'static str {
        match self {
            Section::Fees => "fees-list",
            Section::Clauses => "clauses-list",
            Section::LoanTerms => LOAN_FRAME,
            Section::LoanClauses => LOAN_CLAUSES,
            Section::LoanOptions => LOAN_OPTIONS,
        }
    }
}

/// The loan offer's scroll view, which holds every loan row.
pub(crate) const LOAN_FRAME: &str = "loan-offer-scroll";
const LOAN_CLAUSES: &str = "loan-clauses-template";
const LOAN_OPTIONS: &str = "loan-options-template";
/// The frame of a loan section's add dropdown.
const LOAN_ADD_FRAME: &str = "Frame_AddDropdown";
/// A row's remove button.
const REMOVE_BUTTON: &str = "buttons-controls-pc-default";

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
    /// Remove the row (a loan clause or option) instead of adding or setting it.
    pub(crate) remove: bool,
}

fn same_label(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The arguments of `sections` (`fees` and `clauses` on a transfer, `loan_terms`, `clauses` and
/// `loan_options` on a loan): `[{type, amount?, option?, options?, remove?}]`, `remove` on a loan's
/// clauses and options only. A type may appear once per section, since a row is found again by its
/// type.
pub(crate) fn parse_requests(
    arguments: &Value,
    sections: &[Section],
) -> Result<Vec<TermRequest>, ToolError> {
    let mut requests = Vec::new();
    for &section in sections {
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
            let remove = match item.get("remove").filter(|value| !value.is_null()) {
                None => false,
                Some(remove) => remove.as_bool().ok_or_else(|| {
                    ToolError::invalid(
                        format!("{key} {kind:?}: remove must be true or false"),
                        "Pass remove true to drop the row.",
                    )
                })?,
            };
            if remove && !matches!(section, Section::LoanClauses | Section::LoanOptions) {
                return Err(ToolError::invalid(
                    format!("{key} {kind:?}: only a loan's clauses and options are removed"),
                    "Leave remove out; on a transfer, Undo is the way back.",
                ));
            }
            if remove && (amount.is_some() || !options.is_empty()) {
                return Err(ToolError::invalid(
                    format!("{key} {kind:?}: remove excludes amount and options"),
                    "Pass remove alone to drop the row.",
                ));
            }
            requests.push(TermRequest {
                section,
                kind,
                amount,
                options,
                remove,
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
    element_named(section.container())?.ok_or_else(|| {
        not_confirmed(
            "offer terms",
            format!("the offer card shows no {}", section.container()),
        )
    })
}

fn rows(section: Section) -> Result<Vec<Row>, ToolError> {
    let list = list_of(section)?;
    // The loan terms are the loan rows outside the clause and option sections.
    let elsewhere: Vec<Element> = if section == Section::LoanTerms {
        [LOAN_CLAUSES, LOAN_OPTIONS]
            .into_iter()
            .map(element_named)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect()
    } else {
        Vec::new()
    };
    let mut rows = Vec::new();
    for element in shown(json!({ "name": ROW, "under": list.path }))? {
        if !named(&element, ROW) || elsewhere.iter().any(|other| other.contains(&element)) {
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

/// The labels a dropdown lists, each with whether it can be chosen.
fn dropdown_entries(step: &str, opener: &Element) -> Result<Vec<(String, bool)>, ToolError> {
    press(opener)?;
    let entries = menu_entries(step)?;
    let listed = entries
        .iter()
        .filter_map(|entry| plain(entry).map(|label| (label, entry.enabled)))
        .collect();
    close_dropdown(step, opener)?;
    Ok(listed)
}

/// A section's add dropdown: by name on a transfer, the one in its `Frame_AddDropdown` on a loan;
/// the loan terms have none.
fn add_dropdown(section: Section) -> Result<Option<Element>, ToolError> {
    let name = match section {
        Section::Fees => "fees-add-dropdown",
        Section::Clauses => "clauses-add-dropdown",
        Section::LoanTerms => return Ok(None),
        Section::LoanClauses | Section::LoanOptions => {
            let list = list_of(section)?;
            let Some(frame) = find(json!({ "name": LOAN_ADD_FRAME, "under": list.path }))?
                .into_iter()
                .next()
            else {
                return Ok(None);
            };
            return Ok(find(json!({ "type": "SIDropdown", "under": frame.path }))?
                .into_iter()
                .next());
        }
    };
    element_named(name)?
        .ok_or_else(|| not_confirmed("offer terms", format!("the offer card shows no {name}")))
        .map(Some)
}

/// The text that opens a section's add dropdown, or `None` when the dropdown is disabled: the card
/// shows an offer already sent (its only action is to leave), so no term can be added.
fn add_opener(section: Section) -> Result<Option<Element>, ToolError> {
    let Some(dropdown) = add_dropdown(section)? else {
        return Ok(None);
    };
    if !dropdown.enabled {
        return Ok(None);
    }
    texts_under(&dropdown.path)?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("offer terms", "the add dropdown shows no text to press"))
        .map(Some)
}

/// The types each section's add dropdown lists, keyed by [`Section::key`], each empty when the
/// dropdown is disabled. A loan's menus grey out the types already on the card and those the deal
/// does not allow, so for a loan only the types that can be added are listed.
pub(crate) fn types(sections: &[Section]) -> Result<Value, ToolError> {
    let mut types = serde_json::Map::new();
    for &section in sections {
        if section == Section::LoanTerms {
            continue;
        }
        let listed: Vec<String> = match add_opener(section)? {
            Some(opener) => dropdown_entries(section.key(), &opener)?
                .into_iter()
                .filter(|(_, enabled)| *enabled || !section.loan())
                .map(|(label, _)| label)
                .collect(),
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

/// Every row of `sections`, each with the options of its dropdowns:
/// `{fees: [{type, chosen, options, amount}], clauses: [...]}`. A loan row also says whether it is
/// enabled; a disabled one (a role before its position is chosen) lists no options.
pub(crate) fn read_all(sections: &[Section]) -> Result<Value, ToolError> {
    let mut read_sections = serde_json::Map::new();
    for &section in sections {
        let mut read = Vec::new();
        for row in rows(section)? {
            let mut reading = row.reading.clone();
            let mut options = Vec::new();
            if row.element.enabled {
                for opener in option_openers(&row.element)? {
                    options.push(dropdown_options(section.key(), &opener)?);
                }
            }
            reading["options"] = json!(options);
            if section.loan() {
                reading["enabled"] = json!(row.element.enabled);
            }
            read.push(reading);
        }
        read_sections.insert(section.key().into(), json!(read));
    }
    Ok(Value::Object(read_sections))
}

/// Whether the card can be edited, from [`types`]: an enabled add dropdown always lists types, so
/// both lists empty means both dropdowns are disabled.
pub(crate) fn editable(types: &Value) -> bool {
    Section::TRANSFER.iter().any(|section| {
        types[section.key()]
            .as_array()
            .is_some_and(|listed| !listed.is_empty())
    })
}

/// Whether a loan card can be edited: after an offer for the player was withdrawn it opened with
/// every loan term disabled and its add menus empty (seen 2026-12-04).
pub(crate) fn loan_editable() -> Result<bool, ToolError> {
    Ok(rows(Section::LoanTerms)?
        .iter()
        .any(|row| row.element.enabled))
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
        if request.section.loan() {
            validate_loan(request, types)?;
            continue;
        }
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

/// A loan request: a loan term must be on the card, a removal needs its row, and an added type must
/// be one the add dropdown can still add.
fn validate_loan(request: &TermRequest, types: &Value) -> Result<(), ToolError> {
    let section = request.section;
    let key = section.key();
    let held = rows(section)?;
    let labels: Vec<String> = held
        .iter()
        .filter_map(|row| row.kind().map(str::to_string))
        .collect();
    let count = labels
        .iter()
        .filter(|label| same_label(label, &request.kind))
        .count();
    if count > 1 {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the card already holds {count} {key} rows of type {:?}; which one to set is ambiguous",
                request.kind
            ),
            "Leave this type out.",
        ));
    }
    if count == 1 {
        return Ok(());
    }
    if section == Section::LoanTerms || request.remove {
        return Err(ToolError::invalid(
            format!("the loan card shows no {key} row {:?}", request.kind),
            "Pass type exactly as one of the rows listed in details (read them with submit false).",
        )
        .with_details(json!({ "rows": labels })));
    }
    let listed: Vec<String> = types[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|kind| kind.as_str().map(str::to_string))
        .collect();
    if type_position(&listed, &request.kind).is_none() {
        return Err(ToolError::invalid(
            format!(
                "the loan card neither shows nor can add a {key} row {:?}",
                request.kind
            ),
            format!(
                "Pass type as one of the card's rows or of {}, both listed in details; the game greys out types the deal does not allow.",
                section.types_key()
            ),
        )
        .with_details(json!({ "rows": labels, "types": listed })));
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
    if request.remove {
        return remove(request);
    }
    let existing = rows_of(section, &request.kind)?;
    let added = existing.is_empty();
    let mut opened = None;
    if added {
        let opener = add_opener(section)?.ok_or_else(|| locked(section))?;
        press(&opener)?;
        let entries = menu_entries(key)?;
        let labels: Vec<String> = entries.iter().filter_map(plain).collect();
        let Some(at) = type_position(&labels, &request.kind) else {
            close_dropdown(key, &opener)?;
            return Err(invalid_choice(key, &request.kind, &labels));
        };
        if !entries[at].enabled {
            close_dropdown(key, &opener)?;
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "the {key} type {:?} is greyed out in the add menu",
                    request.kind
                ),
                "The game does not allow this type on this deal now; leave it out.",
            ));
        }
        press(&entries[at])?;
        opened = Some(opener);
    }
    let mut row = match wait_for_row(section, &request.kind) {
        Ok(row) => row,
        Err(error) => {
            // A type with a further choice (a loan's competition and award bonuses) opens its
            // submenu and leaves the add menu open, adding nothing.
            let menu_open = match element_named(MENU)? {
                Some(menu) => texts_under(&menu.path)?
                    .iter()
                    .any(|text| named(text, MENU_ENTRY)),
                None => false,
            };
            if let (true, Some(opener)) = (menu_open, &opened) {
                close_dropdown(key, opener)?;
                return Err(ToolError::new(
                    Code::NotConfirmed,
                    Backend::GameBridge,
                    format!("the {key} type {:?} added no row", request.kind),
                    "This type asks a further choice in its menu, which this tool does not drive: leave it out.",
                ));
            }
            return Err(error.next(format!(
                "The {key} type {:?} did not show as one row: it may add its own sections (a loan with an option to buy) or open its own screen, which this tool does not drive.",
                request.kind
            )));
        }
    };
    if !row.element.enabled {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("the {key} row {:?} is disabled on the card", request.kind),
            "Set the row it depends on first, earlier in the same list (a preferred role after its preferred position), or leave it out.",
        ));
    }
    if let Some(euros) = request.amount {
        let before = row.reading["amount"]["euros"].as_i64();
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
                        .is_some_and(|shown| shows_set(shown, euros, before.as_slice()))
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

/// Drop the row a request names with the button on it, and wait until it is gone.
fn remove(request: &TermRequest) -> Result<Value, ToolError> {
    let section = request.section;
    let key = section.key();
    let row = one_row(section, &request.kind)?.ok_or_else(|| {
        not_confirmed(
            key,
            format!("the card shows no one {key} row {:?}", request.kind),
        )
    })?;
    let button = shown(json!({ "name": REMOVE_BUTTON, "under": row.element.path }))?
        .into_iter()
        .find(|button| named(button, REMOVE_BUTTON) && button.enabled)
        .ok_or_else(|| {
            ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("the {key} row {:?} cannot be removed", request.kind),
                "Leave it out of the removals; only rows with a remove button can be dropped.",
            )
        })?;
    press(&button)?;
    wait_tries(key, "the row going", READ_BACK_TRIES, || {
        Ok(rows_of(section, &request.kind)?.is_empty().then_some(()))
    })?;
    Ok(json!({ "type": request.kind, "removed": true }))
}

/// The texts under the element named `frame`, or null when the card does not show it.
fn frame_texts(frame: &str) -> Result<Value, ToolError> {
    Ok(match element_named(frame)? {
        Some(frame) => json!(
            texts_under(&frame.path)?
                .iter()
                .filter_map(plain)
                .collect::<Vec<_>>()
        ),
        None => Value::Null,
    })
}

/// What the card's terms read as: every text in the transfer terms block and in the loan terms
/// (null for the one the card does not show), and whether Undo is enabled. Two snapshots are equal
/// when the card holds the same terms in the same offer type.
pub(crate) fn snapshot() -> Result<Value, ToolError> {
    let texts = json!({
        "transfer": frame_texts(TERMS_FRAME)?,
        "loan": frame_texts(LOAN_FRAME)?,
    });
    if texts["transfer"].is_null() && texts["loan"].is_null() {
        return Err(not_confirmed(
            "offer terms",
            "the offer card shows no terms block",
        ));
    }
    Ok(json!({ "texts": texts, "undo": undo_enabled()? }))
}

fn undo_switch() -> Result<Element, ToolError> {
    element_named(UNDO_SWITCH)?
        .ok_or_else(|| not_confirmed("offer terms", "the offer card shows no Undo button"))
}

fn undo_enabled() -> Result<bool, ToolError> {
    Ok(undo_switch()?.enabled)
}

/// Undo every edit the card holds, its own and any an earlier visit left, one press at a time
/// until its Undo is disabled. Returns the presses.
pub(crate) fn unwind_all() -> Result<u32, ToolError> {
    let mut presses = 0;
    loop {
        let switch = undo_switch()?;
        if !switch.enabled {
            return Ok(presses);
        }
        if presses >= UNWIND_TRIES {
            return Err(not_confirmed(
                "offer terms",
                format!("the offer card's Undo was still enabled after {presses} presses"),
            ));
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
