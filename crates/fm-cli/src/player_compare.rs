//! `fm catalog-player-compare`: two players of one snapshot side by side, from the archived
//! profiles the window's comparison reads: identity, ability, contract, then every attribute in
//! the groups the window's preset editor uses.

use std::process::ExitCode;

use fm_store::Catalog;
use fm_store::custom_presets::all_writable_fields;
use serde_json::{Value, json};

/// One compared line: its group, its label, each side's value, and for a number how far the
/// right side is above the left.
#[derive(Debug, PartialEq)]
pub(super) struct Line {
    pub(super) group: &'static str,
    pub(super) label: String,
    pub(super) left: Option<Value>,
    pub(super) right: Option<Value>,
    /// Whether the values are amounts, which a difference means something for; an id is not.
    quantity: bool,
    /// Whether more is better, so a difference can be coloured as a lead or a deficit: ability,
    /// feet and attributes are; age, height, wage and value only differ.
    ranked: bool,
}

impl Line {
    pub(super) fn difference(&self) -> Option<i64> {
        if !self.quantity {
            return None;
        }
        Some(self.right.as_ref()?.as_i64()? - self.left.as_ref()?.as_i64()?)
    }
}

fn at<'a>(profile: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let found = path.iter().try_fold(profile, |value, key| value.get(key))?;
    (!found.is_null()).then_some(found)
}

/// The compared lines for two archived player profiles.
pub(super) fn lines(left: &Value, right: &Value) -> Vec<Line> {
    const FACTS: &[(&str, &str, &[&str])] = &[
        ("Player", "Name", &["name"]),
        ("Player", "Club", &["club_name"]),
        ("Player", "Age", &["age"]),
        ("Player", "Nation id", &["nation_id"]),
        ("Player", "Height (cm)", &["height_cm"]),
        ("Player", "Left foot", &["left_foot"]),
        ("Player", "Right foot", &["right_foot"]),
        ("Ability", "Current ability", &["ability", "current"]),
        ("Ability", "Potential ability", &["ability", "potential"]),
        ("Contract", "Transfer value", &["transfer_value"]),
        ("Contract", "Wage", &["contract", "wage"]),
        ("Contract", "Contract end", &["contract", "end"]),
        ("Contract", "Squad status", &["contract", "squad_status"]),
    ];
    let mut lines: Vec<Line> = FACTS
        .iter()
        .map(|(group, label, path)| Line {
            group,
            label: (*label).to_owned(),
            left: at(left, path).cloned(),
            right: at(right, path).cloned(),
            quantity: *label != "Nation id",
            ranked: matches!(
                *label,
                "Left foot" | "Right foot" | "Current ability" | "Potential ability"
            ),
        })
        .collect();
    let positions = |profile: &Value| {
        at(profile, &["natural_positions"])
            .and_then(Value::as_array)
            .map(|codes| {
                json!(
                    codes
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                )
            })
    };
    lines.insert(
        3,
        Line {
            group: "Player",
            label: "Positions".into(),
            left: positions(left),
            right: positions(right),
            quantity: false,
            ranked: false,
        },
    );
    for spec in all_writable_fields() {
        let Some(key) = spec.key.strip_prefix("attribute.") else {
            continue;
        };
        lines.push(Line {
            group: spec.group,
            label: spec.label.to_owned(),
            left: at(left, &["attributes", key]).cloned(),
            right: at(right, &["attributes", key]).cloned(),
            quantity: true,
            ranked: true,
        });
    }
    lines
}

pub(super) fn cell(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// A side's value as the table shows it: an amount with its thousands grouped.
pub(super) fn shown(line: &Line, value: Option<&Value>) -> Option<String> {
    match value.and_then(Value::as_i64) {
        Some(number) if line.quantity => Some(super::table::grouped(number)),
        _ => cell(value),
    }
}

/// The lines as an aligned table, each group under its own heading row.
#[cfg(test)]
fn table(lines: &[Line]) -> Vec<String> {
    layout(lines).0
}

/// What colours a row of the table: a group heading, a lead, a deficit, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Plain,
    Group,
    Lead,
    Deficit,
}

