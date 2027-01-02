// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FINISH: &str = "\n})().catch((error) => { process.stderr.write(String(error.stack) + '\\n'); process.exit(1); });\n";

use std::collections::BTreeSet;

const LANGUAGES: [&str; 4] = ["ar", "es", "zh-hans", "zh-hant"];

fn dictionary(code: &str) -> Value {
    parse_json(&read(format!("{STATIC}/i18n/{code}.json")))
}

fn dictionary_files() -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    for entry in repo_root().join(STATIC).join("i18n").read_dir().unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let code = path.file_stem().unwrap().to_str().unwrap();
            if code != "languages" {
                codes.insert(code.to_owned());
            }
        }
    }
    assert!(!codes.is_empty());
    codes
}

#[test]
fn language_picker_lives_in_the_main_menu() {
    contains(
        &HTML,
        &[
            "openMainMenuPage('language')",
            "mainMenuPage === 'language'",
            "setUiLanguage('system')",
            "setUiLanguage(lang.code)",
            "languageNativeName(lang.code)",
            "currentLanguageName",
            "/static/i18n/",
            "navigator.languages",
            "viewerLocale",
            "document.documentElement.dir",
            "lang.name !== languageNativeName(lang.code)",
            "accountRoleLine",
        ],
    );
}

#[test]
fn time_and_number_strings_have_translatable_fallbacks() {
    contains(
        &HTML,
        &[
            "const formatCount = (n) =>",
            "const formatResultNumber = (value) =>",
            "t('{date} at {time}'",
            "t('{current} of {total}'",
            "tr('{minutes} minutes ago'",
            "buildFlatpickrLocale",
            "Intl.DateTimeFormat",
        ],
    );
    excludes(&HTML, &["momentLocaleFor(", "moment-2.29.4-locales.min.js"]);
}

#[test]
fn only_reviewed_dictionaries_ship() {
    let languages = dictionary("languages");
    let codes = languages
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["code"].as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(codes, BTreeSet::from(LANGUAGES));
    let mut files = dictionary_files();
    assert!(files.remove("en"));
    assert_eq!(files, codes.into_iter().map(String::from).collect());
}

