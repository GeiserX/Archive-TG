// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const JS_PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const isAuthenticated = ref(true);
const userRole = ref('master');
const currentUsername = ref('test-master');
const showAdminPanel = ref(true);
let auditLoads = 0;
const loadAdminAudit = async () => { auditLoads += 1; };
let confirmAnswer = true;
// The question is the dialog-shaped askConfirm now, never the browser's box.
const askConfirm = async () => confirmAnswer;
const calls = [];
let nextResponse = null;
const fetch = async (url, options) => { calls.push({ url, options }); return nextResponse; };
const reply = (status, body) => ({ ok: status < 400, status, json: async () => body });
let unsubscribes = 0;
const unsubscribeFromPush = async () => { unsubscribes += 1; };
const removedKeys = [];
const forgetChatPositions = () => removedKeys.push('positions');
const addresses = [];
const writeChatAddress = ref => addresses.push(ref);
let signingOut = false;
const localStorage = { removeItem: key => removedKeys.push(key) };
"#;

fn end_all_script(body: &str) -> String {
    let ended = extract_const_arrow_function(&HTML, "adminSessionEnded", false);
    let function = extract_const_arrow_function(&HTML, "endAllSessions", true);
    let runner = &r"(async () => {
__BODY__
})().catch(error => { process.stderr.write(`${error.stack}\n`); process.exitCode = 1; });"
        .replace("__BODY__", body);
    [
        JS_PRELUDE,
        "const adminSessionsError = ref('');\nconst adminSessionsMessage = ref('');\n",
        &format!("{ended};"),
        function,
        runner,
    ]
    .join("\n")
}

#[test]
fn admin_panel_has_the_sessions_tab() {
    contains(
        &HTML,
        &[
            r#"@click="endAllSessions(false)""#,
            r#"@click="endAllSessions(true)""#,
            "endAllSessions,",
        ],
    );
}

#[test]
fn a_session_that_ends_in_the_tab_reloads_the_page() {
    contains(
        &HTML,
        &[
            "watch(isAuthenticated, reloadWhenSessionEnds)",
            "const SESSION_END_RELOAD_KEY = 'session_end_reload_at'",
            "const SESSION_END_RELOAD_GUARD_MS = 10000",
        ],
    );
    let function = extract_const_arrow_function(&HTML, "reloadWhenSessionEnds", false);
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');
let reloads = 0;
const window = { location: { reload: () => { reloads += 1 } } };
const store = new Map();
const sessionStorage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, v) };
const SESSION_END_RELOAD_KEY = 'session_end_reload_at';
const SESSION_END_RELOAD_GUARD_MS = 10000;
const SESSION_ENDED_NOTICE_KEY = 'session_ended_notice';
let signingOut = false;
let appGuardActive = false;
const t = key => key;
const loginError = { value: '' };
let clock = 1000000;
Date.now = () => clock;"#,
            function,
            r"reloadWhenSessionEnds(true, false);
reloadWhenSessionEnds(false, false);
assert.equal(reloads, 0);
reloadWhenSessionEnds(false, true);
assert.equal(reloads, 1);
clock += 2000;
reloadWhenSessionEnds(false, true);
assert.equal(reloads, 1);
clock += 10000;
reloadWhenSessionEnds(false, true);
assert.equal(reloads, 2);",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn ending_every_session_returns_to_the_login_page() {
    run_node(
        &end_all_script(
            r"
nextResponse = reply(200, { success: true, ended: 3, current_session_ended: true });
await endAllSessions(false);
assert.equal(unsubscribes, 1);
assert.deepEqual(removedKeys, ['positions', 'push_enabled']);
assert.deepEqual(addresses, [null], 'the last chat stayed in the address');
assert.equal(calls.length, 1);
assert.equal(calls[0].url, '/api/admin/sessions/end-all?keep_current=false');
assert.equal(calls[0].options.method, 'POST');
assert.equal(isAuthenticated.value, false);
assert.equal(showAdminPanel.value, false);
assert.equal(userRole.value, '');
",
        ),
        None,
    );
}

#[test]
fn keeping_this_session_reports_the_count_and_stays() {
    run_node(
        &end_all_script(
            r"
nextResponse = reply(200, { success: true, ended: 2, current_session_ended: false });
await endAllSessions(true);
assert.equal(unsubscribes, 0);
assert.deepEqual(removedKeys, []);
assert.equal(calls[0].url, '/api/admin/sessions/end-all?keep_current=true');
assert.equal(isAuthenticated.value, true);
assert.equal(showAdminPanel.value, true);
assert.equal(adminSessionsMessage.value, 'Ended 2 sessions.');
assert.equal(auditLoads, 1);
",
        ),
        None,
    );
}

#[test]
fn session_that_did_not_end_keeps_its_push() {
    run_node(
        &end_all_script(
            r"
nextResponse = reply(200, { success: true, ended: 3, current_session_ended: false });
await endAllSessions(false);
assert.equal(unsubscribes, 0);
assert.deepEqual(removedKeys, []);
assert.equal(isAuthenticated.value, true);
assert.equal(adminSessionsMessage.value, 'Ended 3 sessions.');
",
        ),
        None,
    );
}

#[test]
fn cancelled_confirm_sends_nothing_and_errors_are_shown() {
    run_node(
        &end_all_script(
            r"
confirmAnswer = false;
await endAllSessions(false);
assert.equal(calls.length, 0);
assert.equal(unsubscribes, 0);

confirmAnswer = true;
nextResponse = reply(403, { detail: 'Admin access required' });
await endAllSessions(false);
assert.equal(adminSessionsError.value, 'Admin access required');
assert.equal(isAuthenticated.value, true);

nextResponse = { ok: false, status: 500, json: async () => { throw new Error('not json'); } };
await endAllSessions(false);
assert.equal(adminSessionsError.value, 'Failed to end sessions');

nextResponse = null;
await endAllSessions(false);
assert.equal(adminSessionsError.value, 'Network error');

// None of the failures touched this browser's push channel.
assert.equal(unsubscribes, 0);
assert.deepEqual(removedKeys, []);
",
        ),
        None,
    );
}
