// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FINISH: &str = "\n__finished = true;\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });\n";

const PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const console = { error: () => {}, log: () => {}, warn: () => {} };
const ref = (value) => ({ value });
let MOUNT = null;
let authChecked = false;
let finishCheck;
let check = Promise.resolve();
const onMounted = (fn) => { MOUNT = fn; };
const navigator = {};
let notificationClickReady = false;
let pendingNotificationClick = null;
const openNotificationTarget = async () => {};
const authRequired = ref(false);
const oidcEnabled = ref(false);
const isAuthenticated = ref(false);
const userRole = ref('');
const currentUsername = ref('');
const noDownload = ref(false);
const loginError = ref('');
const authCheckFailed = ref(false);
const loadingAuth = ref(true);
const checkingSession = ref(true);
const LISTENERS = {};
const window = {
    location: new URL('https://archive.example/'),
    addEventListener(type, fn) { (LISTENERS[type] = LISTENERS[type] || []).push(fn); },
    history: { state: { tgAppGuard: true }, replaceState(s, _t, url) { this.state = s; window.location = new URL(String(url)); } },
};
const history = window.history;
let VIEWS = 0;
const openInitialView = async () => { VIEWS += 1; };
const initNotifications = async () => {};
const initWebSocket = () => {};
const flushPendingNotificationClick = async () => {};
const finishInitialization = () => {};
const takeSessionEndedNotice = () => false;
const POSTS = [];
let SIGNED_IN = false, AUTH_REQUIRED = true;
const fetch = async (url, options = {}) => {
    if (url === '/api/auth/check') await check;
    if (url === '/api/auth/check') return { ok: true, json: async () => ({ authenticated: SIGNED_IN, auth_required: AUTH_REQUIRED, role: SIGNED_IN ? 'viewer' : '' }) };
    if (url === '/auth/token') {
        POSTS.push(JSON.parse(options.body).token);
        return { ok: true, status: 200, json: async () => ({ success: true, role: 'token', username: '' }) };
    }
    throw new Error('unexpected fetch ' + url);
};
const flush = () => new Promise((resolve) => setImmediate(resolve));
const fire = async (type) => { for (const fn of LISTENERS[type] || []) await fn({}); await flush(); };
"#;

const TOKEN: &str = "tok_example_123456789";

const TWO_LINKS: &str = r"
let COOKIE = '';
let AUTH_REQUIRED_NOW = true;
const DELAYS = { linkA: 20, linkB: 5 };
const REFUSED = new Set();
const WAITERS = {};
const INFLIGHT = new Set();
const holdToken = (token) => {
    let enter, release;
    const entered = new Promise((resolve) => { enter = resolve; });
    const done = new Promise((resolve) => { release = resolve; });
    WAITERS[token] = async () => { delete WAITERS[token]; enter(); await done; };
    return { entered, release };
};
let RUNNING = 0, MOST = 0;
const answerToken = async (token) => {
    RUNNING += 1; MOST = Math.max(MOST, RUNNING);
    let done;
    const tracked = new Promise((resolve) => { done = resolve; });
    INFLIGHT.add(tracked);
    try {
        if (WAITERS[token]) await WAITERS[token]();
        else await new Promise((resolve) => setTimeout(resolve, DELAYS[token]));
    } finally {
        RUNNING -= 1;
        INFLIGHT.delete(tracked);
        done();
    }
    if (REFUSED.has(token)) return { ok: false, status: 401, json: async () => ({}) };
    COOKIE = token;
    return { ok: true, status: 200, json: async () => ({ success: true, role: 'token', username: token }) };
};
const SOCKETS = [];
class WebSocket {
    constructor() { this.cookie = COOKIE; this.open = true; SOCKETS.push(this); }
    send() {}
    close() { this.open = false; }
}
const openSockets = () => SOCKETS.filter((socket) => socket.open).map((socket) => socket.cookie);
let ws = null, wsReconnectTimer = null;
const selectedChat = ref(null);
const handleWebSocketMessage = () => {};
const sessionStillLive = async () => true;
const paste = (token) => { window.location.hash = '#token=' + token; for (const fn of LISTENERS.hashchange || []) fn({}); };
const settle = async () => {
    while (exchangingLink || waitingLinkToken || INFLIGHT.size) {
        if (INFLIGHT.size) await Promise.all([...INFLIGHT]);
        await flush();
    }
    // A late second view must still show.
    await new Promise((resolve) => setTimeout(resolve, 20));
};
";

