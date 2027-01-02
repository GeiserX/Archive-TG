// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const selectedChat = ref({ ref: 'c1', type: 'channel', id: -1004200001 });
"#;

const VIEWER_PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const t = key => key;
const selectedChat = { value: null };
const getCurrentSenderName = (msg) => msg.first_name || msg.username || null;
"#;

const OWNER_A: i64 = 420_009_001;
const OWNER_B: i64 = 420_009_002;
fn element_at<'a>(html: &'a str, start: usize, tag: &str) -> &'a str {
    let opening = format!("<{tag}");
    let closing = format!("</{tag}>");
    let mut depth = 0usize;
    let mut at = start;
    loop {
        let end = at + html[at..].find(&closing).unwrap();
        depth += html[at..end].matches(&opening).count();
        depth = depth.checked_sub(1).unwrap();
        at = end + closing.len();
        if depth == 0 {
            return &html[start..at];
        }
    }
}

#[test]
fn message_search_hits_carry_the_account_badge() {
    let row = element_at(
        &HTML,
        HTML.find(r#"<div v-for="(row, index) in messageSearch.results""#)
            .unwrap(),
        "div",
    );
    let at = re(r#"class="account-tag[" ]"#).find(row).unwrap().start();
    let badge = element_at(row, row[..at].rfind("<span").unwrap(), "span");
    assert!(badge.contains("row.chat.account_id"));
    let script = [
        VUE_RUNTIME.as_str(),
        r"
const t = (key, params = {}) => key.replace(/\{(\w+)\}/g, (_, name) => String(params[name]));
const ref = (value) => ({ value });
const computed = (get) => ({ get value() { return get() } });
const accountList = ref([]);
const accountLabels = ref({ 1: 'Account A', 2: 'Account B' });
const multiAccount = computed(() => accountList.value.length > 1)
const accountLabel = (id) => accountLabels.value[id] || t('account {id}', { id })
const ACCOUNT_TAG_ORDER = [5, 3, 2, 1, 4, 6, 0]
",
        extract_const_arrow_function(&HTML, "accountTagStyle", false),
        r"
const hits = [{ chat: { ref: 'a', account_id: 1 } }, { chat: { ref: 'b', account_id: '2' } }, { chat: { ref: 'c' } }];
const render = () => hits.map((row) => {
    const root = mount(BADGE, () => ({ row, t, multiAccount: multiAccount.value, accountLabel, accountTagStyle }));
    return walk(root).filter((n) => n.tag === 'span').map((n) => [(n.text || n.children.map((c) => c.text).join('')).trim(), n.props.style && n.props.style['--tag']]);
});
const single = render();
accountList.value = [{ id: 1 }, { id: 2 }];
console.log(JSON.stringify({ single, multi: render() }));
",
    ]
    .concat()
    .replace("BADGE", &dumps(&json!(badge)));
    let out = parse_json(&run_node_output(&script));
    assert_eq!(out["single"], json!([[], [], []]));
    assert_eq!(
        out["multi"],
        json!([
            [["Account A", "var(--tg-tag-5)"]],
            [["Account B", "var(--tg-tag-3)"]],
            []
        ])
    );
}

#[test]
fn a_chat_row_held_by_three_accounts_keeps_one_readable_badge() {
    let chips = element_at(
        &HTML,
        HTML.find(
            r#"<span v-if="multiAccount && chatAccountLabels(chat).length" class="chat-row-chips""#,
        )
        .unwrap(),
        "span",
    );
    let script = [
        VUE_RUNTIME.as_str(),
        r"
const t = (key, params = {}) => key.replace(/\{(\w+)\}/g, (_, name) => String(params[name]));
const accountLabels = { value: { 1: 'Work', 2: 'Family', 3: 'Phone' } };
const accountLabel = (id) => accountLabels.value[id] || t('account {id}', { id });
const accountTagStyle = (id) => ({ '--tag': 'var(--tg-tag-' + id + ')' });
",
        cut(
            &HTML,
            "const chatAccountLabels = (chat) =>",
            "\n                // ",
        ),
        r"
const render = (accounts) => {
    const root = mount(CHIPS, () => ({ chat: { accounts }, t, multiAccount: true, chatAccountLabels, accountLabel, accountTagStyle }));
    const spans = walk(root).filter((n) => n.tag === 'span' && n !== root.children[0]);
    const text = (n) => (n.text || n.children.map((c) => c.text || '').join('')).trim();
    return {
        shown: spans.filter((n) => !String(n.props.class || '').includes('sr-only')).map(text),
        spoken: spans.filter((n) => String(n.props.class || '').includes('sr-only')).map(text),
        title: root.children[0].props.title || null,
    };
};
console.log(JSON.stringify([render([1, 2, 3]), render([1, 2]), render([2])]));
",
    ]
    .concat()
    .replace("CHIPS", &dumps(&json!(chips)));
    let out = parse_json(&run_node_output(&script));
    let [three, two, one] = out.as_array().unwrap().as_slice() else {
        panic!("expected three rows: {out}")
    };
    assert_eq!(three["shown"], json!(["Work", "+2"]));
    assert_eq!(three["spoken"], json!(["Family, Phone"]));
    assert_eq!(three["title"], "Work, Family, Phone");
    assert_eq!(two["shown"], json!(["Work", "+1"]));
    assert_eq!(
        one,
        &json!({"shown":["Family"],"spoken":[],"title":"Family"})
    );
}

fn own_message(multi_account: bool, chat: Option<Value>, body: &str) {
    let mut script = format!("{PRELUDE}\nconst multiAccount = {{ value: {multi_account} }};\n");
    if let Some(chat) = chat {
        script.push_str(&format!("selectedChat.value = {};\n", dumps(&chat)));
    }
    script.push_str(extract_const_arrow_function(&HTML, "isOwnMessage", false));
    script.push(';');
    script.push_str(body);
    run_node(&script, None);
}
fn row_a() -> Value {
    json!({"ref":"rowA","type":"private","id":OWNER_B,"account_id":1})
}

#[test]
fn the_other_account_s_message_is_mine_even_with_is_outgoing_zero() {
    own_message(
        true,
        None,
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: 2 }), true,
                'a message sent by another entitled account is the reader\'s own');
            assert.equal(isOwnMessage({ is_outgoing: 1, sender_account_id: 1 }), true,
                'the displayed account\'s own messages are unchanged');
",
            "            "
        ),
    );
}

