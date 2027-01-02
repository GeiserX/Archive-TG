// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FINISH: &str =
    "\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });\n";

const PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const console = { error: () => {}, log: () => {}, warn: () => {} };
const ref = (value) => ({ value });
const ENDED = 'Your session ended. Sign in again.';
const STORE = new Map();
let STORAGE_FAILS = false;
const guarded = (fn) => (...args) => { if (STORAGE_FAILS) throw new Error('SecurityError'); return fn(...args); };
const sessionStorage = {
    getItem: guarded((k) => STORE.get(k) ?? null),
    setItem: guarded((k, v) => { STORE.set(k, String(v)); }),
    removeItem: guarded((k) => { STORE.delete(k); }),
};
const localStorage = { removeItem() {} };
const navigator = {};
let CLOCK = 1000000;
Date.now = () => CLOCK;
let RELOADS = 0;
const history = { replaceState() {} };
const window = { location: Object.assign(new URL('https://archive.example/'), { assign() {} }), addEventListener() {}, history };
window.location.reload = () => { RELOADS += 1; };
let AUTH = () => ({ ok: true, status: 200, json: async () => ({ authenticated: SIGNED_IN, auth_required: true }) });
let SIGNED_IN = true;
let END_ALL = () => ({ ok: true, status: 200, json: async () => ({ current_session_ended: true, ended: 1 }) });
let DURING_LOGOUT = () => {};
"#;

const PAGE_STATE: &str = r"
let MOUNT = null;
const onMounted = (fn) => { MOUNT = fn; };
let notificationClickReady = false;
let pendingNotificationClick = null;
const openNotificationTarget = async () => {};
const authRequired = ref(false), oidcEnabled = ref(false), noDownload = ref(false);
const userRole = ref(''), currentUsername = ref(''), loginError = ref('');
let authChecked = false;
const authCheckFailed = ref(false), loadingAuth = ref(true), checkingSession = ref(true);
const showAdminPanel = ref(true), adminSessionsError = ref(''), adminSessionsMessage = ref('');
let live = false;
let appGuardActive = false;
const isAuthenticated = {
    get value() { return live; },
    // Vue runs the watch after the code that set the value, as a microtask.
    set value(now) { const before = live; live = now; if (now !== before) queueMicrotask(() => reloadWhenSessionEnds(now, before)); },
};
const signInWithLinkToken = async () => { if (LINK_ERROR) loginError.value = LINK_ERROR; };
const onLinkTokenHashChange = async () => {};
const openInitialView = async () => {}, initNotifications = async () => {};
const flushPendingNotificationClick = async () => {}, finishInitialization = () => {};
const forgetChatPositions = () => {};
const noteViewPick = () => {}, writeChatAddress = () => {}, unsubscribeFromPush = async () => {}, loadAdminAudit = async () => {};
const askConfirm = async () => true;
const fetch = async (url) => {
    if (url === '/api/auth/check') return AUTH();
    if (url === '/api/logout') { DURING_LOGOUT(isAuthenticated); return { ok: true, json: async () => ({}) }; }
    if (url.startsWith('/api/admin/sessions/end-all')) return END_ALL();
    throw new Error('unexpected fetch ' + url);
};
";

fn page() -> String {
    let mount = setup_function(
        after(&HTML, "// Auth check on mount"),
        "onMounted(async () =>",
    );
    let mount = format!("{mount});");
    let mut parts = vec![PAGE_STATE];
    for declaration in [
        "const SESSION_END_RELOAD_KEY = ",
        "const SESSION_END_RELOAD_GUARD_MS = ",
        "const SESSION_ENDED_NOTICE_KEY = ",
        "let signingOut = ",
    ] {
        parts.push(cut(&HTML, declaration, "\n"));
    }
    parts.extend([
        extract_const_arrow_function(&HTML, "reloadWhenSessionEnds", false),
        extract_const_arrow_function(&HTML, "performLogout", true),
        extract_const_arrow_function(&HTML, "adminSessionEnded", false),
        extract_const_arrow_function(&HTML, "endAllSessions", true),
        &mount,
    ]);
    if HTML.contains("const takeSessionEndedNotice = ") {
        parts.push(extract_const_arrow_function(
            &HTML,
            "takeSessionEndedNotice",
            false,
        ));
    }
    parts.join(";\n")
}

