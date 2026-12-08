//! The player rows the app's table reads: the projected columns plus the fields that exist
//! only in the archived row, its club name, natural positions, contract and position ratings.
//!
//! The catalog stores a player's club as a uid and keeps the club name on the `clubs` row, so
//! the club name comes from the join rather than from decoding the payload twice. Positions
//! have no catalog column at all, and adding one would mean changing the schema every table
//! version shares, so they are read back out of the payload the import already archived.

use crate::{Catalog, Error, Result, schema};
use rusqlite::{OptionalExtension, params};

/// One player as the app lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerRow {
    pub uid: i64,
    /// The game's person UID, which portrait packs use; `uid` is the player row's own id.
    pub unique_id: Option<i64>,
    pub name: String,
    pub club_uid: Option<i64>,
    pub club: Option<String>,
    /// The player's club gender code (`0` = men's, `1` = women's), or `None` for free agents
    /// and clubs whose gender is unknown.
    pub club_gender: Option<i64>,
    pub nation_id: Option<i64>,
    pub age: Option<i64>,
    pub current_ability: i64,
    pub potential_ability: Option<i64>,
    /// Raw weekly wage units from the archived contract, when the contract names one.
    pub wage: Option<i64>,
    /// The archived contract's end date, ISO `YYYY-MM-DD`.
    pub contract_end: Option<String>,
    /// Raw transfer value units, from the projected column.
    pub transfer_value: Option<i64>,
    /// Natural position codes, best rating first, as the reader derived them.
    pub positions: Vec<String>,
    /// FM position code to familiarity (1..=20), in the archived `positions` order.
    pub position_ratings: Vec<(String, u8)>,
}

impl PlayerRow {
    /// The first natural position, which is the one the table shows.
    pub fn position(&self) -> &str {
        self.positions.first().map(String::as_str).unwrap_or("")
    }
}

/// One historical snapshot point of a player across a career's imported snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerProgressionPoint {
    pub save_id: i64,
    pub game_date: Option<String>,
    pub imported_at: String,
    pub age: Option<i64>,
    pub club: Option<String>,
    pub current_ability: Option<i64>,
    pub potential_ability: Option<i64>,
    pub transfer_value: Option<i64>,
    pub wage: Option<i64>,
    pub attributes: std::collections::BTreeMap<String, u8>,
}

