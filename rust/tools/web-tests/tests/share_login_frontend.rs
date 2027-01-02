// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const LOGIN: &str = "const performLogin = async () =>";
const ERROR: &str = "performLogin().then(() => console.log(JSON.stringify(loginError.value)))";
const PRELUDE: &str = r"
const ref = (value) => ({ value })
const isAuthenticated = ref(false)
const loadingAuth = ref(false)
const loginMode = ref(MODE)
const loginForm = ref({ username: 'reader', password: 'right' })
const tokenInput = ref('share')
const loginError = ref('')
const userRole = ref('')
const currentUsername = ref('')
const noDownload = ref(false)
const openInitialView = async () => {}
const initNotifications = async () => {}
const fetch = async () => ({ ok: false, status: 403 })
console.error = () => {}
";
const UNAVAILABLE: &str = "Share login is unavailable in this setup";

fn login_error(mode: &str, status: u16) -> Value {
    let setup = PRELUDE.replace("status: 403", &format!("status: {status}"));
    run_setup_program(
        &HTML,
        &[LOGIN],
        &format!("const MODE = {}\n{setup}", dumps(&json!(mode))),
        ERROR,
    )
}

#[test]
fn token_form_explains_a_refused_share_login() {
    assert_eq!(login_error("token", 403), UNAVAILABLE);
}

#[test]
fn password_form_keeps_its_generic_error_on_403() {
    assert_eq!(
        login_error("password", 403),
        "Unexpected error, please try again"
    );
}

#[test]
fn an_empty_form_says_what_to_fill_in() {
    assert_eq!(
        login_error("password", 400),
        "Enter your username and password."
    );
    assert_eq!(login_error("token", 400), "Enter the share token.");
}

#[test]
fn token_link_explains_a_refused_share_login() {
    let sign_in = extract_const_arrow_function(&HTML, "signInWithLinkToken", true);
    let setup = r"
const ref = (value) => ({ value })
const isAuthenticated = ref(false)
const authRequired = ref(true)
const loginError = ref('')
let authChecked = true
let waitingLinkToken = null
let exchangingLink = false
const CLEANED = []
const window = { location: new URL('https://archive.example/#token=share'), history: { replaceState(_s, _t, url) { CLEANED.push(String(url)) } } }
const fetch = async () => ({ ok: false, status: STATUS, json: async () => ({ detail: 'Invalid or expired token' }) })
";
    for (status, expected) in [
        (403, UNAVAILABLE),
        (401, "This link has expired or was revoked."),
        (429, "Too many attempts. Try again later."),
    ] {
        let out = run_setup_program(&HTML, &[], &format!("const STATUS = {status}\n{setup}"), &[
 ";(async () => {\n",sign_in,"\nconst signedIn = await signInWithLinkToken()",
 "\nconsole.log(JSON.stringify({ signedIn, error: loginError.value, cleaned: CLEANED }))\n})()"
 ].concat());
        assert_eq!(
            out,
            json!({"signedIn":false,"error":expected,"cleaned":["https://archive.example/"]}),
            "{status}"
        );
    }
}

fn password_error(detail: &str) -> Value {
    let setup = PRELUDE.replace(
 "const fetch = async () => ({ ok: false, status: 403 })",
 &format!("const fetch = async () => ({{ ok: false, status: 503, json: async () => ({{ detail: {detail} }}) }})"),
 );
    run_setup_program(
        &HTML,
        &[LOGIN],
        &format!("const MODE = \"password\"\n{setup}\nconst t = (key) => 'TR:' + key\n"),
        ERROR,
    )
}

#[test]
fn password_form_shows_503_detail_when_auth_unconfigured() {
    assert_eq!(
        password_error("'Viewer authentication is not configured'"),
        "TR:Viewer authentication is not configured"
    );
}

#[test]
fn password_form_translates_known_503_details_and_keeps_unknown_verbatim() {
    for (detail, expected) in [
        (
            "Password sign-in is not configured",
            "TR:Password sign-in is not configured",
        ),
        (
            "Database temporarily unavailable",
            "TR:Database temporarily unavailable",
        ),
        (
            "Database temporarily unavailable, please try again later",
            "TR:Database temporarily unavailable, please try again later",
        ),
        ("Custom upstream maintenance", "Custom upstream maintenance"),
        ("toString", "toString"),
        ("constructor", "constructor"),
    ] {
        assert_eq!(password_error(&dumps(&json!(detail))), expected, "{detail}");
    }
}

#[test]
fn an_unverified_address_says_what_to_do() {
    let codes = cut(
        &HTML,
        "cancelled: 'Single sign-on was not completed.'",
        "}[ssoError]",
    );
    assert!(codes.contains("email_unverified: 'Your email address is not verified at the sign-in provider. Verify it there, then try again.'"));
}