fn program(epilogue: &str) -> String {
    let mut parts = vec![PRELUDE];
    if HTML.contains("const startSession = ") {
        parts.push(extract_const_arrow_function(&HTML, "startSession", false));
        parts.push("let waitingLinkToken = null; let exchangingLink = false; let chatPositionsForgotten = false");
    }
    for name in ["signInWithLinkToken", "onLinkTokenHashChange"] {
        if HTML.contains(&format!("const {name} = ")) {
            parts.push(extract_const_arrow_function(&HTML, name, true));
        }
    }
    let mount = setup_function(
        after(&HTML, "// Auth check on mount"),
        "onMounted(async () =>",
    );
    let mount = format!("{mount});");
    let runner = [";let __finished = false; process.on('beforeExit', () => { if (!__finished) { process.stderr.write('test did not finish\\n'); process.exit(1); } });\n(async () => {\n", epilogue, FINISH].concat();
    parts.extend([mount.as_str(), &runner]);
    parts.join(";\n")
}

fn two_links(epilogue: &str) -> String {
    let program = program(epilogue)
        .replace("const initWebSocket = () => {};\n", "")
        .replace(
            "const isAuthenticated = ref(false);",
            r"let live = false;
const isAuthenticated = { get value() { return live; }, set value(now) { const before = live; live = now; if (now !== before) queueMicrotask(() => followSessionForLiveUpdates(now)); } };",
        )
        .replace(
            "        return { ok: true, status: 200, json: async () => ({ success: true, role: 'token', username: '' }) };",
            "        return answerToken(JSON.parse(options.body).token);",
        );
    contains(&program, &["answerToken(JSON", "queueMicrotask"]);
    let socket = [
        "stopWebSocket",
        "initWebSocket",
        "followSessionForLiveUpdates",
    ]
    .map(|name| extract_const_arrow_function(&HTML, name, false))
    .join(";\n");
    let head = PRELUDE.trim_end().lines().last().unwrap();
    assert!(program.contains(head));
    program.replacen(head, &format!("{head}\n{TWO_LINKS}{socket};"), 1)
}

#[test]
fn a_token_hash_on_an_open_sign_in_page_signs_in() {
    run_node(
        &program(
            &concat!(
                r"
            await MOUNT();
            assert.equal(isAuthenticated.value, false);
            assert.deepEqual(POSTS, []);
            window.location.hash = '#token=__TOKEN__';
            await fire('hashchange');
            assert.deepEqual(POSTS, ['__TOKEN__'], 'a #token= hash on an open page sent no POST /auth/token');
            assert.equal(isAuthenticated.value, true);
            assert.equal(VIEWS, 1, 'the signed-in view did not open');
            assert.equal(window.location.hash, '', 'the token stayed in the address');
",
                "            "
            )
            .replace("__TOKEN__", TOKEN),
        ),
        None,
    );
}

#[test]
fn other_hash_changes_send_nothing() {
    run_node(
        &program(concat!(
            r"
            await MOUNT();
            window.location.hash = '#settings';
            await fire('hashchange');
            assert.deepEqual(POSTS, []);
            assert.equal(isAuthenticated.value, false);
",
            "            "
        )),
        None,
    );
}

#[test]
fn a_link_pasted_while_the_page_signs_in_with_another_is_taken() {
    run_node(
        &two_links(concat!(
            r"
            const linkA = holdToken('linkA');
            window.location.hash = '#token=linkA';
            const mounted = MOUNT();
            await linkA.entered;
            paste('linkB');
            linkA.release();
            await mounted;
            await settle();
            assert.deepEqual(POSTS, ['linkA', 'linkB'], 'the second link was dropped');
            assert.equal(COOKIE, 'linkB');
            assert.deepEqual(openSockets(), ['linkB']);
            assert.equal(currentUsername.value, 'linkB');
            assert.equal(VIEWS, 1);
",
            "            "
        )),
        None,
    );
}

#[test]
fn a_refused_newest_link_leaves_the_page_on_the_session_the_cookie_holds() {
    run_node(
        &two_links(concat!(
            r"
            REFUSED.add('linkB');
            const linkA = holdToken('linkA');
            await MOUNT();
            paste('linkA');
            await linkA.entered;
            paste('linkB');
            linkA.release();
            await settle();
            assert.equal(COOKIE, 'linkA');
            assert.equal(isAuthenticated.value, true);
            assert.equal(currentUsername.value, 'linkA');
            assert.deepEqual(openSockets(), ['linkA']);
",
            "            "
        )),
        None,
    );
}

