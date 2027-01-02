// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FINISH: &str =
    "\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });\n";

const PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const console = { error: () => {}, log: () => {}, warn: () => {} };
const ref = (value) => ({ value });
const t = (key) => 'T:' + key;
const isAuthenticated = ref(true);
const adminTokenError = ref('');
const adminNewToken = ref('');
const adminTokenFormOpen = ref(true);
const adminTokenForm = ref({ label: 'test-token', allowed_chat_refs: ['123456789'], no_download: false, expires_at: '' });
const adminSessionEnded = () => false;
const loadAdminTokens = async () => {};
const POSTS = [];
const fetch = async (url, init) => { POSTS.push(init && init.body); return { ok: false, status: 400, json: async () => ({ detail: 'expires_at must be in the future' }) }; };
const pad = (n) => String(n).padStart(2, '0');
const local = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
"#;

const PAST: &str = "Pick an expiry time in the future.";

const PARTIAL: &str = "Enter both the date and the time, or clear the field.";

fn run(epilogue: &str) {
    let mut parts = vec![PRELUDE];
    if HTML.contains("const localDateTimeNow = ") {
        parts.push(extract_const_arrow_function(
            &HTML,
            "localDateTimeNow",
            false,
        ));
        parts.push("\n");
    }
    parts.extend([
        extract_const_arrow_function(&HTML, "createToken", true),
        "\n;(async () => {\n",
        epilogue,
        FINISH,
    ]);
    run_node(&parts.concat(), None);
}

#[test]
fn a_past_expiry_sends_nothing_and_says_why_in_the_users_language() {
    for when in [
        "new Date(Date.now() - 60 * 60 * 1000)",
        "new Date(Date.now() - 60 * 1000)",
    ] {
        run(&concat!(
            r"
            adminTokenForm.value.expires_at = local(__WHEN__);
            await createToken();
            assert.equal(POSTS.length, 0, 'a past expiry was posted to the server');
            assert.equal(adminTokenError.value, __MESSAGE__);
            assert.equal(adminTokenFormOpen.value, true);
",
            "            "
        )
        .replace("__WHEN__", when)
        .replace("__MESSAGE__", &dumps(&json!(format!("T:{PAST}")))));
    }
}

#[test]
fn a_half_typed_expiry_is_not_sent_as_no_expiry() {
    run(&concat!(
        r"
        const field = { validity: { badInput: true } };
        await createToken({ target: { querySelector: () => field } });
        assert.equal(POSTS.length, 0, 'a half-typed expiry was posted as no expiry');
        assert.equal(adminTokenError.value, __MESSAGE__);
        field.validity.badInput = false;
        await createToken({ target: { querySelector: () => field } });
        assert.equal(POSTS.length, 1, 'an empty expiry never reached the server');
",
        "        "
    )
    .replace("__MESSAGE__", &dumps(&json!(format!("T:{PARTIAL}")))));
}

#[test]
fn an_expiry_the_browser_cannot_read_is_reported() {
    run(&concat!(
        r"
        adminTokenForm.value.expires_at = '12026-01-01T10:00';
        await createToken();
        assert.equal(POSTS.length, 0);
        assert.equal(adminTokenError.value, __MESSAGE__);
",
        "        "
    )
    .replace("__MESSAGE__", &dumps(&json!(format!("T:{PAST}")))));
}

#[test]
fn the_form_leaves_the_checks_to_the_page() {
    let form = re(r#"<form\b[^>]*@submit\.prevent="createToken"[^>]*>"#)
        .find(&HTML)
        .unwrap()
        .as_str();
    assert!(re(r"\snovalidate[\s>]").is_match(form), "{form}");
}

#[test]
fn a_future_or_empty_expiry_still_reaches_the_server() {
    for value in [
        "local(new Date(Date.now() + 2 * 24 * 60 * 60 * 1000))",
        "''",
    ] {
        run(&concat!(
            r"
            adminTokenForm.value.expires_at = __VALUE__;
            await createToken();
            assert.equal(POSTS.length, 1, __JSON_DUMPS_VALUE__ + ' never reached the server');
",
            "            "
        )
        .replace("__VALUE__", value)
        .replace("__JSON_DUMPS_VALUE__", &dumps(&json!(value))));
    }
}

#[test]
fn the_picker_offers_no_past_time() {
    let picker = re(r#"<input v-model="adminTokenForm\.expires_at"[^>]*>"#)
        .find(&HTML)
        .unwrap()
        .as_str();
    assert!(picker.contains(r#":min="localDateTimeNow()""#), "{picker}");
    run(concat!(
        r"
        const before = local(new Date());
        const min = localDateTimeNow();
        const after = local(new Date());
        assert.ok(min === before || min === after, 'min is ' + min + ', not the local time now');
",
        "        "
    ));
}

#[test]
fn the_expiry_messages_are_in_every_dictionary() {
    for code in ["en", "es", "ar", "zh-hans", "zh-hant"] {
        let entries = parse_json(&read(format!("{STATIC}/i18n/{code}.json")));
        for key in [PAST, PARTIAL] {
            assert!(entries.get(key).is_some(), "{code}: {key}");
        }
    }
}

#[test]
fn the_copy_box_goes_with_its_token() {
    for name in ["revokeToken", "deleteToken"] {
        let body = ["createToken", name]
            .map(|function| extract_const_arrow_function(&HTML, function, true))
            .join("\n;");
        let mut state = String::new();
        if HTML.contains("const dropNewToken = ") {
            state.push_str("let adminNewTokenId = null;\n");
            state.push_str(extract_const_arrow_function(&HTML, "dropNewToken", false));
        }
        run_node(
            &[
                PRELUDE
                    .replace("const fetch = ", "const refuse = ")
                    .as_str(),
                &state,
                "\n;const askConfirm = async () => true;\nlet ok = true;\n",
                "const localDateTimeNow = () => '';\n",
                r"const fetch = async () => ({ ok, status: ok ? 200 : 500, json: async () => ({ id: 7, token: 'made-up' }) });
",
                &body,
                &r"
;(async () => {
    await createToken();
    assert.equal(adminNewToken.value, 'made-up');
    await __NAME__({ id: 6 });
    assert.equal(adminNewToken.value, 'made-up', 'another token took the box away');
    ok = false;
    await __NAME__({ id: 7 });
    assert.equal(adminNewToken.value, 'made-up', 'the server refused, so the link still works');
    ok = true;
    await __NAME__({ id: 7 });
    assert.equal(adminNewToken.value, '', 'the box still offers a link that opens nothing');
})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });
".replace("__NAME__", name),
            ]
            .concat(),
            None,
        );
    }
}
