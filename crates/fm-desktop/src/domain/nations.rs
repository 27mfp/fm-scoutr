//! Nation display names: built-in FM `database_id` map with optional `nations.csv` override.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;

use fm_core::paths;

pub(crate) const UNNAMED: &str = "The save stores no nation names. This is the nation's position \
     in the save's own nations table, the same number every table in this save uses for it. \
     Names appear when a nation name map is available.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NationLabel {
    pub text: String,
    pub note: &'static str,
}

const BUILTIN_DATA: &str = "\
5=Algeria|6=Angola|7=Benin|8=Botswana|9=Burkina Faso|10=Burundi|11=Cameroon|12=Cape Verde|\
13=Central African Republic|14=Chad|15=Djibouti|16=Egypt|17=Equatorial Guinea|18=Ethiopia|\
19=Gabon|20=Gambia|21=Ghana|22=Guinea|23=Guinea-Bissau|24=Ivory Coast|25=Kenya|26=Lesotho|\
27=Liberia|28=Libya|29=Madagascar|30=Malawi|31=Mali|32=Mauritania|33=Mauritius|34=Morocco|\
35=Mozambique|36=Namibia|37=Niger|38=Nigeria|39=Rwanda|40=São Tomé & Príncipe|41=Senegal|\
42=Seychelles|43=Sierra Leone|44=Somalia|45=South Africa|46=Sudan|47=Eswatini|48=Tanzania|\
49=Congo|50=Togo|51=Tunisia|52=Uganda|53=DR Congo|54=Zambia|55=Zimbabwe|\
106=Afghanistan|107=Bahrain|108=Bangladesh|109=Brunei|110=China|111=Hong Kong|112=India|\
113=Indonesia|114=Iran|115=Iraq|116=Japan|117=Jordan|118=Cambodia|119=Kazakhstan|120=Kuwait|\
121=Kyrgyzstan|122=Laos|123=Lebanon|124=Macau|125=Malaysia|126=Maldives|127=Myanmar|128=Nepal|\
129=North Korea|130=Oman|131=Pakistan|132=Qatar|133=Saudi Arabia|134=Singapore|135=South Korea|\
136=Sri Lanka|137=Syria|138=Chinese Taipei|139=Tajikistan|140=Thailand|141=Philippines|\
142=Turkmenistan|143=United Arab Emirates|144=Uzbekistan|145=Vietnam|146=Yemen|\
359=Antigua & Barbuda|360=Aruba|361=Barbados|362=Belize|363=Bermuda|364=Canada|\
365=Cayman Islands|366=Costa Rica|367=Cuba|368=Dominica|370=El Salvador|371=Grenada|\
373=Guatemala|374=Guyana|375=Haiti|376=Honduras|377=Jamaica|379=Mexico|380=Curaçao|\
381=Nicaragua|382=Panama|383=Puerto Rico|384=Saint Lucia|385=Saint Kitts & Nevis|\
386=Saint Vincent & the Grenadines|387=Suriname|388=Bahamas|389=Trinidad & Tobago|\
390=United States|\
752=Albania|753=Andorra|754=Armenia|755=Austria|756=Azerbaijan|757=Belgium|758=Belarus|\
759=Bosnia & Herzegovina|760=Bulgaria|761=Croatia|762=Cyprus|763=Czechia|764=Denmark|\
765=England|766=Estonia|767=Faroe Islands|768=Finland|769=France|770=Georgia|771=Germany|\
772=Greece|773=Hungary|774=Iceland|775=Israel|776=Italy|777=Latvia|778=Liechtenstein|\
779=Lithuania|780=Luxembourg|781=North Macedonia|782=Malta|783=Moldova|784=Netherlands|\
785=Northern Ireland|786=Norway|787=Poland|788=Portugal|789=Republic of Ireland|790=Romania|\
791=Russia|792=San Marino|793=Scotland|794=Slovakia|795=Slovenia|796=Spain|797=Sweden|\
798=Switzerland|799=Turkey|800=Ukraine|801=Wales|802=Serbia|\
1435=Australia|1436=Cook Islands|1437=Fiji|1438=New Zealand|1439=Papua New Guinea|\
1440=Solomon Islands|1441=Tahiti|1442=Tonga|1443=Vanuatu|1444=Samoa|\
1649=Argentina|1650=Bolivia|1651=Brazil|1652=Chile|1653=Colombia|1654=Ecuador|1655=Paraguay|\
1656=Peru|1657=Uruguay|1658=Venezuela|1662=Palestine|\
129504=American Samoa|129505=Mongolia|129508=Guam|129511=Eritrea|129514=Anguilla|\
129517=British Virgin Islands|129520=Montserrat|129523=U.S. Virgin Islands|\
129526=Turks & Caicos Islands|129532=New Caledonia|131012=Bhutan|142527=Dominican Republic|\
209002=Kiribati|214394=Gibraltar|214395=Bonaire|215446=Crimea|217945=Kosovo|\
917496=French Guiana|917498=Guadeloupe|917502=Martinique|917506=Sint Maarten|\
917508=Saint Martin|917510=Réunion|918740=Mayotte|918745=Wallis & Futuna|\
918748=Saint Pierre & Miquelon|919586=Comoros|5626837=Timor-Leste|13100103=Zanzibar|\
13113220=South Sudan|15064643=Micronesia|23008660=Northern Mariana Islands|23088616=Tuvalu|\
62002127=Montenegro|82082526=Saint Barthélemy";

static BUILTIN_MAP: OnceLock<HashMap<i64, &'static str>> = OnceLock::new();
static NATION_MAP: OnceLock<HashMap<i64, String>> = OnceLock::new();

/// Built-in lookup table of Football Manager nation `database_id`s.
pub fn builtin_name(database_id: i64) -> Option<&'static str> {
    BUILTIN_MAP
        .get_or_init(|| {
            BUILTIN_DATA
                .split('|')
                .filter_map(|e| {
                    let (id, name) = e.split_once('=')?;
                    Some((id.parse().ok()?, name))
                })
                .collect()
        })
        .get(&database_id)
        .copied()
}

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
        .or_else(|| home.map(|h| PathBuf::from(h).join(".local/share")))?;
    let path = paths::data_path(&data, "nations.csv");
    path.is_file().then_some(path)
}

pub(crate) fn parse_csv(text: &str) -> HashMap<i64, String> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            let (id_str, name_str) = trimmed.split_once(',')?;
            let id = id_str.trim().parse::<i64>().ok()?;
            let name = name_str.trim().trim_matches('"').trim();
            (!name.is_empty()).then(|| (id, name.to_string()))
        })
        .collect()
}

pub fn resolve_name(map: &HashMap<i64, String>, nation_id: i64) -> Option<String> {
    map.get(&nation_id).cloned()
}

pub(crate) fn label_with_map(nation_id: Option<i64>, map: &HashMap<i64, String>) -> NationLabel {
    match nation_id {
        None => NationLabel {
            text: String::from("—"),
            note: UNNAMED,
        },
        Some(id) => match resolve_name(map, id) {
            Some(text) => NationLabel { text, note: "" },
            None => NationLabel {
                text: id.to_string(),
                note: UNNAMED,
            },
        },
    }
}

pub(crate) fn label(nation_id: Option<i64>) -> NationLabel {
    label_with_map(nation_id, &HashMap::new())
}

#[allow(dead_code)]
pub(crate) fn column_note(header: &str) -> Option<&'static str> {
    matches!(header, "Nation" | "Nation id").then_some(
        "Nation names use the selected snapshot's nation table. Unmapped nations keep their save-local id.",
    )
}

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
                for v in items {
                    walk(v, names);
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
