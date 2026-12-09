//! The decoded contract types: registration, clauses, terms, loans and the contract itself.

use crate::info::Date;
use crate::json::{self, JsonObject, push_json_string};

/// One entry in a player's registration chain, in file order.
#[derive(Debug, Clone)]
pub struct Registration {
    pub club_uid: Option<u32>,
    pub club_name: Option<String>,
    pub team_id: u32,
    pub wage: u32,
    pub start: Option<Date>,
    pub end: Option<Date>,
    pub has_terms: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Clause {
    pub code: u16,
    pub parameter: Option<u16>,
    pub value: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Terms {
    pub squad_status: u8,
    pub kind: Option<u8>,
    pub event_count: u32,
    pub clauses: Vec<Clause>,
    pub(crate) money: Option<[u32; 3]>,
    pub(crate) e2: u16,
    pub(crate) e8: u32,
    pub(crate) e12: u32,
    pub(crate) e16: u32,
    pub(crate) e20: u32,
    pub(crate) e24: u32,
    pub(crate) e37: u8,
    pub(crate) e38: u8,
    pub(crate) e39: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum EndSource {
    Contract,
    PlayerRecord,
    #[default]
    None,
}

#[derive(Debug, Clone, Default)]
pub struct Loan {
    pub on_loan: Option<bool>,
    pub parent_club_uid: Option<u32>,
    pub parent_club_name: Option<String>,
    pub start: Option<Date>,
    pub end: Option<Date>,
}

/// A player's contract at the save date, including registrations that start in the future.
#[derive(Debug, Clone)]
pub struct Contract {
    pub player_uid: u32,
    pub player_name: Option<String>,
    pub start: Option<Date>,
    pub end: Option<Date>,
    pub end_source: EndSource,
    pub terms: Option<Terms>,
    pub loan: Loan,
    pub chain: Vec<Registration>,
    pub(super) selected_index: Option<usize>,
}

impl Contract {
    pub fn selected_registration(&self) -> Option<&Registration> {
        self.selected_index.and_then(|index| self.chain.get(index))
    }

    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(768);
        Self::write_optional_json(&mut out, Some(self));
        out
    }

    /// The player export expands a missing contract into a record with null fields.
    pub(crate) fn write_optional_json(out: &mut String, contract: Option<&Self>) {
        json::object(out, |out| {
            let selected = contract.and_then(Self::selected_registration);
            let terms = contract.and_then(|contract| contract.terms.as_ref());
            out.optional_number(
                "player_uid",
                contract.map(|contract| u64::from(contract.player_uid)),
            );
            out.optional_text(
                "player_name",
                contract.and_then(|contract| contract.player_name.as_deref()),
            );
            out.optional_number("club_uid", selected.and_then(|r| r.club_uid).map(u64::from));
            out.optional_text("club_name", selected.and_then(|r| r.club_name.as_deref()));
            out.optional_number("team_id", selected.map(|r| u64::from(r.team_id)));
            out.optional_number("wage", selected.map(|r| u64::from(r.wage)));
            out.optional_date("start", contract.and_then(|contract| contract.start));
            out.optional_date("end", contract.and_then(|contract| contract.end));
            out.optional_text(
                "end_source",
                contract.map(|contract| match contract.end_source {
                    EndSource::Contract => "contract",
                    EndSource::PlayerRecord => "player_record",
                    EndSource::None => "none",
                }),
            );
            let status = terms.map(|terms| terms.squad_status);
            let kind = terms.and_then(|terms| terms.kind);
            out.optional_text("squad_status", status.map(squad_status));
            out.optional_number("squad_status_code", status.map(u64::from));
            out.optional_text("kind", kind.map(contract_type));
            out.optional_number("kind_code", kind.map(u64::from));

            if let Some(contract) = contract {
                let clauses = terms.map_or(&[][..], |terms| terms.clauses.as_slice());
                out.array("clauses", clauses, Clause::write_json);
                contract.loan.write_fields(out);
                out.optional_number(
                    "event_count",
                    terms.map(|terms| u64::from(terms.event_count)),
                );
                contract.write_chain(out);
            } else {
                out.null("clauses");
                Loan::default().write_fields(out);
                out.null("event_count");
                for key in [
                    "chain",
                    "chain_club_uids",
                    "chain_club_names",
                    "chain_club_uids_with_terms",
                    "chain_club_names_with_terms",
                ] {
                    out.null(key);
                }
            }
            out.object("unknown", |out| write_unknown(out, terms));
        });
    }

    fn write_chain(&self, out: &mut JsonObject<'_>) {
        out.array("chain", &self.chain, Registration::write_json);
        out.array("chain_club_uids", &self.chain, |out, row| {
            write_uid(out, row.club_uid)
        });
        out.array("chain_club_names", &self.chain, |out, row| {
            write_name(out, row.club_name.as_deref())
        });
        let with_terms = || {
            self.chain
                .iter()
                .filter(|row| row.has_terms && row.club_uid.is_some())
        };
        out.array("chain_club_uids_with_terms", with_terms(), |out, row| {
            write_uid(out, row.club_uid)
        });
        out.array("chain_club_names_with_terms", with_terms(), |out, row| {
            write_name(out, row.club_name.as_deref())
        });
    }
}

impl Loan {
    pub(crate) fn write_fields(&self, out: &mut JsonObject<'_>) {
        out.optional_boolean("on_loan", self.on_loan);
        out.optional_number("loan_parent_club_uid", self.parent_club_uid.map(u64::from));
        out.optional_text("loan_parent_club_name", self.parent_club_name.as_deref());
        out.optional_date("loan_start", self.start);
        out.optional_date("loan_end", self.end);
    }
}

fn write_unknown(out: &mut JsonObject<'_>, terms: Option<&Terms>) {
    let money = terms.and_then(|terms| terms.money);
    for (index, key) in ["money_a", "money_b", "money_c"].into_iter().enumerate() {
        out.optional_number(key, money.map(|values| u64::from(values[index])));
    }
    let fields = terms.map(|terms| {
        [
            u32::from(terms.e2),
            terms.e8,
            terms.e12,
            terms.e16,
            terms.e20,
            terms.e24,
            u32::from(terms.e37),
            u32::from(terms.e38),
            u32::from(terms.e39),
        ]
    });
    for (index, key) in ["e2", "e8", "e12", "e16", "e20", "e24", "e37", "e38", "e39"]
        .into_iter()
        .enumerate()
    {
        out.optional_number(key, fields.map(|values| u64::from(values[index])));
    }
}

impl Registration {
    fn write_json(out: &mut String, row: &Self) {
        json::object(out, |out| {
            out.optional_number("club_uid", row.club_uid.map(u64::from));
            out.optional_text("club_name", row.club_name.as_deref());
            out.number("team_id", u64::from(row.team_id));
            out.number("wage", u64::from(row.wage));
            out.optional_date("start", row.start);
            out.optional_date("end", row.end);
            out.boolean("has_terms", row.has_terms);
        });
    }
}

impl Clause {
    fn write_json(out: &mut String, clause: &Self) {
        json::object(out, |out| {
            out.text("kind", clause_kind(clause.code));
            out.number("kind_code", u64::from(clause.code));
            out.optional_number("parameter", clause.parameter.map(u64::from));
            out.optional_number("value", clause.value.map(u64::from));
        });
    }
}

fn write_uid(out: &mut String, uid: Option<u32>) {
    match uid {
        Some(uid) => out.push_str(&uid.to_string()),
        None => out.push_str("null"),
    }
}

fn write_name(out: &mut String, name: Option<&str>) {
    match name {
        Some(name) => push_json_string(out, name),
        None => out.push_str("null"),
    }
}

pub(crate) fn squad_status(code: u8) -> &'static str {
    match code {
        1 => "star_player",
        2 => "important_player",
        3 => "regular_starter",
        4 => "squad_player",
        5 => "impact_sub",
        7 => "fringe_player",
        9 => "emergency_backup",
        10 => "breakthrough_prospect",
        11 => "future_prospect",
        13 => "youngster",
        14 => "b_team_regular",
        15 => "first_choice_goalkeeper",
        16 => "cup_goalkeeper",
        17 => "domestic_cup_goalkeeper",
        18 => "continental_cup_goalkeeper",
        20 => "backup",
        21 => "goalkeeper_emergency_backup",
        22 => "surplus_to_requirements",
        _ => "unknown",
    }
}

/// The raw squad status byte for a canonical name (e.g. `"star_player"` -> `Some(1)`).
pub fn squad_status_code(name: &str) -> Option<u8> {
    match name.trim().to_ascii_lowercase().as_str() {
        "star_player" => Some(1),
        "important_player" => Some(2),
        "regular_starter" => Some(3),
        "squad_player" => Some(4),
        "impact_sub" => Some(5),
        "fringe_player" => Some(7),
        "emergency_backup" => Some(9),
        "breakthrough_prospect" => Some(10),
        "future_prospect" => Some(11),
        "youngster" => Some(13),
        "b_team_regular" => Some(14),
        "first_choice_goalkeeper" => Some(15),
        "cup_goalkeeper" => Some(16),
        "domestic_cup_goalkeeper" => Some(17),
        "continental_cup_goalkeeper" => Some(18),
        "backup" => Some(20),
        "goalkeeper_emergency_backup" => Some(21),
        "surplus_to_requirements" => Some(22),
        _ => None,
    }
}

fn contract_type(code: u8) -> &'static str {
    match code {
        1 => "full_time",
        3 => "youth",
        _ => "unknown",
    }
}

fn clause_kind(code: u16) -> &'static str {
    match code {
        0x00 => "minimum_fee_release",
        0x01 => "relegation_release",
        0x02 => "non_promotion_release",
        0x0f => "top_division_relegation_salary_drop",
        0x10 => "minimum_fee_release_foreign",
        0x11 => "minimum_fee_release_domestic_higher_division",
        0x12 => "minimum_fee_release_domestic",
        0x16 => "optional_extension_by_club",
        0x20 => "appearance_fee",
        0x22 => "shutout_bonus",
        0x25 => "international_cap_bonus",
        0x26 => "unused_substitute_fee",
        0x29 => "seasonal_landmark_combined_goals_and_assists",
        _ => "unknown",
    }
}
