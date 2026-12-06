//! Window-free structured form helpers for `ParamKind::Json` action parameters.
//!
//! Every `fm_mcp::engine` parameter whose JSON Schema has `type: "array"`, `type: "object"`, or a
//! multi-type union is classified into a [`StructuredKind`] so the desktop UI can render typed
//! editors (tag lists, integer lists, key/value term rows) instead of raw JSON text boxes, while
//! encoding back into the exact JSON payloads expected by `fm-mcp`.

use serde_json::{Map, Value, json};

/// Editor widget family for a `ParamKind::Json` parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructuredKind {
    /// Editable list of strings (`["ST", "AMC"]`).
    StringList,
    /// Editable list of integers (`[1, 2, 3]`).
    IntList,
    /// Editable list of structured key/value rows (squad numbers, contract/transfer terms,
    /// player instructions, save patch edits).
    KeyValueList {
        key_label: &'static str,
        val_label: &'static str,
        val_is_int: bool,
    },
    /// Arbitrary JSON value edited directly as JSON text.
    RawJson,
}

/// One editable key/value entry inside a [`StructuredKind::KeyValueList`] form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermEntry {
    pub key: String,
    pub value: String,
}

impl TermEntry {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

/// Look up one parameter's sub-schema inside an action's `input_schema`.
pub fn param_schema<'a>(input_schema: &'a Value, param_name: &str) -> &'a Value {
    input_schema
        .get("properties")
        .and_then(|props| props.get(param_name))
        .unwrap_or(&Value::Null)
}

/// Classify a `ParamKind::Json` parameter into the structured editor it should use.
///
/// Inspects the JSON Schema first (`type`, `items.type`, `items.properties`) and uses
/// `action_name` / `param_name` to assign domain-accurate labels and handle untyped or union
/// schemas cleanly.
pub fn structured_kind(action_name: &str, param_name: &str, schema: &Value) -> StructuredKind {
    let is_array_schema = schema_accepts_type(schema, "array");
    let items = schema.get("items");
    let items_type = items.and_then(|item| item.get("type"));

    if is_array_schema {
        if items_type.and_then(Value::as_str) == Some("object") {
            return classify_object_array(action_name, param_name, items);
        }
        if items_type.and_then(Value::as_str) == Some("string") {
            return StructuredKind::StringList;
        }
        if items_type.and_then(Value::as_str) == Some("integer") {
            return StructuredKind::IntList;
        }
        if matches!(param_name, "choices" | "indices" | "uids" | "add_branch") {
            return StructuredKind::IntList;
        }
        if let Some(types) = items_type.and_then(Value::as_array) {
            let has_int = types.iter().any(|t| t.as_str() == Some("integer"));
            let has_str = types.iter().any(|t| t.as_str() == Some("string"));
            if has_int && !has_str {
                return StructuredKind::IntList;
            }
            if has_str && !has_int {
                return StructuredKind::StringList;
            }
        }
    }

    // Fallback classification when callers pass an empty/minimal schema or a bare object schema.
    if schema.is_null() || schema.as_object().is_some_and(Map::is_empty) {
        return classify_by_name(action_name, param_name);
    }

    StructuredKind::RawJson
}

fn schema_accepts_type(schema: &Value, expected: &str) -> bool {
    match schema.get("type") {
        Some(Value::String(kind)) => kind == expected,
        Some(Value::Array(kinds)) => kinds.iter().any(|k| k.as_str() == Some(expected)),
        _ => false,
    }
}