impl Line {
    /// How the right side stands against the left: a lead or a deficit only where more is
    /// better and the two differ.
    pub(super) fn mark(&self) -> Mark {
        match self.difference().filter(|_| self.ranked) {
            Some(difference) if difference > 0 => Mark::Lead,
            Some(difference) if difference < 0 => Mark::Deficit,
            _ => Mark::Plain,
        }
    }

    /// The difference as the table prints it, signed and grouped; empty when equal or unknown.
    pub(super) fn difference_text(&self) -> String {
        self.difference()
            .filter(|difference| *difference != 0)
            .map_or_else(String::new, |difference| {
                let sign = if difference > 0 { "+" } else { "" };
                format!("{sign}{}", super::table::grouped(difference))
            })
    }
}

/// The table and, for each of its lines, how it is coloured.
fn layout(lines: &[Line]) -> (Vec<String>, Vec<Mark>) {
    use super::table::{Column, render};
    let left = lines
        .first()
        .and_then(|line| cell(line.left.as_ref()))
        .unwrap_or_else(|| "Left".into());
    let right = lines
        .first()
        .and_then(|line| cell(line.right.as_ref()))
        .unwrap_or_else(|| "Right".into());
    let columns = [
        Column::text("Field", 22),
        Column::text_named(left, 26),
        Column::text_named(right, 26),
        Column::number("Diff"),
    ];
    let mut rows = Vec::new();
    let mut marks = vec![Mark::Plain, Mark::Plain];
    let mut group = "";
    for line in lines.iter().skip(1) {
        if line.group != group {
            group = line.group;
            marks.push(Mark::Group);
            rows.push(vec![
                Some(format!("[{group}]")),
                Some(String::new()),
                Some(String::new()),
                Some(String::new()),
            ]);
        }
        marks.push(line.mark());
        rows.push(vec![
            Some(line.label.clone()),
            shown(line, line.left.as_ref()),
            shown(line, line.right.as_ref()),
            Some(line.difference_text()),
        ]);
    }
    (render(&columns, &rows), marks)
}

/// The table with its header and rule styled, each `[Group]` row cyan, and where more is better
/// a difference green where the right side leads and red where it trails.
fn painted(lines: &[Line], on: bool) -> Vec<String> {
    use super::style::{cyan, green, red, table};
    let (rendered, marks) = layout(lines);
    table(rendered, on)
        .into_iter()
        .zip(marks)
        .map(|(line, mark)| {
            let last = |paint: fn(&str, bool) -> String| match line.rsplit_once(' ') {
                Some((head, last)) => format!("{head} {}", paint(last, on)),
                None => line.clone(),
            };
            match mark {
                Mark::Plain => line.clone(),
                Mark::Group => cyan(&line, on),
                Mark::Lead => last(green),
                Mark::Deficit => last(red),
            }
        })
        .collect()
}

pub(super) fn line_json(line: &Line) -> String {
    json!({
        "group": line.group,
        "field": line.label,
        "left": line.left,
        "right": line.right,
        "difference": line.difference(),
    })
    .to_string()
}

