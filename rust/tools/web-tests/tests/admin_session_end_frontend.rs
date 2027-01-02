// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FINISH: &str = "\n__finished = true;\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });\n";

const PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const console = { error: () => {}, log: () => {}, warn: () => {} };
const ref = (value) => ({ value });
const isAuthenticated = ref(true);
const adminError = ref('');
const adminTokenError = ref('');
const adminNewToken = ref('');
const adminEditingId = ref(null);
const adminFormOpen = ref(true);
const adminTokenFormOpen = ref(true);
const adminViewerAllAccounts = ref(true);
const adminViewerAllChats = ref(true);
const emptyViewerForm = () => ({ username: '', password: '', allowed_chat_refs: [], allowed_accounts: [], is_active: true, no_download: false });
const adminViewerForm = ref({ username: 'viewer123', password: 'example-password-123', allowed_chat_refs: ['123456789'], allowed_accounts: [], is_active: true, no_download: false });
const adminTokenForm = ref({ label: 'test-token', allowed_chat_refs: ['123456789'], no_download: false, expires_at: '' });
const askConfirm = async () => true;
let RELOADS = 0;
const loadAdminViewers = async () => { RELOADS += 1; };
const loadAdminTokens = async () => { RELOADS += 1; };
const adminViewers = ref(['old']);
const adminChats = ref(['old']);
const adminTokens = ref(['old']);
const adminAuditLogs = ref(['old']);
const adminAuditCapped = ref(false);
const adminAuditFilter = ref('all');
let STATUS = 401;
let DETAIL = 'Unauthorized';
let FETCH = async () => ({ ok: STATUS < 300, status: STATUS, json: async () => ({ detail: DETAIL }) });
let REQUEST = () => {};
const fetch = (url, init) => { REQUEST(url, init); return FETCH(url); };
"#;

const ENDED: &str = "Your session ended. Sign in again.";

fn loader(name: &str) -> String {
    let source = extract_const_arrow_function(&HTML, name, true);
    let prefix = if name == "loadAdminAudit" {
        cut(
            &HTML,
            "                const AUDIT_LIMIT = ",
            "                const loadAdminAudit = ",
        )
    } else {
        ""
    };
    format!(
        "{prefix}{}",
        source.replacen(
            &format!("const {name} = "),
            &format!("const real_{name} = "),
            1
        )
    )
}

fn run(epilogue: &str, extra: &str) {
    let mut parts = Vec::new();
    if HTML.contains("const adminSessionEnded = ") {
        parts.push(extract_const_arrow_function(
            &HTML,
            "adminSessionEnded",
            false,
        ));
    }
    for name in [
        "saveViewer",
        "createToken",
        "deleteViewer",
        "revokeToken",
        "deleteToken",
    ] {
        parts.push(extract_const_arrow_function(&HTML, name, true));
    }
    let script = [
        PRELUDE,
        &parts.join("\n"),
        "\n;\n",
        extra,
        "\n;let __finished = false; process.on('beforeExit', () => { if (!__finished) { process.stderr.write('test did not finish\\n'); process.exit(1); } });\n(async () => {\n",
        epilogue,
        FINISH,
    ]
    .concat();
    run_node(&script, None);
}

#[test]
fn a_401_from_a_form_save_says_the_session_ended_and_signs_out() {
    for (call, error) in [
        ("saveViewer()", "adminError"),
        ("(adminEditingId.value = 7, saveViewer())", "adminError"),
        ("createToken()", "adminTokenError"),
    ] {
        run(
            &concat!(
                r"
            await __CALL__;
            assert.notEqual(__BOX__.value, 'Unauthorized', __JSON_DUMPS_CALL__ + ' showed the bare word Unauthorized');
            assert.equal(__BOX__.value, __JSON_DUMPS_ENDED__, __JSON_DUMPS_CALL__);
            assert.equal(isAuthenticated.value, false, __JSON_DUMPS_CALL__ + ' kept the ended session signed in');
",
                "            "
            )
            .replace("__CALL__", call)
            .replace("__BOX__", error)
            .replace("__JSON_DUMPS_CALL__", &dumps(&json!(call)))
            .replace("__JSON_DUMPS_ENDED__", &dumps(&json!(ENDED))),
            "",
        );
    }
}