#[test]
fn template_translation_keys_are_known() {
    let en = dictionary("en");
    let used = matches(r#"\b(?:t|tr)\('([^']+)'[),]"#, &HTML);
    let double = re(r#"\b(?:t|tr)\("([^"]+)"[),]"#);
    for key in used.iter().map(String::as_str).chain(
        double
            .captures_iter(&HTML)
            .map(|c| c.get(1).unwrap().as_str()),
    ) {
        assert!(en.get(key).is_some(), "{key}");
    }
}

#[test]
fn dictionaries_use_known_keys_and_matching_placeholders() {
    let en = dictionary("en");
    let keys = en.as_object().unwrap();
    assert!(!keys.is_empty());
    let pattern = re(r"\{[^{}]+\}");
    let placeholders = |s: &str| {
        let mut found = pattern
            .find_iter(s)
            .map(|m| m.as_str().to_owned())
            .collect::<Vec<_>>();
        found.sort();
        found
    };
    let languages = dictionary("languages");
    let rows = languages.as_array().unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        let code = row["code"].as_str().unwrap();
        let data = dictionary(code);
        let entries = data.as_object().unwrap();
        assert_eq!(entries.len(), keys.len(), "{code}");
        for (key, value) in entries {
            assert!(keys.contains_key(key), "{code}: {key}");
            let value = value.as_str().unwrap();
            assert!(!value.trim().is_empty(), "{code}: {key}");
            assert_eq!(placeholders(value), placeholders(key), "{code}: {key}");
        }
    }
}

#[test]
fn spanish_corrections() {
    let es = dictionary("es");
    assert_eq!(es["Backed up {time}"], "Última copia: {time}");
    assert_eq!(es["From"], "De");
    assert_eq!(es["From date"], "Desde");
    assert_eq!(es["To date"], "Hasta");
    assert_eq!(es["Viewer"], "Lector");
    assert_eq!(es["All time"], "Todo el historial");
    assert_eq!(es["Seek within audio"], "Avanzar o retroceder en el audio");
    assert_eq!(es["Gave up after retries"], "Falló tras varios reintentos");
    assert!(
        !es.as_object()
            .unwrap()
            .values()
            .any(|value| value == "En directo")
    );
}

#[test]
fn archived_chat_and_folder_names_are_never_translated() {
    excludes(
        &HTML,
        &[
            "translateDom",
            "scheduleTranslate",
            "I18N_SKIP_SELECTOR",
            "t(folder.title)",
            "t(getChatName(chat))",
        ],
    );
    contains(&HTML, &[">{{ folder.title }}", ">{{ getChatName(chat) }}"]);
    run_node(
        &[
            r#"
"use strict";
const assert = require("node:assert/strict");
const t = key => key === 'Search' ? 'Buscar' : key;
"#,
            extract_const_arrow_function(&HTML, "getChatName", false),
            r"
assert.equal(getChatName({ type: 'private', first_name: 'Search' }), 'Search');
assert.equal(getChatName({ type: 'private', title: 'Search' }), 'Search');
for (const type of ['group', 'supergroup', 'channel']) {
  assert.equal(getChatName({ type, title: 'Search' }), 'Search', type);
}
",
        ]
        .concat(),
        None,
    );
}

#[test]
fn iso_dates_stay_ascii_and_calendar_uses_intl() {
    assert!(!HTML.contains("moment.locale("));
    contains(
        &HTML,
        &[
            "moment.utc(initialDate).tz(viewerTimezone.value).locale('en').format('YYYY-MM-DD')",
            "moment.tz(viewerTimezone.value).locale('en').format('YYYY-MM-DD')",
            "moment.utc(first).tz(viewerTimezone.value).locale('en').format('YYYY-MM-DD')",
            "moment.utc(message.date).tz(viewerTimezone.value).locale('en').format('YYYY-MM-DD')",
            "monthName(index, 'long')",
            "calendar: 'gregory'",
        ],
    );
}

#[test]
fn first_paint_waits_for_the_dictionary_and_storage_is_optional() {
    contains(
        &HTML,
        &[
            "initUiLocale().finally(() => {\n            app.mount('#app')",
            "v-cloak",
            "const writeStoredLocale = (code) => { try { localStorage.setItem",
            "const clearStoredLocale = () => { try { localStorage.removeItem",
        ],
    );
    let set = cut(
        &HTML,
        "const setUiLanguage = async (code) =>",
        "                const chats = ref([])",
    );
    assert!(set.contains("await applyUiLocale"));
    assert!(!set.contains("location.reload()"));
    assert!(
        cut(
            &HTML,
            "const readStoredPaneWidth = (pane) =>",
            "\n                const chatListWidth"
        )
        .contains("catch (e)")
    );
}

#[test]
fn translation_helper_interpolates_and_falls_back() {
    run_node(
        &[
            r#"
"use strict";
const assert = require("node:assert/strict");
const ref = value => ({ value });
const currentLocale = ref('es');
const i18nData = {
  'No results': 'Sin resultados',
  '{current} of {total}': '{current} de {total}',
};
"#,
            extract_const_arrow_function(&HTML, "t", false),
            r"
assert.equal(t('No results'), 'Sin resultados');
assert.equal(t('{current} of {total}', { current: 3, total: 12 }), '3 de 12');
assert.equal(t('Missing key'), 'Missing key', 'English source is the fallback');
currentLocale.value = 'en';
assert.equal(t('No results'), 'No results', 'English never uses the dictionary');
",
        ]
        .concat(),
        None,
    );
}

#[test]
fn locale_aliases_cover_chinese_regions() {
    run_node(
        &[
            r#"
"use strict";
const assert = require("node:assert/strict");
const available = new Set(['en', 'ar', 'es', 'zh-hans', 'zh-hant']);
"#,
            extract_const_arrow_function(&HTML, "resolveLocaleCode", false),
            r"
assert.equal(resolveLocaleCode('zh-CN', available), 'zh-hans');
assert.equal(resolveLocaleCode('zh-SG', available), 'zh-hans');
assert.equal(resolveLocaleCode('zh', available), 'zh-hans');
assert.equal(resolveLocaleCode('zh-TW', available), 'zh-hant');
assert.equal(resolveLocaleCode('zh-HK', available), 'zh-hant');
assert.equal(resolveLocaleCode('zh-Hant-TW', available), 'zh-hant');
assert.equal(resolveLocaleCode('zh-Hans-CN', available), 'zh-hans');
assert.equal(resolveLocaleCode('es-MX', available), 'es');
assert.equal(resolveLocaleCode('ar-SA', available), 'ar');
assert.equal(resolveLocaleCode('en-US', available), 'en');
assert.equal(resolveLocaleCode('fr-FR', available), null);
",
        ]
        .concat(),
        None,
    );
}

#[test]
fn calendar_week_starts_where_the_language_starts_it() {
    run_node(
        &[
            r#"
"use strict";
const assert = require("node:assert/strict");
const ref = value => ({ value });
const currentLocale = ref('en');
const bcp47For = code => code || 'en';
"#,
            extract_const_arrow_function(&HTML, "buildFlatpickrLocale", false),
            r"
assert.equal(buildFlatpickrLocale().firstDayOfWeek, 0, 'English starts on Sunday, as before');
currentLocale.value = 'es';
assert.equal(buildFlatpickrLocale().firstDayOfWeek, 1, 'Spanish starts on Monday');
assert.equal(buildFlatpickrLocale().weekdays.longhand[1], 'lunes');
",
        ]
        .concat(),
        None,
    );
}

#[test]
fn a_malformed_dictionary_value_falls_back_to_english() {
    run_node(
        &[
            r#"
"use strict";
const assert = require("node:assert/strict");
const ref = value => ({ value });
const currentLocale = ref('es');
const i18nData = { 'No results': 42, '{count} results': ['x'], 'Search': null };
"#,
            extract_const_arrow_function(&HTML, "t", false),
            r"
assert.equal(t('No results'), 'No results');
assert.equal(t('{count} results', { count: 3 }), '3 results');
assert.equal(t('Search'), 'Search');
assert.equal(t('constructor'), 'constructor', 'an inherited property is not an entry');
",
        ]
        .concat(),
        None,
    );
}

#[test]
fn count_formats_with_the_current_locale() {
    let value = run_setup_helpers(
        &HTML,
        &["const formatCount = (n) =>"],
        "formatCount(1234567)",
        "const ref = value => ({ value }); const currentLocale = ref('de'); const bcp47For = code => code;",
    );
    assert_eq!(value, json!("1.234.567"));
}

#[test]
fn plural_counts_are_grouped() {
    let value = run_setup_helpers(
        &HTML,
        &[
            "const formatCount = (n) =>",
            "const plural = (count, one, many) =>",
        ],
        r"[plural(12345, '{count} message', '{count} messages'), plural(1, '{count} message', '{count} messages'), plural('1', '{count} chat', '{count} chats')]",
        r"
const ref = value => ({ value });
const currentLocale = ref('en');
const bcp47For = code => code;
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
",
    );
    assert_eq!(value, json!(["12,345 messages", "1 message", "1 chat"]));
}

#[test]
fn admin_lines_translate_every_word() {
    let value = run_setup_helpers(
        &HTML,
        &[
            "const viewerLine = (viewer) =>",
            "const tokenExpired = (token) =>",
            "const tokenState = (token) =>",
            "const tokenLine = (token) =>",
        ],
        r"[viewerLine({ allowed_chat_refs: ['a', 'b'], no_download: true, is_active: false }), viewerLine({ allowed_chat_refs: [], is_active: true }), viewerLine({ is_active: true }), tokenLine({ allowed_chat_refs: ['a'], use_count: 3, last_used_at: 'x', expires_at: 'past', no_download: true }), tokenLine({ allowed_chat_refs: [], use_count: 0 }), tokenState({ is_revoked: true }), tokenState({ expires_at: 'past' })]",
        r"
const marked = (key, params) => '«' + String(key).replace(/\{(\w+)\}/g, (m, n) => params && params[n] != null ? String(params[n]) : m) + '»'
const t = marked
const plural = (count, one, many) => t(Number(count) === 1 ? one : many, { count: String(count) })
const formatCount = (n) => String(n)
const formatAgo = () => 'AGO'
const formatShortDate = () => 'DATE'
const formatLightboxDate = () => 'DATE at TIME'
const grantAccountLabels = () => 'ACCOUNTS'
const moment = { utc: (value) => ({ isBefore: () => value === 'past' }) }
",
    );
    assert_eq!(
        value,
        json!([
            "«2 chats» · «downloads off» · «inactive»",
            "«no chats»",
            "«every chat»",
            "«1 chat» · «used 3 times» · «last used AGO» · «expired DATE at TIME» · «downloads off»",
            "«0 chats» · «not used yet»",
            "«Revoked»",
            "«Expired»"
        ])
    );
}

#[test]
fn archived_names_stay_raw_in_a_rendered_template() {
    let label = cut(
        &HTML,
        r#"<span v-if="folder.emoticon""#,
        "{{ folder.title }}",
    );
    let label = [label, "{{ folder.title }}"].concat();
    let script = [
        VUE_RUNTIME.as_str(),
        "\nconst t = key => key === 'Search' ? 'Buscar' : key;\n",
        extract_const_arrow_function(&HTML, "getChatName", false),
        r"
const folder = { title: 'Search', emoticon: '', chat_count: 2 };
const person = { type: 'private', first_name: 'Search' };
const group = { type: 'group', title: 'Search' };
const template = '<div><h3>{{ getChatName(person) }}</h3><h3>{{ getChatName(group) }}</h3><span>'
    + FOLDER_LABEL + '</span></div>';
const root = mount(template, () => ({ getChatName, folder, person, group, t }));
const texts = walk(root).filter((n) => typeof n.text === 'string' && n.text.trim()).map((n) => n.text.trim());
console.log(JSON.stringify(texts.slice(0, 3)));
",
    ]
    .concat()
    .replace("FOLDER_LABEL", &dumps(&json!(label)));
    assert_eq!(
        parse_json(&run_node_output(&script)),
        json!(["Search", "Search", "Search"])
    );
}

#[test]
fn a_late_dictionary_never_overrides_a_newer_choice() {
    run_node(
        &[
            r#"
"use strict";
const assert = require("node:assert/strict");
const ref = value => ({ value });
const currentLocale = ref('en');
let i18nData = {};
let uiLocaleRequest = 0;
const uiLanguagesData = [{ code: 'en' }, { code: 'es' }, { code: 'zh-hans' }];
const I18N_RTL = new Set();
const bcp47For = code => code || 'en';
const document = { documentElement: { lang: 'en', dir: 'ltr' } };
const console = { warn() {} };
const pending = {};
const fetch = (url) => new Promise((resolve) => { pending[url.split('/').pop()] = resolve; });
const answer = (file, ok, data) => pending[file]({ ok, status: ok ? 200 : 404, json: async () => data });
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
"#,
            extract_const_arrow_function(&HTML, "applyUiLocale", true),
            "\n(async () => {\n",
            r"
// Spanish is slow; English is picked meanwhile.
const slowSpanish = applyUiLocale('es');
await applyUiLocale('en');
answer('es.json', true, { Search: 'Buscar' });
await slowSpanish;
assert.equal(currentLocale.value, 'en', 'English stays');
assert.deepEqual(i18nData, {});
assert.equal(document.documentElement.lang, 'en');

// Spanish will fail; Simplified Chinese is picked meanwhile and loads first.
const failingSpanish = applyUiLocale('es');
const chinese = applyUiLocale('zh-hans');
answer('zh-hans.json', true, { Search: '搜索' });
await chinese;
answer('es.json', false, null);
await failingSpanish;
assert.equal(currentLocale.value, 'zh-hans', 'a late failure does not fall back to English');
assert.deepEqual(i18nData, { Search: '搜索' });
assert.equal(document.documentElement.lang, 'zh-hans');

// A late success after a newer dictionary loaded.
const lateSpanish = applyUiLocale('es');
const chineseAgain = applyUiLocale('zh-hans');
answer('zh-hans.json', true, { Search: '搜索' });
await chineseAgain;
answer('es.json', true, { Search: 'Buscar' });
await lateSpanish;
await tick();
assert.equal(currentLocale.value, 'zh-hans');
assert.deepEqual(i18nData, { Search: '搜索' });
",
            FINISH,
        ]
        .concat(),
        None,
    );
}

#[test]
fn an_open_calendar_follows_a_language_change() {
    let watcher = cut(
        &HTML,
        "watch(currentLocale, () => {",
        "\n                })",
    );
    run_node(
        &[
            r#"
"use strict";
const assert = require("node:assert/strict");
const ref = value => ({ value });
const currentLocale = ref('en');
let callback = null;
const watch = (source, fn) => { assert.equal(source, currentLocale); callback = fn; };
let flatpickrInstance = null;
const buildFlatpickrLocale = () => ({ code: currentLocale.value });
"#,
            watcher,
            "\n                })",
            r"
callback();
const calls = [];
flatpickrInstance = { set: (key, value) => calls.push([key, value]) };
currentLocale.value = 'es';
callback();
assert.deepEqual(calls, [['locale', { code: 'es' }]]);
",
        ]
        .concat(),
        None,
    );
}

// This script embeds the dictionary with literal Unicode and spaces after separators.
fn spanish_json() -> String {
    let es = dictionary("es");
    let entries = es
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| format!("{}: {value}", json!(key)))
        .collect::<Vec<_>>();
    format!("{{{}}}", entries.join(", "))
}

