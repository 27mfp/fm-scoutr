//! What the window shows for a nation.
//!
//! **No save holds a nation name**, so each save stores a `nations` table mapping save-local
//! `nation_id` positions to stable Football Manager `database_id`s. Scoutr ships a built-in
//! `database_id` table for FIFA/FM nations, and a user-supplied two-column `database_id,name` CSV
//! at `$FM_SCOUTR_NATIONS` or in the app's data directory (`nations.csv`) always takes precedence.
//! Unmapped nations fall back to their numeric id with a tooltip explaining why.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;

use fm_core::paths;

/// Why a nation shows as a number, for a tooltip beside it.
pub(crate) const UNNAMED: &str = "The save stores no nation names. This is the nation's position \
     in the save's own nations table, the same number every table in this save uses for it. \
     Names appear when a nation name map is available.";

/// A nation as a view shows it: its text and the note that explains it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NationLabel {
    pub text: String,
    pub note: &'static str,
}

/// Built-in lookup table of Football Manager nation `database_id`s.
///
/// Entries in a user's `nations.csv` always override this table.
pub fn builtin_name(database_id: i64) -> Option<&'static str> {
    match database_id {
        // Africa (CAF)
        5 => Some("Algeria"),
        6 => Some("Angola"),
        7 => Some("Benin"),
        8 => Some("Botswana"),
        9 => Some("Burkina Faso"),
        10 => Some("Burundi"),
        11 => Some("Cameroon"),
        12 => Some("Cape Verde"),
        13 => Some("Central African Republic"),
        14 => Some("Chad"),
        15 => Some("Djibouti"),
        16 => Some("Egypt"),
        17 => Some("Equatorial Guinea"),
        18 => Some("Ethiopia"),
        19 => Some("Gabon"),
        20 => Some("Gambia"),
        21 => Some("Ghana"),
        22 => Some("Guinea"),
        23 => Some("Guinea-Bissau"),
        24 => Some("Ivory Coast"),
        25 => Some("Kenya"),
        26 => Some("Lesotho"),
        27 => Some("Liberia"),
        28 => Some("Libya"),
        29 => Some("Madagascar"),
        30 => Some("Malawi"),
        31 => Some("Mali"),
        32 => Some("Mauritania"),
        33 => Some("Mauritius"),
        34 => Some("Morocco"),
        35 => Some("Mozambique"),
        36 => Some("Namibia"),
        37 => Some("Niger"),
        38 => Some("Nigeria"),
        39 => Some("Rwanda"),
        40 => Some("São Tomé & Príncipe"),
        41 => Some("Senegal"),
        42 => Some("Seychelles"),
        43 => Some("Sierra Leone"),
        44 => Some("Somalia"),
        45 => Some("South Africa"),
        46 => Some("Sudan"),
        47 => Some("Eswatini"),
        48 => Some("Tanzania"),
        49 => Some("Congo"),
        50 => Some("Togo"),
        51 => Some("Tunisia"),
        52 => Some("Uganda"),
        53 => Some("DR Congo"),
        54 => Some("Zambia"),
        55 => Some("Zimbabwe"),

        // Asia (AFC)
        106 => Some("Afghanistan"),
        107 => Some("Bahrain"),
        108 => Some("Bangladesh"),
        109 => Some("Brunei"),
        110 => Some("China"),
        111 => Some("Hong Kong"),
        112 => Some("India"),
        113 => Some("Indonesia"),
        114 => Some("Iran"),
        115 => Some("Iraq"),
        116 => Some("Japan"),
        117 => Some("Jordan"),
        118 => Some("Cambodia"),
        119 => Some("Kazakhstan"),
        120 => Some("Kuwait"),
        121 => Some("Kyrgyzstan"),
        122 => Some("Laos"),
        123 => Some("Lebanon"),
        124 => Some("Macau"),
        125 => Some("Malaysia"),
        126 => Some("Maldives"),
        127 => Some("Myanmar"),
        128 => Some("Nepal"),
        129 => Some("North Korea"),
        130 => Some("Oman"),
        131 => Some("Pakistan"),
        132 => Some("Qatar"),
        133 => Some("Saudi Arabia"),
        134 => Some("Singapore"),
        135 => Some("South Korea"),
        136 => Some("Sri Lanka"),
        137 => Some("Syria"),
        138 => Some("Chinese Taipei"),
        139 => Some("Tajikistan"),
        140 => Some("Thailand"),
        141 => Some("Philippines"),
        142 => Some("Turkmenistan"),
        143 => Some("United Arab Emirates"),
        144 => Some("Uzbekistan"),
        145 => Some("Vietnam"),
        146 => Some("Yemen"),

        // North & Central America / Caribbean (CONCACAF)
        359 => Some("Antigua & Barbuda"),
        360 => Some("Aruba"),
        361 => Some("Barbados"),
        362 => Some("Belize"),
        363 => Some("Bermuda"),
        364 => Some("Canada"),
        365 => Some("Cayman Islands"),
        366 => Some("Costa Rica"),
        367 => Some("Cuba"),
        368 => Some("Dominica"),
        370 => Some("El Salvador"),
        371 => Some("Grenada"),
        373 => Some("Guatemala"),
        374 => Some("Guyana"),
        375 => Some("Haiti"),
        376 => Some("Honduras"),
        377 => Some("Jamaica"),
        379 => Some("Mexico"),
        380 => Some("Curaçao"),
        381 => Some("Nicaragua"),
        382 => Some("Panama"),
        383 => Some("Puerto Rico"),
        384 => Some("Saint Lucia"),
        385 => Some("Saint Kitts & Nevis"),
        386 => Some("Saint Vincent & the Grenadines"),
        387 => Some("Suriname"),
        388 => Some("Bahamas"),
        389 => Some("Trinidad & Tobago"),
        390 => Some("United States"),

        // Europe (UEFA)
        752 => Some("Albania"),
        753 => Some("Andorra"),
        754 => Some("Armenia"),
        755 => Some("Austria"),
        756 => Some("Azerbaijan"),
        757 => Some("Belgium"),
        758 => Some("Belarus"),
        759 => Some("Bosnia & Herzegovina"),
        760 => Some("Bulgaria"),
        761 => Some("Croatia"),
        762 => Some("Cyprus"),
        763 => Some("Czechia"),
        764 => Some("Denmark"),
        765 => Some("England"),
        766 => Some("Estonia"),
        767 => Some("Faroe Islands"),
        768 => Some("Finland"),
        769 => Some("France"),
        770 => Some("Georgia"),
        771 => Some("Germany"),
        772 => Some("Greece"),
        773 => Some("Hungary"),
        774 => Some("Iceland"),
        775 => Some("Israel"),
        776 => Some("Italy"),
        777 => Some("Latvia"),
        778 => Some("Liechtenstein"),
        779 => Some("Lithuania"),
        780 => Some("Luxembourg"),
        781 => Some("North Macedonia"),
        782 => Some("Malta"),
        783 => Some("Moldova"),
        784 => Some("Netherlands"),
        785 => Some("Northern Ireland"),
        786 => Some("Norway"),
        787 => Some("Poland"),
        788 => Some("Portugal"),
        789 => Some("Republic of Ireland"),
        790 => Some("Romania"),
        791 => Some("Russia"),
        792 => Some("San Marino"),
        793 => Some("Scotland"),
        794 => Some("Slovakia"),
        795 => Some("Slovenia"),
        796 => Some("Spain"),
        797 => Some("Sweden"),
        798 => Some("Switzerland"),
        799 => Some("Turkey"),
        800 => Some("Ukraine"),
        801 => Some("Wales"),
        802 => Some("Serbia"),

        // Oceania (OFC / Australia)
        1435 => Some("Australia"),
        1436 => Some("Cook Islands"),
        1437 => Some("Fiji"),
        1438 => Some("New Zealand"),
        1439 => Some("Papua New Guinea"),
        1440 => Some("Solomon Islands"),
        1441 => Some("Tahiti"),
        1442 => Some("Tonga"),
        1443 => Some("Vanuatu"),
        1444 => Some("Samoa"),

        // South America (CONMEBOL) & Palestine
        1649 => Some("Argentina"),
        1650 => Some("Bolivia"),
        1651 => Some("Brazil"),
        1652 => Some("Chile"),
        1653 => Some("Colombia"),
        1654 => Some("Ecuador"),
        1655 => Some("Paraguay"),
        1656 => Some("Peru"),
        1657 => Some("Uruguay"),
        1658 => Some("Venezuela"),
        1662 => Some("Palestine"),

        // Additional FIFA / regional nations
        129_504 => Some("American Samoa"),
        129_505 => Some("Mongolia"),
        129_508 => Some("Guam"),
        129_511 => Some("Eritrea"),
        129_514 => Some("Anguilla"),
        129_517 => Some("British Virgin Islands"),
        129_520 => Some("Montserrat"),
        129_523 => Some("U.S. Virgin Islands"),
        129_526 => Some("Turks & Caicos Islands"),
        129_532 => Some("New Caledonia"),
        131_012 => Some("Bhutan"),
        142_527 => Some("Dominican Republic"),
        209_002 => Some("Kiribati"),
        214_394 => Some("Gibraltar"),
        214_395 => Some("Bonaire"),
        215_446 => Some("Crimea"),
        217_945 => Some("Kosovo"),
        917_496 => Some("French Guiana"),
        917_498 => Some("Guadeloupe"),
        917_502 => Some("Martinique"),
        917_506 => Some("Sint Maarten"),
        917_508 => Some("Saint Martin"),
        917_510 => Some("Réunion"),
        918_740 => Some("Mayotte"),
        918_745 => Some("Wallis & Futuna"),
        918_748 => Some("Saint Pierre & Miquelon"),
        919_586 => Some("Comoros"),
        5_626_837 => Some("Timor-Leste"),
        13_100_103 => Some("Zanzibar"),
        13_113_220 => Some("South Sudan"),
        15_064_643 => Some("Micronesia"),
        23_008_660 => Some("Northern Mariana Islands"),
        23_088_616 => Some("Tuvalu"),
        62_002_127 => Some("Montenegro"),
        82_082_526 => Some("Saint Barthélemy"),

        _ => None,
    }
}

