//! The catalog commands that read what the window's profile drawers and browsable views read:
//! one player, club or staff member's archived record, a player's season history and
//! progression, and the club and staff lists.

use std::collections::HashSet;
use std::process::ExitCode;

use fm_store::{Catalog, CatalogRow, CatalogTable, PlayerProgressionPoint, View};
use serde_json::{Map, Value, json};

/// The commands this module answers.
const COMMANDS: &[&str] = &[
    "catalog-player",
    "catalog-player-history",
    "catalog-progression",
    "catalog-clubs",
    "catalog-club",
    "catalog-staff",
    "catalog-staff-member",
];

/// Why a command printed nothing: the catalog failed, or it holds no such record.
enum Failure {
    Store(fm_store::Error),
    Missing(String),
}

impl From<fm_store::Error> for Failure {
    fn from(error: fm_store::Error) -> Self {
        Self::Store(error)
    }
}

pub(super) fn run(command: &str, args: &[String]) -> Option<ExitCode> {
    if !COMMANDS.contains(&command) {
        return None;
    }
    let result = match (command, args) {
        ("catalog-clubs" | "catalog-staff", [database, id, options @ ..]) => {
            let (Ok(id), Some(listing)) = (id.parse(), Listing::parse(options)) else {
                return Some(super::usage_error());
            };
            let view = if command == "catalog-clubs" {
                View::Clubs
            } else {
                View::Staff
            };
            list(database, id, view, &listing)
        }
        (_, [database, id, uid]) => {
            let (Ok(id), Ok(uid)) = (id.parse(), uid.parse()) else {
                return Some(super::usage_error());
            };
            match command {
                "catalog-player" => player(database, id, uid),
                "catalog-player-history" => history(database, id, uid),
                "catalog-progression" => progression(database, id, uid),
                "catalog-club" => club(database, id, uid),
                _ => staff_member(database, id, uid),
            }
        }
        _ => return Some(super::usage_error()),
    };
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Store(error)) => {
            fail!("{error}");
            ExitCode::FAILURE
        }
        Err(Failure::Missing(what)) => {
            fail!("{what}");
            ExitCode::FAILURE
        }
    })
}

fn found(record: Option<String>, what: &str, uid: i64, id: i64) -> Result<(), Failure> {
    let record = record
        .ok_or_else(|| Failure::Missing(format!("snapshot {id} holds no {what} with uid {uid}")))?;
    println!("{record}");
    Ok(())
}

fn player(database: &str, id: i64, uid: i64) -> Result<(), Failure> {
    let catalog = Catalog::open_read_only(database)?;
    found(catalog.player_profile_by_uid(id, uid)?, "player", uid, id)
}

fn club(database: &str, id: i64, uid: i64) -> Result<(), Failure> {
    let catalog = Catalog::open_read_only(database)?;
    found(catalog.club_profile(id, uid)?, "club", uid, id)
}

fn staff_member(database: &str, id: i64, uid: i64) -> Result<(), Failure> {
    let catalog = Catalog::open_read_only(database)?;
    found(catalog.staff_profile(id, uid)?, "staff member", uid, id)
}

fn history(database: &str, id: i64, uid: i64) -> Result<(), Failure> {
    let catalog = Catalog::open_read_only(database)?;
    let rows = catalog.player_season_history(id, uid)?.ok_or_else(|| {
        Failure::Missing(format!(
            "snapshot {id} was imported without player-season-history"
        ))
    })?;
    for row in rows {
        println!("{row}");
    }
    Ok(())
}

/// The player across every snapshot of the career the named snapshot belongs to, oldest
/// in-game date first.
fn progression(database: &str, id: i64, uid: i64) -> Result<(), Failure> {
    let catalog = Catalog::open_read_only(database)?;
    let career = catalog.snapshot(id)?.save_name;
    for point in catalog.player_progression(&career, uid)? {
        println!("{}", progression_line(&point));
    }
    Ok(())
}

pub(super) fn progression_line(point: &PlayerProgressionPoint) -> String {
    json!({
        "save_id": point.save_id,
        "game_date": point.game_date,
        "imported_at": point.imported_at,
        "age": point.age,
        "club": point.club,
        "current_ability": point.current_ability,
        "potential_ability": point.potential_ability,
        "transfer_value": point.transfer_value,
        "wage": point.wage,
        "attributes": point.attributes,
    })
    .to_string()
}

fn list(database: &str, id: i64, view: View, listing: &Listing<'_>) -> Result<(), Failure> {
    let catalog = Catalog::open_read_only(database)?;
    let table = view.read(&catalog, id)?;
    let named: Option<HashSet<i64>> = match listing.name {
        Some(name) => Some(
            catalog
                .search_kind(
                    id,
                    view.table(),
                    name,
                    u32::try_from(table.rows.len()).unwrap_or(u32::MAX),
                )?
                .into_iter()
                .collect(),
        ),
        None => None,
    };
    let shown: Vec<&CatalogRow> = table
        .rows
        .iter()
        .filter(|row| named.as_ref().is_none_or(|uids| uids.contains(&row.uid)))
        .take(listing.limit.unwrap_or(usize::MAX))
        .collect();
    if listing.text || (!listing.json && super::table::stdout_is_terminal()) {
        super::table::print(view_table(&table, &shown));
        return Ok(());
    }
    for row in shown {
        println!("{}", view_line(&table, row));
    }
    Ok(())
}

