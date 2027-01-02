// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{BTreeMap, BTreeSet};
use ta_web_tests::*;

fn boot_ids() -> Vec<String> {
    let boot = one(r"const KNOWN_THEMES = \[([^\]]*)\]", &HTML);
    matches(r"'([a-z]+)'", &boot)
}

fn themes() -> BTreeMap<&'static str, BTreeMap<&'static str, &'static str>> {
    let token = re(r"(?m)^\s*((?:--tg-[a-z0-9-]+)|color-scheme):\s*([^;]+);");
    let mut themes = BTreeMap::new();
    for block in re(r#":root\[data-theme="([a-z]+)"\]\s*\{([^}]*)\}"#).captures_iter(&HTML) {
        let name = block.get(1).unwrap().as_str();
        let body = block.get(2).unwrap().as_str();
        let tokens: BTreeMap<_, _> = token
            .captures_iter(body)
            .map(|entry| {
                (
                    entry.get(1).unwrap().as_str(),
                    entry.get(2).unwrap().as_str(),
                )
            })
            .collect();
        assert!(!tokens.is_empty(), "{name}");
        themes.insert(name, tokens);
    }
    assert!(!themes.is_empty());
    themes
}

#[test]
fn scroll_fab_carries_no_position_utility() {
    let classes = matches(r#"(class="[^"]*scroll-to-bottom-btn[^"]*")"#, &HTML);
    for class in classes {
        assert_eq!(class, r#"class="scroll-to-bottom-btn""#);
    }
}

#[test]
fn body_height_is_not_overridden_with_a_dynamic_viewport_unit() {
    let style = &HTML[HTML.find("<style>").unwrap()..HTML.find("</style>").unwrap()];
    let root = re(r"^(?:html|body|#app)(?:[.#:\[][^\s>+~,]*)?$");
    let height = re(r"([a-z-]*height)\s*:\s*([^;]+)");
    let mut roots = 0;
    for rule in re(r"([^{}]+)\{([^{}]*)\}").captures_iter(style) {
        let selector = rule[1].trim();
        if selector.starts_with('@') || !selector.split(',').any(|part| root.is_match(part.trim()))
        {
            continue;
        }
        roots += 1;
        for item in height.captures_iter(&rule[2]) {
            assert!(
                !item[2].contains("dvh") && !item[2].contains("svh"),
                "{selector} {}",
                &item[0]
            );
        }
    }
    assert!(roots > 0);
    assert!(HTML.contains(r#"class="bg-tg-header text-tg-ink h-screen overflow-hidden""#));
}

#[test]
fn theme_boot_precedence_includes_the_server_default() {
    assert_eq!(HTML.matches("'__VIEWER_DEFAULT_THEME__'").count(), 2);
    contains(
        &HTML,
        &[
            "pick(new URLSearchParams(location.search).get('theme')) || pick(localStorage.getItem('viewerTheme')) || pick('__VIEWER_DEFAULT_THEME__')",
        ],
    );
}

#[test]
fn theme_boot_allowlist_matches_the_picker() {
    let ids = boot_ids();
    let picker = one(r"(?s)const viewerThemes = \[(.*?)\n {16}\]", &HTML);
    assert_eq!(ids, matches(r"\{ id: '([a-z]+)', label:", &picker));
    assert_eq!(ids[0], "system");
    assert_eq!(ids.len(), 12);
    let id = re("^[a-z]{3,16}$");
    assert!(ids.iter().all(|value| id.is_match(value)));
}

#[test]
fn every_theme_restates_every_colour_token() {
    let themes = themes();
    let ids = boot_ids();
    let known = ids
        .iter()
        .map(String::as_str)
        .filter(|&id| id != "system")
        .collect::<BTreeSet<_>>();
    assert_eq!(themes.keys().copied().collect::<BTreeSet<_>>(), known);
    assert!(HTML.contains(":root,\n        :root[data-theme=\"telegram\"] {"));
    let base = &themes["telegram"];
    for key in [
        "color-scheme",
        "--tg-n950",
        "--tg-quote-out",
        "--tg-meta-in",
        "--tg-peer-6",
        "--tg-avatar-6",
    ] {
        assert!(base.contains_key(key), "{key}");
    }
    for (name, tokens) in &themes {
        assert!(tokens.keys().eq(base.keys()), "{name}");
        assert!(matches!(tokens["color-scheme"], "light" | "dark"), "{name}");
    }
}

#[test]
fn the_tail_takes_the_bubble_bottom_colour() {
    let tail = &HTML[HTML
        .find(".message-row.run-end > .message-bubble::after {")
        .unwrap()..];
    let tail = tail.split_once("}").unwrap().0;
    contains(tail, &["background: rgb(var(--tg-bubble-tail));"]);
    contains(
        &HTML,
        &[
            "--tg-bubble-tail: var(--tg-other);",
            "--tg-bubble-tail: var(--tg-own-tail);",
        ],
    );
    let blocks = themes();
    assert_eq!(blocks["iosnight"]["--tg-own-tail"], "28 77 184");
    assert!(blocks["iosnight"]["--tg-own-image"].contains("#1C4DB8)"));
    for (name, tokens) in blocks {
        if tokens["--tg-own-image"] == "none" {
            assert_eq!(tokens["--tg-own-tail"], tokens["--tg-own"], "{name}");
        }
    }
}

#[test]
fn no_palette_shadow_is_none() {
    for (name, tokens) in themes() {
        let mut shadows = 0;
        for (token, value) in tokens {
            if token.contains("shadow") {
                shadows += 1;
                assert_ne!(value.trim(), "none", "{name} {token}");
            }
        }
        assert!(shadows > 0, "{name}");
    }
}

#[test]
fn every_palette_token_is_read() {
    let avatar = re(r"^--tg-avatar-\d$");
    for &token in themes()["telegram"].keys() {
        if token != "color-scheme" && !avatar.is_match(token) {
            assert!(
                HTML.contains(&format!("var({token})")) || HTML.contains(&format!("var({token},")),
                "{token}"
            );
        }
    }
    assert!(HTML.contains("`var(--tg-avatar-${getPeerIndex("));
}

#[test]
fn every_static_file_a_palette_names_exists() {
    let url = re(r"url\('/static/([^']+)'\)");
    let mut urls = BTreeSet::new();
    for tokens in themes().values() {
        for value in tokens.values() {
            for found in url.captures_iter(value) {
                urls.insert(found[1].to_owned());
            }
        }
    }
    assert!(!urls.is_empty());
    for path in urls {
        assert!(repo_root().join(STATIC).join(&path).is_file(), "{path}");
    }
}