#[test]
fn a_stranger_is_still_a_stranger() {
    own_message(
        true,
        None,
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: null }), false,
                'an ordinary participant stays on the left');
",
            "            "
        ),
    );
}

#[test]
fn a_masked_account_reads_as_a_stranger() {
    own_message(
        true,
        None,
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: undefined }), false);
",
            "            "
        ),
    );
}

#[test]
fn a_single_account_install_is_driven_by_is_outgoing_alone() {
    own_message(
        false,
        None,
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: 1 }), false,
                'one account: the flag decides, exactly as before 8.12.1');
            assert.equal(isOwnMessage({ is_outgoing: 1, sender_account_id: 1 }), true);
",
            "            "
        ),
    );
}

#[test]
fn from_a_s_row_a_is_right_and_b_is_left() {
    own_message(
        true,
        Some(row_a()),
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 1, sender_account_id: 1 }), true, 'A wrote it, in the row of A');
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: 2 }), false,
                'B is the other person in the row of A, archived or not');
",
            "            "
        ),
    );
}

#[test]
fn from_b_s_row_the_picture_is_mirrored() {
    own_message(
        true,
        Some(json!({"ref":"rowB","type":"private","id":OWNER_A,"account_id":2})),
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: 1 }), false, 'A is the other person here');
            assert.equal(isOwnMessage({ is_outgoing: 1, sender_account_id: 2 }), true, 'B wrote it, in the row of B');
",
            "            "
        ),
    );
}

#[test]
fn the_row_s_own_message_stays_right_before_backfill_reaches_it() {
    own_message(
        true,
        Some(row_a()),
        "\n            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: 1 }), true);\n            ",
    );
}

#[test]
fn a_forward_in_saved_messages_stays_right() {
    own_message(
        true,
        Some(json!({"ref":"rowSaved","type":"private","id":OWNER_A,"account_id":1})),
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: 1 }), true);
            assert.equal(isOwnMessage({ is_outgoing: 1, sender_account_id: 1 }), true);
",
            "            "
        ),
    );
}