#[test]
fn transcription_nudge_is_one_sentence_in_every_language() {
    let key =
        "Voice messages can be transcribed automatically. Point {setting} at an {link} server.";
    for code in ["en", "ar", "es", "zh-hans", "zh-hant"] {
        let data = dictionary(code);
        assert!(
            data.get("Voice messages can be transcribed automatically. Point")
                .is_none(),
            "{code}"
        );
        contains(data[key].as_str().unwrap(), &["{setting}", "{link}"]);
    }
    let nudge = cut(
        &HTML,
        r#"<div v-if="transcriptNudgeVisible""#,
        r#"<button type="button" @click="dismissTranscriptNudge""#,
    );
    let span = &nudge[nudge.find(r#"<span class="min-w-0 flex-1">"#).unwrap()
        ..nudge.rfind("</span>").unwrap() + "</span>".len()];
    assert!(!span.contains("v-html"));
    let script = [
        VUE_RUNTIME.as_str(),
        "const ES = ",
        &spanish_json(),
        ";\nconst t = (key) => typeof ES[key] === 'string' ? ES[key] : key;\n",
        extract_const_arrow_function(&HTML, "splitPlaceholders", false),
        "\nconst root = mount(",
        &dumps(&json!(span)),
        r", () => ({ t, splitPlaceholders }));
const nodes = walk(root);
const text = nodes.filter((n) => n.tag !== '#comment' && n.text).map((n) => n.text).join('');
const tags = nodes.filter((n) => n.tag === 'code' || n.tag === 'a').map((n) => n.tag);
console.log(JSON.stringify({ text: text.replace(/\s+/g, ' ').trim(), tags }));
",
    ]
    .concat();
    let out = parse_json(&run_node_output(&script));
    assert_eq!(
        out["text"],
        "Los mensajes de voz se pueden transcribir automáticamente. Configura TRANSCRIPTION_URL con la dirección de un servidor akou."
    );
    assert_eq!(out["tags"], json!(["code", "a"]));
}

#[test]
fn interface_strings_go_through_the_dictionary() {
    for label in [
        "Copy text",
        "Copy message link",
        "Download media",
        "Go to replied message",
        "Open forwarded from",
        "Open edit history",
        "Sender info",
        "Message info",
    ] {
        assert!(!HTML.contains(&format!("label: '{label}'")));
        assert!(HTML.contains(&format!("label: t('{label}')")));
    }
    for done in [
        "Message copied",
        "Username copied",
        "Telegram ID copied",
        "Path copied",
        "Token copied",
    ] {
        assert!(!HTML.contains(&format!(", '{done}')")));
        assert!(HTML.contains(&format!(", t('{done}'))")));
    }
    excludes(
        &HTML,
        &[
            "'Opening the file' :",
            "'Could not open the file' :",
            "|| 'Could not ask for a transcript'",
            "exportPlayers ? 'Videos",
            "|| 'You' }}",
            "}} at {{",
            "? 'Hide transcript' : 'Show transcript'",
            "? 'Search results' :",
            "? 'Archived Chats' : 'Back'",
            "</span> · matched in its transcript",
        ],
    );
    assert_eq!(
        HTML.matches("t('Hide transcript') : t('Show transcript')")
            .count(),
        6
    );
}

fn app_template() -> String {
    let region = cut(&HTML, r#"<div id="app""#, "<script");
    re(r"(?s)<!--.*?-->").replace_all(region, "").into_owned()
}

// A translated call may contain other calls and quoted parentheses.
fn blank_translated_calls(code: &str) -> String {
    let mut out = String::new();
    let mut start = 0;
    for call in re(r"\bt\(").find_iter(code) {
        if call.start() < start {
            continue;
        }
        out.push_str(&code[start..call.start()]);
        out.push_str("t()");
        let mut depth = 1;
        let mut quote = None;
        let mut chars = code[call.end()..].char_indices();
        while let Some((offset, c)) = chars.next() {
            if let Some(delimiter) = quote {
                if c == '\\' {
                    chars.next();
                } else if c == delimiter {
                    quote = None;
                }
            } else {
                match c {
                    '\'' | '`' => quote = Some(c),
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            start = call.end() + offset + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(depth, 0, "unclosed translation: {code}");
    }
    out.push_str(&code[start..]);
    out
}

fn strip_translated(code: &str) -> String {
    let code = re(r"\b(?:t|tr)\(\s*'(?:[^'\\]|\\.)*'").replace_all(code, "t(");
    let code = re(r"\bplural\(([^,]+),\s*'(?:[^'\\]|\\.)*',\s*'(?:[^'\\]|\\.)*'")
        .replace_all(&code, "plural(");
    let code = blank_translated_calls(&code);
    let code = re(r"(?:===|!==)\s*'[^']*'").replace_all(&code, "=== x");
    let code = re(r"'[^']*'\s*(?:===|!==)").replace_all(&code, "x ===");
    re(r"\b(snapshotNote|snapshotTitle)\(msg, '[a-z]+'\)")
        .replace_all(&code, "$1(msg)")
        .into_owned()
}

#[test]
fn template_text_goes_through_t() {
    let region = app_template();
    let expressions = re(r"(?s)\{\{.*?\}\}");
    let template = expressions.replace_all(&region, " ");
    let entity = re(r"&\w+;");
    let word = re(r"[A-Za-z]{2,}");
    let allowed = [
        "Buy Me a Coffee",
        "CashPilot",
        "GitHub Sponsors",
        "Hostinger VPS",
        "MB",
        "Railway",
        "Sergio Fernández",
        "TRANSCRIPTION_URL",
        "Unraid",
        "akou",
        "geiserx.github.io/referrals",
        "pCloud",
    ];
    for text in matches(r">([^<>]+)<", &template) {
        let text = expressions.replace_all(&text, " ");
        let text = entity.replace_all(&text, " ");
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            !word.is_match(&words) || allowed.contains(&words.as_str()),
            "untranslated: {words}"
        );
    }
    let attributes =
        re(r#"\s(aria-label|aria-description|title|placeholder|alt)="([^"]*[A-Za-z]{2,}[^"]*)""#);
    assert!(
        attributes.find(&region).is_none(),
        "{:?}",
        attributes.find(&region)
    );
}

#[test]
fn template_expressions_translate_their_words() {
    let region = app_template();
    let literals = re(r"'((?:[^'\\]|\\.)*)'|`([^`]*)`");
    let substitution = re(r"\$\{(.*?)\}");
    let nested = re(r#"'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)""#);
    let word = re(r"[A-Za-z]{2,}");
    let check = |value: &str| {
        assert!(
            !word.is_match(value) || ["PostgreSQL", "SQLite", "99+"].contains(&value),
            "untranslated: {value}"
        );
    };
    for pattern in [
        r"(?s)\{\{(.*?)\}\}",
        r#"\s:(?:aria-label|aria-description|title|placeholder|alt)="([^"]*)""#,
    ] {
        for span in matches(pattern, &region) {
            let code = strip_translated(&span);
            for lit in literals.captures_iter(&code) {
                let value = lit.get(1).or_else(|| lit.get(2)).unwrap().as_str();
                check(&substitution.replace_all(value, ""));
                if let Some(template) = lit.get(2) {
                    for inner in substitution.captures_iter(template.as_str()) {
                        for quoted in nested.captures_iter(&inner[1]) {
                            check(quoted.get(1).or_else(|| quoted.get(2)).unwrap().as_str());
                        }
                    }
                }
            }
        }
    }
}

const FIRST_BACKUP_HINT: &str =
    "Sign in to Telegram on the backup service to start the first backup.";

const FIRST_BACKUP_URL: &str = "https://geiserx.github.io/Archive-TG/getting-started/first-backup/";

const NO_CHATS_FOR_LOGIN: &str =
    "This login has no chats. Ask the person who runs this archive for access.";

fn element(opening: &str, tag: &str) -> &'static str {
    let start = HTML.find(opening).unwrap();
    let closing = format!("</{tag}>");
    let opening = format!("<{tag}");
    let mut at = start;
    let mut depth = 0usize;
    loop {
        let end = at + HTML[at..].find(&closing).unwrap();
        depth += HTML[at..end].matches(&opening).count();
        depth = depth.checked_sub(1).unwrap();
        at = end + closing.len();
        if depth == 0 {
            return &HTML[start..at];
        }
    }
}

#[test]
fn activity_rows_name_the_viewer_or_token_they_changed() {
    let title = element(
        r#"<span class="block truncate text-[15px] leading-5 text-tg-ink">{{ auditWords(log.action) }}"#,
        "span",
    );
    assert!(title.contains("<bdi>{{ auditSubject(log.action) }}</bdi>"));
    let helpers = cut(
        &HTML,
        "const AUDIT_WORDS = {",
        "const auditFamily = (action) =>",
    );
    let script = [
        VUE_RUNTIME.as_str(),
        r"
const t = (key) => key === 'Viewer changed' ? 'Visor cambiado' : key === 'Share token changed' ? 'Token cambiado' : key;
const adminTokens = { value: [{ id: 123456789, label: 'Test link' }] };
",
        helpers,
        r"
const texts = (log) => {
    const root = mount(TEMPLATE, () => ({ log, t, auditWords, ...(typeof auditSubject === 'function' ? { auditSubject } : {}) }));
    return walk(root).filter((n) => typeof n.text === 'string' && n.text.trim()).map((n) => n.text).join('').trim();
};
console.log(JSON.stringify([
    texts({ action: 'viewer_updated:viewer1', username: 'admin', role: 'master' }),
    texts({ action: 'token_updated:123456789', username: 'admin', role: 'master' }),
    texts({ action: 'token_deleted:987654321', username: 'admin', role: 'master' }),
    texts({ action: 'sessions_ended_all:kept_current', username: 'admin', role: 'master' }),
    texts({ action: 'sessions_ended_all', username: 'admin', role: 'master' }),
    texts({ action: 'login_success', username: 'admin', role: 'master' }),
]));
",
    ]
    .concat()
    .replace("TEMPLATE", &dumps(&json!(title)));
    let out = parse_json(&run_node_output(&script));
    assert!(out[0].as_str().unwrap().contains("viewer1"));
    assert_eq!(
        out,
        json!([
            "Visor cambiado: viewer1",
            "Token cambiado: Test link",
            "Share token deleted: 987654321",
            "Every other session ended",
            "Every session ended",
            "Signed in"
        ])
    );
}

#[test]
fn viewer_form_says_save_signs_the_viewer_out() {
    let form = cut(
        &HTML,
        r#"<form v-else class="admin-form" @submit.prevent="saveViewer">"#,
        "</form>",
    );
    contains(
        form,
        &[
            "t('Save signs this viewer out on every device.')",
            r#":aria-describedby="adminEditingId ? 'admin-viewer-save-note' : null""#,
        ],
    );
}

#[test]
fn an_empty_install_says_how_to_start_the_first_backup() {
    let block = element(
        r#"<div v-else-if="filteredChats.length === 0 && !chatsError"#,
        "div",
    )
    .replacen("<div v-else-if=", "<div v-if=", 1);
    let script = [
        VUE_RUNTIME.as_str(),
        r"
const t = (key) => key;
const texts = (kind, filter, userRole = 'master', authRequired = true) => {
    const root = mount(TEMPLATE, () => ({
        t, userRole, authRequired, filteredChats: [], chatsError: '', searchActive: false, showArchivedEntry: false,
        currentNav: { filter }, sidebarStatus: { kind }, FIRST_BACKUP_DOCS_URL: URL,
    }));
    const nodes = walk(root);
    return {
        text: nodes.filter((n) => typeof n.text === 'string' && n.text.trim()).map((n) => n.text.trim()),
        links: nodes.filter((n) => n.tag === 'a').map((n) => n.props.href),
    };
};
console.log(JSON.stringify([texts('never', 'all'), texts('idle', 'all'), texts('never', 'archived'),
    ...['viewer', 'token'].flatMap((role) => ['never', 'idle'].map((kind) => texts(kind, 'all', role))),
    texts('never', 'all', 'viewer', false), texts('never', 'archived', 'viewer')]));
",
    ]
    .concat()
    .replace("TEMPLATE", &dumps(&json!(block)))
    .replace(
        "FIRST_BACKUP_DOCS_URL: URL",
        &format!("FIRST_BACKUP_DOCS_URL: {}", dumps(&json!(FIRST_BACKUP_URL))),
    );
    let out = parse_json(&run_node_output(&script));
    let [
        empty,
        backed_up,
        archived,
        others @ ..,
        open_mode,
        others_archived,
    ] = out.as_array().unwrap().as_slice()
    else {
        panic!("missing archive states: {out}")
    };
    assert!(
        empty["text"]
            .as_array()
            .unwrap()
            .contains(&json!(FIRST_BACKUP_HINT))
    );
    assert_eq!(empty["links"], json!([FIRST_BACKUP_URL]));
    assert_eq!(backed_up, &json!({"text":["No chats yet"],"links":[]}));
    assert_eq!(archived, &json!({"text":["No archived chats"],"links":[]}));
    assert_eq!(others.len(), 4);
    for other in others {
        assert_eq!(other, &json!({"text":[NO_CHATS_FOR_LOGIN],"links":[]}));
    }
    assert_eq!(open_mode, empty);
    assert_eq!(others_archived, archived);
    assert!(HTML.contains(&format!(
        "const FIRST_BACKUP_DOCS_URL = '{FIRST_BACKUP_URL}'"
    )));
    for code in dictionary_files() {
        let data = dictionary(&code);
        for key in [FIRST_BACKUP_HINT, "First backup guide"] {
            assert!(data.get(key).is_some(), "{code}: {key}");
        }
    }
}

#[test]
fn label_tables_have_dictionary_entries() {
    let en = dictionary("en");
    let entry = re(r"(?:^|[{\s,])(\w+|'\w+'):\s*'([^']+)'");
    for name in [
        "CHANGE_PILL_WORDS",
        "CHANGE_KIND_WORDS",
        "MEDIA_TYPE_WORDS",
        "CHAT_PREVIEW_WORDS",
        "DELETED_KIND",
        "STICKER_REASONS",
        "VERSION_MEDIA_WORDS",
        "EXTENDED_MEDIA_CHIP_META",
        "AUDIT_WORDS",
        "DRAFT_TAGS",
        "ADMIN_TABS",
        "AUDIT_FILTERS",
        "TRANSCRIPT_REASONS",
        "ROLE_WORDS",
        "MAIN_MENU_LABELS",
    ] {
        let body = setup_slice(&HTML, &format!("const {name} = "));
        assert!(entry.is_match(body), "{name}");
        for pair in entry.captures_iter(body) {
            let key = &pair[1];
            let value = &pair[2];
            if matches!(key, "id" | "value" | "key") || value.starts_with("\\u") {
                continue;
            }
            assert!(en.get(value).is_some(), "{name}: {value}");
        }
    }
}

#[test]
fn tools_page_text_is_translated_and_links_stay_exact() {
    let page = cut(
        &HTML,
        r#"<template v-else-if="mainMenuPage === 'tools'">"#,
        "</template>",
    );
    let visible = re(r"(?s)<!--.*?-->").replace_all(page, " ");
    let visible = re(r"(?s)\{\{.*?\}\}").replace_all(&visible, " ");
    let visible = re(r"<[^>]+>").replace_all(&visible, " ");
    let allowed = [
        "pCloud",
        "Hostinger",
        "VPS",
        "Railway",
        "Unraid",
        "CashPilot",
        "GitHub",
        "Sponsors",
        "Buy",
        "Me",
        "a",
        "Coffee",
        "geiserx.github.io/referrals",
    ];
    assert!(!visible.trim().is_empty());
    for word in visible.split_whitespace() {
        assert!(allowed.contains(&word), "{word}");
    }
    assert!(!re(r#"\saria-label="[^"]"#).is_match(page));
    let keys = matches(r"\bt\('([^']+)'", page);
    assert!(keys.len() >= 12);
    let hostinger = keys
        .iter()
        .find(|key| key.starts_with("A Linux server"))
        .unwrap();
    assert!(hostinger.contains("{code}") && !hostinger.contains("ZETQINFOOMAB"));
    contains(
        page,
        &[
            "{ code: 'ZETQINFOOMAB' }",
            "REFERRALCODE=ZETQINFOOMAB",
            "railway.com?referralCode=QfZlHJ",
            "partner.pcloud.com/r/159820",
            "unraid.net/pricing?via=b4de8c",
        ],
    );
    let en = dictionary("en");
    for code in LANGUAGES {
        let data = dictionary(code);
        for key in &keys {
            assert!(en.get(key).is_some(), "{key}");
            let translation = data[key].as_str().unwrap();
            assert!(
                !translation.is_empty() && translation != key,
                "{code}: {key}"
            );
        }
        assert!(data[hostinger].as_str().unwrap().contains("{code}"));
    }
    let es = dictionary("es");
    assert_eq!(es["Tools & discounts"], "Herramientas y descuentos");
    assert_eq!(es["Useful tools"], "Herramientas útiles");
}

#[test]
fn arabic_corrections() {
    let ar = dictionary("ar");
    let cancel = ar["Cancel"].as_str().unwrap();
    for key in ["Revoke", "Revoke share token", "Revoke {name}", "Revoked"] {
        assert!(!ar[key].as_str().unwrap().contains(cancel), "{key}");
    }
    assert_eq!(ar["Revoke"], "إبطال");
    assert!(
        ar["Revoke {name}? The link stops working; the token stays in the list."]
            .as_str()
            .unwrap()
            .starts_with("إبطال {name}؟")
    );
    assert_eq!(ar["Revoked"], "مُبطَل");
    assert_eq!(ar["Telegram Night"], "تيليجرام الليلي");
    assert_eq!(ar["Telegram Day"], "تيليجرام النهاري");
}

#[test]
fn rtl_keeps_archived_facts_in_order_and_mirrors_direction() {
    contains(
        &HTML,
        &[
            r#"<bdi dir="ltr">{{ selectedChat.id }}</bdi>"#,
            r#"<bdi dir="ltr">@{{ selectedChat.username }}</bdi>"#,
            r#"<bdi dir="ltr">{{ senderInfoMessage.sender_id ?? t('Unknown') }}</bdi>"#,
            "html[dir=\"rtl\"] .message-bubble {\n            border-radius: var(--r-tr) var(--r-tl) var(--r-bl) var(--r-br);",
            r#"class="tg-fact-value hit-40 text-start break-all"#,
        ],
    );
    assert!(re(r#"<span dir="auto" class="tg-fact-value[^"]*"[^>]*>\{\{ selectedChat\.description \}\}"#).is_match(&HTML));
    let incoming = &["left: auto", "right: -8.5px", "transform: scaleX(-1)"][..];
    let outgoing = &["right: auto", "left: -8.5px", "transform: scaleX(-1)"][..];
    for (selector, expected) in [
        (
            r#"html[dir="rtl"] .message-row.run-end > .message-bubble.bubble-in::after"#,
            incoming,
        ),
        (
            r#"html[dir="rtl"] .change-row > .change-bubble::after"#,
            incoming,
        ),
        (
            r#"html[dir="rtl"] .message-row.run-end > .message-bubble.bubble-out::after"#,
            outgoing,
        ),
        (
            r#"html[dir="rtl"] .change-row {"#,
            &["padding-left: 0", "padding-right: 9px"],
        ),
        (
            r#"html[dir="rtl"] .message-bubble:not(.bubble-media-only) .media-block.is-edge:first-child {"#,
            &["border-radius: var(--r-tr) var(--r-tl) 0 0"],
        ),
        (r#"html[dir="rtl"] .rtl-flip {"#, &["transform: scaleX(-1)"]),
    ] {
        let body = between(&HTML[HTML.find(selector).unwrap()..], "{", "}");
        let declarations = body
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            declarations,
            expected.iter().copied().collect(),
            "{selector}"
        );
    }
    let flipped = re(r#"<svg class="[^"]*\brtl-flip\b"#);
    for handler in [
        "closeChatFromHeader()",
        "closeChangesFeed()",
        "navigateBackToChats()",
        "navigateBack()",
        "closePinnedView",
        "showMediaGallery = false",
        "closeInfoPanel",
        "showAdminPanel = false",
    ] {
        let svg = cut(&HTML, &format!(r#"@click="{handler}""#), "</svg>");
        assert!(flipped.is_match(svg), "{handler}");
    }
    assert!(cut(&HTML, "{{ t('Archived Chats') }}</h3>", "</svg>").contains("rtl-flip"));
}
