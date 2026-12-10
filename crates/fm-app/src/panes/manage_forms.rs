//! Window-free structured form helpers for `ParamKind::Json` action parameters.

use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructuredKind {
    StringList,
    IntList,
    KeyValueList {
        key_label: &'static str,
        val_label: &'static str,
        val_is_int: bool,
    },
    RawJson,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermEntry {
    pub key: String,
    pub value: String,
}
#[derive(Clone, Copy)]
enum Mode {
    Kv(&'static str, &'static str, &'static str, &'static str, bool),
    Edits,
    Term(&'static str, &'static str, bool),
    LoanOpt,
}
struct KvSpec {
    param: &'static str,
    kl: &'static str,
    vl: &'static str,
    vi: bool,
    mode: Mode,
}
const STR_PARAMS: &[&str] = &[
    "players",
    "targets",
    "path",
    "properties",
    "positions",
    "remove_terms",
    "styles",
    "personality",
    "categories",
];
const INT_PARAMS: &[&str] = &["choices", "indices", "uids", "add_branch"];
impl TermEntry {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

macro_rules! kv_specs {
    ($( ($p:literal, $kl:literal, $vl:literal, $vi:literal, $m:expr) ),* $(,)?) => {
        const KV_SPECS: &[KvSpec] = &[$( KvSpec { param: $p, kl: $kl, vl: $vl, vi: $vi, mode: $m } ),*];
    };
}

kv_specs! {
    ("numbers", "Player", "Number", true, Mode::Kv("name player", "number value", "name", "number", true)),
    ("assignments", "Player", "Number", true, Mode::Kv("name player", "number value", "name", "number", true)),
    ("edits", "UID:Field", "Value", true, Mode::Edits),
    ("instructions", "Group", "Value", false, Mode::Kv("group", "value", "group", "value", false)),
    ("set_terms", "Term", "Amount / option:N", true, Mode::Term("term type", "term", false)),
    ("fees", "Fee Type", "Amount / option:N", true, Mode::Term("type term", "type", false)),
    ("clauses", "Clause", "Amount / option:N", true, Mode::Term("type term", "type", true)),
    ("loan_terms", "Loan Term", "Amount / option:N", true, Mode::Term("type term", "type", false)),
    ("bonuses", "Bonus", "Amount / option:N", true, Mode::Term("type term", "type", false)),
    ("promises", "Promise", "Amount / option:N", true, Mode::Term("type term", "type", false)),
    ("loan_options", "Loan Option", "remove (optional)", false, Mode::LoanOpt),
}

pub fn param_schema<'a>(input_schema: &'a Value, param_name: &str) -> &'a Value {
    &input_schema["properties"][param_name]
}
fn kv(key_label: &'static str, val_label: &'static str, val_is_int: bool) -> StructuredKind {
    StructuredKind::KeyValueList {
        key_label,
        val_label,
        val_is_int,
    }
}
fn spec_for(param: &str) -> Option<&'static KvSpec> {
    KV_SPECS.iter().find(|s| s.param == param)
}
fn scalar(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
fn first_str<'a>(o: &'a Map<String, Value>, keys: &str) -> Option<&'a str> {
    keys.split(' ').find_map(|k| o.get(k)?.as_str())
}
fn first_val(o: &Map<String, Value>, keys: &str) -> Option<String> {
    keys.split(' ').find_map(|k| o.get(k)).map(scalar)
}
fn is_rm(o: &Map<String, Value>) -> bool {
    o.get("remove").and_then(Value::as_bool) == Some(true)
}
fn enc_vec<T: serde::Serialize>(xs: &[T]) -> String {
    if xs.is_empty() {
        String::new()
    } else {
        serde_json::to_string(xs).unwrap_or_default()
    }
}
pub fn encode_string_list(items: &[String]) -> String {
    let c: Vec<&str> = items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    enc_vec(&c)
}
pub fn encode_int_list(items: &[i64]) -> String {
    enc_vec(items)
}
pub fn encode_entries(entries: &[TermEntry], param_name: &str) -> String {
    let enc: Vec<Value> = entries
        .iter()
        .filter_map(|e| encode_one_entry(e, param_name))
        .collect();
    enc_vec(&enc)
}
pub fn parse_entries(raw: &str, param_name: &str) -> Vec<TermEntry> {
    match serde_json::from_str::<Value>(raw.trim()) {
        Ok(Value::Array(xs)) => xs
            .iter()
            .filter_map(|i| parse_one_entry(i, param_name))
            .collect(),
        Ok(Value::Object(m)) => m
            .into_iter()
            .map(|(k, v)| TermEntry::new(k, scalar(&v)))
            .collect(),
        _ => vec![],
    }
}
fn parse_clean_int(raw: &str) -> Option<i64> {
    raw.trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| !matches!(c, '_' | ',' | ' ' | '€' | '£' | '$'))
        .collect::<String>()
        .parse()
        .ok()
}
pub fn is_valid_json_or_empty(raw: &str) -> bool {
    let t = raw.trim();
    t.is_empty() || serde_json::from_str::<Value>(t).is_ok()
}
fn strip_any<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    s.strip_prefix(a).or_else(|| s.strip_prefix(b))
}
fn json_item_str(i: Value) -> Option<String> {
    match i {
        Value::String(s) => (!s.trim().is_empty()).then(|| s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}
fn json_item_i64(i: Value) -> Option<i64> {
    match i {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn structured_kind(_action_name: &str, param_name: &str, schema: &Value) -> StructuredKind {
    use StructuredKind::*;
    let ty = &schema["type"];
    if ty == "array"
        || ty
            .as_array()
            .is_some_and(|ks| ks.iter().any(|k| k == "array"))
    {
        let items = schema.get("items");
        return match items.and_then(|i| i.get("type")) {
            Some(Value::String(s)) if s == "object" => object_editor(param_name),
            Some(Value::String(s)) if s == "string" => StringList,
            Some(Value::String(s)) if s == "integer" => IntList,
            _ if INT_PARAMS.contains(&param_name) => IntList,
            Some(Value::Array(ts)) => match (
                ts.iter().any(|t| t == "integer"),
                ts.iter().any(|t| t == "string"),
            ) {
                (true, false) => IntList,
                (false, true) => StringList,
                _ => RawJson,
            },
            _ => RawJson,
        };
    }
    if !(schema.is_null() || schema.as_object().is_some_and(Map::is_empty)) {
        return RawJson;
    }
    match param_name {
        p if STR_PARAMS.contains(&p) => StringList,
        p if INT_PARAMS.contains(&p) || p == "items" => IntList,
        p if spec_for(p).is_some() => object_editor(p),
        _ => RawJson,
    }
}

/// A label that *looks* like a key is not enough: the editor must have a matching
/// encoder for this parameter. Otherwise a generic {key,value} edit can silently
/// discard the schema's actual property names. The JSON input preserves them.
fn object_editor(param: &str) -> StructuredKind {
    spec_for(param).map_or(StructuredKind::RawJson, |s| kv(s.kl, s.vl, s.vi))
}

pub fn parse_string_list(raw: &str) -> Vec<String> {
    let t = raw.trim();
    match serde_json::from_str::<Value>(t) {
        Ok(Value::Array(xs)) => xs.into_iter().filter_map(json_item_str).collect(),
        Ok(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_owned()],
        Ok(_) => vec![],
        Err(_) => t
            .split([',', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
    }
}

pub fn parse_int_list(raw: &str) -> Vec<i64> {
    let t = raw.trim();
    match serde_json::from_str::<Value>(t) {
        Ok(Value::Array(xs)) => xs.into_iter().filter_map(json_item_i64).collect(),
        Ok(Value::Number(n)) => n.as_i64().into_iter().collect(),
        Ok(_) => vec![],
        Err(_) => t
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|s| s.parse().ok())
            .collect(),
    }
}

fn parse_one_entry(item: &Value, param: &str) -> Option<TermEntry> {
    let o = item.as_object()?;
    let (k, v) = match spec_for(param).map(|s| s.mode) {
        Some(Mode::Kv(ks, vs, ..)) => (
            first_str(o, ks)?.into(),
            first_val(o, vs).unwrap_or_default(),
        ),
        Some(Mode::Edits) => (
            format!("{}:{}", scalar(o.get("uid")?), o.get("field")?.as_str()?),
            first_val(o, "value").unwrap_or_default(),
        ),
        Some(Mode::Term(keys, ..)) => (first_str(o, keys)?.into(), format_term_value(o)),
        Some(Mode::LoanOpt) => (
            first_str(o, "type")?.into(),
            if is_rm(o) { "remove" } else { "" }.into(),
        ),
        None => (
            first_str(o, "key name type term field group")?.into(),
            first_val(o, "value amount number").unwrap_or_else(|| format_term_value(o)),
        ),
    };
    Some(TermEntry::new(k, v))
}

fn format_term_value(o: &Map<String, Value>) -> String {
    if is_rm(o) {
        return "remove".into();
    }
    let get_i = |k| o.get(k).and_then(Value::as_i64);
    let mut parts: Vec<String> = get_i("amount").map(|a| a.to_string()).into_iter().collect();
    if let Some(opt) = get_i("option") {
        parts.push(format!("option:{opt}"));
    } else if let Some(opts) = o.get("options").and_then(Value::as_array) {
        let enc: Vec<_> = opts
            .iter()
            .map(|i| i.as_i64().map_or_else(String::new, |n| n.to_string()))
            .collect();
        parts.push(format!("options:{}", enc.join(",")));
    }
    if parts.is_empty() {
        o.get("value").map_or_else(String::new, scalar)
    } else {
        parts.join(";")
    }
}

fn apply_term_value(map: &mut Map<String, Value>, raw: &str, allow_remove: bool) {
    for seg in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let lo = seg.to_lowercase();
        if let Some(rest) = strip_any(&lo, "options:", "opts:") {
            let list = rest
                .split(',')
                .map(|p| p.trim().parse::<i64>().map_or(Value::Null, |n| json!(n)))
                .collect();
            map.insert("options".into(), Value::Array(list));
        } else if let Some(rest) = strip_any(&lo, "option:", "opt:") {
            if let Ok(n) = rest.trim().parse::<i64>() {
                map.insert("option".into(), json!(n));
            }
        } else if allow_remove && lo == "remove" {
            map.insert("remove".into(), Value::Bool(true));
        } else if let Some(a) = parse_clean_int(seg) {
            map.insert("amount".into(), json!(a));
        } else {
            map.insert("value".into(), Value::String(seg.to_owned()));
        }
    }
}

fn encode_one_entry(entry: &TermEntry, param: &str) -> Option<Value> {
    let (key, val) = (entry.key.trim(), entry.value.trim());
    if key.is_empty() {
        return None;
    }
    let mut m = Map::new();
    let put_num = |m: &mut Map<String, Value>, k: &str| {
        if let Some(v) = parse_clean_int(val)
            .map(|n| json!(n))
            .or_else(|| (!val.is_empty()).then(|| val.into()))
        {
            m.insert(k.into(), v);
        }
    };
    match spec_for(param).map(|s| s.mode) {
        Some(Mode::Kv(_, _, ok, ov, as_num)) => {
            m.insert(ok.into(), key.into());
            if as_num {
                put_num(&mut m, ov);
            } else {
                m.insert(ov.into(), val.into());
            }
        }
        Some(Mode::Edits) => {
            if let Some((u, f)) = [":", ".", " "].into_iter().find_map(|s| key.split_once(s))
                && let Ok(uid) = u.trim().parse::<u64>()
                && !f.trim().is_empty()
            {
                m.insert("uid".into(), json!(uid));
                m.insert("field".into(), f.trim().into());
            } else {
                m.insert("field".into(), key.into());
            }
            put_num(&mut m, "value");
        }
        Some(Mode::Term(_, out_key, allow_remove)) => {
            m.insert(out_key.into(), key.into());
            apply_term_value(&mut m, val, allow_remove);
        }
        Some(Mode::LoanOpt) => {
            m.insert("type".into(), key.into());
            if val.eq_ignore_ascii_case("remove") || val.eq_ignore_ascii_case("true") {
                m.insert("remove".into(), Value::Bool(true));
            }
        }
        None => {
            let v = parse_clean_int(val).map_or_else(|| val.into(), |n| json!(n));
            return Some(json!({ "key": key, "value": v }));
        }
    }
    Some(Value::Object(m))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn classifies_string_lists_from_schema_and_names() {
        let str_arr = json!({"type": "array", "items": {"type": "string"}});
        for (action, param) in [
            ("game_scouting_focus_manage", "positions"),
            ("game_player_offer_to_clubs", "targets"),
            ("game_contract_negotiate", "remove_terms"),
            ("game_manager_profile_create", "styles"),
            ("game_manager_profile_create", "personality"),
            ("game_club_values", "properties"),
            ("game_squad_register", "players"),
            ("game_player_action", "path"),
            ("game_mentoring_group_set", "players"),
        ] {
            assert_eq!(
                structured_kind(action, param, &str_arr),
                StructuredKind::StringList,
                "{action}.{param}"
            );
            assert_eq!(
                structured_kind(action, param, &Value::Null),
                StructuredKind::StringList,
                "fallback {action}.{param}"
            );
        }
        assert_eq!(
            structured_kind("custom", "categories", &Value::Null),
            StructuredKind::StringList
        );
    }

    #[test]
    fn classifies_int_lists_from_schema_and_names() {
        let int_arr = json!({"type": "array", "items": {"type": "integer", "minimum": 0}});
        assert_eq!(
            structured_kind("save_bulk", "uids", &int_arr),
            StructuredKind::IntList
        );
        assert_eq!(
            structured_kind("game_squad_planner_edit", "add_branch", &int_arr),
            StructuredKind::IntList
        );
        let union_int_arr =
            json!({"type": ["array", "string"], "items": {"type": "integer", "minimum": 0}});
        assert_eq!(
            structured_kind("game_advice_apply", "items", &union_int_arr),
            StructuredKind::IntList
        );
        let choices_untyped = json!({"type": "array"});
        assert_eq!(
            structured_kind("game_press_conference", "choices", &choices_untyped),
            StructuredKind::IntList
        );
        let choices_mixed = json!({"type": "array", "items": {"type": ["integer", "string"]}});
        assert_eq!(
            structured_kind("game_meeting", "choices", &choices_mixed),
            StructuredKind::IntList
        );
        assert_eq!(
            structured_kind("custom", "indices", &Value::Null),
            StructuredKind::IntList
        );
    }

    #[test]
    fn classifies_key_value_lists_and_raw_json_fallback() {
        let numbers_schema = json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"name": {"type": "string"}, "number": {"type": "integer"}},
                "required": ["name", "number"]
            }
        });
        assert_eq!(
            structured_kind("game_squad_numbers_set", "numbers", &numbers_schema),
            StructuredKind::KeyValueList {
                key_label: "Player",
                val_label: "Number",
                val_is_int: true,
            }
        );
        assert_eq!(
            structured_kind("game_squad_numbers_set", "assignments", &numbers_schema),
            StructuredKind::KeyValueList {
                key_label: "Player",
                val_label: "Number",
                val_is_int: true,
            }
        );

        let edits_schema = json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "uid": {"type": "integer"},
                    "field": {"type": "string"},
                    "value": {"type": "integer"}
                }
            }
        });
        assert_eq!(
            structured_kind("save_patch", "edits", &edits_schema),
            StructuredKind::KeyValueList {
                key_label: "UID:Field",
                val_label: "Value",
                val_is_int: true,
            }
        );

        let instr_schema = json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"group": {"type": "string"}, "value": {"type": "string"}}
            }
        });
        assert_eq!(
            structured_kind(
                "game_player_instructions_set",
                "instructions",
                &instr_schema
            ),
            StructuredKind::KeyValueList {
                key_label: "Group",
                val_label: "Value",
                val_is_int: false,
            }
        );

        let term_schema = json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"type": {"type": "string"}, "amount": {"type": "integer"}}
            }
        });
        for param in [
            "set_terms",
            "fees",
            "clauses",
            "loan_terms",
            "bonuses",
            "promises",
        ] {
            assert!(
                matches!(
                    structured_kind("game_transfer_offer", param, &term_schema),
                    StructuredKind::KeyValueList {
                        val_is_int: true,
                        ..
                    }
                ),
                "{param}"
            );
        }

        let loan_opt_schema = json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"type": {"type": "string"}, "remove": {"type": "boolean"}}
            }
        });
        assert_eq!(
            structured_kind("game_transfer_offer", "loan_options", &loan_opt_schema),
            StructuredKind::KeyValueList {
                key_label: "Loan Option",
                val_label: "remove (optional)",
                val_is_int: false,
            }
        );

        // Multi-type scalar and arbitrary objects fall back to RawJson.
        assert_eq!(
            structured_kind(
                "game_ui_set_value",
                "value",
                &json!({"type": ["string", "number", "boolean"]})
            ),
            StructuredKind::RawJson
        );
        assert_eq!(
            structured_kind(
                "game_match_shout",
                "shout",
                &json!({"type": ["integer", "string"]})
            ),
            StructuredKind::RawJson
        );
        assert_eq!(
            structured_kind("custom", "payload", &json!({"type": "object"})),
            StructuredKind::RawJson
        );
    }

    #[test]
    fn unknown_object_fields_use_the_lossless_json_editor() {
        let custom = json!({"type": "array", "items": {"type": "object",
            "required": ["name", "number", "unit"],
            "properties": {"name": {"type": "string"}, "number": {"type": "integer"},
                "unit": {"type": "string"}}}});
        for tool in ["game_example", "game_squad_numbers_set"] {
            assert_eq!(
                structured_kind(tool, "measurements", &custom),
                StructuredKind::RawJson
            );
        }
    }

    #[test]
    fn catalogue_forms_keep_apply_out_of_the_input_and_default_to_preview() {
        use crate::manage_view::ActionForm;
        use fm_mcp::engine;
        let catalog = engine::catalog();
        for spec in catalog {
            assert!(spec.params.iter().all(|p| p.name != "apply"));
            assert!(
                spec.params
                    .iter()
                    .all(|p| !param_schema(&spec.input_schema, &p.name).is_null())
            );
            if !spec.read_only {
                assert_eq!(
                    param_schema(&spec.input_schema, "apply")["default"],
                    false,
                    "{}",
                    spec.name
                );
            }
            if spec.params.iter().all(|p| !p.required) {
                let read = spec.read_only;
                let args = ActionForm::new(spec).build_arguments(false, None).unwrap();
                assert_eq!(args.get("apply"), (!read).then_some(&Value::Bool(false)));
            }
        }
    }

    #[test]
    fn round_trips_string_and_int_lists() {
        let strings = vec![String::from("ST"), String::from("AMC"), String::from("DL")];
        let encoded = encode_string_list(&strings);
        assert_eq!(encoded, r#"["ST","AMC","DL"]"#);
        assert_eq!(parse_string_list(&encoded), strings);
        assert_eq!(encode_string_list(&[]), "");
        assert!(parse_string_list("").is_empty());
        assert_eq!(parse_string_list("GK, DC\nMC"), vec!["GK", "DC", "MC"]);

        let ints = vec![1, 3, 2];
        let encoded_ints = encode_int_list(&ints);
        assert_eq!(encoded_ints, "[1,3,2]");
        assert_eq!(parse_int_list(&encoded_ints), ints);
        assert_eq!(encode_int_list(&[]), "");
        assert!(parse_int_list("").is_empty());
        assert_eq!(parse_int_list("0, 4 9"), vec![0, 4, 9]);
    }

    #[test]
    fn round_trips_squad_numbers_and_save_patch_edits() {
        let numbers = vec![
            TermEntry::new("Antonio Silva", "4"),
            TermEntry::new("Trubin", "1"),
        ];
        let encoded = encode_entries(&numbers, "numbers");
        let parsed_json: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(
            parsed_json,
            json!([
                {"name": "Antonio Silva", "number": 4},
                {"name": "Trubin", "number": 1}
            ])
        );
        assert_eq!(parse_entries(&encoded, "numbers"), numbers);
        assert_eq!(parse_entries(&encoded, "assignments"), numbers);

        let edits = vec![
            TermEntry::new("12345:ca", "165"),
            TermEntry::new("67890:pa", "185"),
        ];
        let encoded_edits = encode_entries(&edits, "edits");
        let parsed_edits: Value = serde_json::from_str(&encoded_edits).unwrap();
        assert_eq!(
            parsed_edits,
            json!([
                {"uid": 12345, "field": "ca", "value": 165},
                {"uid": 67890, "field": "pa", "value": 185}
            ])
        );
        assert_eq!(parse_entries(&encoded_edits, "edits"), edits);
    }

    #[test]
    fn round_trips_transfer_and_contract_term_entries() {
        let set_terms = vec![
            TermEntry::new("Salário", "50000"),
            TermEntry::new("Tempo de Jogo", "option:2"),
        ];
        let encoded = encode_entries(&set_terms, "set_terms");
        assert_eq!(
            serde_json::from_str::<Value>(&encoded).unwrap(),
            json!([
                {"term": "Salário", "amount": 50000},
                {"term": "Tempo de Jogo", "option": 2}
            ])
        );
        assert_eq!(parse_entries(&encoded, "set_terms"), set_terms);

        let fees = vec![
            TermEntry::new("Prestações", "2000000;option:1"),
            TermEntry::new("Após jogos na liga", "1000000"),
        ];
        let encoded_fees = encode_entries(&fees, "fees");
        assert_eq!(
            serde_json::from_str::<Value>(&encoded_fees).unwrap(),
            json!([
                {"type": "Prestações", "amount": 2000000, "option": 1},
                {"type": "Após jogos na liga", "amount": 1000000}
            ])
        );
        assert_eq!(parse_entries(&encoded_fees, "fees"), fees);

        let clauses = vec![
            TermEntry::new("Percentagem de venda", "options:0,,2"),
            TermEntry::new("Posição preferida", "remove"),
        ];
        let encoded_clauses = encode_entries(&clauses, "clauses");
        assert_eq!(
            serde_json::from_str::<Value>(&encoded_clauses).unwrap(),
            json!([
                {"type": "Percentagem de venda", "options": [0, null, 2]},
                {"type": "Posição preferida", "remove": true}
            ])
        );
        assert_eq!(parse_entries(&encoded_clauses, "clauses"), clauses);

        let loan_opts = vec![
            TermEntry::new("Pode jogar nas taças", ""),
            TermEntry::new("Pode ser chamado de volta", "remove"),
        ];
        let encoded_opts = encode_entries(&loan_opts, "loan_options");
        assert_eq!(
            serde_json::from_str::<Value>(&encoded_opts).unwrap(),
            json!([
                {"type": "Pode jogar nas taças"},
                {"type": "Pode ser chamado de volta", "remove": true}
            ])
        );
        assert_eq!(parse_entries(&encoded_opts, "loan_options"), loan_opts);

        let instructions = vec![TermEntry::new("AttackingWidth", "Normal")];
        let encoded_instr = encode_entries(&instructions, "instructions");
        assert_eq!(
            serde_json::from_str::<Value>(&encoded_instr).unwrap(),
            json!([{"group": "AttackingWidth", "value": "Normal"}])
        );
        assert_eq!(parse_entries(&encoded_instr, "instructions"), instructions);
    }

    #[test]
    fn empty_entries_encode_to_empty_string_and_validate_json() {
        assert_eq!(encode_entries(&[], "fees"), "");
        assert_eq!(encode_entries(&[TermEntry::new("  ", "100")], "fees"), "");
        assert!(is_valid_json_or_empty(""));
        assert!(is_valid_json_or_empty(r#"{"a":1}"#));
        assert!(!is_valid_json_or_empty("{broken"));
    }
}
