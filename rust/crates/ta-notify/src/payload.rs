use std::io::{self, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, ser::Formatter};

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
    /// Send the chat only, never the text. The viewer tells its administrators
    /// alone.
    DraftUpdate,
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

/// The texts of a new message that people read. Only these can be cut: a part
/// of a date or of an identifier is wrong.
const TEXTS: [&str; 6] = [
    "text",
    "sender_name",
    "first_name",
    "last_name",
    "username",
    "reply_to_text",
];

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
        if kind == NotificationType::NewMessage {
            new.fit();
        }
        new
    }

    /// Shorten a new message that PostgreSQL would still refuse, one step at a
    /// time. The page soon reads the whole message.
    fn fit(&mut self) {
        // The viewer names the sender by `sender_name`. The current names go
        // together, or it would show the username as a newer name.
        if self.excess() > 0
            && let Some(message) = self.message()
            && matches!(message.get("sender_name"), Some(Value::String(s)) if !s.trim().is_empty())
        {
            for key in ["first_name", "last_name", "username"] {
                message.remove(key);
            }
        }
        // The formatting goes next, then the longest other part of the raw
        // data. The origin of a forward goes last.
        while self.excess() > 0
            && let Some(message) = self.message()
            && let Some(Value::Object(raw)) = message.get_mut("raw_data")
            && let Some(key) = raw
                .iter()
                .max_by_key(|(key, value)| {
                    let (first, last) = (*key == "entities", *key == "forward_origin");
                    (first, !last, wire_json(value).len())
                })
                .map(|(key, _)| key.clone())
        {
            raw.remove(&key);
        }
        if self.excess() > 0
            && let Some(message) = self.message()
        {
            message.remove("media");
        }
        // Only the texts are left. The longest one is cut.
        loop {
            let excess = self.excess();
            if excess > 0
                && let Some(message) = self.message()
                && let Some((len, Value::String(text))) = message
                    .iter_mut()
                    .filter(|(key, value)| TEXTS.contains(&key.as_str()) && value.is_string())
                    .map(|(_, value)| (wire_json(value).len(), value))
                    .max_by_key(|(len, _)| *len)
                && len > wire_json(&'…').len()
            {
                cut(text, excess);
            } else {
                break;
            }
        }
    }

    /// The number of bytes that PostgreSQL would refuse.
    fn excess(&self) -> usize {
        (self.to_json().len() + 1).saturating_sub(POSTGRES_LIMIT)
    }

    fn message(&mut self) -> Option<&mut Map<String, Value>> {
        self.data.get_mut("message")?.as_object_mut()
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

/// Make the text at least this many bytes shorter on the wire, if it can be.
fn cut(text: &mut String, bytes: usize) {
    let wire = |c: char| wire_json(&c).len() - 2;
    let mut left = bytes + wire('…');
    while left > 0
        && let Some(c) = text.pop()
    {
        left = left.saturating_sub(wire(c));
    }
    text.push('…');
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
