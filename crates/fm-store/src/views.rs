//! The rows the window's club and staff views list.
//!
//! Both views read what the import already projected into columns, so a view costs one SQL scan
//! and no payload decompression: the archive stays the archive. A staff row's club is a uid, so
//! its name comes from one scan of the snapshot's `clubs` rows rather than a correlated
//! subquery, which is the join `players.rs` documents at 81 s against 0.6 s.
//!
//! Rows come back in name order rather than the catalog's ordinal, because these two views are
//! browsed rather than joined: a club list sorted by stored index is a list sorted by nothing a
//! reader can see. Names sort by the case- and accent-sensitive `NOCASE` collation SQLite
//! provides, which keeps `É` where its codepoint falls; the window's search does the folding.
//! A row with no name at all sorts last, because a save holds a few thousand unnamed staff and
//! they would otherwise be the first screen of the staff view.
//!
//! `cells` holds one value per header, `None` where the row has no value there. Sending strings
//! rather than typed cells keeps one table widget: the alternative is a delegate per view, and
//! these views sort by nothing and sum nothing.

use std::collections::HashSet;

use rusqlite::{OptionalExtension, params};

use crate::{Catalog, Error, Result, schema};

/// The schema version that added the columns the club and staff views show. A catalog written
/// before it still lists its rows; the cells it has no column for stay empty rather than the
/// view failing, because the alternative is a window that cannot show data it holds.
const VIEW_COLUMNS_VERSION: i64 = 5;

/// The club view's headers, in the order its cells come.
pub const CLUB_HEADERS: &[&str] = &["Name", "Short name", "Nation id", "Reputation"];

/// The staff view's headers, in the order its cells come.
pub const STAFF_HEADERS: &[&str] = &["Name", "Club", "Job", "Age", "CA", "PA"];

/// One row of a browsable view: the uid it joins by, optional artwork ids, and its cells in
/// header order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogRow {
    pub uid: i64,
    pub unique_id: Option<i64>,
    pub club_uid: Option<i64>,
    pub cells: Vec<Option<String>>,
}

/// A browsable view: its headers and its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogTable {
    pub headers: &'static [&'static str],
    pub rows: Vec<CatalogRow>,
}

/// A number as a cell, with `None` for a column the row leaves empty.
fn number(value: Option<i64>) -> Option<String> {
    value.map(|value| value.to_string())
}

/// The archived row of a snapshot imported before the view columns existed.
///
/// A catalog migrated in place has the columns but no values in them, because the import that
/// wrote those rows projected fewer columns. Rather than show an empty table until every
/// snapshot is imported again, a cell the column left null is read back out of the row's
/// archived JSON — the same archive the payload has always held. A snapshot imported by this
/// build projects every cell, so this decoder is never built for it.
struct Archive {
    decompressor: zstd::bulk::Decompressor<'static>,
    json: Vec<u8>,
}

impl Archive {
    fn open(catalog: &Catalog, save_id: i64, table: &str) -> Result<Self> {
        let dictionary: Vec<u8> = catalog.connection.query_row(
            "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = ?2",
            params![save_id, table],
            |row| row.get(0),
        )?;
        Ok(Self {
            decompressor: zstd::bulk::Decompressor::with_dictionary(&dictionary)?,
            json: Vec::new(),
        })
    }

    fn row(&mut self, compressed: &[u8], size: i64) -> Result<&str> {
        if !(1..=crate::MAX_ROW_BYTES as i64).contains(&size) {
            return Err(Error::WrongCatalog(format!(
                "an archived row has an invalid length ({size} bytes)"
            )));
        }
        self.json = self.decompressor.decompress(compressed, size as usize)?;
        std::str::from_utf8(&self.json)
            .map_err(|error| Error::WrongCatalog(format!("an archived row is not UTF-8: {error}")))
    }
}