/// `fm catalog-player-compare <catalog.sqlite> <save-id> <uid> <uid> [--json]`.
pub(super) fn run(args: &[String]) -> ExitCode {
    let (database, id, left, right, as_json) = match args {
        [database, id, left, right] => (database, id, left, right, false),
        [database, id, left, right, flag] if flag == "--json" => (database, id, left, right, true),
        _ => return super::usage_error(),
    };
    let (Ok(id), Ok(left), Ok(right)) =
        (id.parse::<i64>(), left.parse::<i64>(), right.parse::<i64>())
    else {
        return super::usage_error();
    };
    match compare(database, id, left, right) {
        Ok(lines) => {
            if as_json {
                for line in &lines {
                    println!("{}", line_json(line));
                }
            } else {
                for line in painted(&lines, super::style::out()) {
                    println!("{line}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            fail!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// One player's archived profile in a snapshot.
pub(super) fn profile(catalog: &Catalog, id: i64, uid: i64) -> Result<Value, String> {
    let text = catalog
        .player_profile_by_uid(id, uid)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("snapshot {id} holds no player with uid {uid}"))?;
    serde_json::from_str(&text).map_err(|error| format!("player {uid}: {error}"))
}

fn compare(database: &str, id: i64, left: i64, right: i64) -> Result<Vec<Line>, String> {
    let catalog = Catalog::open_read_only(database).map_err(|error| error.to_string())?;
    Ok(lines(
        &profile(&catalog, id, left)?,
        &profile(&catalog, id, right)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str, current: i64, pace: i64) -> Value {
        json!({
            "name": name,
            "nation_id": current + 22,
            "club_name": "SL Benfica",
            "age": 21,
            "ability": {"current": current, "potential": 170},
            "natural_positions": ["DC", "DM"],
            "contract": {"wage": current * 10 + 500, "end": "2030-06-30"},
            "attributes": {"pace": pace, "passing": 12},
        })
    }

    #[test]
    fn numbers_carry_the_right_sides_lead() {
        let lines = lines(&player("Ana", 140, 15), &player("Bia", 150, 12));
        let find = |label: &str| lines.iter().find(|line| line.label == label).unwrap();
        assert_eq!(find("Current ability").difference(), Some(10));
        assert_eq!(find("Pace").difference(), Some(-3));
        assert_eq!(find("Pace").group, "Physical");
        assert_eq!(find("Name").difference(), None);
        assert_eq!(find("Nation id").right, Some(json!(172)));
        assert_eq!(find("Nation id").difference(), None);
        assert_eq!(find("Positions").left, Some(json!("DC,DM")));
        assert_eq!(find("Height (cm)").left, None);
    }

    #[test]
    fn the_table_is_headed_by_the_two_names_and_skips_equal_differences() {
        let lines = lines(&player("Ana", 140, 15), &player("Bia", 140, 12));
        let table = table(&lines);
        assert!(table[0].contains("Ana") && table[0].contains("Bia"));
        let current = table
            .iter()
            .find(|line| line.starts_with("Current ability"))
            .unwrap();
        assert!(current.trim_end().ends_with("140"));
        let pace = table.iter().find(|line| line.starts_with("Pace")).unwrap();
        assert!(pace.trim_end().ends_with("-3"));
        assert!(table.iter().any(|line| line.starts_with("[Technical]")));
        let wage = table.iter().find(|line| line.starts_with("Wage")).unwrap();
        assert!(wage.contains("1,900"));
    }

    #[test]
    fn a_lead_is_green_a_deficit_red_and_groups_cyan() {
        let compared = lines(&player("Ana", 140, 15), &player("Bia", 150, 12));
        let coloured = painted(&compared, true);
        let find = |start: &str| {
            coloured
                .iter()
                .find(|line| line.starts_with(start))
                .unwrap()
                .clone()
        };
        assert!(find("Pace").ends_with("\x1b[31m-3\x1b[0m"));
        assert!(find("Current").ends_with("\x1b[32m+10\x1b[0m"));
        assert!(find("Passing").ends_with("12"));
        let wage = find("Wage");
        assert!(wage.ends_with("+100") && !wage.contains('\x1b'));
        assert!(
            coloured
                .iter()
                .any(|line| line.starts_with("\x1b[36m[Technical]"))
        );
        assert_eq!(painted(&compared, false), table(&compared));
    }

    #[test]
    fn a_json_line_names_its_group_and_field() {
        let lines = lines(&player("Ana", 140, 15), &player("Bia", 150, 12));
        let current = lines
            .iter()
            .find(|line| line.label == "Current ability")
            .unwrap();
        let line: Value = serde_json::from_str(&line_json(current)).unwrap();
        assert_eq!(line["group"], "Ability");
        assert_eq!(line["field"], "Current ability");
        assert_eq!(line["difference"], 10);
    }
}
