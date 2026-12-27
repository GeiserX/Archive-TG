use crate::real_speaker_label;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

/// What one speaker said until another one spoke.
#[derive(Debug, PartialEq, Serialize)]
pub struct Turn {
    /// Numbered from 1, in the order in which the speakers first appear.
    pub speaker: usize,
    pub text: String,
}

/// The speaker turns of a stored transcript, or None when it does not name at
/// least two speakers. Text without a real label belongs to the turn before it,
/// and text before the first label to the first turn.
pub fn turns(segments: &[Value]) -> Option<Vec<Turn>> {
    let mut numbers = HashMap::new();
    let mut turns = Vec::<Turn>::new();
    let mut leading = Vec::new();
    for segment in segments {
        let Some(text) = segment["text"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let speaker = segment["speaker"]
            .as_str()
            .and_then(real_speaker_label)
            .map(|name| {
                let next = numbers.len() + 1;
                *numbers.entry(name).or_insert(next)
            });
        if let Some(previous) = turns.last_mut()
            && speaker.is_none_or(|n| n == previous.speaker)
        {
            previous.text.push(' ');
            previous.text.push_str(text);
        } else {
            leading.push(text);
            if let Some(speaker) = speaker {
                turns.push(Turn {
                    speaker,
                    text: leading.join(" "),
                });
                leading.clear();
            }
        }
    }
    (numbers.len() > 1).then_some(turns)
}

#[cfg(test)]
mod tests {
    use super::turns;
    use serde_json::{Value, json};

    /// The JSON that a route returns for these (speaker, text) segments.
    fn shown(segments: &[(Value, &str)]) -> Value {
        let segments: Vec<_> = segments
            .iter()
            .map(|(speaker, text)| json!({"speaker":speaker,"text":text}))
            .collect();
        json!(turns(&segments))
    }

    #[test]
    fn text_before_the_first_label_opens_the_first_turn() {
        assert_eq!(
            shown(&[
                (Value::Null, " well "),
                (json!("?"), "now"),
                (json!("B"), "hi"),
                (json!("B"), "there"),
                (json!(" A "), "reply"),
                (json!("B"), "end"),
            ]),
            json!([{"speaker":1,"text":"well now hi there"},
                {"speaker":2,"text":"reply"},{"speaker":1,"text":"end"}])
        );
    }

    #[test]
    fn a_label_that_names_nobody_continues_the_turn() {
        for label in ["?", "A?", "unknown", "Unknown", "NONE", "null", " ", ""] {
            assert_eq!(
                shown(&[
                    (json!("A"), "one"),
                    (json!(label), "two"),
                    (json!("B"), "three")
                ]),
                json!([{"speaker":1,"text":"one two"},{"speaker":2,"text":"three"}]),
                "{label:?}"
            );
        }
    }

    #[test]
    fn fewer_than_two_speakers_have_no_turns() {
        assert_eq!(shown(&[]), Value::Null);
        assert_eq!(shown(&[(Value::Null, "a"), (json!("?"), "b")]), Value::Null);
        assert_eq!(shown(&[(json!("A"), "a"), (json!("A"), "b")]), Value::Null);
        // A speaker without a word does not count.
        assert_eq!(shown(&[(json!("A"), "a"), (json!("B"), " ")]), Value::Null);
        // Stored values of another shape are skipped, not an error.
        assert_eq!(json!(turns(&[json!(1), json!({"text":2})])), Value::Null);
    }
}