#[test]
fn a_legacy_private_row_falls_back_to_the_sender_id() {
    own_message(
        true,
        Some(row_a()),
        &concat!(
            r"
            assert.equal(isOwnMessage({ sender_account_id: 2, sender_id: __OWNER_B__ }), false);
            assert.equal(isOwnMessage({ sender_account_id: 1, sender_id: __OWNER_A__ }), true);
",
            "            "
        )
        .replace("__OWNER_B__", &OWNER_B.to_string())
        .replace("__OWNER_A__", &OWNER_A.to_string()),
    );
}

#[test]
fn a_shared_group_is_unchanged() {
    own_message(
        true,
        Some(
            json!({"ref":"rowG","type":"supergroup","id":-1004200002,"account_id":1,"accounts":[1,2]}),
        ),
        concat!(
            r"
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: 2 }), true);
            assert.equal(isOwnMessage({ is_outgoing: 0, sender_account_id: null }), false);
",
            "            "
        ),
    );
}

#[test]
fn the_legacy_private_chat_fallback_still_works() {
    run_node(
        &[
            PRELUDE,
            concat!(
                r"
            const multiAccount = { value: true };
            selectedChat.value = { ref: 'c2', type: 'private', id: 555 };
",
                "            "
            ),
            extract_const_arrow_function(&HTML, "isOwnMessage", false),
            concat!(
                r";
            assert.equal(isOwnMessage({ sender_id: 555 }), false, 'the other party');
            assert.equal(isOwnMessage({ sender_id: 999 }), true, 'anyone else in a one-to-one chat is me');
",
                "            "
            ),
        ]
        .concat(),
        None,
    );
}

#[test]
fn a_run_never_mixes_own_and_other() {
    let key = extract_const_arrow_function(&HTML, "getSenderRunKey", false);
    run_node(
        &[
            PRELUDE,
            "const getSenderName = msg => msg.sender_name || 'x';",
            &format!("{key};"),
            concat!(
                r"
                const fromA = { sender_id: 420009001, sender_account_id: 1, is_outgoing: 1 };
                const fromB = { sender_id: 420009002, sender_account_id: 2, is_outgoing: 0 };
                assert.notEqual(getSenderRunKey(fromA), getSenderRunKey(fromB),
                    'two accounts must never share a run');
",
                "                "
            ),
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn the_viewer_names_the_group_for_a_row_with_no_sender() {
    run_node(
        &[
            VIEWER_PRELUDE,
            extract_const_arrow_function(&HTML, "getSenderName", false),
            &r#"
const group = { id: __GROUP_ID__, type: 'supergroup', title: 'Test Group' };
selectedChat.value = group;
// A row archived before the fix: no sender at all.
assert.equal(getSenderName({ chat_id: __GROUP_ID__, sender_id: null, sender_name: null }), 'Test Group');
// The admin's signature still comes first, as for a channel post.
assert.equal(getSenderName({ chat_id: __GROUP_ID__, sender_id: null, raw_data: { post_author: 'Admin Title' } }), 'Admin Title');
// A row stored with the group as sender but no name.
assert.equal(getSenderName({ chat_id: __GROUP_ID__, sender_id: __GROUP_ID__, sender_name: null }), 'Test Group');
// A member posting as another channel keeps that channel's id.
assert.equal(getSenderName({ chat_id: __GROUP_ID__, sender_id: -100999 }), 'User -100999');
// A group with no title never reads "Deleted Account".
selectedChat.value = { id: __GROUP_ID__, type: 'supergroup', title: null };
assert.equal(getSenderName({ chat_id: __GROUP_ID__, sender_id: null }), 'Unknown');
selectedChat.value = group;
// A row from another chat is not given this chat's name.
assert.equal(getSenderName({ chat_id: -100999, sender_id: null }), 'Unknown');
// A private chat with no sender says it does not know.
selectedChat.value = { id: 555, type: 'private', first_name: 'Sample' };
assert.equal(getSenderName({ chat_id: 555, sender_id: null }), 'Unknown');
// Only a recorded deletion says Deleted Account.
assert.equal(getSenderName({ sender_id: null, sender_account_deleted_at: '2026-01-02T03:04:05' }), 'Deleted Account');
assert.equal(getSenderName({ sender_id: 777 }), 'User 777');
"#
                .replace("__GROUP_ID__", "-1001234567890"),
        ]
        .join("\n"),
        None,
    );
}
