// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn address(body: &str) {
    let mut parts = vec![
        r#"
"use strict";
const assert = require('node:assert/strict');
const WATCHERS = [];
const ref = (initial) => {
    let value = initial;
    const box = {
        get value() { return value; },
        set value(next) {
            value = next;
            for (const watcher of WATCHERS) {
                const now = watcher.source();
                if (now !== watcher.last) { const before = watcher.last; watcher.last = now; watcher.callback(now, before); }
            }
        },
    };
    return box;
};
const watch = (source, callback) => { WATCHERS.push({ source, callback, last: source() }); };
const window = { location: new URL('https://archive.example/?theme=night') };
const location = window.location;
const REPLACED = [];
const history = {
    state: { tgAppGuard: true },
    replaceState(state, _title, url) {
        REPLACED.push(state);
        window.location.href = new URL(String(url), window.location.href).href;
    },
};
window.history = history;
const selectedChat = ref(null);
let addressLink = null;
const TOASTS = [];
const showToast = (text) => TOASTS.push(text);
const CLIPBOARD = [];
const navigator = { clipboard: { writeText: async (text) => { CLIPBOARD.push(text); } } };
const chatMenuOpen = ref(true);
"#,
    ];
    if HTML.contains("const writeChatAddress = ") {
        parts.push(extract_const_arrow_function(
            &HTML,
            "writeChatAddress",
            false,
        ));
    }
    let watch = "watch(() => selectedChat.value?.ref, writeChatAddress)";
    if HTML.contains(watch) {
        parts.push(watch);
    }
    if HTML.contains("const copyChatLink = ") {
        parts.push(extract_const_arrow_function(&HTML, "copyChatLink", true));
    }
    let drive = format!(
        ";(async () => {{\n{body}\n}})().catch((e) => {{ process.stderr.write(String(e && e.stack || e)); process.exit(1); }});\n"
    );
    parts.push(&drive);
    run_node(&parts.join("\n"), None);
}

#[test]
fn selecting_a_chat_writes_its_address_and_closing_clears_it() {
    address(concat!(
        r"
            selectedChat.value = { ref: '123456789' };
            assert.equal(new URLSearchParams(location.search).get('chat'), '123456789', 'opening a chat left the address at /');
            assert.equal(location.search, '?theme=night&chat=123456789', 'other address parameters were lost');
            // The entry's own state stays: the Back guard reads it.
            assert.deepEqual(REPLACED[REPLACED.length - 1], { tgAppGuard: true });
            selectedChat.value = { ref: 'other' };
            assert.equal(new URLSearchParams(location.search).get('chat'), 'other');
            selectedChat.value = null;
            assert.equal(location.search, '?theme=night', 'closing the chat left its address');
",
        "            "
    ));
}

#[test]
fn a_message_link_keeps_its_message_while_that_chat_is_open() {
    address(concat!(
        r"
            addressLink = { chat: '123456789', msg: '42' };
            selectedChat.value = { ref: '123456789' };
            assert.equal(location.search, '?theme=night&chat=123456789&msg=42');
            selectedChat.value = { ref: 'other' };
            assert.equal(location.search, '?theme=night&chat=other', 'another chat kept the old message id');
            selectedChat.value = { ref: '123456789' };
            assert.equal(location.search, '?theme=night&chat=123456789', 'the message link came back after it was left');
",
        "            "
    ));
}

#[test]
fn more_actions_menu_copies_the_chat_link() {
    let menu = cut(
        &HTML,
        r#"<div v-if="chatMenuOpen" role="group" :aria-label="t('More actions')""#,
        "<!-- Info panel toggle (#433)",
    );
    contains(
        menu,
        &[r#"@click="copyChatLink()""#, "{{ t('Copy chat link') }}"],
    );
    address(concat!(
        r"
            selectedChat.value = { ref: '123456789' };
            await copyChatLink();
            assert.deepEqual(CLIPBOARD, ['https://archive.example/?chat=123456789']);
            assert.deepEqual(TOASTS, ['Link copied']);
            assert.equal(chatMenuOpen.value, false);
",
        "            "
    ));
    let mut count = 0;
    for entry in std::fs::read_dir(repo_root().join(STATIC).join("i18n")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "json") && path.file_stem().unwrap() != "languages"
        {
            assert!(
                parse_json(&read(&path)).get("Copy chat link").is_some(),
                "{}",
                path.display()
            );
            count += 1;
        }
    }
    assert!(count > 0);
}

#[test]
fn signing_out_clears_the_address_and_an_ended_session_keeps_it() {
    let logout = extract_const_arrow_function(&HTML, "performLogout", true);
    let alias = if HTML.contains("const logOut = ") {
        extract_const_arrow_function(&HTML, "logOut", false)
    } else {
        "const logOut = performLogout"
    };
    let end_all = extract_const_arrow_function(&HTML, "endAllSessions", true);
    address(
        &[
            concat!(
                r"
    let signingOut = false, providerUrl = null;
    const isAuthenticated = ref(true), userRole = ref('viewer'), currentUsername = ref('demo'), showAdminPanel = ref(false);
    const adminSessionsError = ref(''), adminSessionsMessage = ref('');
    const forgetChatPositions = () => {}, noteViewPick = () => {}, unsubscribeFromPush = async () => {};
    const askConfirm = async () => true, adminSessionEnded = () => false, loadAdminAudit = async () => {};
    const t = (key) => key, plural = (count, one, many) => many;
    const localStorage = { removeItem() {} };
    window.location.assign = () => {};
    let ended = true;
    const fetch = async () => ({ ok: true, json: async () => ({ logout_url: providerUrl, current_session_ended: ended, ended: 1 }) });
    const open = () => { selectedChat.value = null; selectedChat.value = { ref: 'r1' }; assert.match(location.search, /chat=r1/); };
",
                "    "
            ),
            logout,
            ";\n",
            alias,
            ";\n",
            end_all,
            concat!(
                r";
            for (const url of [null, 'https://sso.example/logout']) {
                providerUrl = url;
                open();
                await logOut();
                assert.equal(location.search, '?theme=night', 'signing out left the chat in the address');
            }
            open();
            await endAllSessions(false);
            assert.equal(location.search, '?theme=night', 'ending every session left the chat in the address');
            // Sessions elsewhere ended, or this one ended by itself: the chat stays.
            ended = false;
            open();
            await endAllSessions(true);
            assert.match(location.search, /chat=r1/);
            isAuthenticated.value = false;
            assert.match(location.search, /chat=r1/);
",
                "            "
            ),
        ]
        .concat(),
    );
}
