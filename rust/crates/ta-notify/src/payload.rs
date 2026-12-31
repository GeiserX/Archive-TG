use std::io::{self, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Value, ser::Formatter};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationType {
    NewMessage,
    Edit,
    Delete,
    ChatUpdate,
    Pin,
    Reaction,
    /// Send identifiers and status only. The viewer fetches transcript text.
    Transcript,
}

#[derive(Serialize, Deserialize)]
pub struct Notification {
    #[serde(rename = "type")]
    pub kind: NotificationType,
    pub chat_id: i64,
    pub account_id: Option<i64>,
    pub data: Value,
}

/// PostgreSQL refuses a notification of this many bytes or more.
pub(crate) const POSTGRES_LIMIT: usize = 8000;

impl Notification {
    /// Take ownership so truncation never modifies the caller's copy.
    pub fn new(
        kind: NotificationType,
        chat_id: i64,
        account_id: Option<i64>,
        mut data: Value,
    ) -> Self {
        if let Some(fields) = data.as_object_mut() {
            shorten(fields.get_mut("message").and_then(|m| m.get_mut("text")));
            if shorten(fields.get_mut("new_text")) {
                fields.remove("entities");
            }
            for key in ["entities", "media", "forward_from_name"] {
                if fields.get(key).is_some_and(nonempty) && wire_json(fields).len() > 6000 {
                    fields.remove(key);
                }
            }
            // A new message has the name of a forward's source in its raw data.
            let name = "/message/raw_data/forward_from_name";
            if data.pointer(name).is_some_and(nonempty)
                && wire_json(&data).len() > 6000
                && let Some(raw) = data.pointer_mut("/message/raw_data")
                && let Some(raw) = raw.as_object_mut()
            {
                raw.remove("forward_from_name");
            }
        }
        let mut new = Self {
            kind,
            chat_id,
            account_id,
            data,
        };
        // That can be too little. The formatting goes next, then the longest
        // other part of the raw data. The page soon reads the whole message.
        while new.to_json().len() >= POSTGRES_LIMIT
            && let Some(raw) = new.data.pointer_mut("/message/raw_data")
            && let Some(raw) = raw.as_object_mut()
            && let Some(key) = raw
                .iter()
                .max_by_key(|(key, value)| (*key == "entities", wire_json(value).len()))
                .map(|(key, _)| key.clone())
        {
            raw.remove(&key);
        }
        new
    }

    pub fn to_json(&self) -> String {
        wire_json(self)
    }
}

fn shorten(field: Option<&mut Value>) -> bool {
    if let Some(Value::String(text)) = field
        && let Some((offset, _)) = text.char_indices().nth(500)
    {
        text.truncate(offset);
        text.push('…');
        return true;
    }
    false
}

fn nonempty(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

// Match json.dumps' separators and ensure_ascii, including UTF-16 surrogate
// pairs. Otherwise the byte threshold would silently change for non-ASCII data.
struct WireFormat;

impl Formatter for WireFormat {
    fn begin_array_value<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if !first {
            writer.write_all(b", ")?;
        }
        Ok(())
    }

    fn begin_object_key<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.begin_array_value(writer, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }

    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        for unit in fragment.encode_utf16() {
            if unit < 0x7f {
                writer.write_all(&[unit as u8])?;
            } else {
                write!(writer, "\\u{unit:04x}")?;
            }
        }
        Ok(())
    }
}

fn wire_json(value: &impl Serialize) -> String {
    let mut serializer = serde_json::Serializer::with_formatter(Vec::new(), WireFormat);
    value
        .serialize(&mut serializer)
        .expect("serializable notification fields");
    String::from_utf8(serializer.into_inner()).expect("ASCII JSON")
}
