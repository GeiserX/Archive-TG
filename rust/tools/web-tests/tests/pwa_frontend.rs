// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn manifest_names_the_root_as_its_id_and_scope() {
    let manifest = parse_json(&read("web/static/manifest.json"));
    for key in ["id", "scope", "start_url"] {
        assert_eq!(manifest[key], "/", "{key}");
    }
    assert_eq!(manifest["display"], "standalone");
    let icons = manifest["icons"].as_array().unwrap();
    assert!(!icons.is_empty());
    for icon in icons {
        let src = icon["src"].as_str().unwrap();
        let path = repo_root()
            .join(STATIC)
            .join(src.strip_prefix("/static/").unwrap_or(src));
        assert!(path.is_file(), "{}", path.display());
    }
}

#[test]
fn template_links_the_static_manifest() {
    assert!(HTML.contains(r#"<link rel="manifest" href="/static/manifest.json">"#));
}

#[test]
fn worker_registers_only_when_notifications_are_on() {
    assert!(HTML.contains(
        "if ('serviceWorker' in navigator && (notificationsEnabled.value || pushEnabled.value)) {"
    ));
    assert_eq!(HTML.matches("navigator.serviceWorker.register(").count(), 1);
}

#[test]
fn service_worker_has_no_fetch_handler() {
    excludes(
        &read("web/static/sw.js"),
        &["addEventListener('fetch'", "cache.put("],
    );
}

fn install(setup: &str, drive: &str) {
    let start = HTML.find("// Install to the home screen (#992).").unwrap();
    let listener = HTML[start..]
        .find("window.addEventListener('appinstalled'")
        .unwrap()
        + start;
    let end = listener + HTML[listener..].find("\n\n").unwrap();
    let program = [
        r#"
"use strict";
const assert = require('node:assert/strict');
const ref = (value) => ({ value });
const computed = (get) => ({ get value() { return get() } });
let STANDALONE = false;
let PHONE = true;
const LISTENERS = {};
const window = {
    navigator: {},
    matchMedia: (query) => ({ matches: query.includes('standalone') ? STANDALONE : PHONE }),
    addEventListener(type, fn) { (LISTENERS[type] = LISTENERS[type] || []).push(fn); },
};
"#,
        setup,
        &HTML[start..end],
        "\n;(async () => {\n",
        drive,
        "\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });\n",
    ].concat();
    run_node(&program, None);
}

#[test]
fn phone_main_menu_offers_install_app() {
    let menu = cut(
        &HTML,
        r#"<template v-if="mainMenuPage === 'main'">"#,
        r#"<template v-else-if="mainMenuPage === 'tools'">"#,
    );
    contains(
        menu,
        &[
            r#"v-if="installAppRow""#,
            r#"@click="installApp()""#,
            "{{ t('Install app') }}",
        ],
    );
    // Preserve the indentation before the end of each original script.
    install(
        "",
        concat!(
            r"
            assert.equal(installAppRow.value, true);
            let prompted = 0;
            const event = { preventDefault() { this.prevented = true }, prompt: async () => { prompted += 1 }, userChoice: Promise.resolve({ outcome: 'accepted' }) };
            for (const fn of LISTENERS.beforeinstallprompt) fn(event);
            assert.equal(event.prevented, true);
            await installApp();
            assert.equal(prompted, 1, 'the row did not open the browser install prompt');
            assert.equal(installHintOpen.value, false);
            for (const fn of LISTENERS.appinstalled) fn({});
            assert.equal(installAppRow.value, false, 'the row stayed after the install');
",
            "            "
        ),
    );
    install(
        "",
        concat!(
            r"
            await installApp();
            assert.equal(installHintOpen.value, true, 'without a prompt the row shows no hint');
",
            "            "
        ),
    );
    for setup in ["STANDALONE = true;", "PHONE = false;"] {
        install(setup, "assert.equal(installAppRow.value, false);");
    }
}