static NATION_MAP: OnceLock<HashMap<i64, String>> = OnceLock::new();

fn nation_map() -> &'static HashMap<i64, String> {
    NATION_MAP.get_or_init(|| {
        let path = choose_path(
            paths::env_override("FM_SCOUTR_NATIONS", "FM_SCOUT_NATIONS"),
            std::env::var_os("XDG_DATA_HOME"),
            std::env::var_os("HOME"),
        );
        path.and_then(|p| std::fs::read_to_string(p).ok())
            .map(|text| parse_csv(&text))
            .unwrap_or_default()
    })
}

fn choose_path(
    override_path: Option<OsString>,
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = override_path {
        let p = PathBuf::from(path);
        return p.is_file().then_some(p);
    }
    let data = xdg_data_home
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".local/share")))?;
    let path = paths::data_path(&data, "nations.csv");
    path.is_file().then_some(path)
}

/// Parse a simple two-column `database_id,name` CSV (skipping blank lines, `#` comments and header rows).
pub(crate) fn parse_csv(text: &str) -> HashMap<i64, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((id_str, name_str)) = trimmed.split_once(',') else {
            continue;
        };
        let Ok(id) = id_str.trim().parse::<i64>() else {
            continue;
        };
        let name = name_str.trim().trim_matches('"').trim();
        if !name.is_empty() {
            map.insert(id, name.to_string());
        }
    }
    map
}

