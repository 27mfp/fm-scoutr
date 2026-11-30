//! Arguments are checked against the tool's own `inputSchema` before any backend runs.
//!
//! This covers the JSON Schema subset the schemas in `tools/schema.rs` use: `type`, `required`,
//! `additionalProperties: false`, `enum`, `minimum`, `maximum`, `minLength` and array `items`.
//! A schema keyword outside that subset is ignored, so a new keyword must be added here before a
//! schema relies on it.

use serde_json::Value;

use crate::reply::ToolError;

/// `Ok` when `arguments` fit `schema`; otherwise the first mismatch, as `invalid_argument`.
pub fn check(tool: &str, schema: &Value, arguments: &Value) -> Result<(), ToolError> {
    let fail = |message: String| {
        ToolError::invalid(
            format!("{tool}: {message}"),
            format!("Fix the argument and call {tool} again; tools/list has its inputSchema."),
        )
    };
    let Some(object) = arguments.as_object() else {
        return Err(fail("arguments must be an object".into()));
    };
    let properties = schema.get("properties").and_then(Value::as_object);
    let closed = schema.get("additionalProperties") == Some(&Value::Bool(false));
    for (name, value) in object {
        match properties.and_then(|properties| properties.get(name)) {
            Some(property) => {
                value_fits(property, value).map_err(|why| fail(format!("{name} {why}")))?
            }
            None if closed => {
                let known: Vec<&str> = properties
                    .map(|properties| properties.keys().map(String::as_str).collect())
                    .unwrap_or_default();
                return Err(fail(format!(
                    "takes no argument {name:?}; it takes {}",
                    if known.is_empty() {
                        "none".to_string()
                    } else {
                        known.join(", ")
                    }
                )));
            }
            None => {}
        }
    }
    for name in schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !object.contains_key(name) {
            return Err(fail(format!("{name} is required")));
        }
    }
    Ok(())
}

fn value_fits(schema: &Value, value: &Value) -> Result<(), String> {
    if let Some(kind) = schema.get("type").and_then(Value::as_str) {
        let fits = match kind {
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "array" => value.is_array(),
            "object" => value.is_object(),
            _ => true,
        };
        if !fits {
            return Err(format!("must be {kind}, not {value}"));
        }
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        let list: Vec<String> = allowed.iter().map(Value::to_string).collect();
        return Err(format!("must be one of {}, not {value}", list.join(", ")));
    }
    if let Some(number) = value.as_f64() {
        if let Some(minimum) = schema.get("minimum").and_then(Value::as_f64)
            && number < minimum
        {
            return Err(format!("must be at least {minimum}, not {value}"));
        }
        if let Some(maximum) = schema.get("maximum").and_then(Value::as_f64)
            && number > maximum
        {
            return Err(format!("must be at most {maximum}, not {value}"));
        }
    }
    if let (Some(text), Some(min)) = (
        value.as_str(),
        schema.get("minLength").and_then(Value::as_u64),
    ) && (text.chars().count() as u64) < min
    {
        return Err(format!("must be at least {min} characters"));
    }
    if let (Some(items), Some(values)) = (schema.get("items"), value.as_array()) {
        for (index, item) in values.iter().enumerate() {
            value_fits(items, item).map_err(|why| format!("[{index}] {why}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "slot": {"type": "integer", "minimum": 0, "maximum": 10},
                "mode": {"type": "string", "enum": ["a", "b"]},
                "names": {"type": "array", "items": {"type": "string"}}
            },
            "required": ["slot"],
            "additionalProperties": false
        })
    }

    fn message(arguments: Value) -> String {
        check("t", &schema(), &arguments).unwrap_err().message
    }

    #[test]
    fn accepts_arguments_that_fit() {
        assert!(
            check(
                "t",
                &schema(),
                &json!({"slot": 3, "mode": "a", "names": ["x"]})
            )
            .is_ok()
        );
    }

    #[test]
    fn names_the_missing_wrong_or_unknown_argument() {
        assert!(message(json!({})).contains("slot is required"));
        assert!(message(json!({"slot": "3"})).contains("must be integer"));
        assert!(message(json!({"slot": 11})).contains("at most 10"));
        assert!(message(json!({"slot": 1, "mode": "c"})).contains("one of"));
        assert!(message(json!({"slot": 1, "names": [1]})).contains("names [0]"));
        assert!(message(json!({"slot": 1, "extra": true})).contains("no argument \"extra\""));
        // An unknown name is reported before a missing one: it is usually the same argument, misspelt.
        assert!(message(json!({"slott": 1})).contains("no argument \"slott\""));
    }
}