#[test]
fn a_good_link_after_a_refused_one_leaves_no_error() {
    run_node(
        &two_links(concat!(
            r"
            REFUSED.add('linkA');
            const linkA = holdToken('linkA');
            await MOUNT();
            paste('linkA');
            await linkA.entered;
            paste('linkB');
            linkA.release();
            await settle();
            assert.equal(isAuthenticated.value, true);
            assert.equal(loginError.value, '');
            assert.deepEqual(openSockets(), ['linkB']);
",
            "            "
        )),
        None,
    );
}

#[test]
fn a_link_that_replaces_a_password_session_gets_its_own_socket() {
    run_node(
        &two_links(concat!(
            r"
            const linkA = holdToken('linkA');
            await MOUNT();
            paste('linkA');
            await linkA.entered;
            COOKIE = 'password';
            isAuthenticated.value = true;
            await flush();
            assert.deepEqual(openSockets(), ['password']);
            linkA.release();
            await settle();
            assert.equal(COOKIE, 'linkA');
            assert.deepEqual(openSockets(), ['linkA'], 'the page kept the socket of the replaced session');
            assert.equal(currentUsername.value, 'linkA');
",
            "            "
        )),
        None,
    );
}

fn a_token_leaves_the_address_when_nobody_has_to_sign_in(state: &str, address: &str) {
    run_node(
        &program(
            &concat!(
                r"
            __STATE__;
            window.location = new URL('__ADDRESS____TOKEN__', window.location);
            await MOUNT();
            assert.equal(window.location.href, 'https://archive.example/?theme=night', 'the token stayed in the address');
            assert.deepEqual(window.history.state, { tgAppGuard: true }, 'the Back guard lost its state');
            loginError.value = 'kept';
            window.location.hash = '#token=__TOKEN__';
            await fire('hashchange');
            assert.equal(window.location.hash, '', 'a pasted token stayed in the address');
            assert.deepEqual(POSTS, [], 'a token was exchanged over the open session');
            assert.equal(isAuthenticated.value, SIGNED_IN);
            // Signed out, and the page loads again.
            SIGNED_IN = false; AUTH_REQUIRED = true; isAuthenticated.value = false;
            await MOUNT();
            assert.deepEqual(POSTS, [], 'the link signed the browser back in');
",
                "            "
            )
            .replace("__STATE__", state)
            .replace("__ADDRESS__", address)
            .replace("__TOKEN__", TOKEN),
        ),
        None,
    );
}

cases!(
    a_token_leaves_the_address_when_nobody_has_to_sign_in,
    signed_in_hash("SIGNED_IN = true", "/?theme=night#token="),
    signed_in_query("SIGNED_IN = true", "/?theme=night&token="),
    public_hash("AUTH_REQUIRED = false", "/?theme=night#token="),
    public_query("AUTH_REQUIRED = false", "/?theme=night&token=")
);

fn of_two_quick_links_the_newest_wins_with_one_socket_of_its_own(slow: &str) {
    run_node(
        &two_links(
            &concat!(
                r"
            DELAYS.linkA = DELAYS.linkB = 5;
            DELAYS.__SLOW__ = 25;
            const linkA = holdToken('linkA');
            await MOUNT();
            paste('linkA');
            await linkA.entered;
            paste('linkB');
            linkA.release();
            await settle();
            assert.deepEqual(openSockets(), [COOKIE], 'the live socket belongs to another session than the cookie');
            assert.equal(COOKIE, 'linkB', 'the older link won');
            assert.equal(currentUsername.value, 'linkB');
            assert.equal(MOST, 1, 'two exchanges ran at the same time');
            assert.equal(VIEWS, 1);
            assert.equal(window.location.hash, '');
",
                "            "
            )
            .replace("__SLOW__", slow),
        ),
        None,
    );
}

cases!(
    of_two_quick_links_the_newest_wins_with_one_socket_of_its_own,
    first_slow("linkA"),
    second_slow("linkB")
);

fn link_arrives_during_initial_auth_check(state: &str) {
    run_node(
        &program(
            &concat!(
                r"
            __STATE__;
            check = new Promise(resolve => { finishCheck = resolve; });
            const mounting = MOUNT();
            window.location.hash = '#token=__TOKEN__';
            await fire('hashchange');
            assert.deepEqual(POSTS, []);
            assert.equal(window.location.hash, '');
            finishCheck();
            await mounting;
            assert.deepEqual(POSTS, SIGNED_IN || !AUTH_REQUIRED ? [] : ['__TOKEN__']);
            assert.equal(window.location.hash, '');
",
                "            "
            )
            .replace("__STATE__", state)
            .replace("__TOKEN__", TOKEN),
        ),
        None,
    );
}

cases!(
    link_arrives_during_initial_auth_check,
    signed_out(""),
    signed_in("SIGNED_IN = true"),
    public("AUTH_REQUIRED = false")
);
