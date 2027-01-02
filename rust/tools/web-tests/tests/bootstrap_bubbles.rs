// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn reply_quote_is_reachable_from_the_keyboard() {
    let start = HTML
        .find(r#"<div v-if="msg.reply_to_msg_id" @click="jumpToReply(msg.reply_to_msg_id)""#)
        .unwrap();
    let button = &HTML[start..];
    let class = button.find(r#"class="reply-quote"#).unwrap();
    let quote = &button[..class + button[class..].find('>').unwrap()];
    contains(
        quote,
        &[
            r#"role="button" tabindex="0""#,
            r#"@keydown.enter.prevent="jumpToReply(msg.reply_to_msg_id)""#,
        ],
    );
}

#[test]
fn deleted_text_stays_readable() {
    excludes(
        &HTML,
        &["{ 'opacity-50': msg.is_deleted }", "message-text-deleted"],
    );
    contains(&HTML, &["isBubbleDeleted(msg) ? 'is-deleted' : ''"]);
    let rule = &HTML[HTML.find(".message-bubble.is-deleted {").unwrap()..];
    let rule = rule.split_once("}").unwrap().0;
    contains(
        rule,
        &[
            "background-image: linear-gradient(var(--tg-deleted-wash), var(--tg-deleted-wash)), var(--tg-bubble-image, none);",
        ],
    );
    excludes(&HTML, &["--tg-deleted-edge"]);
    excludes(rule, &["box-shadow"]);
    assert_eq!(
        HTML.matches("--tg-deleted-wash: rgb(122 46 46 / 0.22);")
            .count(),
        5
    );
    assert_eq!(
        HTML.matches("--tg-deleted-wash: rgb(122 46 46 / 0.2);")
            .count(),
        1
    );
    assert_eq!(
        HTML.matches("--tg-deleted-wash: rgb(90 30 30 / 0.38);")
            .count(),
        1
    );
    assert_eq!(
        HTML.matches("--tg-deleted-wash: rgb(255 80 72 / 0.11);")
            .count(),
        4
    );
    excludes(
        &HTML,
        &[
            "rgb(163 58 47 / 0.06)",
            "rgb(122 46 46 / 0.16)",
            "--tg-deleted-wash: rgb(255 154 143",
            "inset 0 0 0 1.5px",
            "--tg-deleted-bar",
        ],
    );
    contains(
        &HTML,
        &[
            ".message-meta .meta-deleted {",
            "background: linear-gradient(var(--tg-deleted-wash), var(--tg-deleted-wash)), rgb(var(--tg-bubble-tail));",
        ],
    );
}

#[test]
fn deleted_boxes_skip_the_wash() {
    for (selector, token) in [
        (".bg-tg-quote-bg", "--tg-quote-bg"),
        (".bg-tg-preview-bg", "--tg-preview-bg"),
        (".tg-blockquote", "--tg-blockquote-bg"),
        (".reaction-chip", "--tg-reaction-bg"),
    ] {
        let rule = cut(
            &HTML,
            &format!(".message-bubble.is-deleted {selector} {{"),
            "}",
        );
        assert!(
            rule.contains(&format!("background: linear-gradient(var({token}), var({token})), rgb(var(--tg-bubble-fill));")),
            "{selector}"
        );
    }
}

#[test]
fn a_failed_load_is_neither_an_empty_chat_nor_the_end_of_history() {
    contains(
        &HTML,
        &["if (chatVersion === myVersion) messagesLoadError.value = opening ? 'opening' : 'page'"],
    );
    let edge = &HTML[HTML
        .find(r#"v-else-if="!loading && messagesLoadError""#)
        .unwrap()..HTML.find(r#"ref="scrollAnchor""#).unwrap()];
    before(
        edge,
        r#"@click="retryLoadMessages""#,
        "No messages to show in this chat",
    );
    contains(
        edge,
        &[
            r#"v-else-if="hasMore && !loading && messages.length > 0" ref="loadMoreSentinel""#,
            r#"v-else-if="!hasMore && messages.length > 0""#,
            "Nothing older in the archive",
        ],
    );
}

#[test]
fn an_empty_chat_says_so() {
    contains(
        &HTML,
        &[
            r#"v-else-if="!loading && !hasMore && sortedMessages.length === 0""#,
            "No messages to show in this chat",
        ],
    );
}

#[test]
fn search_hits_take_the_chat_rows_peer_colour() {
    contains(
        &HTML,
        &[r#":style="{ background: getSearchChatAvatarFill(row.chat) }""#],
    );
    excludes(&HTML, &["getChatAvatarFill(row.chat)"]);
    let body = cut(
        &HTML,
        "const getSearchChatAvatarFill = (chat) =>",
        "\n                }\n",
    );
    contains(
        body,
        &[
            "chats.value.find(c => c.ref === chat?.ref)",
            "return `var(--tg-avatar-${hash % 7})`",
        ],
    );
}

#[test]
fn header_popovers_are_a_bottom_sheet_on_phones() {
    assert_eq!(HTML.matches(r#"class="popover-sheet "#).count(), 3);
    let sheet = &HTML[HTML
        .find("        @media (max-width: 767px) {\n            html .popover-sheet {")
        .unwrap()..];
    let sheet = sheet.split_once("\n        }\n").unwrap().0;
    for rule in [
        "position: fixed;",
        "left: 0;",
        "right: 0;",
        "bottom: 0;",
        "max-height: 70vh;",
        "var(--sab)",
    ] {
        contains(sheet, &[rule]);
    }
    contains(sheet, &["min-height: 48px;"]);
}

#[test]
fn the_viewer_uses_the_system_font_and_ships_no_webfont() {
    excludes(&HTML, &["inter.css", "'Inter'"]);
    contains(
        &HTML,
        &[r#"--tg-font: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto,"#],
    );
}

#[test]
fn the_meta_row_is_twelve_pixels_with_tabular_figures() {
    contains(&HTML, &["--tg-meta-size: 0.75rem;"]);
    let meta = &HTML[HTML.find("        .message-meta {").unwrap()..];
    let meta = meta.split_once("\n        }").unwrap().0;
    contains(
        meta,
        &[
            "font-size: var(--tg-meta-size);",
            "font-variant-numeric: tabular-nums;",
        ],
    );
    excludes(&HTML, &[r#"class="message-meta text-[10px]"#]);
}

#[test]
fn archive_figures_use_one_icon_set_not_emoji() {
    for emoji in ["📊", "💬 Chats", "📬", "🖼️ Media", "💾"] {
        excludes(&HTML, &[emoji]);
    }
    excludes(&HTML, &["stats-inline"]);
    let stats = &HTML[HTML
        .find(r#"<template v-else-if="mainMenuPage === 'stats'">"#)
        .unwrap()..];
    let stats = stats.split_once("</template>").unwrap().0;
    assert_eq!(stats.matches(r#"<div class="tg-row"><svg"#).count(), 2);
    assert_eq!(stats.matches(r#"class="tg-row"><svg"#).count(), 4);
    assert_eq!(
        HTML.matches(r#"<button v-if="chatStats.deleted_messages > 0" type="button" class="tg-row" @click="openDeletedOnlyFromInfo""#)
            .count(),
        1
    );
    excludes(&HTML, &[".info-row"]);
    contains(
        &HTML,
        &[
            r#"aria-labelledby="info-archive-title""#,
            "{{ t('In the archive') }}</h4>",
        ],
    );
}