/// A top-level integer field of an archived row.
fn number_field(json: &str, key: &str) -> Option<i64> {
    let pattern = format!("\"{key}\":");
    let rest = &json[json.find(&pattern)? + pattern.len()..];
    let rest = rest.trim_start();
    let end = rest
        .find(|character: char| !character.is_ascii_digit() && character != '-')
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// One field of a person's `ability` object, which sits one level down in an archived row.
fn ability_field(json: &str, key: &str) -> Option<i64> {
    let block = &json[json.find("\"ability\":")?..];
    let block = &block[..block.find('}')?];
    number_field(block, key)
}

/// Fast check for whether a JSON integer array field contains `target`, avoiding full JSON
/// parsing for non-matching archived rows.
fn json_array_has_i64(json: &str, key: &str, target: i64) -> bool {
    let needle = format!("\"{key}\"");
    let mut rest = json;
    while let Some(at) = rest.find(&needle) {
        rest = &rest[at + needle.len()..];
        let after_key = rest.trim_start();
        let Some(after_colon) = after_key.strip_prefix(':') else {
            continue;
        };
        let after_colon = after_colon.trim_start();
        let Some(inside) = after_colon.strip_prefix('[') else {
            continue;
        };
        let Some(close) = inside.find(']') else {
            return false;
        };
        if inside[..close]
            .split(',')
            .any(|item| item.trim().parse::<i64>().ok() == Some(target))
        {
            return true;
        }
    }
    false
}

impl Catalog {
    /// Every club of one snapshot, in name order.
    pub fn club_table(&self, save_id: i64) -> Result<CatalogTable> {
        self.require_snapshot(save_id)?;
        schema::table("clubs")?;
        let current = schema::check(&self.connection)? >= VIEW_COLUMNS_VERSION;
        let sql = if current {
            "SELECT uid, name, short_name, nation_id, reputation, payload, payload_bytes
             FROM clubs WHERE save_id = ?1
             ORDER BY (name IS NULL), name COLLATE NOCASE, uid"
        } else {
            "SELECT uid, name, NULL, nation_id, reputation, payload, payload_bytes
             FROM clubs WHERE save_id = ?1
             ORDER BY (name IS NULL), name COLLATE NOCASE, uid"
        };
        let mut statement = self.connection.prepare(sql)?;
        let mut rows = statement.query([save_id])?;
        let mut archive: Option<Archive> = None;
        let mut clubs = Vec::new();
        while let Some(row) = rows.next()? {
            let uid: i64 = row.get(0)?;
            let mut short_name: Option<String> = row.get(2)?;
            // Read the saved club's editor/graphics identity, not its relational uid.
            // Older snapshots already contain this field in the compressed row when
            // the decoder could prove it; no DB migration or source-save reopen.
            let compressed = row.get_ref(5)?.as_blob().map_err(rusqlite::Error::from)?;
            let archive = match archive.as_mut() {
                Some(archive) => archive,
                None => archive.insert(Archive::open(self, save_id, "clubs")?),
            };
            let json = archive.row(compressed, row.get(6)?)?;
            let payload: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
            short_name = short_name.or_else(|| payload["short_name"].as_str().map(String::from));
            let unique_id = payload["unique_id"]
                .as_i64()
                .filter(|id| (1..i64::from(u32::MAX)).contains(id));
            clubs.push(CatalogRow {
                uid,
                unique_id,
                club_uid: Some(uid),
                cells: vec![
                    row.get(1)?,
                    short_name,
                    number(row.get(3)?),
                    number(row.get(4)?),
                ],
            });
        }
        Ok(CatalogTable {
            headers: CLUB_HEADERS,
            rows: clubs,
        })
    }

    /// Only portrait identity projections; never decompress the full player/staff archive
    /// merely to decorate the diff view. Legacy snapshots without the column stay text-only.
    pub fn person_artwork_keys(
        &self,
        save_id: i64,
        staff: bool,
    ) -> Result<Vec<(i64, Option<i64>)>> {
        self.require_snapshot(save_id)?;
        let table = if staff { "staff" } else { "players" };
        let present: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = 'unique_id')",
            [table],
            |row| row.get(0),
        )?;
        if !present {
            return Ok(Vec::new());
        }
        let sql = format!("SELECT uid, unique_id FROM {table} WHERE save_id = ?1");
        let mut stmt = self.connection.prepare(&sql)?;
        let keys = stmt.query_map([save_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(keys.collect::<rusqlite::Result<_>>()?)
    }

    /// Every staff member of one snapshot, in name order, with the club each is listed at.
    pub fn staff_table(&self, save_id: i64) -> Result<CatalogTable> {
        self.require_snapshot(save_id)?;
        schema::table("staff")?;
        let clubs = self.club_names(save_id)?;
        let current = schema::check(&self.connection)? >= VIEW_COLUMNS_VERSION;
        let has_unique_id: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('staff') WHERE name = 'unique_id')",
            [],
            |row| row.get(0),
        )?;
        let sql = match (current, has_unique_id) {
            (true, true) => {
                "SELECT uid, unique_id, name, club_uid, job, age, current_ability,
                        potential_ability, payload, payload_bytes
                 FROM staff WHERE save_id = ?1
                 ORDER BY (name IS NULL), name COLLATE NOCASE, uid"
            }
            (true, false) => {
                "SELECT uid, NULL, name, club_uid, job, age, current_ability,
                        potential_ability, payload, payload_bytes
                 FROM staff WHERE save_id = ?1
                 ORDER BY (name IS NULL), name COLLATE NOCASE, uid"
            }
            (false, true) => {
                "SELECT uid, unique_id, name, club_uid, job, NULL, NULL, NULL,
                        payload, payload_bytes
                 FROM staff WHERE save_id = ?1
                 ORDER BY (name IS NULL), name COLLATE NOCASE, uid"
            }
            (false, false) => {
                "SELECT uid, NULL, name, club_uid, job, NULL, NULL, NULL,
                        payload, payload_bytes
                 FROM staff WHERE save_id = ?1
                 ORDER BY (name IS NULL), name COLLATE NOCASE, uid"
            }
        };
        let mut statement = self.connection.prepare(sql)?;
        let mut rows = statement.query(params![save_id])?;
        let mut archive: Option<Archive> = None;
        let mut staff = Vec::new();
        while let Some(row) = rows.next()? {
            let mut unique_id: Option<i64> = row.get(1)?;
            let club_uid: Option<i64> = row.get(3)?;
            let mut age: Option<i64> = row.get(5)?;
            let mut current: Option<i64> = row.get(6)?;
            let mut potential: Option<i64> = row.get(7)?;
            if unique_id.is_none() || age.is_none() || current.is_none() || potential.is_none() {
                let compressed = row.get_ref(8)?.as_blob().map_err(rusqlite::Error::from)?;
                let size: i64 = row.get(9)?;
                let archive = match archive.as_mut() {
                    Some(archive) => archive,
                    None => archive.insert(Archive::open(self, save_id, "staff")?),
                };
                let json = archive.row(compressed, size)?;
                unique_id = unique_id.or_else(|| number_field(json, "unique_id"));
                age = age.or_else(|| number_field(json, "age"));
                current = current.or_else(|| ability_field(json, "current"));
                potential = potential.or_else(|| ability_field(json, "potential"));
            }
            staff.push(CatalogRow {
                uid: row.get(0)?,
                unique_id,
                club_uid,
                cells: vec![
                    row.get(2)?,
                    club_uid.and_then(|uid| clubs.get(&uid).cloned()),
                    row.get(4)?,
                    number(age),
                    number(current),
                    number(potential),
                ],
            });
        }
        Ok(CatalogTable {
            headers: STAFF_HEADERS,
            rows: staff,
        })
    }

    /// The club and its related archived records from this snapshot. Absent imported tables
    /// are null, distinct from an imported table holding no matching records.
    pub fn club_profile(&self, save_id: i64, uid: i64) -> Result<Option<String>> {
        self.require_snapshot(save_id)?;
        let club = self.profile_rows(save_id, "clubs", "uid", uid)?;
        let Some(club) = club.and_then(|rows| rows.into_iter().next()) else {
            return Ok(None);
        };
        let mut profile = serde_json::Map::new();
        profile.insert("club".into(), club);
        for (table, column) in [
            ("finances", "club_uid"),
            ("facilities", "club_uid"),
            ("sponsorships", "club_uid"),
            ("staff", "club_uid"),
        ] {
            let rows = self.profile_rows(save_id, table, column, uid)?;
            profile.insert(
                table.into(),
                rows.map_or(serde_json::Value::Null, serde_json::Value::Array),
            );
        }
        let stadiums = self.club_stadiums(save_id, uid)?;
        profile.insert(
            "stadiums".into(),
            stadiums.map_or(serde_json::Value::Null, serde_json::Value::Array),
        );
        let affiliates = self.profile_rows(save_id, "affiliates", "1", 1)?;
        profile.insert(
            "affiliates".into(),
            affiliates.map_or(serde_json::Value::Null, |rows| {
                serde_json::Value::Array(
                    rows.into_iter()
                        .filter(|row| {
                            row["club_uids"]
                                .as_array()
                                .is_some_and(|ids| ids.iter().any(|id| id.as_i64() == Some(uid)))
                        })
                        .collect(),
                )
            }),
        );
        Ok(Some(serde_json::Value::Object(profile).to_string()))
    }

    /// Stadiums owned by `club_uid` or listing `club_uid` in their `home_club_uids` array,
    /// deduplicated by stadium `uid`.
    fn club_stadiums(&self, save_id: i64, club_uid: i64) -> Result<Option<Vec<serde_json::Value>>> {
        let imported: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM imported_tables WHERE save_id = ?1 AND name = 'stadiums')",
            params![save_id],
            |row| row.get(0),
        )?;
        if !imported {
            return Ok(None);
        }
        let mut statement = self.connection.prepare(
            "SELECT uid, owner_club_uid, payload, payload_bytes
             FROM stadiums WHERE save_id = ?1 ORDER BY ordinal",
        )?;
        let mut rows = statement.query([save_id])?;
        let mut archive = Archive::open(self, save_id, "stadiums")?;
        let mut seen = HashSet::new();
        let mut matched = Vec::new();
        while let Some(row) = rows.next()? {
            let stadium_uid: Option<i64> = row.get(0)?;
            let owner_club_uid: Option<i64> = row.get(1)?;
            let payload = row.get_ref(2)?.as_blob().map_err(rusqlite::Error::from)?;
            let json = archive.row(payload, row.get(3)?)?;
            let owned = owner_club_uid == Some(club_uid);
            if !owned && !json_array_has_i64(json, "home_club_uids", club_uid) {
                continue;
            }
            let value: serde_json::Value = serde_json::from_str(json).map_err(|error| {
                Error::WrongCatalog(format!("stadiums: invalid archived JSON: {error}"))
            })?;
            let is_home = value["home_club_uids"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|id| id.as_i64() == Some(club_uid)));
            if !owned && !is_home {
                continue;
            }
            if let Some(suid) = stadium_uid.or_else(|| value["uid"].as_i64())
                && !seen.insert(suid)
            {
                continue;
            }
            matched.push(value);
        }
        Ok(Some(matched))
    }

    // Callers supply only fixed, internal projection names. Decompress matching records alone.
    fn profile_rows(
        &self,
        save_id: i64,
        table: &str,
        column: &str,
        uid: i64,
    ) -> Result<Option<Vec<serde_json::Value>>> {
        let imported: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM imported_tables WHERE save_id = ?1 AND name = ?2)",
            params![save_id, table],
            |row| row.get(0),
        )?;
        if !imported {
            return Ok(None);
        }
        let spec = schema::table(table)?;
        let mut statement = self.connection.prepare(&format!(
            "SELECT payload, payload_bytes FROM {} WHERE save_id = ?1 AND {column} = ?2 ORDER BY ordinal", spec.sql))?;
        let mut rows = statement.query(params![save_id, uid])?;
        let mut archive = Archive::open(self, save_id, table)?;
        let mut decoded = Vec::new();
        while let Some(row) = rows.next()? {
            let payload = row.get_ref(0)?.as_blob().map_err(rusqlite::Error::from)?;
            let json = archive.row(payload, row.get(1)?)?;
            decoded.push(serde_json::from_str(json).map_err(|error| {
                Error::WrongCatalog(format!("{table}: invalid archived JSON: {error}"))
            })?);
        }
        Ok(Some(decoded))
    }

    /// One staff member's whole archived row, decoded with the staff table's dictionary, or
    /// `None` when the snapshot holds no staff member with that uid.
    pub fn staff_profile(&self, save_id: i64, uid: i64) -> Result<Option<String>> {
        self.require_snapshot(save_id)?;
        schema::table("staff")?;
        let record: Option<(Vec<u8>, i64)> = self
            .connection
            .query_row(
                "SELECT payload, payload_bytes FROM staff WHERE save_id = ?1 AND uid = ?2",
                params![save_id, uid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((payload, size)) = record else {
            return Ok(None);
        };
        let mut archive = Archive::open(self, save_id, "staff")?;
        Ok(Some(archive.row(&payload, size)?.to_owned()))
    }
}

/// The view a name asked for, so the window and the store cannot disagree about which table a
/// view reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Clubs,
    Staff,
}