fn run(epilogue: &str) {
    let program = [
        PRELUDE,
        "let LINK_ERROR = '';\nconst load = async () => {\n",
        &page(),
        r"
;await MOUNT();
return { isAuthenticated, loginError, performLogout, endAllSessions, settle: () => new Promise((r) => setImmediate(r)) };
};
(async () => {
",
        epilogue,
        FINISH,
    ]
    .concat();
    run_node(&with_i18n_stubs(&program), None);
}

#[test]
fn an_ended_session_says_so_on_the_sign_in_page_once() {
    run(concat!(
        r"
        const app = await load();
        SIGNED_IN = false;
        app.isAuthenticated.value = false;
        await app.settle();
        assert.equal(RELOADS, 1);
        assert.equal((await load()).loginError.value, ENDED, 'the sign-in page after the reload does not say the session ended');
        assert.equal((await load()).loginError.value, '', 'the notice came back after another reload');
",
        "        "
    ));
}

#[test]
fn the_notice_shows_when_the_reload_is_held_back() {
    run(concat!(
        r"
        STORE.set('session_end_reload_at', String(CLOCK - 2000));
        const app = await load();
        app.isAuthenticated.value = false;
        await app.settle();
        assert.equal(RELOADS, 0);
        assert.equal(app.loginError.value, ENDED, 'the held-back page does not say the session ended');
        SIGNED_IN = false;
        assert.equal((await load()).loginError.value, '', 'the notice came back after a reload');
",
        "        "
    ));
}

#[test]
fn a_first_visit_and_a_new_sign_in_say_nothing() {
    run(concat!(
        r"
        SIGNED_IN = false;
        assert.equal((await load()).loginError.value, '');
        // The session came back before the reload: signed in, and nothing is kept for later.
        SIGNED_IN = true;
        const app = await load();
        app.isAuthenticated.value = false;
        await app.settle();
        assert.equal((await load()).loginError.value, '');
        SIGNED_IN = false;
        assert.equal((await load()).loginError.value, '', 'an old notice was kept');
",
        "        "
    ));
}

#[test]
fn a_poll_refused_while_signing_out_says_nothing() {
    run(concat!(
        r"
        DURING_LOGOUT = (isAuthenticated) => { isAuthenticated.value = false; };
        const app = await load();
        await app.performLogout();
        await app.settle();
        SIGNED_IN = false;
        assert.equal((await load()).loginError.value, '');
",
        "        "
    ));
}

#[test]
fn a_link_error_is_not_replaced_by_the_notice() {
    run(concat!(
        r"
        const app = await load();
        app.isAuthenticated.value = false;
        await app.settle();
        SIGNED_IN = false;
        LINK_ERROR = 'This link has expired or was revoked.';
        assert.equal((await load()).loginError.value, LINK_ERROR);
",
        "        "
    ));
}

#[test]
fn without_session_storage_the_page_still_loads_and_reloads() {
    run(concat!(
        r"
        STORAGE_FAILS = true;
        const app = await load();
        app.isAuthenticated.value = false;
        await app.settle();
        assert.equal(RELOADS, 1);
        assert.equal((await load()).loginError.value, '');
",
        "        "
    ));
}

#[test]
fn the_notice_survives_a_failed_session_check() {
    for answer in [
        "() => ({ ok: false, status: 502 })",
        "() => { throw new TypeError('offline'); }",
    ] {
        run(&concat!(
            r"
            const app = await load();
            app.isAuthenticated.value = false;
            await app.settle();
            AUTH = __ANSWER__;
            assert.equal((await load()).loginError.value, ENDED);
",
            "            "
        )
        .replace("__ANSWER__", answer));
    }
}

#[test]
fn signing_out_on_purpose_says_nothing() {
    for leave in ["performLogout()", "endAllSessions(false)"] {
        for guard in [
            "",
            "STORE.set('session_end_reload_at', String(CLOCK - 2000));",
        ] {
            run(&concat!(
                r"
                __GUARD__
                const app = await load();
                await app.__LEAVE__;
                await app.settle();
                assert.equal(app.isAuthenticated.value, false);
                assert.equal(app.loginError.value, '');
                SIGNED_IN = false;
                assert.equal((await load()).loginError.value, '', __LEAVE_R__ + ' was reported as an ended session');
",
                "                "
            )
            .replace("__GUARD__", guard)
            .replace("__LEAVE__", leave)
            .replace("__LEAVE_R__", &format!("'{leave}'")));
        }
    }
}

#[test]
fn a_refused_end_all_does_not_hide_a_later_ended_session() {
    for answer in [
        "() => ({ ok: false, status: 500, json: async () => ({}) })",
        "() => { throw new TypeError('offline'); }",
        "() => ({ ok: true, status: 200, json: async () => ({ current_session_ended: false, ended: 0 }) })",
        "() => ({ ok: false, status: 401, json: async () => ({}) })",
    ] {
        run(&concat!(
            r"
            END_ALL = __ANSWER__;
            const app = await load();
            await app.endAllSessions(false);
            app.isAuthenticated.value = false;
            await app.settle();
            SIGNED_IN = false;
            assert.equal((await load()).loginError.value, ENDED);
",
            "            "
        )
        .replace("__ANSWER__", answer));
    }
}
