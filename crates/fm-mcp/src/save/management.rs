//! Save-backed management reads: squad planner, training & mentoring, facilities & affiliates,
//! and club staff by department.
//!
//! Each reader uses a single `ReadSession` per call so shared indexes (`clubs`, `players`,
//! `training_man`) are decoded once even when a tool joins two tables.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use fm_core::ReadSession;
use serde_json::{Value, json};

use crate::reply::ToolError;
use crate::save::club::{belongs_to, club, open};
use crate::save::saves::save_failed;

/// Rows of one table decoded through `session`, or empty when the table yields no rows.
fn session_rows(session: &ReadSession<'_>, name: &str) -> Result<Vec<Value>, ToolError> {
    let read = session.read(name).map_err(save_failed)?;
    Ok(read
        .map(|table| {
            table
                .rows
                .iter()
                .filter_map(|row| serde_json::from_str(row).ok())
                .collect()
        })
        .unwrap_or_default())
}

/// The human manager's squad planner: three seasons of 27 numbered slots, with player names and
/// positions resolved from the save's player table.
pub fn squad_planner_json(path: &Path, season_offset: Option<u32>) -> Result<Value, ToolError> {
    if let Some(offset) = season_offset
        && offset > 2
    {
        return Err(ToolError::invalid(
            format!("season_offset {offset} is out of range"),
            "Pass season_offset as 0 (current season), 1 (next season), or 2 (season after), or omit it for all three.",
        ));
    }

    let save = open(path)?;
    let info = save.info();
    let session = save.session();
    let all_slots = session_rows(&session, "squad-planner")?;

    let filtered: Vec<&Value> = all_slots
        .iter()
        .filter(|row| {
            season_offset.is_none_or(|want| {
                row.get("season_offset").and_then(Value::as_u64) == Some(u64::from(want))
            })
        })
        .collect();

    let has_any_player = filtered.iter().any(|row| {
        row.get("player_uids")
            .and_then(Value::as_array)
            .is_some_and(|uids| uids.iter().any(|uid| uid.as_u64().is_some()))
    });

    // Only decode the full players table when the planner actually references players.
    let player_map: HashMap<u64, Value> = if has_any_player {
        session_rows(&session, "players")?
            .into_iter()
            .filter_map(|player| {
                let uid = player.get("uid").and_then(Value::as_u64)?;
                let summary = json!({
                    "uid": uid,
                    "name": player.get("name"),
                    "age": player.get("age"),
                    "club_name": player.get("club_name"),
                    "positions": player.get("natural_positions"),
                    "current_ability": player.get("ability").and_then(|a| a.get("current")),
                });
                Some((uid, summary))
            })
            .collect()
    } else {
        HashMap::new()
    };

    let mut non_empty_slots = 0usize;
    let slots: Vec<Value> = filtered
        .iter()
        .map(|row| {
            let players: Vec<Value> = row
                .get("player_uids")
                .and_then(Value::as_array)
                .map(|uids| {
                    uids.iter()
                        .map(|uid| match uid.as_u64() {
                            Some(id) => player_map
                                .get(&id)
                                .cloned()
                                .unwrap_or_else(|| json!({"uid": id, "name": null})),
                            None => json!({"uid": null, "name": null}),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !players.is_empty() {
                non_empty_slots += 1;
            }
            json!({
                "season_offset": row.get("season_offset"),
                "slot": row.get("slot"),
                "players": players,
            })
        })
        .collect();

    let note = if all_slots.is_empty() {
        Some(format!(
            "the save returned no squad-planner slots (build {}): either this build has no \
             registered squad-planner layout or the save does not have a single human manager",
            info.build,
        ))
    } else {
        None
    };

    Ok(json!({
        "save": path.display().to_string(),
        "build": info.build,
        "game_date": info.game_date.map(|date| date.to_string()),
        "season_offset": season_offset,
        "slot_count": slots.len(),
        "non_empty_slots": non_empty_slots,
        "slots": slots,
        "note": note,
    }))
}

/// The managed club's training calendars and mentoring groups, read from one walk of `training_man`.
pub fn training_json(path: &Path, team_slot: Option<u32>) -> Result<Value, ToolError> {
    let save = open(path)?;
    let info = save.info();
    let session = save.session();

    let training_rows = session_rows(&session, "training")?;
    let mentoring_rows = session_rows(&session, "mentoring")?;

    let matches_slot = |row: &Value| {
        team_slot.is_none_or(|want| {
            row.get("team_slot").and_then(Value::as_u64) == Some(u64::from(want))
        })
    };

    let teams: Vec<Value> = training_rows
        .iter()
        .filter(|row| matches_slot(row))
        .map(|row| {
            let weeks = row
                .get("weeks")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            json!({
                "team_id": row.get("team_id"),
                "club_uid": row.get("club_uid"),
                "club_name": row.get("club_name"),
                "team_slot": row.get("team_slot"),
                "weeks_count": weeks.len(),
                "weeks": weeks,
                "schedule_library": row.get("schedule_library"),
            })
        })
        .collect();

    let mentoring_groups: Vec<Value> = mentoring_rows
        .iter()
        .filter(|row| matches_slot(row))
        .map(|row| {
            let uids = row
                .get("member_uids")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let names = row
                .get("member_names")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let members: Vec<Value> = uids
                .iter()
                .enumerate()
                .map(|(idx, uid)| {
                    json!({
                        "uid": uid,
                        "name": names.get(idx).cloned().unwrap_or(Value::Null),
                    })
                })
                .collect();
            json!({
                "team_id": row.get("team_id"),
                "club_uid": row.get("club_uid"),
                "club_name": row.get("club_name"),
                "team_slot": row.get("team_slot"),
                "group_number": row.get("group_number"),
                "label": row.get("label"),
                "members": members,
            })
        })
        .collect();

    Ok(json!({
        "save": path.display().to_string(),
        "game_date": info.game_date.map(|date| date.to_string()),
        "team_slot": team_slot,
        "teams_count": teams.len(),
        "teams": teams,
        "mentoring_count": mentoring_groups.len(),
        "mentoring_groups": mentoring_groups,
    }))
}

/// A club's corporate facilities rating and the affiliate groups it belongs to.
pub fn facilities_json(path: &Path, requested: Option<&str>) -> Result<Value, ToolError> {
    let save = open(path)?;
    let info = save.info();
    let (club_name, club_uid) = club(&save, requested)?;
    let session = save.session();

    let facility_rows = session_rows(&session, "facilities")?;
    let facility = facility_rows
        .iter()
        .find(|row| belongs_to(row, "club_name", "club_uid", &club_name, club_uid));

    let affiliate_rows = session_rows(&session, "affiliates")?;
    let affiliate_groups: Vec<Value> = affiliate_rows
        .iter()
        .filter(|row| group_contains_club(row, &club_name, club_uid))
        .map(|row| {
            let uids = row
                .get("club_uids")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let names = row
                .get("club_names")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let clubs: Vec<Value> = uids
                .iter()
                .enumerate()
                .map(|(idx, uid)| {
                    json!({
                        "uid": uid,
                        "name": names.get(idx).cloned().unwrap_or(Value::Null),
                    })
                })
                .collect();
            json!({
                "group_index": row.get("group_index"),
                "clubs": clubs,
            })
        })
        .collect();

    Ok(json!({
        "save": path.display().to_string(),
        "club": club_name,
        "club_uid": club_uid,
        "game_date": info.game_date.map(|date| date.to_string()),
        "corporate_facilities": facility.and_then(|row| row.get("corporate_facilities")).cloned().unwrap_or(Value::Null),
        "corporate_facilities_code": facility.and_then(|row| row.get("corporate_facilities_code")).cloned().unwrap_or(Value::Null),
        "affiliate_groups_count": affiliate_groups.len(),
        "affiliate_groups": affiliate_groups,
        "note": "the save's facilities table stores the corporate facilities rating only; training, youth and stadium facility ratings are not in this table",
    }))
}

fn group_contains_club(row: &Value, name: &str, uid: Option<u32>) -> bool {
    // The group's uids decide alone when it has them: a name is matched by substring, and
    // "Arsenal" is in "Arsenal Tula" too.
    if let Some(uid) = uid
        && let Some(uids) = row
            .get("club_uids")
            .and_then(Value::as_array)
            .filter(|uids| !uids.is_empty())
    {
        return uids
            .iter()
            .any(|entry| entry.as_u64() == Some(u64::from(uid)));
    }
    let needle = name.to_ascii_lowercase();
    row.get("club_names")
        .and_then(Value::as_array)
        .is_some_and(|names| {
            names.iter().any(|entry| {
                entry.as_str().is_some_and(|club_name| {
                    club_name.eq_ignore_ascii_case(name)
                        || club_name.to_ascii_lowercase().contains(&needle)
                })
            })
        })
}

/// Map a decoded `StaffJob` label into its Football Manager department.
pub(crate) fn staff_department(job: Option<&str>) -> &'static str {
    match job {
        Some(
            "manager"
            | "assistant_manager"
            | "coach"
            | "goalkeeping_coach"
            | "head_of_youth_development"
            | "performance_analyst",
        ) => "coaching",
        Some("director_of_football" | "technical_director" | "scout") => "recruitment",
        Some(
            "chief_doctor"
            | "head_physio"
            | "physio"
            | "head_of_sports_science"
            | "sports_scientist",
        ) => "medical",
        Some("chairperson" | "director" | "managing_director") => "board",
        _ => "other",
    }
}

/// The staff employed by one club, grouped by department and optionally filtered to one department.
pub fn staff_list_json(
    path: &Path,
    requested: Option<&str>,
    department: Option<&str>,
    limit: usize,
) -> Result<Value, ToolError> {
    let department_filter = match department.map(str::trim).filter(|d| !d.is_empty()) {
        Some(valid @ ("coaching" | "recruitment" | "medical" | "board" | "other")) => Some(valid),
        Some(other) => {
            return Err(ToolError::invalid(
                format!("unknown staff department {other:?}"),
                "Pass department as coaching, recruitment, medical, board or other, or omit it for all.",
            ));
        }
        None => None,
    };

    let save = open(path)?;
    let info = save.info();
    let (club_name, club_uid) = club(&save, requested)?;
    let session = save.session();
    let all_staff = session_rows(&session, "staff")?;

    let club_staff: Vec<&Value> = all_staff
        .iter()
        .filter(|row| belongs_to(row, "club_name", "club_uid", &club_name, club_uid))
        .collect();

    let mut by_department: BTreeMap<&'static str, usize> = BTreeMap::from([
        ("board", 0),
        ("coaching", 0),
        ("medical", 0),
        ("other", 0),
        ("recruitment", 0),
    ]);

    for row in &club_staff {
        let dept = staff_department(row.get("job").and_then(Value::as_str));
        *by_department.entry(dept).or_insert(0) += 1;
    }

    let mut filtered: Vec<(&Value, &'static str)> = club_staff
        .into_iter()
        .map(|row| {
            let dept = staff_department(row.get("job").and_then(Value::as_str));
            (row, dept)
        })
        .filter(|(_, dept)| department_filter.is_none_or(|want| *dept == want))
        .collect();

    filtered.sort_by(|(a, _), (b, _)| {
        let a_human = a
            .get("is_human_manager")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let b_human = b
            .get("is_human_manager")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let a_ca = a
            .get("ability")
            .and_then(|ab| ab.get("current"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let b_ca = b
            .get("ability")
            .and_then(|ab| ab.get("current"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let a_name = a.get("name").and_then(Value::as_str).unwrap_or("");
        let b_name = b.get("name").and_then(Value::as_str).unwrap_or("");
        b_human
            .cmp(&a_human)
            .then_with(|| b_ca.cmp(&a_ca))
            .then_with(|| a_name.cmp(b_name))
    });

    let total = filtered.len();
    filtered.truncate(limit);

    let staff: Vec<Value> = filtered
        .into_iter()
        .map(|(row, dept)| {
            let attributes = row
                .get("attributes")
                .and_then(Value::as_object)
                .map(|attrs| {
                    attrs
                        .iter()
                        .filter(|(_, value)| !value.is_null())
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect::<serde_json::Map<String, Value>>()
                })
                .unwrap_or_default();
            json!({
                "uid": row.get("uid"),
                "name": row.get("name"),
                "age": row.get("age"),
                "is_human_manager": row.get("is_human_manager"),
                "job": row.get("job"),
                "job_code": row.get("job_code"),
                "department": dept,
                "has_contract": row.get("has_contract"),
                "wage": row.get("wage"),
                "contract_end": row.get("contract_end"),
                "current_ability": row.get("ability").and_then(|a| a.get("current")),
                "potential": row.get("ability").and_then(|a| a.get("potential")),
                "attributes": attributes,
            })
        })
        .collect();

    Ok(json!({
        "save": path.display().to_string(),
        "club": club_name,
        "club_uid": club_uid,
        "game_date": info.game_date.map(|date| date.to_string()),
        "department": department_filter,
        "by_department": by_department,
        "total": total,
        "returned": staff.len(),
        "staff": staff,
    }))
}

/// A club's youth and reserve teams (`team_slot > 0` or affiliate team) plus players loaned out
/// and loaned in, read from the save's `players` table.
pub fn youth_and_loans_json(
    path: &Path,
    requested: Option<&str>,
    limit: usize,
) -> Result<Value, ToolError> {
    let save = open(path)?;
    let info = save.info();
    let (club_name, club_uid) = club(&save, requested)?;
    let session = save.session();
    let players = session_rows(&session, "players")?;

    let mut youth_and_reserves: Vec<Value> = Vec::new();
    let mut loaned_out: Vec<Value> = Vec::new();
    let mut loaned_in: Vec<Value> = Vec::new();

    for row in &players {
        let on_loan = row.get("on_loan").and_then(Value::as_bool).unwrap_or(false);
        let at_club = belongs_to(row, "club_name", "club_uid", &club_name, club_uid);
        let owned_by_club = belongs_to(
            row,
            "loan_parent_club_name",
            "loan_parent_club_uid",
            &club_name,
            club_uid,
        );

        let ca = row
            .get("ability")
            .and_then(|a| a.get("current"))
            .and_then(Value::as_u64);
        let pa = row
            .get("ability")
            .and_then(|a| a.get("potential"))
            .and_then(Value::as_u64);

        if on_loan && owned_by_club && !at_club {
            loaned_out.push(json!({
                "uid": row.get("uid"),
                "name": row.get("name"),
                "age": row.get("age"),
                "positions": row.get("natural_positions"),
                "current_ability": ca,
                "potential": pa,
                "loan_club_uid": row.get("club_uid"),
                "loan_club_name": row.get("club_name"),
                "loan_start": row.get("loan_start"),
                "loan_end": row.get("loan_end"),
            }));
            continue;
        }

        if at_club && on_loan && !owned_by_club {
            loaned_in.push(json!({
                "uid": row.get("uid"),
                "name": row.get("name"),
                "age": row.get("age"),
                "positions": row.get("natural_positions"),
                "current_ability": ca,
                "potential": pa,
                "team_slot": row.get("team_slot"),
                "parent_club_uid": row.get("loan_parent_club_uid"),
                "parent_club_name": row.get("loan_parent_club_name"),
                "loan_start": row.get("loan_start"),
                "loan_end": row.get("loan_end"),
            }));
        }

        if at_club {
            let slot = row.get("team_slot").and_then(Value::as_u64).unwrap_or(0);
            let affiliate_team = row
                .get("team_club_uid")
                .and_then(Value::as_u64)
                .is_some_and(|tuid| club_uid.is_some_and(|cuid| tuid != u64::from(cuid)));
            if slot > 0 || affiliate_team {
                youth_and_reserves.push(json!({
                    "uid": row.get("uid"),
                    "name": row.get("name"),
                    "age": row.get("age"),
                    "positions": row.get("natural_positions"),
                    "current_ability": ca,
                    "potential": pa,
                    "team_id": row.get("team_id"),
                    "team_slot": slot,
                    "team_club_name": row.get("team_club_name"),
                    "on_loan": on_loan,
                }));
            }
        }
    }

    let sort_by_ca = |list: &mut Vec<Value>| {
        list.sort_by(|a, b| {
            let a_ca = a
                .get("current_ability")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let b_ca = b
                .get("current_ability")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let a_pa = a.get("potential").and_then(Value::as_u64).unwrap_or(0);
            let b_pa = b.get("potential").and_then(Value::as_u64).unwrap_or(0);
            b_ca.cmp(&a_ca).then_with(|| b_pa.cmp(&a_pa))
        });
    };
    sort_by_ca(&mut youth_and_reserves);
    sort_by_ca(&mut loaned_out);
    sort_by_ca(&mut loaned_in);

    let youth_total = youth_and_reserves.len();
    let loaned_out_total = loaned_out.len();
    let loaned_in_total = loaned_in.len();
    youth_and_reserves.truncate(limit);
    loaned_out.truncate(limit);
    loaned_in.truncate(limit);

    Ok(json!({
        "save": path.display().to_string(),
        "club": club_name,
        "club_uid": club_uid,
        "game_date": info.game_date.map(|date| date.to_string()),
        "youth_and_reserves_total": youth_total,
        "youth_and_reserves": youth_and_reserves,
        "loaned_out_total": loaned_out_total,
        "loaned_out": loaned_out,
        "loaned_in_total": loaned_in_total,
        "loaned_in": loaned_in,
    }))
}

/// Filter parameters for searching staff across the whole save.
pub struct StaffSearch<'a> {
    pub department: Option<&'a str>,
    pub job: Option<&'a str>,
    pub min_ability: Option<u64>,
    pub max_wage: Option<u64>,
    pub free_agent: Option<bool>,
    pub attribute: Option<&'a str>,
    pub min_attribute: Option<u64>,
    pub include_own_club: bool,
    pub limit: usize,
}

/// Search staff across the entire save, sorted by current ability descending.
pub fn staff_search_json(path: &Path, query: &StaffSearch<'_>) -> Result<Value, ToolError> {
    let department_filter = match query.department.map(str::trim).filter(|d| !d.is_empty()) {
        Some(valid @ ("coaching" | "recruitment" | "medical" | "board" | "other")) => Some(valid),
        Some(other) => {
            return Err(ToolError::invalid(
                format!("unknown staff department {other:?}"),
                "Pass department as coaching, recruitment, medical, board or other, or omit it.",
            ));
        }
        None => None,
    };
    let job_filter = query
        .job
        .map(str::trim)
        .filter(|j| !j.is_empty())
        .map(str::to_ascii_lowercase);
    let attr_filter = query
        .attribute
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_ascii_lowercase);

    let save = open(path)?;
    let info = save.info();
    let own_club_uid = fm_core::managed_clubs::read(save.container(), save.info())
        .ok()
        .and_then(|managed| managed.clubs.first().map(|c| c.club_uid));
    let session = save.session();
    let all_staff = session_rows(&session, "staff")?;
    let scanned = all_staff.len();

    let mut matches: Vec<(&Value, &'static str, u64)> = all_staff
        .iter()
        .filter_map(|row| {
            if row
                .get("is_human_manager")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return None;
            }
            if !query.include_own_club
                && let Some(own) = own_club_uid
                && row.get("club_uid").and_then(Value::as_u64) == Some(u64::from(own))
            {
                return None;
            }
            let job = row.get("job").and_then(Value::as_str);
            let dept = staff_department(job);
            if let Some(want_dept) = department_filter
                && dept != want_dept
            {
                return None;
            }
            if let Some(ref want_job) = job_filter
                && !job.is_some_and(|j| j.eq_ignore_ascii_case(want_job))
            {
                return None;
            }
            let ca = row
                .get("ability")
                .and_then(|a| a.get("current"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if let Some(min_ca) = query.min_ability
                && ca < min_ca
            {
                return None;
            }
            if let Some(max_w) = query.max_wage
                && let Some(wage) = row.get("wage").and_then(Value::as_u64)
                && wage > max_w
            {
                return None;
            }
            if let Some(want_free) = query.free_agent {
                let has_contract = row
                    .get("has_contract")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if want_free && has_contract {
                    return None;
                }
                if !want_free && !has_contract {
                    return None;
                }
            }
            if let Some(ref attr_name) = attr_filter {
                let val = row
                    .get("attributes")
                    .and_then(|a| a.get(attr_name))
                    .and_then(Value::as_u64)?;
                if val < query.min_attribute.unwrap_or(1) {
                    return None;
                }
            }
            Some((row, dept, ca))
        })
        .collect();

    matches.sort_by(|(a, _, a_ca), (b, _, b_ca)| {
        let a_wage = a.get("wage").and_then(Value::as_u64).unwrap_or(0);
        let b_wage = b.get("wage").and_then(Value::as_u64).unwrap_or(0);
        let a_name = a.get("name").and_then(Value::as_str).unwrap_or("");
        let b_name = b.get("name").and_then(Value::as_str).unwrap_or("");
        b_ca.cmp(a_ca)
            .then_with(|| a_wage.cmp(&b_wage))
            .then_with(|| a_name.cmp(b_name))
    });

    let total_matches = matches.len();
    matches.truncate(query.limit);

    let results: Vec<Value> = matches
        .into_iter()
        .map(|(row, dept, ca)| {
            let attributes = row
                .get("attributes")
                .and_then(Value::as_object)
                .map(|attrs| {
                    attrs
                        .iter()
                        .filter(|(_, value)| !value.is_null())
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect::<serde_json::Map<String, Value>>()
                })
                .unwrap_or_default();
            json!({
                "uid": row.get("uid"),
                "name": row.get("name"),
                "age": row.get("age"),
                "club_uid": row.get("club_uid"),
                "club_name": row.get("club_name"),
                "job": row.get("job"),
                "department": dept,
                "has_contract": row.get("has_contract"),
                "wage": row.get("wage"),
                "contract_end": row.get("contract_end"),
                "current_ability": ca,
                "potential": row.get("ability").and_then(|a| a.get("potential")),
                "attributes": attributes,
            })
        })
        .collect();

    Ok(json!({
        "save": path.display().to_string(),
        "game_date": info.game_date.map(|date| date.to_string()),
        "scanned": scanned,
        "total_matches": total_matches,
        "returned": results.len(),
        "staff": results,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staff_jobs_map_to_expected_departments() {
        assert_eq!(staff_department(Some("manager")), "coaching");
        assert_eq!(staff_department(Some("assistant_manager")), "coaching");
        assert_eq!(staff_department(Some("goalkeeping_coach")), "coaching");
        assert_eq!(staff_department(Some("scout")), "recruitment");
        assert_eq!(
            staff_department(Some("director_of_football")),
            "recruitment"
        );
        assert_eq!(staff_department(Some("physio")), "medical");
        assert_eq!(staff_department(Some("sports_scientist")), "medical");
        assert_eq!(staff_department(Some("chairperson")), "board");
        assert_eq!(staff_department(Some("unknown")), "other");
        assert_eq!(staff_department(None), "other");
    }

    #[test]
    fn group_contains_club_matches_by_uid_or_name() {
        let group = json!({
            "group_index": 0,
            "club_uids": [1487, 9999],
            "club_names": ["SL Benfica", "Benfica B"],
        });
        assert!(group_contains_club(&group, "SL Benfica", Some(1487)));
        assert!(group_contains_club(&group, "benfica", None));
        assert!(!group_contains_club(&group, "FC Porto", Some(1488)));
    }

    #[test]
    fn a_groups_uids_decide_over_a_name_it_contains() {
        let group = json!({
            "club_uids": [130501, 102475],
            "club_names": ["Arsenal Tula", "Arsenal Fútbol Club de Sarandí"],
        });
        assert!(!group_contains_club(&group, "Arsenal FC", Some(602)));
        assert!(!group_contains_club(&group, "Arsenal", Some(2000104098)));
        assert!(group_contains_club(&group, "Arsenal Tula", Some(130501)));
        let chelsea = json!({
            "club_uids": [1001],
            "club_names": ["Berekum Chelsea"],
        });
        assert!(!group_contains_club(&chelsea, "Chelsea", Some(667)));
        // A group without uids still matches by name.
        let unnamed = json!({ "club_uids": [], "club_names": ["Arsenal Tula"] });
        assert!(group_contains_club(&unnamed, "Arsenal", Some(602)));
    }
}