fn classify_object_array(
    action_name: &str,
    param_name: &str,
    items: Option<&Value>,
) -> StructuredKind {
    let props = items
        .and_then(|item| item.get("properties"))
        .and_then(Value::as_object);

    match (action_name, param_name) {
        ("game_squad_numbers_set", _) | (_, "numbers" | "assignments") => {
            StructuredKind::KeyValueList {
                key_label: "Player",
                val_label: "Number",
                val_is_int: true,
            }
        }
        ("save_patch", "edits") | (_, "edits") => StructuredKind::KeyValueList {
            key_label: "UID:Field",
            val_label: "Value",
            val_is_int: true,
        },
        ("game_player_instructions_set", "instructions") | (_, "instructions") => {
            StructuredKind::KeyValueList {
                key_label: "Group",
                val_label: "Value",
                val_is_int: false,
            }
        }
        (_, "set_terms") => StructuredKind::KeyValueList {
            key_label: "Term",
            val_label: "Amount / option:N",
            val_is_int: true,
        },
        (_, "fees") => StructuredKind::KeyValueList {
            key_label: "Fee Type",
            val_label: "Amount / option:N",
            val_is_int: true,
        },
        (_, "clauses") => StructuredKind::KeyValueList {
            key_label: "Clause",
            val_label: "Amount / option:N",
            val_is_int: true,
        },
        (_, "loan_terms") => StructuredKind::KeyValueList {
            key_label: "Loan Term",
            val_label: "Amount / option:N",
            val_is_int: true,
        },
        (_, "bonuses") => StructuredKind::KeyValueList {
            key_label: "Bonus",
            val_label: "Amount / option:N",
            val_is_int: true,
        },
        (_, "promises") => StructuredKind::KeyValueList {
            key_label: "Promise",
            val_label: "Amount / option:N",
            val_is_int: true,
        },
        (_, "loan_options") => StructuredKind::KeyValueList {
            key_label: "Loan Option",
            val_label: "remove (optional)",
            val_is_int: false,
        },
        _ => {
            let Some(props) = props else {
                return StructuredKind::RawJson;
            };
            if props.contains_key("uid") && props.contains_key("field") {
                return StructuredKind::KeyValueList {
                    key_label: "UID:Field",
                    val_label: "Value",
                    val_is_int: true,
                };
            }
            if props.contains_key("name") && props.contains_key("number") {
                return StructuredKind::KeyValueList {
                    key_label: "Player",
                    val_label: "Number",
                    val_is_int: true,
                };
            }
            let key_label = if props.contains_key("term") {
                Some("Term")
            } else if props.contains_key("type") {
                Some("Type")
            } else if props.contains_key("field") {
                Some("Field")
            } else if props.contains_key("group") {
                Some("Group")
            } else if props.contains_key("name") {
                Some("Name")
            } else {
                None
            };
            let Some(key_label) = key_label else {
                return StructuredKind::RawJson;
            };
            let val_is_int = props
                .get("amount")
                .or_else(|| props.get("value"))
                .or_else(|| props.get("option"))
                .is_some_and(|v| v.get("type").and_then(Value::as_str) == Some("integer"));
            let val_label = if props.contains_key("amount") {
                "Amount / option:N"
            } else if props.contains_key("option") {
                "Option"
            } else if props.contains_key("remove") {
                "remove (optional)"
            } else {
                "Value"
            };
            StructuredKind::KeyValueList {
                key_label,
                val_label,
                val_is_int,
            }
        }
    }
}

fn classify_by_name(action_name: &str, param_name: &str) -> StructuredKind {
    match param_name {
        "players" | "targets" | "path" | "properties" | "positions" | "remove_terms" | "styles"
        | "personality" | "categories" => StructuredKind::StringList,
        "choices" | "indices" | "uids" | "add_branch" | "items" => StructuredKind::IntList,
        "numbers" | "assignments" | "edits" | "instructions" | "set_terms" | "fees" | "clauses"
        | "loan_terms" | "bonuses" | "promises" | "loan_options" => {
            classify_object_array(action_name, param_name, None)
        }
        _ => StructuredKind::RawJson,
    }
}

/// Parse a JSON string-array (or newline/comma-separated fallback text) into a clean `Vec<String>`.
pub fn parse_string_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        match value {
            Value::Array(items) => {
                return items
                    .into_iter()
                    .filter_map(|item| match item {
                        Value::String(s) => {
                            let s = s.trim();
                            (!s.is_empty()).then(|| s.to_owned())
                        }
                        Value::Number(n) => Some(n.to_string()),
                        Value::Bool(b) => Some(b.to_string()),
                        _ => None,
                    })
                    .collect();
            }
            Value::String(s) => {
                let s = s.trim();
                return if s.is_empty() {
                    Vec::new()
                } else {
                    vec![s.to_owned()]
                };
            }
            _ => return Vec::new(),
        }
    }
    trimmed
        .split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Encode a slice of strings into a compact JSON array string (or empty string when no non-empty
/// items exist, so optional parameters are omitted cleanly).
pub fn encode_string_list(items: &[String]) -> String {
    let cleaned: Vec<&str> = items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.is_empty() {
        return String::new();
    }
    serde_json::to_string(&cleaned).unwrap_or_default()
}

/// Parse a JSON integer-array (or comma/whitespace-separated fallback text) into a `Vec<i64>`.
pub fn parse_int_list(raw: &str) -> Vec<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        match value {
            Value::Array(items) => {
                return items
                    .into_iter()
                    .filter_map(|item| match item {
                        Value::Number(n) => n.as_i64(),
                        Value::String(s) => s.trim().parse::<i64>().ok(),
                        _ => None,
                    })
                    .collect();
            }
            Value::Number(n) => return n.as_i64().into_iter().collect(),
            _ => return Vec::new(),
        }
    }
    trimmed
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<i64>().ok())
        .collect()
}