/// One row of a browsable view as a JSON object: the header names in snake case as keys, and
/// the columns that hold numbers as numbers.
pub(super) fn view_line(table: &CatalogTable, row: &CatalogRow) -> String {
    const NUMERIC: &[&str] = &["Nation id", "Reputation", "Age", "CA", "PA"];
    let mut object = Map::new();
    object.insert("uid".into(), json!(row.uid));
    object.insert("unique_id".into(), json!(row.unique_id));
    object.insert("club_uid".into(), json!(row.club_uid));
    for (header, cell) in table.headers.iter().zip(&row.cells) {
        let value = match cell {
            None => Value::Null,
            Some(text) if NUMERIC.contains(header) => text
                .parse::<i64>()
                .map_or_else(|_| json!(text), |number| json!(number)),
            Some(text) => json!(text),
        };
        object.insert(header.to_lowercase().replace(' ', "_"), value);
    }
    Value::Object(object).to_string()
}

/// A view as an aligned table: the uid, then the view's own columns.
fn view_table(table: &CatalogTable, rows: &[&CatalogRow]) -> Vec<String> {
    use super::table::{Column, render};
    const NUMERIC: &[&str] = &["Nation id", "Reputation", "Age", "CA", "PA"];
    let columns: Vec<Column> = [Column::number("UID")]
        .into_iter()
        .chain(table.headers.iter().map(|header| {
            if NUMERIC.contains(header) {
                Column::number(header)
            } else {
                Column::text(header, 30)
            }
        }))
        .collect();
    let cells: Vec<Vec<Option<String>>> = rows
        .iter()
        .map(|row| {
            [Some(row.uid.to_string())]
                .into_iter()
                .chain(row.cells.iter().cloned())
                .collect()
        })
        .collect();
    render(&columns, &cells)
}

/// `[--name TEXT] [--limit N] [--text]`, each once.
#[derive(Debug, Default, PartialEq, Eq)]
struct Listing<'a> {
    name: Option<&'a str>,
    limit: Option<usize>,
    text: bool,
    /// JSON lines even on a terminal, where the table is the default.
    json: bool,
}

impl<'a> Listing<'a> {
    fn parse(options: &'a [String]) -> Option<Self> {
        let mut listing = Self::default();
        let mut rest = options.iter();
        while let Some(flag) = rest.next() {
            match flag.as_str() {
                "--text" if !listing.text && !listing.json => listing.text = true,
                "--json" if !listing.json && !listing.text => listing.json = true,
                "--name" if listing.name.is_none() => listing.name = Some(rest.next()?),
                "--limit" if listing.limit.is_none() => {
                    listing.limit = Some(rest.next()?.parse().ok()?);
                }
                _ => return None,
            }
        }
        Some(listing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn list_options_take_a_name_a_limit_and_text_once_each() {
        assert_eq!(Listing::parse(&[]), Some(Listing::default()));
        let given = options(&["--name", "Ben", "--text", "--limit", "5"]);
        assert_eq!(
            Listing::parse(&given),
            Some(Listing {
                name: Some("Ben"),
                limit: Some(5),
                text: true,
                json: false
            })
        );
        for refused in [
            &["--limit", "x"][..],
            &["--name", "a", "--name", "b"],
            &["--text", "--text"],
            &["--offset", "1"],
            &["--name"],
        ] {
            assert_eq!(Listing::parse(&options(refused)), None, "{refused:?}");
        }
    }

    #[test]
    fn a_view_table_leads_with_the_uid() {
        let table = CatalogTable {
            headers: fm_store::CLUB_HEADERS,
            rows: Vec::new(),
        };
        let row = CatalogRow {
            uid: 1487,
            unique_id: None,
            club_uid: None,
            cells: vec![
                Some("SL Benfica".into()),
                Some("Benfica".into()),
                Some("120".into()),
                None,
            ],
        };
        let lines = view_table(&table, &[&row]);
        assert!(lines[0].starts_with(" UID  Name"));
        assert!(lines[2].starts_with("1487  SL Benfica"));
        assert!(lines[2].ends_with("-"));
    }

    #[test]
    fn a_view_row_is_keyed_by_its_snake_case_headers() {
        let table = CatalogTable {
            headers: fm_store::STAFF_HEADERS,
            rows: Vec::new(),
        };
        let row = CatalogRow {
            uid: 5,
            unique_id: None,
            club_uid: Some(1487),
            cells: vec![
                Some("Ana \"A\" Lima".into()),
                Some("SL Benfica".into()),
                Some("Coach".into()),
                Some("41".into()),
                None,
                Some("150".into()),
            ],
        };
        let line: Value = serde_json::from_str(&view_line(&table, &row)).unwrap();
        assert_eq!(line["uid"], 5);
        assert_eq!(line["unique_id"], Value::Null);
        assert_eq!(line["name"], "Ana \"A\" Lima");
        assert_eq!(line["job"], "Coach");
        assert_eq!(line["age"], 41);
        assert_eq!(line["ca"], Value::Null);
        assert_eq!(line["pa"], 150);
    }

    #[test]
    fn a_progression_point_keeps_its_attributes_as_an_object() {
        let point = PlayerProgressionPoint {
            save_id: 2,
            game_date: Some("2028-09-15".into()),
            imported_at: "2026-12-01 10:00:00".into(),
            age: Some(20),
            club: None,
            current_ability: Some(120),
            potential_ability: Some(160),
            transfer_value: None,
            wage: Some(900),
            attributes: [("pace".to_owned(), 15u8)].into_iter().collect(),
        };
        let line: Value = serde_json::from_str(&progression_line(&point)).unwrap();
        assert_eq!(line["save_id"], 2);
        assert_eq!(line["club"], Value::Null);
        assert_eq!(line["attributes"]["pace"], 15);
    }

    #[test]
    fn only_this_modules_commands_are_claimed() {
        assert!(run("catalog-table", &[]).is_none());
        assert!(run("catalog-players", &[]).is_none());
    }
}
