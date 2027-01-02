// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

use html5gum::{Error, State, Token, Tokenizer};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

struct Element {
    name: String,
    attrs: BTreeMap<String, String>,
}
impl Element {
    fn attr(&self, key: &str) -> &str {
        self.attrs.get(key).map_or("", String::as_str)
    }
    fn custom(&self) -> bool {
        self.name != "button" && self.attr("role") == "button"
    }
    fn opens(&self) -> bool {
        format!("{}{}", self.attr("@click"), self.attr("@click.stop")).contains("openMedia(")
    }
    fn handles(&self, key: &str) -> bool {
        let pattern = re(&format!(r"^(?:@|v-on:)keydown\.(?:\w+\.)*{key}(?:\.|$)"));
        self.attrs
            .iter()
            .any(|(k, v)| !v.is_empty() && pattern.is_match(k))
    }
    fn keyboard(&self) -> bool {
        self.name == "button"
            || (self.custom()
                && (self.attrs.contains_key("tabindex") || self.attrs.contains_key(":tabindex"))
                && self.handles("enter")
                && self.handles("space"))
    }
    fn accessible(&self) -> bool {
        self.keyboard()
            && (!self.attr("aria-label").is_empty() || !self.attr(":aria-label").is_empty())
    }
}
#[derive(Default)]
struct Audit {
    elements: Vec<Element>,
    inside: String,
    stack: Vec<String>,
}
fn void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
    )
}
fn audit(source: &str, balance: bool) -> Audit {
    let mut result = Audit::default();
    let mut depth = None;
    let mut tokens = Tokenizer::new(source);
    while let Some(token) = tokens.next() {
        match token.unwrap() {
            Token::Error(e) if e.value == Error::DuplicateAttribute => {
                panic!("duplicate attribute")
            }
            Token::StartTag(tag) => {
                let name = std::str::from_utf8(&tag.name).unwrap();
                match name {
                    "script" => tokens.set_state(State::ScriptData),
                    "style" => tokens.set_state(State::RawText),
                    _ => {}
                }
                let attrs = tag
                    .attributes
                    .iter()
                    .map(|(k, v)| {
                        (
                            std::str::from_utf8(k).unwrap().to_owned(),
                            std::str::from_utf8(v).unwrap().to_owned(),
                        )
                    })
                    .collect();
                let element = Element {
                    name: name.into(),
                    attrs,
                };
                if balance && !void(name) {
                    if tag.self_closing {
                        assert!(
                            matches!(
                                name,
                                "path"
                                    | "rect"
                                    | "circle"
                                    | "ellipse"
                                    | "line"
                                    | "polyline"
                                    | "polygon"
                                    | "use"
                                    | "stop"
                            ) && result.stack.iter().any(|t| t == "svg"),
                            "invalid <{name}/>"
                        );
                    } else {
                        if matches!(
                            name,
                            "button" | "form" | "a" | "p" | "select" | "option" | "label"
                        ) {
                            assert!(!result.stack.iter().any(|t| t == name), "nested {name}");
                        }
                        if element.attr("id") == "app" {
                            assert!(depth.is_none());
                            depth = Some(result.stack.len());
                        }
                        result.stack.push(name.into());
                    }
                }
                result.elements.push(element);
            }
            Token::EndTag(tag) if balance => {
                let name = std::str::from_utf8(&tag.name).unwrap();
                if !void(name) {
                    assert_eq!(
                        result.stack.pop().as_deref(),
                        Some(name),
                        "closing </{name}>"
                    );
                    if depth == Some(result.stack.len()) {
                        depth = None;
                    }
                }
            }
            Token::String(text) if depth.is_some() => {
                result.inside.push_str(std::str::from_utf8(&text).unwrap())
            }
            _ => {}
        }
    }
    assert!(!result.elements.is_empty());
    result
}
static PAGE: LazyLock<Audit> = LazyLock::new(|| audit(&HTML, true));
fn undefined(html: &str) -> BTreeSet<String> {
    let defined: BTreeSet<_> = matches(r"(--tg-[a-z0-9-]+)\s*:", html)
        .into_iter()
        .collect();
    let used: BTreeSet<_> = re(r"var\((--tg-[a-z0-9-]+)(\$\{)?")
        .captures_iter(html)
        .filter(|c| c.get(2).is_none())
        .map(|c| c[1].to_string())
        .collect();
    assert!(!used.is_empty());
    used.difference(&defined).cloned().collect()
}

#[test]
fn template_elements_are_perfectly_balanced() {
    assert!(
        PAGE.stack.iter().all(|name| name == "html"),
        "{:?}",
        PAGE.stack
    );
}

#[test]
fn every_app_surface_lives_inside_the_mount_target() {
    contains(
        &PAGE.inside,
        &[
            "Admin settings",
            "toastMessage",
            "adminTokenError",
            "Add share token",
        ],
    );
}

#[test]
fn every_theme_token_the_template_reads_is_declared() {
    assert_eq!(undefined(&HTML), BTreeSet::new());
}

#[test]
fn the_token_check_can_fail() {
    assert_eq!(
        undefined(&format!(
            "{}\n.x {{ color: rgb(var(--tg-not-a-token)); }}",
            HTML.as_str()
        )),
        BTreeSet::from(["--tg-not-a-token".to_owned()])
    );
}