/// Encode a slice of integers into a compact JSON array string (or empty string when empty).
pub fn encode_int_list(items: &[i64]) -> String {
    if items.is_empty() {
        return String::new();
    }
    serde_json::to_string(items).unwrap_or_default()
}

/// Parse a structured key/value JSON string into editable [`TermEntry`] rows according to
/// `param_name`.
pub fn parse_entries(raw: &str, param_name: &str) -> Vec<TermEntry> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
        return Vec::new();
    };
    match value {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| parse_one_entry(item, param_name))
            .collect(),
        Value::Object(map) => map
            .into_iter()
            .map(|(k, v)| TermEntry::new(k, scalar_to_text(&v)))
            .collect(),
        _ => Vec::new(),
    }
}

fn scalar_to_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn parse_one_entry(item: &Value, param_name: &str) -> Option<TermEntry> {
    let obj = item.as_object()?;
    match param_name {
        "numbers" | "assignments" => {
            let key = obj
                .get("name")
                .or_else(|| obj.get("player"))
                .and_then(Value::as_str)?;
            let val = obj
                .get("number")
                .or_else(|| obj.get("value"))
                .map(scalar_to_text)
                .unwrap_or_default();
            Some(TermEntry::new(key, val))
        }
        "edits" => {
            let uid = obj.get("uid").map(scalar_to_text)?;
            let field = obj.get("field").and_then(Value::as_str)?;
            let val = obj.get("value").map(scalar_to_text).unwrap_or_default();
            Some(TermEntry::new(format!("{uid}:{field}"), val))
        }
        "instructions" => {
            let key = obj.get("group").and_then(Value::as_str)?;
            let val = obj.get("value").map(scalar_to_text).unwrap_or_default();
            Some(TermEntry::new(key, val))
        }
        "set_terms" => {
            let key = obj
                .get("term")
                .or_else(|| obj.get("type"))
                .and_then(Value::as_str)?;
            Some(TermEntry::new(key, format_term_value(obj)))
        }
        "loan_options" => {
            let key = obj.get("type").and_then(Value::as_str)?;
            let val = if obj.get("remove").and_then(Value::as_bool) == Some(true) {
                String::from("remove")
            } else {
                String::new()
            };
            Some(TermEntry::new(key, val))
        }
        "fees" | "clauses" | "loan_terms" | "bonuses" | "promises" => {
            let key = obj
                .get("type")
                .or_else(|| obj.get("term"))
                .and_then(Value::as_str)?;
            Some(TermEntry::new(key, format_term_value(obj)))
        }
        _ => {
            let key = obj
                .get("key")
                .or_else(|| obj.get("name"))
                .or_else(|| obj.get("type"))
                .or_else(|| obj.get("term"))
                .or_else(|| obj.get("field"))
                .or_else(|| obj.get("group"))
                .and_then(Value::as_str)?;
            let val = obj
                .get("value")
                .or_else(|| obj.get("amount"))
                .or_else(|| obj.get("number"))
                .map(scalar_to_text)
                .unwrap_or_else(|| format_term_value(obj));
            Some(TermEntry::new(key, val))
        }
    }
}

fn format_term_value(obj: &Map<String, Value>) -> String {
    if obj.get("remove").and_then(Value::as_bool) == Some(true) {
        return String::from("remove");
    }
    let mut parts = Vec::new();
    if let Some(amount) = obj.get("amount").and_then(Value::as_i64) {
        parts.push(amount.to_string());
    }
    if let Some(option) = obj.get("option").and_then(Value::as_i64) {
        parts.push(format!("option:{option}"));
    } else if let Some(options) = obj.get("options").and_then(Value::as_array) {
        let encoded: Vec<String> = options
            .iter()
            .map(|item| item.as_i64().map(|n| n.to_string()).unwrap_or_default())
            .collect();
        parts.push(format!("options:{}", encoded.join(",")));
    }
    if parts.is_empty()
        && let Some(val) = obj.get("value")
    {
        return scalar_to_text(val);
    }
    parts.join(";")
}

/// Encode [`TermEntry`] rows into the exact JSON array shape expected by `fm-mcp` for `param_name`.
///
/// Entries with an empty key are skipped; returns an empty string when no entries remain.
pub fn encode_entries(entries: &[TermEntry], param_name: &str) -> String {
    let encoded: Vec<Value> = entries
        .iter()
        .filter_map(|entry| encode_one_entry(entry, param_name))
        .collect();
    if encoded.is_empty() {
        return String::new();
    }
    serde_json::to_string(&encoded).unwrap_or_default()
}

fn parse_clean_int(raw: &str) -> Option<i64> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| !matches!(c, '_' | ',' | ' ' | '€' | '£' | '$'))
        .collect();
    cleaned.parse::<i64>().ok()
}