#[test]
fn a_401_from_delete_and_revoke_signs_out() {
    for call in [
        "deleteViewer({ id: 7, username: 'viewer123' })",
        "revokeToken({ id: 3, label: 'test-token' })",
        "deleteToken({ id: 3, label: 'test-token' })",
    ] {
        run(
            &concat!(
                r"
            await __CALL__;
            assert.equal(isAuthenticated.value, false, __JSON_DUMPS_CALL__ + ' ignored a 401');
            assert.equal(RELOADS, 0, __JSON_DUMPS_CALL__ + ' reloaded the admin list after a 401');
",
                "            "
            )
            .replace("__CALL__", call)
            .replace("__JSON_DUMPS_CALL__", &dumps(&json!(call))),
            "",
        );
    }
}

#[test]
fn a_403_keeps_its_own_message_and_the_session() {
    run(
        concat!(
            r"
        STATUS = 403; DETAIL = 'Admin access required';
        await saveViewer();
        assert.equal(adminError.value, 'Admin access required');
        await createToken();
        assert.equal(adminTokenError.value, 'Admin access required');
        assert.equal(isAuthenticated.value, true);
",
            "        "
        ),
        "",
    );
}

fn a_401_from_each_admin_list_signs_out(name: &str) {
    let error = if name == "loadAdminTokens" {
        "adminTokenError"
    } else {
        "adminError"
    };
    run(
        &concat!(
            r"
        await real___NAME__();
        assert.equal(isAuthenticated.value, false, '__NAME__ kept an ended session signed in');
        assert.equal(__BOX__.value, __JSON_DUMPS_ENDED__, '__NAME__');
",
            "        "
        )
        .replace("__NAME__", name)
        .replace("__BOX__", error)
        .replace("__JSON_DUMPS_ENDED__", &dumps(&json!(ENDED))),
        &loader(name),
    );
}

cases!(
    a_401_from_each_admin_list_signs_out,
    viewers("loadAdminViewers"),
    chats("loadAdminChats"),
    audit("loadAdminAudit"),
    tokens("loadAdminTokens")
);

fn a_list_that_loads_keeps_the_session(name: &str) {
    run(
        &concat!(
            r"
        STATUS = 200;
        await real___NAME__();
        assert.equal(isAuthenticated.value, true, '__NAME__');
        assert.equal(adminError.value, '');
",
            "        "
        )
        .replace("__NAME__", name),
        &loader(name),
    );
}

cases!(
    a_list_that_loads_keeps_the_session,
    viewers("loadAdminViewers"),
    chats("loadAdminChats"),
    audit("loadAdminAudit"),
    tokens("loadAdminTokens")
);

fn a_401_beside_another_answer_still_says_the_session_ended(other: &str, ended_first: bool) {
    let order = if ended_first {
        "[ended, second]"
    } else {
        "[second, ended]"
    };
    run(
        &concat!(
            r"
        adminAuditFilter.value = 'signin';
        const hold = () => {
            let enter, release;
            const entered = new Promise((resolve) => { enter = resolve; });
            const done = new Promise((resolve) => { release = resolve; });
            return { entered, release, wait: async () => { enter(); await done; } };
        };
        const ended = hold();
        const second = hold();
        FETCH = async (url) => {
            if (url.includes('token_auth_success')) {
                await ended.wait();
                return { ok: false, status: 401, json: async () => ({ detail: 'Unauthorized' }) };
            }
            await second.wait();
            if (__OTHER__ === 'rejected') throw new TypeError('offline');
            return { ok: __OK__, status: __STATUS__, json: async () => ({ logs: [{ id: 1, created_at: '2026-01-01' }] }) };
        };
        const loading = real_loadAdminAudit();
        await Promise.all([ended.entered, second.entered]);
        const [firstGate, lastGate] = __ORDER__;
        firstGate.release();
        await new Promise((resolve) => setTimeout(resolve, 5));
        lastGate.release();
        await loading;
        await new Promise((resolve) => setTimeout(resolve, 5));
        assert.equal(isAuthenticated.value, false);
        assert.equal(adminError.value, __ENDED__, 'the other answer hid the ended session');
        assert.deepEqual(adminAuditLogs.value, ['old']);
",
            "        "
        )
        .replace("__ORDER__", order)
        .replace("__OTHER__", &dumps(&json!(other)))
        .replace("__OK__", if other == "200" { "true" } else { "false" })
        .replace("__STATUS__", if other == "200" { "200" } else { "500" })
        .replace("__ENDED__", &dumps(&json!(ENDED))),
        &loader("loadAdminAudit"),
    );
}

