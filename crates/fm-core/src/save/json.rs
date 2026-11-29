//! Encode table rows in the JSONL shape shared with the reference reader.

use crate::info::Date;

/// Write one decimal, in the shortest spelling that round-trips.
///
/// `ryu` and `{:?}` print the same text for every finite value except the decade
/// `1e-5 .. 1e-4`, where the debug formatter writes `1e-5` and `ryu` writes `0.00001`. The
/// payload is compared byte for byte against `fmsave`, so the divergent decade keeps the
/// debug formatter and everything else takes the faster path.
fn push_decimal(out: &mut String, value: f64) {
    let magnitude = value.abs();
    if value.is_finite() && !(1e-5..1e-4).contains(&magnitude) {
        let mut buffer = ryu::Buffer::new();
        out.push_str(buffer.format_finite(value));
    } else {
        use std::fmt::Write;
        write!(out, "{value:?}").expect("writing to a String");
    }
}

pub(crate) struct JsonObject<'a> {
    out: &'a mut String,
    first: bool,
}

impl<'a> JsonObject<'a> {
    fn new(out: &'a mut String) -> Self {
        out.push('{');
        JsonObject { out, first: true }
    }

    fn key(&mut self, name: &str) {
        if !self.first {
            self.out.push(',');
        }
        self.first = false;
        push_json_string(self.out, name);
        self.out.push(':');
    }

    pub(crate) fn number(&mut self, name: &str, value: u64) {
        self.key(name);
        self.out.push_str(&value.to_string());
    }

    pub(crate) fn signed(&mut self, name: &str, value: i64) {
        self.key(name);
        self.out.push_str(&value.to_string());
    }

    pub(crate) fn optional_number(&mut self, name: &str, value: Option<u64>) {
        self.key(name);
        match value {
            Some(value) => self.out.push_str(&value.to_string()),
            None => self.out.push_str("null"),
        }
    }

    pub(crate) fn optional_signed(&mut self, name: &str, value: Option<i64>) {
        self.key(name);
        match value {
            Some(value) => self.out.push_str(&value.to_string()),
            None => self.out.push_str("null"),
        }
    }

    pub(crate) fn ratio(&mut self, name: &str, numerator: i64, denominator: i64) {
        self.decimal(name, Some(numerator as f64 / denominator as f64));
    }

    pub(crate) fn decimal(&mut self, name: &str, value: Option<f64>) {
        self.key(name);
        match value {
            Some(value) => push_decimal(self.out, value),
            None => self.out.push_str("null"),
        }
    }

    pub(crate) fn text(&mut self, name: &str, value: &str) {
        self.key(name);
        push_json_string(self.out, value);
    }

    pub(crate) fn optional_text(&mut self, name: &str, value: Option<&str>) {
        self.key(name);
        match value {
            Some(value) => push_json_string(self.out, value),
            None => self.out.push_str("null"),
        }
    }

    pub(crate) fn boolean(&mut self, name: &str, value: bool) {
        self.key(name);
        self.out.push_str(if value { "true" } else { "false" });
    }

    pub(crate) fn optional_boolean(&mut self, name: &str, value: Option<bool>) {
        self.key(name);
        match value {
            Some(value) => self.out.push_str(if value { "true" } else { "false" }),
            None => self.out.push_str("null"),
        }
    }

    pub(crate) fn null(&mut self, name: &str) {
        self.key(name);
        self.out.push_str("null");
    }
    pub(crate) fn optional_date(&mut self, name: &str, value: Option<Date>) {
        self.optional_text(name, value.map(|date| date.to_string()).as_deref());
    }

    pub(crate) fn field(&mut self, name: &str, write: impl FnOnce(&mut String)) {
        self.key(name);
        write(self.out);
    }

    pub(crate) fn object(&mut self, name: &str, fields: impl FnOnce(&mut JsonObject<'_>)) {
        self.field(name, |out| object(out, fields));
    }

    pub(crate) fn array<T>(
        &mut self,
        name: &str,
        items: impl IntoIterator<Item = T>,
        mut write_item: impl FnMut(&mut String, T),
    ) {
        self.field(name, |out| array(out, items, &mut write_item));
    }
}

pub(crate) fn object(out: &mut String, fields: impl FnOnce(&mut JsonObject<'_>)) {
    fields(&mut JsonObject::new(out));
    out.push('}');
}

pub(crate) fn array<T>(
    out: &mut String,
    items: impl IntoIterator<Item = T>,
    mut write_item: impl FnMut(&mut String, T),
) {
    out.push('[');
    for (index, item) in items.into_iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        write_item(out, item);
    }
    out.push(']');
}

/// Encode one string as a complete JSON value using the table writer's escapes.
pub fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    push_json_string(&mut out, value);
    out
}

pub(crate) fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    // A key or a name is almost always plain ASCII with nothing to escape, and the byte scan
    // is one pass with no char decoding. Every byte of a multi-byte UTF-8 sequence is >= 0x80,
    // so a scan for `"`, `\` and the control range cannot split a character.
    if value
        .bytes()
        .all(|byte| byte != b'"' && byte != b'\\' && byte >= 0x20)
    {
        out.push_str(value);
        out.push('"');
        return;
    }
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decimal_is_spelled_the_way_the_debug_formatter_spells_it() {
        let mut values = vec![
            0.0,
            -0.0,
            1.0,
            -1.0,
            12.5,
            100.0,
            1.0 / 3.0,
            0.1 + 0.2,
            1e16,
            1e300,
        ];
        for exponent in -12..=3 {
            for mantissa in [1.0, 1.5, 9.0, 9.99] {
                values.push(mantissa * 10f64.powi(exponent));
            }
        }
        for step in 0..2000 {
            values.push(step as f64 / 1024.0);
            values.push(step as f64 / 1000.0);
        }
        for value in values {
            let mut written = String::new();
            push_decimal(&mut written, value);
            assert_eq!(written, format!("{value:?}"), "value {value:e}");
        }
    }

    #[test]
    fn a_key_holding_nothing_to_escape_is_written_whole() {
        let mut out = String::new();
        push_json_string(&mut out, "game_info");
        assert_eq!(out, "\"game_info\"");
        let mut out = String::new();
        push_json_string(&mut out, "a\"b\\c\nd\re\tf");
        assert_eq!(out, "\"a\\\"b\\\\c\\nd\\re\\tf\"");
    }
}
