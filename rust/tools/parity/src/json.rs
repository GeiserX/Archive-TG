// SPDX-License-Identifier: GPL-3.0-or-later
//! JSON helpers that keep the exact value and never print it.

use std::fmt;

use anyhow::Result;
use serde_json::Value;

/// Returned by [`exact`] when valid JSON contains an integer that does not fit in 64 bits.
#[derive(Debug)]
pub struct BigInteger;

impl fmt::Display for BigInteger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an integer does not fit 64 bits")
    }
}

impl std::error::Error for BigInteger {}

fn is_big_integer(number: &str) -> bool {
    let digits = number.strip_prefix('-').unwrap_or(number);
    matches!(digits.as_bytes(), [b'1'..=b'9', rest @ ..] if rest.iter().all(u8::is_ascii_digit))
        && number.parse::<i64>().is_err()
        && number.parse::<u64>().is_err()
}

/// Read JSON, and refuse an integer that would lose digits. The whole number `-0` is 0, which
/// serde_json alone would read as a fraction.
pub fn exact(data: &[u8]) -> Result<Value> {
    let mut plain = data.to_vec();
    let (mut text, mut escaped, mut start, mut big) = (false, false, None, false);
    for (index, byte) in data.iter().chain(b" ").enumerate() {
        if text {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => text = false,
                _ => {}
            }
            continue;
        }
        match (start, byte) {
            (_, b'"') => text = true,
            (None, b'-' | b'0'..=b'9') => start = Some(index),
            (Some(_), b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') | (None, _) => {}
            (Some(from), _) => {
                let number = std::str::from_utf8(&data[from..index])?;
                if is_big_integer(number) {
                    big = true;
                    plain[from..index].fill(b' ');
                    plain[index - 1] = b'0';
                } else if number == "-0" {
                    plain[from] = b' ';
                }
                start = None;
            }
        }
    }
    let value = serde_json::from_slice(&plain)?;
    if big {
        return Err(BigInteger.into());
    }
    Ok(value)
}

/// The size of the compact form, as a server sends it.
pub fn size(value: &Value) -> i64 {
    i64::try_from(value.to_string().len()).expect("a small answer")
}

/// The JSON type of a value. A whole number and a fraction are different types.
pub fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_f64() => "fraction",
        Value::Number(_) => "integer",
        Value::String(_) => "text",
        Value::Array(_) => "list",
        Value::Object(_) => "object",
    }
}

/// The value with every object in key order.
pub fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by_key(|(key, _)| *key);
            let entries = entries.into_iter();
            Value::Object(
                entries
                    .map(|(key, item)| (key.clone(), sorted(item)))
                    .collect(),
            )
        }
        Value::Array(items) => items.iter().map(sorted).collect(),
        other => other.clone(),
    }
}

/// Where two values first differ, and how. It never carries a value.
pub fn first_diff(left: &Value, right: &Value) -> Option<String> {
    diff_at(left, right, "$")
}

fn diff_at(left: &Value, right: &Value, path: &str) -> Option<String> {
    let name = kind(left);
    if name != kind(right) {
        return Some(format!("{path}: {name} != {}", kind(right)));
    }
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            let only = |a: &serde_json::Map<String, Value>, b: &serde_json::Map<String, Value>| {
                let keys = a.keys().filter(|key| !b.contains_key(*key)).cloned();
                keys.collect::<Vec<_>>()
            };
            let mut fields = [only(a, b), only(b, a)].concat();
            if !fields.is_empty() {
                fields.sort();
                return Some(format!("{path}: different fields {fields:?}"));
            }
            a.iter()
                .find_map(|(key, item)| diff_at(item, &b[key], &format!("{path}.{key}")))
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}: length {} != {}", a.len(), b.len()));
            }
            let pairs = a.iter().zip(b).enumerate();
            let mut pairs = pairs.map(|(i, (a, b))| diff_at(a, b, &format!("{path}[{i}]")));
            pairs.find_map(|found| found)
        }
        _ => (left != right).then(|| format!("{path}: different {name} values")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_integer_keeps_every_digit() {
        let big = exact(br#"{"id": 9007199254740993, "n": -9223372036854775808, "s": "99999999999999999999999"}"#);
        assert_eq!(big.unwrap()["id"].to_string(), "9007199254740993");
        for huge in [
            "99999999999999999999999",
            "[1, -9223372036854775809]",
            r#"{"a\"": 18446744073709551616}"#,
        ] {
            assert!(
                exact(huge.as_bytes()).unwrap_err().is::<BigInteger>(),
                "{huge}"
            );
        }
        for invalid in [
            "{",
            "",
            r#"{"a": 99999999999999999999999"#,
            "099999999999999999999999",
            "--99999999999999999999999",
        ] {
            let err = exact(invalid.as_bytes()).unwrap_err();
            assert!(!err.is::<BigInteger>(), "{invalid}: {err}");
        }
    }

    #[test]
    fn a_negative_zero_keeps_its_type() {
        let read = |text: &str| exact(text.as_bytes()).unwrap();
        assert_eq!(
            read(r#"{"n":-0,"m":[-0, -0.0]}"#),
            json!({"n": 0, "m": [0, -0.0]})
        );
        assert_eq!(first_diff(&read("-0"), &read("0")), None);
        for fraction in ["0.0", "-0.0", "-0e0"] {
            assert!(
                first_diff(&read("-0"), &read(fraction)).is_some(),
                "{fraction}"
            );
        }
        assert_eq!(read(r#"["-0", "\" -0"]"#), json!(["-0", "\" -0"]));
        for bad in ["--0", "-00", "1 -0", "true-0", "-"] {
            assert!(exact(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_difference_names_the_place_and_the_type_only() {
        for (left, right, expected) in [
            (json!(1), json!(true), Some("$: integer != boolean")),
            (json!(1), json!(1.0), Some("$: integer != fraction")),
            (json!(null), json!(""), Some("$: null != text")),
            (json!("1"), json!(1), Some("$: text != integer")),
            (
                json!({"a": [1, {"b": "x"}]}),
                json!({"a": [1, {"b": "y"}]}),
                Some("$.a[1].b: different text values"),
            ),
            (
                json!([1, 2]),
                json!([2, 1]),
                Some("$[0]: different integer values"),
            ),
            (json!([1]), json!([1, 1]), Some("$: length 1 != 2")),
            (
                json!({"a": null}),
                json!({}),
                Some("$: different fields [\"a\"]"),
            ),
            (json!({"a": 1, "b": 2}), json!({"b": 2, "a": 1}), None),
            (
                json!("é"),
                json!("e\u{301}"),
                Some("$: different text values"),
            ),
            (
                json!(9007199254740993_i64),
                json!(9007199254740992_i64),
                Some("$: different integer values"),
            ),
        ] {
            assert_eq!(
                first_diff(&left, &right).as_deref(),
                expected,
                "{left} {right}"
            );
        }
    }
}