#[test]
fn the_toast_wraps_between_words() {
    let toast = HTML
        .lines()
        .find(|l| l.contains("z-[9999]") && l.contains("bg-tg-n900"))
        .unwrap();
    assert!(!toast.contains("break-all"));
    assert!(toast.contains("break-words"));
    assert!(toast.split_whitespace().any(|w| w == "w-max"));
}

#[test]
fn every_custom_button_answers_enter_and_space() {
    let buttons: Vec<_> = PAGE.elements.iter().filter(|e| e.custom()).collect();
    assert!(buttons.len() >= 4);
    for b in buttons {
        assert!(b.keyboard(), "{:?}", b.attrs);
    }
}

#[test]
fn a_custom_button_without_its_keys_is_caught() {
    let start =
        r#"<div role="button" tabindex="0" aria-label="Open photo" @click="openMedia(msg)""#;
    let enter = r#" @keydown.enter.prevent="openMedia(msg)""#;
    let space = r#" @keydown.space.self.prevent="openMedia(msg)""#;
    for keys in ["", enter, space, " @keydown.enter @keydown.space=\"\""] {
        let page = audit(&format!("{start}{keys}></div>"), true);
        assert!(page.elements.iter().any(|e| e.custom() && !e.keyboard()));
        assert!(page.elements.iter().any(|e| e.opens() && !e.accessible()));
    }
    let page = audit(&format!("{start}{enter}{space}></div>"), true);
    let button = &page.elements[0];
    assert!(button.custom() && button.opens() && button.keyboard() && button.accessible());
}

#[test]
fn every_media_opener_is_a_named_keyboard_control() {
    let openers: Vec<_> = PAGE.elements.iter().filter(|e| e.opens()).collect();
    assert!(!openers.is_empty());
    for e in openers {
        assert!(e.accessible(), "{:?}", e.attrs);
    }
}

#[test]
fn the_media_opener_check_can_fail() {
    for source in [
        r#"<div class="frame" @click="msg.mediaLoadFailed || openMedia(msg)"></div>"#,
        r#"<button type="button" :aria-label="t('Open photo')" @click="openMedia(msg)"></button>"#,
    ] {
        let page = audit(source, true);
        assert!(page.elements[0].opens());
        assert_eq!(page.elements[0].accessible(), source.starts_with("<button"));
    }
}

#[test]
fn the_video_bubble_is_named_play_video() {
    let block = excerpt(
        &HTML,
        r#"<div v-else-if="msg.media?.type === 'video'">"#,
        6000,
    );
    let page = audit(block, false);
    let opener = page.elements.iter().find(|e| e.opens()).unwrap();
    let expr = opener.attr(":aria-label");
    assert_eq!(opener.name, "button");
    assert!(!expr.is_empty());
    for (deleted, name) in [
        (false, "Play video"),
        (true, "Play video, deleted in Telegram"),
    ] {
        let script = format!(
            "const t = (key) => key;\nconst isBubbleDeleted = () => {deleted};\nconst msg = {{ is_deleted: {deleted}, media: {{ type: 'video' }} }};\nrequire('node:assert/strict').equal(({expr}), {});\n",
            json!(name)
        );
        run_node(&script, None);
    }
}

#[test]
fn the_sign_in_page_and_the_archive_each_have_one_main_landmark() {
    let mains: Vec<_> = PAGE
        .elements
        .iter()
        .filter(|e| e.name == "main")
        .map(|e| {
            ["v-if", "v-else-if", "v-else"]
                .into_iter()
                .find(|k| e.attrs.contains_key(*k))
                .unwrap()
        })
        .collect();
    assert_eq!(mains, ["v-else-if", "v-else"]);
    assert!(HTML.contains(r#"<main v-else-if="!isAuthenticated""#));
    assert!(re(r"<!-- Main App -->\s*<main v-else ").is_match(&HTML));
}

#[test]
fn the_resize_handles_say_their_width() {
    let handles: Vec<_> = PAGE
        .elements
        .iter()
        .filter(|e| e.attr("role") == "separator" && e.attrs.contains_key("tabindex"))
        .collect();
    assert_eq!(handles.len(), 2);
    for (handle, (width, pane)) in handles
        .into_iter()
        .zip([("chatListWidth", "chatList"), ("infoPanelWidth", "info")])
    {
        assert_eq!(handle.attr(":aria-valuenow"), width);
        assert_eq!(
            handle.attr(":aria-valuemin"),
            format!("PANE_LIMITS.{pane}.min")
        );
        assert_eq!(
            handle.attr(":aria-valuemax"),
            format!("PANE_LIMITS.{pane}.max")
        );
    }
    assert!(
        HTML.rsplit_once("                return {")
            .unwrap()
            .1
            .contains("                    PANE_LIMITS,\n")
    );
}

#[test]
fn the_main_menu_opens_from_the_start_of_the_sidebar_on_a_wide_screen() {
    let css = re(r"(?s)/\*.*?\*/").replace_all(HTML.split_once(r#"<div id="app""#).unwrap().0, "");
    let wide = matches(r"(?s)@media \(min-width: 768px\) \{(.*?)\n        \}", &css).concat();
    let rule = one(r"html \.popover-sheet\.main-menu \{([^}]*)\}", &wide);
    contains(
        &rule,
        &["inset-inline-start: 0;", "inset-inline-end: auto;"],
    );
    assert!(re(r"\.sidebar-bar \{[^}]*position: relative;").is_match(&wide));
    assert!(re(r#"<div class="shrink-0">\s*<button ref="mainMenuButton""#).is_match(&HTML));
}