fn apply_term_value(map: &mut Map<String, Value>, raw_val: &str, allow_remove: bool) {
    let trimmed = raw_val.trim();
    if trimmed.is_empty() {
        return;
    }
    if allow_remove && trimmed.eq_ignore_ascii_case("remove") {
        map.insert(String::from("remove"), Value::Bool(true));
        return;
    }
    for segment in trimmed.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let lower = segment.to_lowercase();
        if let Some(rest) = lower
            .strip_prefix("options:")
            .or_else(|| lower.strip_prefix("opts:"))
        {
            let list: Vec<Value> = rest
                .split(',')
                .map(|part| {
                    let part = part.trim();
                    if part.is_empty() || part == "null" || part == "-" {
                        Value::Null
                    } else if let Ok(n) = part.parse::<i64>() {
                        json!(n)
                    } else {
                        Value::Null
                    }
                })
                .collect();
            map.insert(String::from("options"), Value::Array(list));
        } else if let Some(rest) = lower
            .strip_prefix("option:")
            .or_else(|| lower.strip_prefix("opt:"))
        {
            if let Ok(n) = rest.trim().parse::<i64>() {
                map.insert(String::from("option"), json!(n));
            }
        } else if allow_remove && lower == "remove" {
            map.insert(String::from("remove"), Value::Bool(true));
        } else if let Some(amount) = parse_clean_int(segment) {
            map.insert(String::from("amount"), json!(amount));
        } else {
            map.insert(String::from("value"), Value::String(segment.to_owned()));
        }
    }
}

fn split_uid_field(key: &str) -> Option<(u64, String)> {
    let (uid_part, field_part) = key
        .split_once(':')
        .or_else(|| key.split_once('.'))
        .or_else(|| key.split_once(' '))?;
    let uid = uid_part.trim().parse::<u64>().ok()?;
    let field = field_part.trim();
    if field.is_empty() {
        return None;
    }
    Some((uid, field.to_owned()))
}

fn encode_one_entry(entry: &TermEntry, param_name: &str) -> Option<Value> {
    let key = entry.key.trim();
    if key.is_empty() {
        return None;
    }
    let val = entry.value.trim();
    match param_name {
        "numbers" | "assignments" => {
            let mut map = Map::new();
            map.insert(String::from("name"), Value::String(key.to_owned()));
            if let Some(num) = parse_clean_int(val) {
                map.insert(String::from("number"), json!(num));
            } else if !val.is_empty() {
                map.insert(String::from("number"), Value::String(val.to_owned()));
            }
            Some(Value::Object(map))
        }
        "edits" => {
            let mut map = Map::new();
            if let Some((uid, field)) = split_uid_field(key) {
                map.insert(String::from("uid"), json!(uid));
                map.insert(String::from("field"), Value::String(field));
            } else {
                map.insert(String::from("field"), Value::String(key.to_owned()));
            }
            if let Some(num) = parse_clean_int(val) {
                map.insert(String::from("value"), json!(num));
            } else if !val.is_empty() {
                map.insert(String::from("value"), Value::String(val.to_owned()));
            }
            Some(Value::Object(map))
        }
        "instructions" => Some(json!({
            "group": key,
            "value": val,
        })),
        "set_terms" => {
            let mut map = Map::new();
            map.insert(String::from("term"), Value::String(key.to_owned()));
            apply_term_value(&mut map, val, false);
            Some(Value::Object(map))
        }
        "loan_options" => {
            let mut map = Map::new();
            map.insert(String::from("type"), Value::String(key.to_owned()));
            if val.eq_ignore_ascii_case("remove") || val.eq_ignore_ascii_case("true") {
                map.insert(String::from("remove"), Value::Bool(true));
            }
            Some(Value::Object(map))
        }
        "clauses" => {
            let mut map = Map::new();
            map.insert(String::from("type"), Value::String(key.to_owned()));
            apply_term_value(&mut map, val, true);
            Some(Value::Object(map))
        }
        "fees" | "loan_terms" | "bonuses" | "promises" => {
            let mut map = Map::new();
            map.insert(String::from("type"), Value::String(key.to_owned()));
            apply_term_value(&mut map, val, false);
            Some(Value::Object(map))
        }
        _ => {
            let val_json = parse_clean_int(val)
                .map(|n| json!(n))
                .unwrap_or_else(|| Value::String(val.to_owned()));
            Some(json!({
                "key": key,
                "value": val_json,
            }))
        }
    }
}

/// Returns true when `raw` is empty/whitespace or parses as valid JSON.
pub fn is_valid_json_or_empty(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.is_empty() || serde_json::from_str::<Value>(trimmed).is_ok()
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
