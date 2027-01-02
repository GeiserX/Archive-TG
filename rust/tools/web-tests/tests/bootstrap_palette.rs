// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn page_chrome_paints_the_header_not_the_wallpaper() {
    for selector in ["        html {", "        body {"] {
        let rule = &HTML[HTML.find(selector).unwrap()..];
        let rule = rule.split_once("\n        }").unwrap().0;
        contains(rule, &["background-color: rgb(var(--tg-header));"]);
        excludes(rule, &["--tg-bg"]);
    }
    contains(&HTML, &[r#"class="flex w-full h-full bg-tg-header">"#]);
}

#[test]
fn accent_is_a_fill_never_panel_text() {
    assert!(!re(r"text-tg-accent(?:[^-\w]|$)").is_match(&HTML));
    excludes(&HTML, &["hover:bg-tg-accent ", "hover:bg-tg-n500"]);
}

#[test]
fn bubbles_draw_no_neutral_scale_text() {
    let rows = cut(
        &HTML,
        "<!-- Regular Message. Album",
        "<!-- Scroll to Bottom Button -->",
    );
    assert!(!re(r"text-tg-n\d00").is_match(rows));
    excludes(rows, &["opacity-80"]);
    contains(
        &HTML,
        &[".message-bubble.bubble-out {\n            --tg-focus: var(--tg-quote-out);"],
    );
}

#[test]
fn a_jump_marks_its_target_in_the_accent() {
    excludes(&HTML, &["bg-tg-warning/10"]);
    contains(&HTML, &["markJumpTarget(msgId)"]);
}
