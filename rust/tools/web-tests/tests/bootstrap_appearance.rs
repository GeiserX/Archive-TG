// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn lightbox_block() -> &'static str {
    cut(
        &HTML,
        "<!-- Lightbox Modal for Images -->",
        "<!-- Admin Panel",
    )
}

#[test]
fn lightbox_controls_are_drawn_for_the_scrim() {
    let lightbox = lightbox_block();
    excludes(lightbox, &["text-tg-ink"]);
    assert_eq!(lightbox.matches("lightbox-control absolute").count(), 3);
    contains(
        lightbox,
        &[
            r#":aria-label="t('Close')""#,
            r#":aria-label="t('Download')""#,
            r#":aria-label="t('Show in chat')""#,
        ],
    );
}

#[test]
fn bubble_type_follows_the_browser_font_size() {
    let root = cut(
        &HTML,
        "        :root {\n            --tg-font:",
        "\n        }",
    );
    for token in [
        "--tg-text-size",
        "--tg-line-height",
        "--tg-bubble-pad-y",
        "--tg-bubble-pad-x",
    ] {
        let value = one(&format!(r"{token}:\s*([^;]+);"), root);
        assert!(value.ends_with("rem"), "{token} is {value}");
    }
}

#[test]
fn forward_header_has_its_own_colour_token() {
    let header = cut(&HTML, r#"class="forward-header"#, "</div>");
    contains(header, &["text-tg-forward"]);
    excludes(header, &["border-", "bg-tg-quote-bg"]);
    contains(
        &HTML,
        &[
            "--tg-forward: var(--tg-forward-in);",
            "--tg-forward: var(--tg-forward-out);",
        ],
    );
}

#[test]
fn selected_chat_row_is_a_class_hover_cannot_override() {
    contains(&HTML, &["'is-active': selectedChat?.ref === chat.ref"]);
    excludes(&HTML, &["'bg-tg-active': selectedChat"]);
    contains(
        &HTML,
        &[
            ".chat-row.is-active:hover {",
            "color: rgb(var(--tg-active-muted));",
        ],
    );
}

#[test]
fn lightbox_shows_caption_deleted_tag_and_way_back() {
    let lightbox = lightbox_block();
    contains(
        lightbox,
        &[
            "{{ lightboxCaption(lightboxMedia) }}",
            r#"<span v-if="lightboxMedia.is_deleted" class="lightbox-deleted"#,
            r#"@click="lightboxShowInChat""#,
        ],
    );
    contains(&HTML, &["-webkit-line-clamp: 3;"]);
}