/// Look up a save-local nation id in a snapshot's resolved nation map.
pub fn resolve_name(map: &HashMap<i64, String>, nation_id: i64) -> Option<String> {
    map.get(&nation_id).cloned()
}

/// Resolve a nation id using a supplied map, falling back to the raw id.
pub(crate) fn label_with_map(nation_id: Option<i64>, map: &HashMap<i64, String>) -> NationLabel {
    match nation_id {
        None => NationLabel {
            text: String::from("—"),
            note: UNNAMED,
        },
        Some(id) => {
            if let Some(name) = resolve_name(map, id) {
                NationLabel {
                    text: name,
                    note: "",
                }
            } else {
                NationLabel {
                    text: id.to_string(),
                    note: UNNAMED,
                }
            }
        }
    }
}

/// The label for a nation field: its mapped name when `nations.csv` names it, else the id, or a
/// dash where the save records none.
pub(crate) fn label(nation_id: Option<i64>) -> NationLabel {
    label_with_map(nation_id, &HashMap::new())
}

/// The note for a column header that holds a nation, if it does.
pub(crate) fn column_note(header: &str) -> Option<&'static str> {
    matches!(header, "Nation" | "Nation id").then_some(
        "Nation names use the selected snapshot's nation table. Unmapped nations keep their save-local id.")
}

