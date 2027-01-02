// SPDX-License-Identifier: GPL-3.0-or-later
//! Give each Python file its own integration test in tests/, without the test_ prefix.
//! Keep large JavaScript in adjacent .js fixtures under tests/<name>/ and include_str!
//! them. Join the prelude, real page slices and driver in order, keeping line endings.
//! Use run_node for JS assertions, run_setup_program for a file that prints JSON.
//! Compare whole values with assert_eq! and json! when possible. Use get().unwrap()
//! for nullable fields so a missing key cannot pass for null.
//! Give each parameter or subTest a separate name with ta_repo_tests::cases!.
//! Share one invocation across checks of its output with a static LazyLock.

use std::sync::LazyLock;

pub use serde_json::{Value, json};
pub use ta_repo_tests::{
    after, before, between, cases, contains, excludes, files, matches, one, re, read, repo_root,
};

mod node;
mod runtime;
pub use node::*;
pub use runtime::*;

pub const WEB: &str = "web";
pub const INDEX_HTML: &str = "web/templates/index.html";
pub const STATIC: &str = "web/static";
pub const VENDOR: &str = "web/static/vendor";
pub const CRATES: &str = "rust/crates";
pub static HTML: LazyLock<String> = LazyLock::new(|| read(INDEX_HTML));

/// From the start marker up to (but excluding) the next end marker.
#[track_caller]
pub fn cut<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    assert!(!start.is_empty() && !end.is_empty());
    let i = text
        .find(start)
        .unwrap_or_else(|| panic!("missing {start:?}"));
    let body = between(&text[i..], start, end);
    &text[i..i + start.len() + body.len()]
}

/// The original checks bound their search in characters, including the marker.
#[track_caller]
pub fn excerpt<'a>(text: &'a str, marker: &str, count: usize) -> &'a str {
    assert!(!marker.is_empty() && count > 0);
    let start = text
        .find(marker)
        .unwrap_or_else(|| panic!("missing {marker:?}"));
    let tail = &text[start..];
    &tail[..tail
        .char_indices()
        .nth(count)
        .map_or(tail.len(), |(i, _)| i)]
}

pub fn reading_position_js() -> &'static str {
    cut(
        &HTML,
        "const CHAT_POSITIONS_MAX = ",
        "window.addEventListener('pagehide', saveCurrentChatPosition)",
    )
}

pub fn rust_strings(source: &str, name: &str) -> Vec<String> {
    let list = one(
        &format!(r"pub const {}: [^=]+= &?\[([^\]]*)\];", regex::escape(name)),
        &read(format!("{CRATES}/{source}")),
    );
    matches(r#""(\w+)""#, &list)
}

#[track_caller]
pub fn const_line<'a>(html: &'a str, name: &str) -> &'a str {
    let prefix = format!("const {name} = ");
    html.lines()
        .map(str::trim_start)
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
        .trim_end()
}

pub fn search_predicates(html: &str) -> String {
    [
        "messageFilterOn",
        "messageSearchActive",
        "chatSearchPanelOn",
    ]
    .map(|name| const_line(html, name))
    .join("\n")
}

/// Byte offsets, skipping quoted strings, template literals and comments.
#[track_caller]
pub fn matching_closing_brace(source: &str, opening: usize) -> usize {
    assert_eq!(source.as_bytes().get(opening), Some(&b'{'));
    let mut bytes = source.bytes().enumerate().skip(opening).peekable();
    let mut depth = 0;
    while let Some((i, byte)) = bytes.next() {
        match byte {
            b'/' if bytes.next_if(|&(_, c)| c == b'/').is_some() => {
                bytes.find(|&(_, c)| c == b'\n');
            }
            b'/' if bytes.next_if(|&(_, c)| c == b'*').is_some() => {
                while let Some((_, c)) = bytes.next() {
                    if c == b'*' && bytes.next_if(|&(_, c)| c == b'/').is_some() {
                        break;
                    }
                }
            }
            b'\'' | b'"' | b'`' => {
                while let Some((_, c)) = bytes.next() {
                    if c == b'\\' {
                        bytes.next();
                    } else if c == byte {
                        break;
                    }
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    panic!("unclosed JavaScript block at byte {opening}")
}

#[track_caller]
pub fn extract_const_arrow_function<'a>(html: &'a str, name: &str, asynchronous: bool) -> &'a str {
    let prefix = if asynchronous { r"async\s+" } else { "" };
    let declaration = re(&format!(
        r"\bconst\s+{}\s*=\s*{prefix}\([^)]*\)\s*=>\s*\{{",
        regex::escape(name)
    ));
    let found = declaration
        .find(html)
        .unwrap_or_else(|| panic!("missing {declaration}"));
    &html[found.start()..=matching_closing_brace(html, found.end() - 1)]
}

pub fn window_cursors(html: &str) -> String {
    [
        const_line(html, "jumpDateById"),
        "let newestMessageCursor = null",
        extract_const_arrow_function(html, "messageCursor", false),
        extract_const_arrow_function(html, "newestLoadedMessage", false),
    ]
    .join("\n")
}

pub fn pin_functions(html: &str) -> String {
    let line = html
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with("let pinDeletions = "))
        .expect("pinDeletions");
    [
        line.trim_end(),
        extract_const_arrow_function(html, "applyPinDeletion", false),
        extract_const_arrow_function(html, "loadPinnedMessages", true),
    ]
    .join("\n")
}

pub fn without_comments(source: &str) -> String {
    re(r"//[^\n]*").replace_all(source, "").into_owned()
}

#[track_caller]
pub fn setup_slice<'a>(html: &'a str, declaration: &str) -> &'a str {
    cut(html, declaration, "\n                const ")
}

/// Stop at the closing brace even when a let or watch follows this function.
/// Setup bodies balance braces including those inside template literals.
#[track_caller]
pub fn setup_function<'a>(html: &'a str, declaration: &str) -> &'a str {
    assert!(!declaration.is_empty());
    let start = html
        .find(declaration)
        .unwrap_or_else(|| panic!("missing {declaration}"));
    let mut depth = 0;
    for (i, byte) in html.bytes().enumerate().skip(start) {
        match byte {
            b'{' => depth += 1,
            b'}' if depth == 1 => return &html[start..=i],
            b'}' if depth > 1 => depth -= 1,
            _ => {}
        }
    }
    panic!("unclosed {declaration}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_stops_at_the_matching_brace() {
        let body = r#"const read = async () => {
            // }
            const label = "a \"} in a string";
            if (label) { return '}' } /* } */
        }"#;
        let html = format!("α {body}\nlet other = 1");
        assert_eq!(extract_const_arrow_function(&html, "read", true), body);
    }

    #[test]
    fn stubs_keep_strict_mode_and_local_definitions() {
        let head = "\n'use strict';\n";
        let body = "const t = String; t('a'); keepChatSearch();";
        assert_eq!(
            with_i18n_stubs(&format!("{head}{body}")),
            format!("{head}const keepChatSearch = () => {{}};\n{body}")
        );
    }

    #[test]
    fn javascript_inputs_preserve_key_order_punctuation_and_unicode_escapes() {
        assert_eq!(
            dumps(&json!({"z": ["a,\":b", "📊"], "a": "é"})),
            r#"{"z": ["a,\":b", "\ud83d\udcca"], "a": "\u00e9"}"#
        );
    }
}