impl View {
    /// The catalog table this view reads, which is also the kind its name search uses.
    pub fn table(self) -> &'static str {
        match self {
            View::Clubs => "clubs",
            View::Staff => "staff",
        }
    }

    /// This view's rows from one snapshot.
    pub fn read(self, catalog: &Catalog, save_id: i64) -> Result<CatalogTable> {
        match self {
            View::Clubs => catalog.club_table(save_id),
            View::Staff => catalog.staff_table(save_id),
        }
    }
}

/// Both views share the name search, so the app asks for a kind rather than a table name.
impl std::fmt::Display for View {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(self.table())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::insert_table;
    use crate::schema;
    use rusqlite::Connection;

    fn catalog() -> (Catalog, i64) {
        let mut connection = Connection::open_in_memory().unwrap();
        schema::initialize(&mut connection).unwrap();
        let mut catalog = Catalog { connection };
        let transaction = catalog.connection.transaction().unwrap();
        let save: i64 = transaction
            .execute(
                "INSERT INTO snapshots(source, save_name, game, build, size_bytes)
                 VALUES ('synthetic.fm', 'Sample', 'FM27', 'test', 1)",
                [],
            )
            .map(|_| transaction.last_insert_rowid())
            .unwrap();
        let clubs = [
            r#"{"uid":7,"unique_id":1487,"name":"Zeta FC","short_name":"Zeta","nation_id":3,"reputation":5000}"#,
            r#"{"uid":2,"name":"alpha United","short_name":"alpha","nation_id":null}"#,
        ];
        insert_table(
            &transaction,
            schema::table("clubs").unwrap(),
            save,
            &clubs.map(String::from),
        )
        .unwrap();
        let staff = [
            r#"{"uid":11,"name":"Ana Silva","unique_id":7711,"club_uid":7,"job":"manager","age":44,"ability":{"current":120,"potential":140}}"#,
            r#"{"uid":12,"name":"Bo Nunes","club_uid":99,"job":null,"ability":{"current":30}}"#,
        ];
        insert_table(
            &transaction,
            schema::table("staff").unwrap(),
            save,
            &staff.map(String::from),
        )
        .unwrap();
        transaction.commit().unwrap();
        (catalog, save)
    }

