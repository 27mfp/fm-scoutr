//! Required schema fields are prompted only when no argument option was supplied on a terminal.
use super::*;
use crate::prompt::Stop;
use inquire::{Select, Text};

fn typed(param: &ParamSpec, input: &str) -> Result<Value, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("enter a value".into());
    }
    match &param.kind {
        ParamKind::String => Ok(json!(input)),
        ParamKind::Enum(choices) if choices.iter().any(|c| c == input) => Ok(json!(input)),
        ParamKind::Enum(_) => Err("choose a listed option".into()),
        ParamKind::Integer { minimum, maximum } => {
            let n = raw
                .parse::<i64>()
                .map_err(|_| "enter a whole number".to_owned())?;
            if minimum.is_some_and(|v| n < v) || maximum.is_some_and(|v| n > v) {
                return Err("outside the allowed range".into());
            }
            Ok(json!(n))
        }
        ParamKind::Number => serde_json::from_str::<Value>(raw)
            .ok()
            .filter(Value::is_number)
            .ok_or("enter a number".into()),
        ParamKind::Boolean => raw
            .parse::<bool>()
            .map(Value::Bool)
            .map_err(|_| "enter true or false".into()),
        ParamKind::Json => serde_json::from_str(raw).map_err(|e| format!("enter valid JSON: {e}")),
    }
}

pub(super) fn fill(request: &mut CallRequest, params: &[ParamSpec]) -> Result<(), Stop> {
    for p in params.iter().filter(|p| p.required) {
        let label = format!("{}:", p.name);
        let mut hint = p.description.clone();
        let value = loop {
            let text = match &p.kind {
                ParamKind::Enum(opts) => Select::new(&label, opts.clone()).prompt()?,
                ParamKind::Boolean => Select::new(&label, vec!["false", "true"])
                    .prompt()?
                    .to_string(),
                _ => Text::new(&label).with_help_message(&hint).prompt()?,
            };
            match typed(p, &text) {
                Ok(v) => break v,
                Err(e) => hint = e,
            }
        };
        request
            .insert(p.name.clone(), value)
            .map_err(Stop::Failed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompt_values_keep_schema_types_and_ranges() {
        let p = |kind| ParamSpec {
            name: "a".into(),
            kind,
            required: true,
            description: String::new(),
            default: None,
        };
        assert_eq!(typed(&p(ParamKind::String), "001").unwrap(), "001");
        let range = p(ParamKind::Integer {
            minimum: Some(1),
            maximum: Some(3),
        });
        assert!(typed(&range, "0").is_err());
        assert_eq!(typed(&range, "3").unwrap(), 3);
        assert_eq!(typed(&p(ParamKind::Boolean), "false").unwrap(), false);
        assert_eq!(typed(&p(ParamKind::Json), "[1,2]").unwrap(), json!([1, 2]));
        assert!(typed(&p(ParamKind::Number), "NaN").is_err());
    }
}