impl Catalog {
    /// Retrieve one player's complete archived JSON profile by immutable snapshot and ordinal.
    ///
    /// The primary key (save_id, ordinal) makes this a single-row lookup. The expected UID
    /// guards against a stale/mismatched visual index. The payload is decoded with the same
    /// per-table zstd dictionary used by `players`, without reading the source .fm file or
    /// decompressing all the other players.
    pub fn player_profile(&self, save_id: i64, ordinal: i64, uid: i64) -> Result<Option<String>> {
        self.require_snapshot(save_id)?;
        let record: Option<(Vec<u8>, i64)> = self
            .connection
            .query_row(
                "SELECT payload, payload_bytes FROM players WHERE save_id = ?1 AND ordinal = ?2 AND uid = ?3",
                params![save_id, ordinal, uid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((payload, size)) = record else {
            return Ok(None);
        };
        if !(1..=crate::MAX_ROW_BYTES as i64).contains(&size) {
            return Err(Error::WrongCatalog(format!(
                "players: invalid profile length ({size} bytes)"
            )));
        }
        let dictionary: Vec<u8> = self.connection.query_row(
            "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = 'players'",
            [save_id],
            |row| row.get(0),
        )?;
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dictionary)?;
        let bytes = decoder.decompress(&payload, size as usize)?;
        if bytes.len() != size as usize {
            return Err(Error::WrongCatalog(
                "players: decoded profile length differs from its catalog entry".into(),
            ));
        }
        Ok(Some(String::from_utf8(bytes).map_err(|error| {
            Error::WrongCatalog(format!("players: profile is not UTF-8: {error}"))
        })?))
    }

    /// One player's archived JSON profile found by uid alone, for a caller that holds a uid
    /// rather than the row's place in the snapshot, or `None` when the snapshot holds no player
    /// with that uid.
    pub fn player_profile_by_uid(&self, save_id: i64, uid: i64) -> Result<Option<String>> {
        self.require_snapshot(save_id)?;
        let ordinal: Option<i64> = self
            .connection
            .query_row(
                "SELECT ordinal FROM players WHERE save_id = ?1 AND uid = ?2 LIMIT 1",
                params![save_id, uid],
                |row| row.get(0),
            )
            .optional()?;
        match ordinal {
            Some(ordinal) => self.player_profile(save_id, ordinal, uid),
            None => Ok(None),
        }
    }

    /// Every player of one snapshot, in the order its reader emitted them.
    ///
    /// The tabled columns come from the projection the import bound; the club name comes from
    /// the snapshot's own `clubs` rows, and the positions from the archived payload. Callers
    /// that need a name filter ask [`Catalog::search_players`] first and match the uids.
    pub fn players(&self, save_id: i64) -> Result<Vec<PlayerRow>> {
        self.require_snapshot(save_id)?;
        schema::table("players")?;
        let dictionary: Vec<u8> = self.connection.query_row(
            "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = 'players'",
            [save_id],
            |row| row.get(0),
        )?;
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dictionary)?;
        // The club names and genders come from one scan of the snapshot's clubs, not a correlated
        // subquery: SQLite answers that subquery from the clubs primary key and rescans every
        // club for every player, which measured 81 s over this snapshot instead of 0.6 s.
        let clubs = self.club_info(save_id)?;
        let mut statement = self.connection.prepare(
            "SELECT uid, unique_id, name, age, current_ability, potential_ability, club_uid,
                    nation_id, transfer_value, payload, payload_bytes
             FROM players WHERE save_id = ?1 ORDER BY ordinal",
        )?;
        let mut rows = statement.query([save_id])?;
        let mut players = Vec::new();
        while let Some(row) = rows.next()? {
            let uid: i64 = row.get(0)?;
            let unique_id: Option<i64> = row.get(1)?;
            let name: Option<String> = row.get(2)?;
            let age: Option<i64> = row.get(3)?;
            let current_ability: i64 = row.get(4)?;
            let potential_ability: Option<i64> = row.get(5)?;
            let club_uid: Option<i64> = row.get(6)?;
            let nation_id: Option<i64> = row.get(7)?;
            let transfer_value: Option<i64> = row.get(8)?;
            let compressed: &[u8] = row.get_ref(9)?.as_blob().map_err(rusqlite::Error::from)?;
            let size: i64 = row.get(10)?;
            if !(1..=crate::MAX_ROW_BYTES as i64).contains(&size) {
                return Err(Error::WrongCatalog(format!(
                    "players: invalid row length ({size} bytes)"
                )));
            }
            let json = decoder.decompress(compressed, size as usize)?;
            let json = std::str::from_utf8(&json).map_err(|error| {
                Error::WrongCatalog(format!("players: decoded row is not UTF-8: {error}"))
            })?;
            let (wage, contract_end) = archived_contract(json);
            let (club, club_gender) = club_uid
                .and_then(|uid| clubs.get(&uid))
                .map(|(club, gender)| (club.clone(), *gender))
                .unwrap_or((None, None));
            players.push(PlayerRow {
                uid,
                unique_id,
                name: name.unwrap_or_default(),
                club_uid,
                club,
                club_gender,
                nation_id,
                age,
                current_ability,
                potential_ability,
                wage,
                contract_end,
                transfer_value,
                positions: natural_positions(json),
                position_ratings: archived_position_ratings(json),
            });
        }
        Ok(players)
    }

