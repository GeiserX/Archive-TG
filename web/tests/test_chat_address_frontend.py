"""An open chat has its own address (#952).

Opening a chat used to leave the address at ``/``: a reload, Back from another
site and a copied address all lost the place. The chat header's More actions
menu had no chat link either. The template's own address writer and its
``Copy chat link`` handler run here under node with a stubbed ``history``.
"""

import json

from test_frontend_audit_fixes import INDEX_HTML, _extract_const_arrow_function, _run_node

HTML = INDEX_HTML.read_text(encoding="utf-8")
CHAT = "123456789"

PRELUDE = """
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
"""


def _program(epilogue: str) -> str:
    parts = [PRELUDE]
    if "const writeChatAddress = " in HTML:
        parts.append(_extract_const_arrow_function(HTML, "writeChatAddress", asynchronous=False))
    if "watch(() => selectedChat.value?.ref, writeChatAddress)" in HTML:
        parts.append("watch(() => selectedChat.value?.ref, writeChatAddress)")
    if "const copyChatLink = " in HTML:
        parts.append(_extract_const_arrow_function(HTML, "copyChatLink", asynchronous=True))
    parts.append(
        ";(async () => {\n"
        + epilogue
        + "\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });\n"
    )
    return "\n".join(parts)


def test_selecting_a_chat_writes_its_address_and_closing_clears_it() -> None:
    _run_node(
        _program(
            f"""
            selectedChat.value = {{ ref: '{CHAT}' }};
            assert.equal(new URLSearchParams(location.search).get('chat'), '{CHAT}', 'opening a chat left the address at /');
            assert.equal(location.search, '?theme=night&chat={CHAT}', 'other address parameters were lost');
            // The entry's own state stays: the Back guard reads it.
            assert.deepEqual(REPLACED[REPLACED.length - 1], {{ tgAppGuard: true }});
            selectedChat.value = {{ ref: 'other' }};
            assert.equal(new URLSearchParams(location.search).get('chat'), 'other');
            selectedChat.value = null;
            assert.equal(location.search, '?theme=night', 'closing the chat left its address');
            """
        )
    )


def test_signing_out_clears_the_address_and_an_ended_session_keeps_it() -> None:
    """The next person on this browser does not land on the last chat. A
    session that ended by itself opens the same chat after the sign-in."""
    logout = _extract_const_arrow_function(HTML, "performLogout", asynchronous=True)
    if "const logOut = " in HTML:
        logout += ";\n" + _extract_const_arrow_function(HTML, "logOut", asynchronous=False)
    else:
        logout += ";\nconst logOut = performLogout"
    end_all = _extract_const_arrow_function(HTML, "endAllSessions", asynchronous=True)
    stubs = """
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
    """
    _run_node(
        _program(
            stubs
            + logout
            + ";\n"
            + end_all
            + """;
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
            """
        )
    )


def test_a_message_link_keeps_its_message_while_that_chat_is_open() -> None:
    _run_node(
        _program(
            f"""
            addressLink = {{ chat: '{CHAT}', msg: '42' }};
            selectedChat.value = {{ ref: '{CHAT}' }};
            assert.equal(location.search, '?theme=night&chat={CHAT}&msg=42');
            selectedChat.value = {{ ref: 'other' }};
            assert.equal(location.search, '?theme=night&chat=other', 'another chat kept the old message id');
            selectedChat.value = {{ ref: '{CHAT}' }};
            assert.equal(location.search, '?theme=night&chat={CHAT}', 'the message link came back after it was left');
            """
        )
    )


def test_more_actions_menu_copies_the_chat_link() -> None:
    menu_start = HTML.index('<div v-if="chatMenuOpen" role="group" :aria-label="t(\'More actions\')"')
    menu = HTML[menu_start : HTML.index("<!-- Info panel toggle (#433)", menu_start)]
    assert '@click="copyChatLink()"' in menu, "the chat header's More actions menu has no Copy chat link"
    assert "{{ t('Copy chat link') }}" in menu
    _run_node(
        _program(
            f"""
            selectedChat.value = {{ ref: '{CHAT}' }};
            await copyChatLink();
            assert.deepEqual(CLIPBOARD, ['https://archive.example/?chat={CHAT}']);
            assert.deepEqual(TOASTS, ['Link copied']);
            assert.equal(chatMenuOpen.value, false);
            """
        )
    )
    for path in sorted((INDEX_HTML.parent.parent / "static" / "i18n").glob("*.json")):
        if path.stem != "languages":
            assert "Copy chat link" in json.loads(path.read_text(encoding="utf-8")), path.name
