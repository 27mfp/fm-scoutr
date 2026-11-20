//! Encode table rows in the JSONL shape shared with the reference reader.

use crate::info::Date;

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
        use std::fmt::Write;

        self.key(name);
        match value {
            Some(value) => write!(self.out, "{value:?}").expect("writing to a String"),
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

pub(crate) fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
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
