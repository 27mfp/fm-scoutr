//! JSON-line export of the staff list and of one staff member.

use crate::info::Date;
use crate::json::{self, push_json_string};

use super::{ATTRIBUTE_NAMES, PREFERENCE_NAMES, Staff, StaffList, UNKNOWN_KEYS};

impl StaffList {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `StaffList`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(64 + self.staff_uids.len() * 32);
        json::object(&mut out, |out| {
            out.number("club_uid", u64::from(self.club_uid));
            out.text("club_name", &self.club_name);
            out.number("list_index", u64::from(self.list_index));
            out.array("staff_uids", &self.staff_uids, |out, uid| {
                out.push_str(&uid.to_string());
            });
            out.array("staff_names", &self.staff_names, |out, name| match name {
                Some(name) => push_json_string(out, name),
                None => out.push_str("null"),
            });
        });
        out
    }
}

/// The label `fmsave`'s `StaffJob` gives a stored code: its member name, lowercased.
pub(super) fn job_label(code: u8) -> &'static str {
    match code {
        2 => "coach",
        4 => "chairperson",
        6 => "director",
        8 => "managing_director",
        10 => "director_of_football",
        12 => "physio",
        14 => "scout",
        16 => "manager",
        20 => "assistant_manager",
        34 => "goalkeeping_coach",
        38 => "chief_doctor",
        40 => "head_of_sports_science",
        48 => "sports_scientist",
        50 => "head_physio",
        60 => "performance_analyst",
        64 => "head_of_youth_development",
        88 => "technical_director",
        _ => "unknown",
    }
}

impl Staff {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `Staff`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(1024);
        out.push('{');
        push_u32_field(&mut out, "uid", self.uid);
        push_option_u32_field(&mut out, "unique_id", self.unique_id);
        push_bool_field(&mut out, "is_human_manager", self.is_human_manager);
        push_option_string_field(&mut out, "name", &self.name);
        push_option_string_field(&mut out, "first_name", &self.first_name);
        push_option_string_field(&mut out, "last_name", &self.last_name);
        push_option_string_field(&mut out, "common_name", &self.common_name);
        push_option_string_field(&mut out, "full_name", &self.full_name);
        push_option_string_field(&mut out, "legal_name", &self.legal_name);
        push_option_date_field(&mut out, "birth_date", self.birth_date);
        push_option_u32_field(&mut out, "age", self.age);
        push_option_u32_field(&mut out, "nation_id", self.nation_id);
        push_u32_field(&mut out, "club_uid", self.club_uid);
        push_string_field(&mut out, "club_name", &self.club_name);
        push_option_u32_field(&mut out, "team_id", self.team_id);
        push_option_u32_field(&mut out, "team_slot", self.team_slot);
        // A coded value exports as its label and the raw code beside it, both or neither.
        out.push_str("\"job\":");
        match self.job_code {
            Some(code) => push_json_string(&mut out, job_label(code)),
            None => out.push_str("null"),
        }
        out.push(',');
        push_option_u32_field(&mut out, "job_code", self.job_code.map(u32::from));
        push_option_u32_field(&mut out, "listed_club_uid", self.listed_club_uid);
        push_option_string_field(&mut out, "listed_club_name", &self.listed_club_name);
        push_bool_field(&mut out, "in_club_lists", self.in_club_lists);
        out.push_str("\"list_indexes\":[");
        for (index, list_number) in self.list_indexes.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&list_number.to_string());
        }
        out.push_str("],");
        push_bool_field(&mut out, "has_contract", self.has_contract);
        push_option_u32_field(&mut out, "wage", self.wage);
        push_option_date_field(&mut out, "contract_start", self.contract_start);
        push_option_date_field(&mut out, "contract_end", self.contract_end);
        out.push_str("\"ability\":{");
        match self.ability {
            Some(ability) => {
                push_u32_field(&mut out, "current", ability.current);
                push_option_u32_field(&mut out, "potential", ability.potential);
                push_option_i32_field(
                    &mut out,
                    "potential_range_code",
                    ability.potential_range_code,
                );
            }
            None => {
                push_option_u32_field(&mut out, "current", None);
                push_option_u32_field(&mut out, "potential", None);
                push_option_i32_field(&mut out, "potential_range_code", None);
            }
        }
        trim_trailing_comma(&mut out);
        out.push_str("},");
        out.push_str("\"personality\":{");
        const PERSONALITY_NAMES: [&str; 8] = [
            "adaptability",
            "ambition",
            "loyalty",
            "pressure",
            "professionalism",
            "sportsmanship",
            "temperament",
            "controversy",
        ];
        for (index, name) in PERSONALITY_NAMES.into_iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":");
            match &self.personality {
                Some(personality) => out.push_str(&(personality.values[index] as u32).to_string()),
                None => out.push_str("null"),
            }
        }
        out.push_str("},");
        out.push_str("\"attributes\":{");
        for (index, name) in ["adaptability"]
            .into_iter()
            .chain(ATTRIBUTE_NAMES)
            .enumerate()
        {
            if index > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":");
            let value = self
                .attributes
                .as_ref()
                .and_then(|attributes| {
                    attributes
                        .iter()
                        .find(|(attribute_name, _)| *attribute_name == name)
                        .and_then(|(_, value)| *value)
                })
                .map(u32::from);
            match value {
                Some(value) => out.push_str(&value.to_string()),
                None => out.push_str("null"),
            }
        }
        out.push_str("},");
        out.push_str("\"preferences\":{");
        match &self.preferences {
            Some(preferences) => {
                for (index, (name, value)) in preferences.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(name);
                    out.push_str("\":");
                    out.push_str(&value.to_string());
                }
            }
            // A missing group keeps every key, all null, the way the reference exports it.
            None => {
                for (index, name) in PREFERENCE_NAMES.into_iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(name);
                    out.push_str("\":null");
                }
            }
        }
        trim_trailing_comma(&mut out);
        out.push_str("},");
        out.push_str("\"unknown\":{");
        for (index, name) in UNKNOWN_KEYS.into_iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":");
            match self.unknown.get(index).copied().flatten() {
                Some(value) => out.push_str(&value.to_string()),
                None => out.push_str("null"),
            }
        }
        out.push_str("}}");
        out
    }
}

/// The named preferences, in the order `StaffPreferences` declares them; a row whose ability
/// Remove the separator a field push leaves behind, before closing a group or the object.
fn trim_trailing_comma(out: &mut String) {
    if out.ends_with(',') {
        out.pop();
    }
}

fn push_u32_field(out: &mut String, name: &str, value: u32) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    out.push_str(&value.to_string());
    out.push(',');
}

fn push_option_u32_field(out: &mut String, name: &str, value: Option<u32>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&value.to_string()),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_option_i32_field(out: &mut String, name: &str, value: Option<i32>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&value.to_string()),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_option_string_field(out: &mut String, name: &str, value: &Option<String>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(value) => push_json_string(out, value),
        None => out.push_str("null"),
    }
    out.push(',');
}

fn push_string_field(out: &mut String, name: &str, value: &str) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    push_json_string(out, value);
    out.push(',');
}

fn push_bool_field(out: &mut String, name: &str, value: bool) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    out.push_str(if value { "true" } else { "false" });
    out.push(',');
}

fn push_option_date_field(out: &mut String, name: &str, value: Option<Date>) {
    out.push('"');
    out.push_str(name);
    out.push_str("\":");
    match value {
        Some(date) => push_json_string(out, &date.to_string()),
        None => out.push_str("null"),
    }
    out.push(',');
}
