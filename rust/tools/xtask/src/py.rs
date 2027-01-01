// SPDX-License-Identifier: GPL-3.0-or-later
//! Values in messages, written as Python's `repr` writes them.
//!
//! The evidence these tools check comes from Python scripts, so a message shows a
//! value the way the script that wrote it does.

use serde_json::Value;

pub fn string(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => out.extend(['\\', c]),
            c if c == ' ' || !(c.is_control() || c.is_whitespace()) => out.push(c),
            c if (c as u32) < 0x100 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push_str(&format!("\\u{:04x}", c as u32)),
        }
    }
    out.push(quote);
    out
}

pub fn value(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => string(text),
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(self::value).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(map) => {
            let items: Vec<_> = map
                .iter()
                .map(|(key, item)| format!("{}: {}", string(key), self::value(item)))
                .collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

pub fn list<T: AsRef<str>>(items: impl IntoIterator<Item = T>) -> String {
    let items: Vec<_> = items.into_iter().map(|i| string(i.as_ref())).collect();
    format!("[{}]", items.join(", "))
}

/// Whether Python's `if value:` holds.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_read_as_in_python() {
        assert_eq!(string("it's"), "\"it's\"");
        assert_eq!(string("a'b\"c"), "'a\\'b\"c'");
        assert_eq!(string("é\n\u{a0}\u{2028}\\"), "'é\\n\\xa0\\u2028\\\\'");
        assert_eq!(
            value(&json!({"a": [1, null, true], "b": {"c": "d"}})),
            "{'a': [1, None, True], 'b': {'c': 'd'}}"
        );
        assert_eq!(list(["a", "b"]), "['a', 'b']");
    }

    #[test]
    fn empty_values_are_false() {
        for empty in [json!(null), json!(0), json!(""), json!([]), json!({})] {
            assert!(!truthy(&empty), "{empty}");
        }
        for full in [json!(1), json!("0"), json!([0]), json!({"a": null})] {
            assert!(truthy(&full), "{full}");
        }
    }
}