    /// The snapshot's club names and genders by uid, the join the player table needs.
    ///
    /// Snapshots imported before `clubs.gender_code` was projected still carry `"gender_code"`
    /// inside their archived JSON payload, so a null column falls back to decoding it once per
    /// club without requiring a re-import.
    fn club_info(
        &self,
        save_id: i64,
    ) -> Result<std::collections::HashMap<i64, (Option<String>, Option<i64>)>> {
        let has_gender: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('clubs') WHERE name = 'gender_code')",
            [],
            |row| row.get(0),
        )?;
        let sql = if has_gender {
            "SELECT uid, name, gender_code, payload, payload_bytes FROM clubs WHERE save_id = ?1"
        } else {
            "SELECT uid, name, NULL, payload, payload_bytes FROM clubs WHERE save_id = ?1"
        };
        let mut statement = self.connection.prepare(sql)?;
        let mut rows = statement.query([save_id])?;
        let mut decoder: Option<Option<zstd::bulk::Decompressor<'static>>> = None;
        let mut clubs = std::collections::HashMap::new();
        while let Some(row) = rows.next()? {
            let uid: i64 = row.get(0)?;
            let name: Option<String> = row.get(1)?;
            let mut gender_code: Option<i64> = row.get(2)?;
            if gender_code.is_none() {
                let size: i64 = row.get(4)?;
                if (1..=crate::MAX_ROW_BYTES as i64).contains(&size) {
                    let decompressor = decoder.get_or_insert_with(|| {
                        self.connection
                            .query_row(
                                "SELECT dictionary FROM imported_tables
                                 WHERE save_id = ?1 AND name = 'clubs'",
                                [save_id],
                                |row| row.get::<_, Vec<u8>>(0),
                            )
                            .ok()
                            .and_then(|dict| zstd::bulk::Decompressor::with_dictionary(&dict).ok())
                    });
                    if let Some(decompressor) = decompressor.as_mut()
                        && let Ok(compressed) = row.get_ref(3)?.as_blob()
                        && let Ok(bytes) = decompressor.decompress(compressed, size as usize)
                        && let Ok(json) = std::str::from_utf8(&bytes)
                    {
                        gender_code = archived_gender_code(json);
                    }
                }
            }
            let gender = gender_code.filter(|code| matches!(code, 0 | 1));
            clubs.insert(uid, (name, gender));
        }
        Ok(clubs)
    }

    /// The snapshot's club names by uid, the join the staff table needs.
    pub(crate) fn club_names(
        &self,
        save_id: i64,
    ) -> Result<std::collections::HashMap<i64, String>> {
        let mut statement = self
            .connection
            .prepare("SELECT uid, name FROM clubs WHERE save_id = ?1")?;
        let mut rows = statement.query([save_id])?;
        let mut clubs = std::collections::HashMap::new();
        while let Some(row) = rows.next()? {
            let uid: i64 = row.get(0)?;
            if let Some(name) = row.get::<_, Option<String>>(1)? {
                clubs.insert(uid, name);
            }
        }
        Ok(clubs)
    }

    /// Player uids whose name matches, with the same prefix and accent folding as
    /// [`Catalog::search`], restricted to players.
    ///
    /// The app's table asks for only players, and `search` also ranks staff, club and stadium
    /// names, which at a small limit would crowd the players out of the answer. The stored kind
    /// is the table name, `players`.
    pub fn search_players(&self, save_id: i64, name: &str, limit: u32) -> Result<Vec<i64>> {
        self.search_kind(save_id, "players", name, limit)
    }

    /// One player's `player-season-history` rows in one snapshot, in the reader's order, or
    /// `None` when that snapshot was imported without the table.
    ///
    /// The rows are found by the projected `player_uid` column, so only this player's payloads
    /// are decompressed; the table has no index on it, which costs one scan of the snapshot's
    /// projected rows rather than a decode of all of them.
    pub fn player_season_history(
        &self,
        save_id: i64,
        player_uid: i64,
    ) -> Result<Option<Vec<String>>> {
        const NAME: &str = "player-season-history";
        let table = schema::table(NAME)?;
        self.require_snapshot(save_id)?;
        let dictionary: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = ?2",
                params![save_id, NAME],
                |row| row.get(0),
            )
            .optional()?;
        let Some(dictionary) = dictionary else {
            return Ok(None);
        };
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dictionary)?;
        let sql = format!(
            "SELECT payload, payload_bytes FROM {} WHERE save_id = ?1 AND player_uid = ?2
             ORDER BY ordinal",
            table.sql,
        );
        let mut statement = self.connection.prepare(&sql)?;
        let mut rows = statement.query(params![save_id, player_uid])?;
        let mut decoded = Vec::new();
        while let Some(row) = rows.next()? {
            let compressed: &[u8] = row.get_ref(0)?.as_blob().map_err(rusqlite::Error::from)?;
            let size: i64 = row.get(1)?;
            if !(1..=crate::MAX_ROW_BYTES as i64).contains(&size) {
                return Err(Error::WrongCatalog(format!(
                    "{NAME}: invalid row length ({size} bytes)"
                )));
            }
            let bytes = decoder.decompress(compressed, size as usize)?;
            if bytes.len() != size as usize {
                return Err(Error::WrongCatalog(format!(
                    "{NAME}: decoded row length differs from its catalog entry"
                )));
            }
            decoded.push(String::from_utf8(bytes).map_err(|error| {
                Error::WrongCatalog(format!("{NAME}: decoded row is not UTF-8: {error}"))
            })?);
        }
        Ok(Some(decoded))
    }

    /// Track one player's CA, PA, value, wage and attributes across every snapshot of `career_name`
    /// in chronological in-game date order (oldest -> newest). Decompresses at most one row per
    /// snapshot.
    pub fn player_progression(
        &self,
        career_name: &str,
        player_uid: i64,
    ) -> Result<Vec<PlayerProgressionPoint>> {
        let mut snap_stmt = self.connection.prepare(
            "SELECT id, game_date, imported_at FROM snapshots
             WHERE save_name = ?1
             ORDER BY (game_date IS NULL) ASC, game_date ASC, id ASC",
        )?;
        let snapshots: Vec<(i64, Option<String>, String)> = snap_stmt
            .query_map([career_name], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut points = Vec::new();
        for (save_id, game_date, imported_at) in snapshots {
            let dictionary: Option<Vec<u8>> = self
                .connection
                .query_row(
                    "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = 'players'",
                    [save_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(dictionary) = dictionary else {
                continue;
            };
            let row: Option<(
                Option<i64>,
                Option<i64>,
                Option<i64>,
                Option<i64>,
                Vec<u8>,
                i64,
            )> = self
                .connection
                .query_row(
                    "SELECT age, current_ability, potential_ability, transfer_value, payload, payload_bytes
                     FROM players WHERE save_id = ?1 AND uid = ?2 LIMIT 1",
                    params![save_id, player_uid],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    },
                )
                .optional()?;
            let Some((age, ca, pa, value, compressed, size)) = row else {
                continue;
            };
            if !(1..=crate::MAX_ROW_BYTES as i64).contains(&size) {
                continue;
            }
            let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dictionary)?;
            let Ok(bytes) = decoder.decompress(&compressed, size as usize) else {
                continue;
            };
            let Ok(json_str) = String::from_utf8(bytes) else {
                continue;
            };
            let (wage, _) = archived_contract(&json_str);
            let parsed: serde_json::Value =
                serde_json::from_str(&json_str).unwrap_or(serde_json::Value::Null);
            let club = parsed
                .get("club_name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let mut attributes = std::collections::BTreeMap::new();
            if let Some(map) = parsed
                .get("attributes")
                .and_then(serde_json::Value::as_object)
            {
                for (k, v) in map {
                    if let Some(n) = v.as_u64()
                        && n <= 20
                    {
                        attributes.insert(k.clone(), n as u8);
                    }
                }
            }
            points.push(PlayerProgressionPoint {
                save_id,
                game_date,
                imported_at,
                age,
                club,
                current_ability: ca,
                potential_ability: pa,
                transfer_value: value,
                wage,
                attributes,
            });
        }
        Ok(points)
    }
}

/// Natural position codes out of an archived player row.
///
/// The payload is written by this project's own encoder, so the array is a run of plain
/// lowercase codes; a row that does not hold the key, or holds something else, yields no
/// positions rather than a guess.
fn natural_positions(json: &str) -> Vec<String> {
    const KEY: &str = "\"natural_positions\":[";
    let Some(at) = json.find(KEY) else {
        return Vec::new();
    };
    let mut rest = &json[at + KEY.len()..];
    let mut positions = Vec::new();
    loop {
        rest = rest.trim_start_matches([' ', ',']);
        if rest.starts_with(']') {
            break;
        }
        let Some(inner) = rest.strip_prefix('"') else {
            break;
        };
        let Some(end) = inner.find('"') else {
            break;
        };
        positions.push(inner[..end].to_owned());
        rest = &inner[end + 1..];
    }
    positions
}

/// The FM position codes, in the order the archived `positions` object writes them.
const POSITION_CODES: [(&str, &str); 15] = [
    ("gk", "GK"),
    ("sw", "SW"),
    ("dl", "DL"),
    ("dc", "DC"),
    ("dr", "DR"),
    ("dm", "DM"),
    ("ml", "ML"),
    ("mc", "MC"),
    ("mr", "MR"),
    ("aml", "AML"),
    ("amc", "AMC"),
    ("amr", "AMR"),
    ("stc", "STC"),
    ("wbl", "WBL"),
    ("wbr", "WBR"),
];

/// `(wage, end)` out of an archived player row's contract.
///
/// A row without a contract, or with a null one, yields two `None`s. Only the contract's own
/// top-level fields are read: its registration chain repeats both names for past clubs, and
/// those are not the player's current terms. Malformed JSON omits both rather than panicking.
fn archived_contract(json: &str) -> (Option<i64>, Option<String>) {
    let Some(contract) = archived_object(json, "contract") else {
        return (None, None);
    };
    let number = |key: &str| contract.get(key).and_then(serde_json::Value::as_i64);
    let wage = number("wage");
    let end = contract
        .get("end")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    (wage, end)
}

/// Top-level `"gender_code"` out of an archived club row, or `None` when absent or null.
fn archived_gender_code(json: &str) -> Option<i64> {
    const KEY: &str = "\"gender_code\":";
    let rest = json[json.find(KEY)? + KEY.len()..].trim_start();
    let end = rest
        .find(|character: char| !character.is_ascii_digit() && character != '-')
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The familiarity rating of every position the archived object rates within 1..=20.
///
/// A missing object, a value that is not a number, or a rating outside the game's own 1..=20
/// range omits that position instead of clamping it or guessing. The order is the object's
/// written order, not the rating, so a caller sees the same 15 codes in the same places.
fn archived_position_ratings(json: &str) -> Vec<(String, u8)> {
    let Some(positions) = archived_object(json, "positions") else {
        return Vec::new();
    };
    let Some(positions) = positions.as_object() else {
        return Vec::new();
    };
    POSITION_CODES
        .iter()
        .filter_map(|(key, code)| {
            let rating = u8::try_from(positions.get(*key)?.as_u64()?).ok()?;
            (1..=20)
                .contains(&rating)
                .then(|| ((*code).to_owned(), rating))
        })
        .collect()
}

/// The JSON object that a top-level archived key holds, parsed without decoding the rest of
/// the row a second time.
///
/// The player payload is one flat object whose `positions` and `contract` keys each hold an
/// object; the contract nests further, so its slice is found by matching braces while skipping
/// strings. A missing key, a null value or a truncated object yields `None`.
fn archived_object(json: &str, key: &str) -> Option<serde_json::Value> {
    let pattern = format!("\"{key}\":");
    let at = json.find(&pattern)? + pattern.len();
    let rest = json[at..].trim_start();
    if !rest.starts_with('{') {
        return None;
    }
    let end = object_end(rest)?;
    serde_json::from_str(&rest[..end]).ok()
}

/// The byte just past the `}` that closes the object starting at `text[0]`.
fn object_end(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, character) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        match character {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{archived_contract, archived_position_ratings, natural_positions};
    use crate::Catalog;
    use crate::ingest::insert_table;
    use crate::schema;
    use rusqlite::Connection;

    #[test]
    fn a_players_season_history_is_his_rows_alone_and_none_when_not_imported() {
        let mut connection = Connection::open_in_memory().unwrap();
        schema::initialize(&mut connection).unwrap();
        let mut catalog = Catalog { connection };
        let transaction = catalog.connection.transaction().unwrap();
        let snapshot = |transaction: &rusqlite::Transaction| -> i64 {
            transaction
                .execute(
                    "INSERT INTO snapshots(source, save_name, game, build, size_bytes)
                     VALUES ('synthetic.fm', 'Sample', 'FM27', 'test', 1)",
                    [],
                )
                .map(|_| transaction.last_insert_rowid())
                .unwrap()
        };
        let with = snapshot(&transaction);
        let without = snapshot(&transaction);
        let season = |player: u32, year: u32, goals: u32| {
            format!(
                r#"{{"player_uid":{player},"club_uid":7,"season_year":{year},"kind":"league","goals":{goals}}}"#
            )
        };
        let rows = [season(1, 2026, 3), season(2, 2026, 9), season(1, 2027, 5)];
        insert_table(
            &transaction,
            schema::table("player-season-history").unwrap(),
            with,
            &rows,
        )
        .unwrap();
        transaction.commit().unwrap();

        let history = catalog.player_season_history(with, 1).unwrap();
        assert_eq!(history, Some(vec![rows[0].clone(), rows[2].clone()]));
        assert_eq!(
            catalog.player_season_history(with, 3).unwrap(),
            Some(vec![])
        );
        assert_eq!(catalog.player_season_history(without, 1).unwrap(), None);
        assert!(catalog.player_season_history(999, 1).is_err());
    }

    #[test]
    fn rows_carry_their_club_positions_and_only_players_match_the_name_search() {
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
        let row = |uid: u32, name: &str, extra: &str| {
            format!(r#"{{"uid":{uid},"name":"{name}"{extra}}}"#)
        };
        let players = [
            row(
                1,
                "João Silva",
                r#","nation_id":42,"age":30,"club_uid":7,"ability":{"current":100,"potential":150},"natural_positions":["DC","DM"],"positions":{"gk":0,"sw":0,"dl":0,"dc":18,"dr":0,"dm":15,"ml":0,"mc":12,"mr":0,"aml":0,"amc":0,"amr":0,"stc":0,"wbl":0,"wbr":0},"transfer_value":2500000,"contract":{"wage":12000,"end":"2028-06-30","chain":[{"wage":1,"end":"2020-06-30"}]}"#,
            ),
            row(2, "No Positions", r#","ability":{"current":40}"#),
        ];
        insert_table(
            &transaction,
            schema::table("players").unwrap(),
            save,
            &players,
        )
        .unwrap();
        let clubs = [row(7, "FC Porto", r#","nation_id":1"#)];
        insert_table(&transaction, schema::table("clubs").unwrap(), save, &clubs).unwrap();
        let staff = [row(3, "Silva Coach", "")];
        insert_table(&transaction, schema::table("staff").unwrap(), save, &staff).unwrap();
        transaction.commit().unwrap();

        let rows = catalog.players(save).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "João Silva");
        assert_eq!(rows[0].club.as_deref(), Some("FC Porto"));
        assert_eq!(rows[0].positions, ["DC", "DM"]);
        assert_eq!(rows[0].position(), "DC");
        assert_eq!(rows[0].current_ability, 100);
        assert_eq!(rows[0].potential_ability, Some(150));
        assert_eq!(rows[0].nation_id, Some(42));
        assert_eq!(rows[0].transfer_value, Some(2_500_000));
        assert_eq!(rows[0].wage, Some(12_000));
        assert_eq!(rows[0].contract_end.as_deref(), Some("2028-06-30"));
        assert_eq!(
            rows[0].position_ratings,
            [
                (String::from("DC"), 18),
                (String::from("DM"), 15),
                (String::from("MC"), 12),
            ]
        );
        assert_eq!(rows[1].nation_id, None);
        assert_eq!(rows[1].wage, None);
        assert_eq!(rows[1].contract_end, None);
        assert!(rows[1].positions.is_empty());
        assert!(rows[1].position_ratings.is_empty());

        // The staff row carries the same name but is not a player.
        assert_eq!(catalog.search_players(save, "silva", 10).unwrap(), [1]);
        assert_eq!(
            catalog.search_players(save, "  ", 10).unwrap(),
            Vec::<i64>::new()
        );

        let profile = catalog.player_profile(save, 0, 1).unwrap().unwrap();
        assert!(profile.contains("\"natural_positions\":[\"DC\",\"DM\"]"));
        assert!(profile.contains("\"name\":\"João Silva\""));
        assert!(catalog.player_profile(save, 0, 3).unwrap().is_none());
        assert!(catalog.player_profile(save, 1, 1).unwrap().is_none());
        assert!(matches!(
            catalog.player_profile(save + 999, 0, 1),
            Err(crate::Error::MissingSnapshot(_))
        ));
    }

    #[test]
    fn positions_are_read_from_the_archived_array() {
        let row = r#"{"uid":1,"club_name":"A \"B\"","natural_positions":["dc","dm"],"age":20}"#;
        assert_eq!(natural_positions(row), ["dc", "dm"]);

        let empty = r#"{"uid":1,"natural_positions":[],"age":20}"#;
        assert!(natural_positions(empty).is_empty());

        // A row written before positions existed, or with the key removed, has none.
        assert!(natural_positions(r#"{"uid":1,"age":20}"#).is_empty());
        assert!(natural_positions(r#"{"natural_positions":null}"#).is_empty());
    }

    #[test]
    fn contract_terms_are_read_from_the_top_level_object() {
        let row = r#"{"uid":1,"contract":{"wage":9000,"end":"2027-06-30",
            "chain":[{"wage":100,"end":"2019-06-30"}]}}"#;
        assert_eq!(
            archived_contract(row),
            (Some(9000), Some(String::from("2027-06-30")))
        );

        // A missing, null or malformed contract has no terms, and neither does a row whose
        // fields are null rather than absent.
        assert_eq!(archived_contract(r#"{"uid":1}"#), (None, None));
        assert_eq!(
            archived_contract(r#"{"uid":1,"contract":null}"#),
            (None, None)
        );
        assert_eq!(
            archived_contract(r#"{"uid":1,"contract":{"wage":null,"end":null}}"#),
            (None, None)
        );
        assert_eq!(
            archived_contract(r#"{"uid":1,"contract":{"wage":12"#),
            (None, None)
        );
        // A `contract` key inside a string or a nested object is not the top-level one.
        assert_eq!(
            archived_contract(r#"{"name":"no contract here"}"#),
            (None, None)
        );
    }

    #[test]
    fn position_ratings_keep_only_the_fm_range_in_the_archived_order() {
        let row = r#"{"uid":1,"positions":{"gk":0,"sw":1,"dl":21,"dc":18,"dr":20,"dm":15,
            "ml":0,"mc":12,"mr":0,"aml":0,"amc":0,"amr":0,"stc":17,"wbl":0,"wbr":0}}"#;
        assert_eq!(
            archived_position_ratings(row),
            [
                (String::from("SW"), 1),
                (String::from("DC"), 18),
                (String::from("DR"), 20),
                (String::from("DM"), 15),
                (String::from("MC"), 12),
                (String::from("STC"), 17),
            ]
        );

        // No object, a null one, a value that is not a number and malformed JSON all omit
        // positions instead of panicking or clamping the rating.
        assert!(archived_position_ratings(r#"{"uid":1}"#).is_empty());
        assert!(archived_position_ratings(r#"{"positions":null}"#).is_empty());
        assert!(archived_position_ratings(r#"{"positions":[1,2]}"#).is_empty());
        assert!(archived_position_ratings(r#"{"positions":{"dc":"high"}}"#).is_empty());
        assert!(archived_position_ratings(r#"{"positions":{"dc":18"#).is_empty());
    }

    #[test]
    fn players_carry_club_gender_from_column_or_archive() {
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
            String::from(r#"{"uid":10,"name":"SL Benfica","gender":"men","gender_code":0}"#),
            String::from(
                r#"{"uid":20,"name":"SL Benfica Women","gender":"women","gender_code":1}"#,
            ),
        ];
        insert_table(&transaction, schema::table("clubs").unwrap(), save, &clubs).unwrap();
        let players = [
            String::from(r#"{"uid":1,"name":"João","club_uid":10,"ability":{"current":150}}"#),
            String::from(r#"{"uid":2,"name":"Kika","club_uid":20,"ability":{"current":150}}"#),
            String::from(r#"{"uid":3,"name":"Livre","club_uid":null,"ability":{"current":120}}"#),
        ];
        insert_table(
            &transaction,
            schema::table("players").unwrap(),
            save,
            &players,
        )
        .unwrap();
        transaction.commit().unwrap();

        let rows = catalog.players(save).unwrap();
        assert_eq!(rows[0].club_gender, Some(0));
        assert_eq!(rows[1].club_gender, Some(1));
        assert_eq!(rows[2].club_gender, None);

        // Simulate a snapshot imported before `clubs.gender_code` was projected: the value is
        // still recovered from the archived club payload.
        catalog
            .connection
            .execute(
                "UPDATE clubs SET gender_code = NULL WHERE save_id = ?1",
                [save],
            )
            .unwrap();
        let rows = catalog.players(save).unwrap();
        assert_eq!(rows[0].club_gender, Some(0));
        assert_eq!(rows[1].club_gender, Some(1));
        assert_eq!(rows[2].club_gender, None);
    }

    #[test]
    fn player_progression_tracks_player_across_career_snapshots_oldest_first() {
        let mut connection = Connection::open_in_memory().unwrap();
        schema::initialize(&mut connection).unwrap();
        let mut catalog = Catalog { connection };
        let tx = catalog.connection.transaction().unwrap();
        let s2: i64 = tx
            .execute(
                "INSERT INTO snapshots(source, save_name, game, build, game_date, size_bytes)
                 VALUES ('late.fm', 'Benfica', 'FM27', 'test', '2028-05-01', 1)",
                [],
            )
            .map(|_| tx.last_insert_rowid())
            .unwrap();
        let s1: i64 = tx
            .execute(
                "INSERT INTO snapshots(source, save_name, game, build, game_date, size_bytes)
                 VALUES ('early.fm', 'Benfica', 'FM27', 'test', '2027-08-01', 1)",
                [],
            )
            .map(|_| tx.last_insert_rowid())
            .unwrap();
        insert_table(
            &tx,
            schema::table("players").unwrap(),
            s1,
            &[String::from(
                r#"{"uid":42,"name":"Silva","club_name":"SL Benfica","age":21,"ability":{"current":145,"potential":175},"transfer_value":30000000,"contract":{"wage":40000},"attributes":{"passing":13,"tackling":15}}"#,
            )],
        )
        .unwrap();
        insert_table(
            &tx,
            schema::table("players").unwrap(),
            s2,
            &[String::from(
                r#"{"uid":42,"name":"Silva","club_name":"SL Benfica","age":22,"ability":{"current":156,"potential":175},"transfer_value":52000000,"contract":{"wage":65000},"attributes":{"passing":15,"tackling":17}}"#,
            )],
        )
        .unwrap();
        tx.commit().unwrap();

        let prog = catalog.player_progression("Benfica", 42).unwrap();
        assert_eq!(prog.len(), 2);
        assert_eq!(prog[0].game_date.as_deref(), Some("2027-08-01"));
        assert_eq!(prog[0].current_ability, Some(145));
        assert_eq!(prog[0].attributes.get("passing"), Some(&13));
        assert_eq!(prog[1].game_date.as_deref(), Some("2028-05-01"));
        assert_eq!(prog[1].current_ability, Some(156));
        assert_eq!(prog[1].wage, Some(65000));
        assert_eq!(prog[1].attributes.get("passing"), Some(&15));
    }
}
