// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn deletion(body: &str) {
    let mut parts = vec![
        r#"
"use strict";
const assert = require('node:assert/strict');
const isGroupChatType = (type) => type === 'group' || type === 'supergroup';
const t = key => key;
"#,
    ];
    for name in [
        "getChatName",
        "isDeletedChat",
        "isKeptDeletedAccount",
        "isDeletedSender",
        "getChatTypeLabel",
    ] {
        parts.push(extract_const_arrow_function(&HTML, name, false));
    }
    parts.push(body);
    run_node(&parts.join("\n"), None);
}

cases!(
    deletion,
    recorded_deletion_marks_a_chat_that_kept_its_name(
        r"
const kept = { type: 'private', first_name: 'Sample', last_name: 'Person', account_deleted_at: '2026-01-02T03:04:05' };
assert.equal(getChatName(kept), 'Sample Person');
assert.equal(isDeletedChat(kept), true);
assert.equal(isKeptDeletedAccount(kept), true);
assert.equal(getChatTypeLabel(kept), 'deleted account');

// A row an older snapshot erased still reads as deleted, with no tag: its name says it.
const erased = { type: 'private', first_name: null, last_name: null, username: null };
assert.equal(getChatName(erased), 'Deleted Account');
assert.equal(isDeletedChat(erased), true);
assert.equal(isKeptDeletedAccount(erased), false);
// Erased by an older snapshot, then flagged: the name already says it, so no tag.
const erasedFlagged = { ...erased, account_deleted_at: '2026-01-02T03:04:05' };
assert.equal(isDeletedChat(erasedFlagged), true);
assert.equal(isKeptDeletedAccount(erasedFlagged), false);

const live = { type: 'private', first_name: 'Sample' };
assert.equal(isDeletedChat(live), false);
assert.equal(isKeptDeletedAccount(live), false);
assert.equal(getChatTypeLabel(live), 'private chat');
assert.equal(isDeletedChat(null), false);
assert.equal(isKeptDeletedAccount(null), false);
"
    ),
    sender_reads_the_recorded_field(
        r"
assert.equal(isDeletedSender({ sender_name: 'Sample Person', sender_account_deleted_at: '2026-01-02T03:04:05' }), true);
assert.equal(isDeletedSender({ sender_name: 'Sample Person', sender_account_deleted_at: null }), false);
assert.equal(isDeletedSender({ sender_name: 'Sample Person' }), false);
assert.equal(isDeletedSender(null), false);
"
    ),
);

#[test]
fn templates_show_the_tag_and_expose_the_helpers() {
    for prefix in [
        r#"isKeptDeletedAccount\(chat\)" class="chat-row-sub deleted-account-tag""#,
        r#"isKeptDeletedAccount\(row\.chat\)" class="chat-row-sub deleted-account-tag""#,
        r#"isDeletedSender\(msg\)" class="deleted-account-tag[^"]*""#,
    ] {
        let pattern = [
            r#"<span v-if=""#,
            prefix,
            r"[^>]*>.*?\{\{ t\('Deleted account'\) \}\}</span>",
        ]
        .concat();
        assert!(re(&pattern).is_match(&HTML), "{pattern}");
    }
    contains(
        &HTML,
        &[
            r#"<template v-else-if="isDeletedChat(row.chat)">"#,
            r#"v-if="isDeletedSender(senderInfoMessage)""#,
        ],
    );
    for name in ["isDeletedChat", "isKeptDeletedAccount", "isDeletedSender"] {
        assert!(re(&format!(r"(?m)^\s+{name},$")).is_match(&HTML), "{name}");
    }
}