cases!(
    a_401_beside_another_answer_still_says_the_session_ended,
    ok_ended_first("200", true),
    ok_ended_last("200", false),
    error_ended_first("500", true),
    error_ended_last("500", false),
    rejected_ended_first("rejected", true),
    rejected_ended_last("rejected", false)
);

#[test]
fn a_failed_activity_request_keeps_the_rows_and_the_session() {
    run(
        concat!(
            r"
        STATUS = 500;
        await real_loadAdminAudit();
        assert.equal(isAuthenticated.value, true);
        assert.equal(adminError.value, '');
        assert.deepEqual(adminAuditLogs.value, ['old']);
",
            "        "
        ),
        &loader("loadAdminAudit"),
    );
}

fn form(epilogue: &str) {
    let extra = ["startNewViewer", "editViewer", "cancelEdit"]
        .map(|name| extract_const_arrow_function(&HTML, name, false))
        .join("\n");
    run(
        &[
            r"STATUS = 200;
const SENT = [];
REQUEST = (url, init) => { SENT.push(JSON.parse(init.body)); };
",
            epilogue,
        ]
        .concat(),
        &extra,
    );
}

#[test]
fn saving_a_viewer_with_no_chats_keeps_it_at_no_chats() {
    form(concat!(
        r"
        editViewer({ id: 7, username: 'reader', allowed_chat_refs: [], allowed_accounts: null, is_active: 1, no_download: 0 });
        const opened = adminViewerAllChats.value;
        await saveViewer();
        assert.deepEqual(SENT[0].allowed_chat_refs, [], 'an unchanged Save granted every chat');
        assert.equal(opened, false, 'an empty grant opened as All chats');
        assert.equal(adminViewerAllChats.value, true, 'the next new viewer starts with All chats');
",
        "        "
    ));
}

#[test]
fn all_chats_is_its_own_choice_in_the_viewer_form() {
    form(concat!(
        r"
        editViewer({ id: 7, username: 'reader', allowed_chat_refs: null, allowed_accounts: null, is_active: 1, no_download: 0 });
        assert.equal(adminViewerAllChats.value, true);
        await saveViewer();
        assert.equal(SENT[0].allowed_chat_refs, null, 'an unrestricted viewer stays unrestricted');

        // Unticked: the list says which chats, down to none.
        editViewer({ id: 7, username: 'reader', allowed_chat_refs: ['a'], allowed_accounts: null, is_active: 1, no_download: 0 });
        assert.equal(adminViewerAllChats.value, false);
        await saveViewer();
        assert.deepEqual(SENT[1].allowed_chat_refs, ['a']);

        // Cancel leaves nothing of an edit behind for the next new viewer.
        editViewer({ id: 7, username: 'reader', allowed_chat_refs: [], allowed_accounts: null, is_active: 1, no_download: 0 });
        cancelEdit();
        assert.equal(adminViewerAllChats.value, true);
        startNewViewer();
        await saveViewer();
        assert.equal(SENT[2].allowed_chat_refs, null, 'a new viewer sees every chat, as before');

        adminViewerForm.value.allowed_chat_refs = ['a'];
        adminViewerAllChats.value = true;
        await saveViewer();
        assert.equal(SENT[3].allowed_chat_refs, null, 'the ticked box wins over the list under it');
",
        "        "
    ));
}

#[test]
fn the_viewer_form_says_what_no_chat_selected_means() {
    let form = cut(
        &HTML,
        r#"<form v-else class="admin-form" @submit.prevent="saveViewer">"#,
        "</form>",
    );
    assert!(!form.contains("None selected: every chat."));
    contains(
        form,
        &[
            r#"type="checkbox" v-model="adminViewerAllChats""#,
            r#"v-if="!adminViewerAllChats && !adminViewerForm.allowed_chat_refs.length""#,
            "t('No chats selected: this viewer will see no chats.')",
        ],
    );
}
