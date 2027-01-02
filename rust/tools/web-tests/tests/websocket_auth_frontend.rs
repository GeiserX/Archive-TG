// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FINISH: &str =
    "\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });\n";

const PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const console = { error: () => {}, log: () => {}, warn: () => {} };
const WATCHERS = [];
const ref = (initial) => {
    let value = initial;
    const box = {
        get value() { return value; },
        set value(next) {
            const before = value;
            value = next;
            for (const { source, callback } of WATCHERS) if (source === box && before !== next) callback(next, before);
        },
    };
    return box;
};
const watch = (source, callback) => { WATCHERS.push({ source, callback }); };
const isAuthenticated = ref(false);
const selectedChat = ref(null);
const handleWebSocketMessage = () => {};
const window = { location: { protocol: 'https:', host: 'archive.example' } };
const SOCKETS = [];
class WebSocket {
    constructor(url) { this.url = url; this.closed = false; SOCKETS.push(this); }
    send() {}
    close() { this.closed = true; }
}
let TIMERS = [];
const setTimeout = (fn, ms) => { TIMERS.push({ fn, ms }); return TIMERS.length; };
const clearTimeout = (id) => { if (TIMERS[id - 1]) TIMERS[id - 1].cancelled = true; };
const pending = () => TIMERS.filter((timer) => !timer.cancelled);
const fireTimers = () => { const due = pending(); TIMERS = []; for (const timer of due) timer.fn(); };
let SESSION_LIVE = true;
const FETCHES = [];
let PINS = () => ({ ok: true, json: async () => [] });
const fetch = async (url) => {
    FETCHES.push(url);
    if (url.endsWith('/pinned')) return PINS();
    return { ok: true, json: async () => ({ authenticated: SESSION_LIVE, auth_required: true }) };
};
let ws = null;
let wsReconnectTimer = null;
let liveFramesMissed = false;
let resubscribedRef = null;
const flush = () => new Promise((resolve) => setImmediate(resolve));
"#;

fn declarations() -> String {
    let mut parts = Vec::new();
    for name in [
        "stopWebSocket",
        "sessionStillLive",
        "followSessionForLiveUpdates",
    ] {
        if HTML.contains(&format!("const {name} = ")) {
            parts.push(extract_const_arrow_function(
                &HTML,
                name,
                name == "sessionStillLive",
            ));
        }
    }
    parts.push(extract_const_arrow_function(&HTML, "initWebSocket", false));
    let watch = "watch(isAuthenticated, followSessionForLiveUpdates)";
    if HTML.contains(watch) {
        parts.push(watch);
    }
    parts.join("\n")
}

fn run(epilogue: &str) {
    run_node(
        &[
            PRELUDE,
            &declarations(),
            "\n;(async () => {\n",
            epilogue,
            FINISH,
        ]
        .concat(),
        None,
    );
}

#[test]
fn sign_in_page_opens_no_socket_and_sign_in_opens_exactly_one() {
    run(concat!(
        r"
        // The mount path on the signed-out sign-in page.
        initWebSocket();
        fireTimers();
        assert.equal(SOCKETS.length, 0, 'the sign-in page opened /ws/updates before sign-in');
        assert.equal(pending().length, 0, 'a reconnect timer is pending on the sign-in page');
        // Signing in opens the socket once, without a reload.
        isAuthenticated.value = true;
        assert.equal(SOCKETS.length, 1, 'sign-in did not open exactly one socket');
        assert.equal(SOCKETS[0].url, 'wss://archive.example/ws/updates');
        // The session ending closes it, and nothing retries.
        isAuthenticated.value = false;
        assert.equal(SOCKETS[0].closed, true, 'the socket stayed open after the session ended');
        fireTimers();
        assert.equal(SOCKETS.length, 1);
",
        "        "
    ));
}

#[test]
fn refused_handshake_of_an_ended_session_stops_retrying() {
    run(concat!(
        r"
        isAuthenticated.value = true;
        initWebSocket();
        const opened = SOCKETS.length;
        // The server ended the session: the handshake is refused (403) before it opens.
        SESSION_LIVE = false;
        SOCKETS[SOCKETS.length - 1].onclose();
        await flush();
        assert.deepEqual(FETCHES, ['/api/auth/check'], 'a refused handshake did not ask whether the session is live');
        assert.equal(isAuthenticated.value, false, 'an ended session still counts as signed in');
        fireTimers();
        assert.equal(SOCKETS.length, opened, 'a refused handshake retried on the 5 s loop');
        assert.equal(pending().length, 0);
",
        "        "
    ));
}

