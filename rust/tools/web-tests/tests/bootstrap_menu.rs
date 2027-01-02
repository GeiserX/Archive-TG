// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn the_empty_note_yields_to_the_archived_entry() {
    let cond = one(r#"v-else-if="(filteredChats\.length === 0[^"]*)""#, &HTML);
    let prelude = "const filteredChats = []; const chatsError = ''; const searchActive = false;\n";
    let drive = format!(
        "const showArchivedEntry = true; const a = {cond};\nconsole.log(JSON.stringify([a, (() => {{ const showArchivedEntry = false; return {cond} }})()]))"
    );
    assert_eq!(
        run_setup_program(&HTML, &[], prelude, &drive),
        json!([false, true])
    );
    assert!(HTML.contains(r#"v-if="showArchivedEntry""#));
    assert!(re(r"(?m)^\s+showArchivedEntry,\s*$").is_match(&HTML));
}

#[test]
fn the_entry_shows_only_in_the_all_chats_view() {
    let out = run_setup_helpers(
        &HTML,
        &["const showArchivedEntry = computed("],
        r"[showArchivedEntry.value,(archivedCount.value = 1, showArchivedEntry.value),(currentNav.value = { type: 'chatList', filter: 'archived' }, showArchivedEntry.value),(currentNav.value = { type: 'chatList', filter: 'all' }, searchQuery.value = 'query', showArchivedEntry.value),(searchQuery.value = '   ', showArchivedEntry.value)]",
        r"const ref = (v) => ({ value: v });
const computed = (fn) => ({ get value() { return fn(); } });
const archivedCount = ref(0);
const currentNav = ref({ type: 'chatList', filter: 'all' });
const searchQuery = ref('');
const searchActive = computed(() => searchQuery.value.trim().length > 0);
",
    );
    assert_eq!(out, json!([false, true, false, false, true]));
}

#[test]
fn tools_page_opens_only_from_the_menu_footer() {
    let footer = &HTML[HTML.find(r#"<div class="menu-footer">"#).unwrap()..];
    let footer = footer.split_once("</div>").unwrap().0;
    contains(footer, &[r#"@click="openMainMenuPage('tools')""#]);
    contains(footer, &["{{ t('Tools & discounts') }}</button>"]);
    assert_eq!(HTML.matches("openMainMenuPage('tools')").count(), 1);
    excludes(&HTML, &["openMainMenuPage('support')"]);
    contains(&HTML, &["tools: 'Tools & discounts'"]);
    let page = &HTML[HTML
        .find(r#"<template v-else-if="mainMenuPage === 'tools'">"#)
        .unwrap()..];
    let page = page.split_once("</template>").unwrap().0;
    contains(page, &["{{ t('Tools & discounts') }}</h2>"]);
    let tools = &page[page.find(r#":aria-label="t('Useful tools')""#).unwrap()..];
    let tools = tools.split_once("</div>").unwrap().0;
    assert_eq!(
        matches(r#"href="([^"]+)""#, tools),
        &[
            "https://partner.pcloud.com/r/159820",
            "https://www.hostinger.com/vps-hosting?REFERRALCODE=ZETQINFOOMAB",
            "https://railway.com?referralCode=QfZlHJ",
            "https://unraid.net/pricing?via=b4de8c",
            "https://github.com/GeiserX/CashPilot",
            "https://geiserx.github.io/referrals/"
        ]
    );
    let support = &page[page.find(r#":aria-label="t('Support')""#).unwrap()..];
    let support = support.split_once("</div>").unwrap().0;
    assert_eq!(
        matches(r#"href="([^"]+)""#, support),
        &[
            "https://github.com/sponsors/geiserx",
            "https://www.buymeacoffee.com/geiser"
        ]
    );
    let note = page.find("Some links above are affiliate links").unwrap();
    assert!(note > page.rfind("<a ").unwrap());
    contains(
        page,
        &[r#"<p class="tg-note text-xs">{{ t('Some links above are affiliate links"#],
    );
    assert!(!page.to_lowercase().contains("support this project"));
    let links = matches(r"(<a [^>]*>)", page);
    assert_eq!(links.len(), 8);
    for link in links {
        assert!(link.contains(r#"target="_blank" rel="noopener""#), "{link}");
    }
}