/// Resolve save-local nation ids through this snapshot's database ids before naming them.
/// Missing nation tables keep ids; no other snapshot's positions are reused.
pub(crate) fn for_snapshot(
    catalog: &fm_store::Catalog,
    save_id: i64,
) -> fm_store::Result<HashMap<i64, String>> {
    if !catalog
        .table_counts(save_id)?
        .iter()
        .any(|(name, _)| name == "nations")
    {
        return Ok(HashMap::new());
    }
    let rows = catalog.table_rows(save_id, "nations", 0, u32::MAX)?;
    Ok(join_names(&rows, nation_map()))
}

fn join_names(rows: &[String], overrides: &HashMap<i64, String>) -> HashMap<i64, String> {
    rows.iter()
        .filter_map(|row| {
            let value: serde_json::Value = serde_json::from_str(row).ok()?;
            let id = value["nation_id"].as_i64()?;
            let db = value["database_id"].as_i64()?;
            let name = overrides
                .get(&db)
                .cloned()
                .or_else(|| builtin_name(db).map(str::to_owned))?;
            Some((id, name))
        })
        .collect()
}

/// Resolve nation fields for display without changing the catalog's archived JSON.
pub(crate) fn profile_json(json: String, names: &HashMap<i64, String>) -> String {
    if names.is_empty() {
        return json;
    }
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&json) else {
        return json;
    };
    fn walk(value: &mut serde_json::Value, names: &HashMap<i64, String>) {
        match value {
            serde_json::Value::Object(object) => {
                for (key, value) in object {
                    if matches!(
                        key.as_str(),
                        "nation_id" | "fa_nation_id" | "club_nation_id" | "club_fa_nation_id"
                    ) {
                        if let Some(name) = value.as_i64().and_then(|id| resolve_name(names, id)) {
                            *value = serde_json::Value::String(name);
                        }
                    } else if matches!(key.as_str(), "second_nation_ids" | "home_grown_nation_ids")
                    {
                        if let Some(items) = value.as_array_mut() {
                            for item in items {
                                if let Some(name) =
                                    item.as_i64().and_then(|id| resolve_name(names, id))
                                {
                                    *item = serde_json::Value::String(name);
                                }
                            }
                        }
                    } else {
                        walk(value, names);
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for value in items {
                    walk(value, names);
                }
            }
            _ => {}
        }
    }
    walk(&mut value, names);
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nation_names_follow_each_snapshots_database_ids() {
        let names = parse_csv("database_id,name\n100,Portugal\n200,Spain\n");
        let a = join_names(&[r#"{"nation_id":1,"database_id":100}"#.into()], &names);
        let b = join_names(&[r#"{"nation_id":1,"database_id":200}"#.into()], &names);
        assert_eq!(a[&1], "Portugal");
        assert_eq!(b[&1], "Spain");
        let json = profile_json(
            r#"{"nation_id":1,"staff":[{"nation_id":1}],"fa_nation_id":9}"#.into(),
            &a,
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["nation_id"], "Portugal");
        assert_eq!(value["staff"][0]["nation_id"], "Portugal");
        assert_eq!(value["fa_nation_id"], 9);
    }

    #[test]
    fn builtin_table_resolves_fm_database_ids_and_csv_overrides_it() {
        assert_eq!(builtin_name(765), Some("England"));
        assert_eq!(builtin_name(788), Some("Portugal"));
        assert_eq!(builtin_name(796), Some("Spain"));
        assert_eq!(builtin_name(1651), Some("Brazil"));
        assert_eq!(builtin_name(1649), Some("Argentina"));
        assert_eq!(builtin_name(1435), Some("Australia"));
        assert_eq!(builtin_name(34), Some("Morocco"));
        assert_eq!(builtin_name(390), Some("United States"));
        assert_eq!(builtin_name(999_999), None);

        let rows = [
            r#"{"nation_id":162,"database_id":788}"#.to_string(),
            r#"{"nation_id":170,"database_id":796}"#.to_string(),
        ];
        let builtin_only = join_names(&rows, &HashMap::new());
        assert_eq!(
            resolve_name(&builtin_only, 162).as_deref(),
            Some("Portugal")
        );
        assert_eq!(resolve_name(&builtin_only, 170).as_deref(), Some("Spain"));
        assert_eq!(resolve_name(&builtin_only, 999), None);

        let overrides = parse_csv("database_id,name\n788,República Portuguesa\n");
        let overridden = join_names(&rows, &overrides);
        assert_eq!(
            resolve_name(&overridden, 162).as_deref(),
            Some("República Portuguesa")
        );
        assert_eq!(resolve_name(&overridden, 170).as_deref(), Some("Spain"));
    }

    #[test]
    fn profile_json_resolves_club_and_array_nation_fields() {
        let mut names = HashMap::new();
        names.insert(1, "Portugal".to_string());
        names.insert(2, "Brazil".to_string());
        let json = profile_json(
            r#"{"nation_id":1,"fa_nation_id":1,"club_nation_id":2,"club_fa_nation_id":2,"second_nation_ids":[2,99],"home_grown_nation_ids":[1,2]}"#.into(),
            &names,
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["nation_id"], "Portugal");
        assert_eq!(value["fa_nation_id"], "Portugal");
        assert_eq!(value["club_nation_id"], "Brazil");
        assert_eq!(value["club_fa_nation_id"], "Brazil");
        assert_eq!(
            value["second_nation_ids"],
            serde_json::json!(["Brazil", 99])
        );
        assert_eq!(
            value["home_grown_nation_ids"],
            serde_json::json!(["Portugal", "Brazil"])
        );
    }

    #[test]
    fn a_nation_shows_its_id_and_says_why() {
        let empty = HashMap::new();
        assert_eq!(label_with_map(Some(42), &empty).text, "42");
        assert_eq!(label_with_map(None, &empty).text, "—");
        assert_eq!(label_with_map(Some(42), &empty).note, UNNAMED);
        assert!(column_note("Nation id").is_some());
        assert_eq!(column_note("Reputation"), None);
    }

    #[test]
    fn parses_nations_csv_and_resolves_names() {
        let map = parse_csv("nation_id,name\n# comment\n42,Portugal\n10,\"United States\"\n");
        let pt = label_with_map(Some(42), &map);
        assert_eq!(pt.text, "Portugal");
        assert_eq!(pt.note, "");
        let us = label_with_map(Some(10), &map);
        assert_eq!(us.text, "United States");
        let unknown = label_with_map(Some(99), &map);
        assert_eq!(unknown.text, "99");
        assert_eq!(unknown.note, UNNAMED);
    }
}