#[test]
fn a_dropped_live_socket_still_reconnects() {
    run(concat!(
        r"
        isAuthenticated.value = true;
        initWebSocket();
        const socket = SOCKETS[SOCKETS.length - 1];
        socket.onopen();
        socket.onclose();
        await flush();
        assert.deepEqual(FETCHES, [], 'a socket that had opened asked the session check');
        assert.equal(pending().length, 1, 'a dropped live socket did not schedule its reconnect');
        assert.equal(pending()[0].ms, 5000);
        fireTimers();
        assert.equal(SOCKETS.length >= 2, true, 'the reconnect did not open a new socket');
        assert.equal(SOCKETS[SOCKETS.length - 1].url, 'wss://archive.example/ws/updates');
",
        "        "
    ));
}

fn run_reconnect(body: &str) {
    let stub = "const handleWebSocketMessage = () => {};\n";
    assert!(PRELUDE.contains(stub));
    run_node(
        &[
            PRELUDE.replace(stub, "").as_str(),
            r"
const selectedPaneTopic = ref(null);
const pinnedMessages = ref([]);
const currentPinnedIndex = ref(0);
let pinsRequestSeq = 0;
",
            &pin_functions(&HTML),
            "\n",
            &declarations(),
            "\n",
            extract_const_arrow_function(&HTML, "handleWebSocketMessage", false),
            r"
const socket = () => SOCKETS[SOCKETS.length - 1];
const subscribed = async (chat) => {
    socket().onmessage({ data: JSON.stringify({ type: 'subscribed', chat_ref: chat }) });
    await flush();
};
const reconnect = async () => { socket().onclose(); await flush(); fireTimers(); socket().onopen(); };
const shown = () => pinnedMessages.value.map((pin) => pin.id);
(async () => {
    isAuthenticated.value = true;
    selectedChat.value = { ref: 'a' };
    pinnedMessages.value = [{ id: 50 }];
    socket().onopen();
    await subscribed('a');
    assert.deepEqual(FETCHES, [], 'the first connection asked for the pins');
",
            body,
            r"
    process.stdout.write('DONE');
})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });
",
        ]
        .concat(),
        Some("DONE"),
    );
}

#[test]
fn a_reconnect_refreshes_the_pins_once_after_the_acknowledgement() {
    run_reconnect(concat!(
        r"
        PINS = () => ({ ok: true, json: async () => [{ id: 60 }] });
        // The first try fails before it opens, the second one opens.
        socket().onclose();
        await flush();
        fireTimers();
        await reconnect();
        FETCHES.length = 0;
        await flush();
        assert.deepEqual(FETCHES, [], 'the pins were read before the server subscribed the chat');
        await subscribed('a');
        assert.deepEqual(FETCHES, ['/api/chats/a/pinned']);
        assert.deepEqual(shown(), [60]);
        await subscribed('a');
        assert.equal(FETCHES.length, 1, 'a repeated acknowledgement asked again');
",
        "        "
    ));
}

#[test]
fn a_failed_refresh_after_a_reconnect_keeps_the_pins() {
    run_reconnect(concat!(
        r"
        const down = async () => { throw new TypeError('network down'); };
        for (const answer of [() => ({ ok: false, status: 503 }), down]) {
            PINS = answer;
            FETCHES.length = 0;
            await reconnect();
            await subscribed('a');
            assert.deepEqual(FETCHES, ['/api/chats/a/pinned']);
            assert.deepEqual(shown(), [50]);
        }
",
        "        "
    ));
}

#[test]
fn a_chat_change_before_the_acknowledgement_refreshes_no_pins() {
    run_reconnect(concat!(
        r"
        await reconnect();
        // Opening the other chat loads its pins and subscribes it.
        selectedChat.value = { ref: 'b' };
        await subscribed('a');
        await subscribed('b');
        assert.deepEqual(FETCHES, []);
",
        "        "
    ));
}

#[test]
fn mount_leaves_the_socket_to_the_session_watcher() {
    let start = HTML.find("onMounted(async () => {").unwrap();
    let end = matching_closing_brace(&HTML, start + HTML[start..].find('{').unwrap());
    assert!(!HTML[start..=end].contains("initWebSocket()"));
}