    #[test]
    fn clubs_arrive_in_name_order_with_empty_cells_left_empty() {
        let (catalog, save) = catalog();
        let table = catalog.club_table(save).unwrap();
        assert_eq!(table.headers, CLUB_HEADERS);
        assert_eq!(
            table.rows.iter().map(|row| row.uid).collect::<Vec<_>>(),
            [2, 7]
        );
        assert_eq!(table.rows[0].unique_id, None);
        assert_eq!(table.rows[0].club_uid, Some(2));
        assert_eq!(table.rows[1].unique_id, Some(1487));
        assert_eq!(table.rows[1].club_uid, Some(7));
        // A club whose reputation the save does not store has no cell, not a zero.
        assert_eq!(table.rows[0].cells[3], None);
        assert_eq!(table.rows[1].cells[3], Some(String::from("5000")));
    }

    #[test]
    fn portrait_projection_is_scoped_to_the_requested_snapshot() {
        let (catalog, save) = catalog();
        let rows = catalog.person_artwork_keys(save, true).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&(11, Some(7711))));
        assert!(rows.contains(&(12, None)));
        assert!(catalog.person_artwork_keys(save + 100, true).is_err());
    }

    #[test]
    fn staff_name_the_club_they_are_at_or_hold_no_club() {
        let (catalog, save) = catalog();
        let table = catalog.staff_table(save).unwrap();
        assert_eq!(table.headers, STAFF_HEADERS);
        assert_eq!(table.rows.len(), 2);
        let ana = &table.rows[0];
        assert_eq!(ana.unique_id, Some(7711));
        assert_eq!(ana.club_uid, Some(7));
        assert_eq!(ana.cells[0], Some(String::from("Ana Silva")));
        assert_eq!(ana.cells[1], Some(String::from("Zeta FC")));
        assert_eq!(ana.cells[4], Some(String::from("120")));
        assert_eq!(ana.cells[5], Some(String::from("140")));
        // A club uid no club claims leaves the name empty rather than showing the uid.
        let bo = &table.rows[1];
        assert_eq!(bo.unique_id, None);
        assert_eq!(bo.club_uid, Some(99));
        assert_eq!(bo.cells[1], None);
        assert_eq!(bo.cells[2], None);
        assert_eq!(bo.cells[5], None);
    }

    #[test]
    fn club_profile_finds_owned_and_rented_home_stadiums_without_duplicates() {
        let (mut catalog, save) = catalog();
        let tx = catalog.connection.transaction().unwrap();
        let stadiums = [
            // Owned by club 7 and also lists 7 as a home club: must appear once.
            r#"{"uid":501,"name":"Estádio Zeta","owner_club_uid":7,"home_club_uids":[7]}"#,
            // Municipal/shared stadium not owned by club 7, but club 7 plays home games there.
            r#"{"uid":502,"name":"Estádio Municipal","owner_club_uid":null,"home_club_uids":[2,7]}"#,
            // Duplicate row for uid 502 to ensure deduplication by uid.
            r#"{"uid":502,"name":"Estádio Municipal","owner_club_uid":null,"home_club_uids":[7]}"#,
            // Another club's ground: must not match club 7 (even though 70 contains '7').
            r#"{"uid":503,"name":"Alpha Park","owner_club_uid":2,"home_club_uids":[2,70]}"#,
        ];
        insert_table(
            &tx,
            schema::table("stadiums").unwrap(),
            save,
            &stadiums.map(String::from),
        )
        .unwrap();
        tx.commit().unwrap();

        let profile: serde_json::Value =
            serde_json::from_str(&catalog.club_profile(save, 7).unwrap().unwrap()).unwrap();
        let grounds = profile["stadiums"].as_array().unwrap();
        let uids: Vec<i64> = grounds
            .iter()
            .filter_map(|row| row["uid"].as_i64())
            .collect();
        assert_eq!(uids, [501, 502]);
    }

    #[test]
    fn club_profile_joins_only_the_selected_clubs_records_in_the_same_snapshot() {
        let (mut catalog, save) = catalog();
        let tx = catalog.connection.transaction().unwrap();
        for (table, rows) in [
            (
                "finances",
                vec![
                    r#"{"club_uid":7,"month":"2027-01","balance":100}"#,
                    r#"{"club_uid":2,"month":"2027-01","balance":999}"#,
                ],
            ),
            ("stadiums", vec![]),
            (
                "affiliates",
                vec![
                    r#"{"group_index":1,"club_uids":[2,7],"club_names":["Alpha","Zeta"]}"#,
                    r#"{"group_index":2,"club_uids":[2,9]}"#,
                ],
            ),
        ] {
            insert_table(
                &tx,
                schema::table(table).unwrap(),
                save,
                &rows.into_iter().map(String::from).collect::<Vec<_>>(),
            )
            .unwrap();
        }
        tx.execute("INSERT INTO snapshots(source, save_name, game, build, size_bytes) VALUES ('other.fm', 'other', 'FM27', '2700', 1)", []).unwrap();
        let other_save = tx.last_insert_rowid();
        insert_table(
            &tx,
            schema::table("finances").unwrap(),
            other_save,
            &[String::from(
                r#"{"club_uid":7,"month":"2027-01","balance":8888}"#,
            )],
        )
        .unwrap();
        tx.commit().unwrap();
        let profile: serde_json::Value =
            serde_json::from_str(&catalog.club_profile(save, 7).unwrap().unwrap()).unwrap();
        assert_eq!(profile["club"]["uid"], 7);
        assert_eq!(profile["finances"].as_array().unwrap().len(), 1);
        assert_eq!(profile["finances"][0]["balance"], 100);
        assert_eq!(profile["staff"].as_array().unwrap().len(), 1);
        assert_eq!(profile["staff"][0]["name"], "Ana Silva");
        assert_eq!(profile["affiliates"].as_array().unwrap().len(), 1);
        assert_eq!(profile["stadiums"], serde_json::json!([]));
        assert!(profile["facilities"].is_null());
        assert!(catalog.club_profile(save, 404).unwrap().is_none());
        assert!(catalog.club_profile(other_save + 1, 7).is_err());
    }

    #[test]
    fn a_staff_profile_is_the_whole_archived_row_of_that_uid() {
        let (catalog, save) = catalog();
        let json = catalog.staff_profile(save, 11).unwrap().unwrap();
        assert!(
            json.starts_with(r#"{"uid":11,"name":"Ana Silva""#),
            "{json}"
        );
        assert!(json.contains(r#""ability":{"current":120,"potential":140}"#));
        assert_eq!(catalog.staff_profile(save, 404).unwrap(), None);
    }

    #[test]
    fn a_migrated_catalog_reads_the_cells_its_columns_could_not_hold_from_the_archive() {
        let (catalog, save) = catalog();
        // A snapshot imported before the view columns existed: the columns are there, the
        // values in them are not.
        catalog
            .connection
            .execute_batch(
                "UPDATE staff SET age = NULL, current_ability = NULL, potential_ability = NULL;
                 UPDATE clubs SET short_name = NULL;",
            )
            .unwrap();
        let clubs = catalog.club_table(save).unwrap();
        assert_eq!(clubs.rows[1].cells[1], Some(String::from("Zeta")));
        let staff = catalog.staff_table(save).unwrap();
        let ana = &staff.rows[0];
        assert_eq!(ana.cells[3], Some(String::from("44")));
        assert_eq!(ana.cells[4], Some(String::from("120")));
        assert_eq!(ana.cells[5], Some(String::from("140")));
        // A field the archived row does not hold stays empty, rather than becoming a guess.
        assert_eq!(staff.rows[1].cells[5], None);
    }

    #[test]
    fn a_version_four_catalog_gains_the_view_columns_on_the_next_open() {
        let (mut catalog, save) = catalog();
        catalog
            .connection
            .execute_batch(
                "ALTER TABLE clubs DROP COLUMN short_name;
                 ALTER TABLE staff DROP COLUMN age;
                 ALTER TABLE staff DROP COLUMN current_ability;
                 ALTER TABLE staff DROP COLUMN potential_ability;
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        // The views still answer from the columns the catalog has, with the cells it cannot
        // hold left empty, rather than failing on a column that does not exist.
        assert_eq!(
            catalog.club_table(save).unwrap().rows[1].cells[1],
            Some(String::from("Zeta"))
        );
        schema::initialize(&mut catalog.connection).unwrap();
        assert_eq!(schema::check(&catalog.connection).unwrap(), 6);
        // The migration adds the columns; the rows it did not rewrite answer from the archive.
        assert_eq!(
            catalog.staff_table(save).unwrap().rows[0].cells[4],
            Some(String::from("120"))
        );
    }

    #[test]
    fn the_name_search_is_scoped_to_the_view_it_serves() {
        let (catalog, save) = catalog();
        assert_eq!(catalog.search_kind(save, "clubs", "zeta", 10).unwrap(), [7]);
        assert_eq!(catalog.search_kind(save, "staff", "ana", 10).unwrap(), [11]);
        assert!(
            catalog
                .search_kind(save, "staff", "zeta", 10)
                .unwrap()
                .is_empty()
        );
    }
}
