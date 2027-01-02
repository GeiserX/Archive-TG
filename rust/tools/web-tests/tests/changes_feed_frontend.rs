// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FEED: &[&str] = &[
    "const fetchChanges = async (before) =>",
    "let changesFeedChatRef = null",
    "const setChangesChat = (chat) =>",
    "const openChangesFeed = (fromMenu = false, chat = null, returnFocus = null) =>",
    "const closeChangesFeed = (restoreFocus = true) =>",
    "const openChangesFeedForChat = (from) =>",
    "const widenChangesFeed = () =>",
];

const FILTERS: &[&str] = &[
    "const CHANGE_PERIODS = [",
    "const readStored = (key, fallback) =>",
    "const storedPeriod = readStored(",
    "const changesFeedPeriod = ref(",
    "const changesSince = ref(",
    "const CHANGE_KIND_DEFAULTS = ",
    "const changesKinds = ref(",
    "const changesSinceIso = () =>",
    "const fetchChanges = async (before) =>",
    "let changesFeedChatRef = null",
    "const setChangesChat = (chat) =>",
    "const openChangesFeed = (fromMenu = false, chat = null, returnFocus = null) =>",
    "const openChangesFeedForChat = (from) =>",
    "const widenChangesFeed = () =>",
    "const toggleChangeKind = (kind) =>",
    "const setChangesPeriod = (value) =>",
    "const changeKindOptions = computed(",
    "const changesFilterActive = computed(",
    "const changeReactionText = (card) =>",
];

const FEED_PRELUDE: &str = r"
const ref = (value) => ({ value })
const nextTick = (fn) => Promise.resolve().then(fn)
const URLS = []
const CALLS = []
// What the feed held when each request went out: the cards under the chip.
const FEED_AT_FETCH = []
const fetch = async (url) => {
    FEED_AT_FETCH.push({ cards: changesFeed.value.length, next: changesNextBefore.value })
    URLS.push(url)
    return { ok: true, status: 200, json: async () => ({ changes: [], next_cursor: null, next_before: null }) }
}
globalThis.HTMLElement = class {}
const document = { activeElement: null, addEventListener: () => {}, removeEventListener: () => {} }
const showChangesFeed = ref(false)
const changesFeed = ref([])
const changesChat = ref(null)
const changesNextBefore = ref(null)
const changesLoading = ref(false)
const changesLoadingOlder = ref(false)
const changesError = ref('')
const changesEmptyPages = ref(0)
const changesFilterOpen = ref(false)
let changesRequestSeq = 0
let changesTrigger = null
let changesReturnFocus = null
let changesReturnState = null
const changesSinceIso = () => null
const changesFeedPeriod = ref('7')
const changesSince = ref('7')
const changesKinds = ref({ deleted: true, edited: true, transcript: true, reaction: false })
const shownChangeCount = () => 0
const isAuthenticated = ref(true)
const loadMoreChangesIfInView = () => {}
const markChangesSeen = () => CALLS.push('seen')
const handleChangesKeydown = () => {}
const mainMenuButton = ref(null)
const selectedChat = ref({ ref: 'fakeRefGroupA0000001', title: 'Fixture Group' })
const selectedPaneTopic = ref(null)
const messagesContainer = ref(null)
const showInfoPanel = ref(true)
const changesTitle = ref({ focus: () => CALLS.push('focusTitle') })
const chatMenuOpen = ref(true)
const closeInfoPanel = () => { showInfoPanel.value = false; CALLS.push('closeInfo') }
const getChatName = (chat) => chat.title
const infoPanelToggleBtn = ref(null)
const chatMenuButton = ref(null)
const setupMessagesScrollObserver = () => {}
// A focusable stand-in for a button, connected to the page or not.
const fakeButton = (name, isConnected = true) => Object.assign(new HTMLElement(), {
    isConnected,
    focus: () => CALLS.push(`focus:${name}`),
})
const settle = () => new Promise(r => setTimeout(r, 0))
";

const PRELUDE: &str = r"
const ref = (value) => ({ value })
const computed = (fn) => ({ get value() { return fn() } })
const nextTick = (fn) => Promise.resolve().then(fn)
const STORE = {}
const localStorage = {
    getItem: (key) => (key in STORE ? STORE[key] : null),
    setItem: (key, value) => { STORE[key] = String(value) },
}
const URLS = []
const fetch = async (url) => {
    URLS.push(url)
    return { ok: true, status: 200, json: async () => ({ changes: [], next_cursor: null, next_before: null }) }
}
globalThis.HTMLElement = class {}
const document = { activeElement: null, addEventListener: () => {}, removeEventListener: () => {} }
const showChangesFeed = ref(false)
const changesFeed = ref([])
const changesChat = ref(null)
const changesNextBefore = ref(null)
const changesLoading = ref(false)
const changesLoadingOlder = ref(false)
const changesError = ref('')
const changesEmptyPages = ref(0)
const changesFilterOpen = ref(false)
let changesRequestSeq = 0
let changesTrigger = null
let changesReturnFocus = null
let changesReturnState = null
const shownChangeCount = () => 0
const isAuthenticated = ref(true)
const loadMoreChangesIfInView = () => {}
const markChangesSeen = () => {}
const handleChangesKeydown = () => {}
const mainMenuButton = ref(null)
const selectedChat = ref({ ref: 'fakeRefGroupA0000001', title: 'Fixture Group' })
const selectedPaneTopic = ref(null)
const messagesContainer = ref(null)
const showInfoPanel = ref(false)
const changesTitle = ref({ focus: () => {} })
const chatMenuOpen = ref(false)
const closeInfoPanel = () => {}
const getChatName = (chat) => chat.title
const infoPanelToggleBtn = ref(null)
const chatMenuButton = ref(null)
const noDownload = ref(false)
const formatCount = (n) => String(n)
const formatReactionEmoji = (emoji) => emoji
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
const settle = () => new Promise(r => setTimeout(r, 0))
const sinceOf = (url) => new URLSearchParams(url.split('?')[1]).get('since')
const params = (url) => Object.fromEntries(new URLSearchParams(url.split('?')[1]))
";

#[test]
fn the_menu_opens_it_narrowed_and_the_chip_widens_it() {
    let out = run_setup_program(
        &HTML,
        FEED,
        FEED_PRELUDE,
        r"(async () => {
    openChangesFeedForChat('menu')
    await new Promise(r => setTimeout(r, 0))
    const opened = { url: URLS[0], chat: changesChat.value, menu: chatMenuOpen.value, calls: CALLS.splice(0) }
    widenChangesFeed()
    await new Promise(r => setTimeout(r, 0))
    const widened = { url: URLS[1], chat: changesChat.value, calls: CALLS.splice(0) }
    console.log(JSON.stringify({ opened, widened }))
})();",
    );
    assert!(
        out["opened"]["url"]
            .as_str()
            .unwrap()
            .contains("chat_ref=fakeRefGroupA0000001")
    );
    assert_eq!(
        out["opened"]["chat"],
        json!({"ref":"fakeRefGroupA0000001","title":"Fixture Group"})
    );
    assert_eq!(out["opened"]["menu"], false);
    assert!(
        !out["opened"]["calls"]
            .as_array()
            .unwrap()
            .contains(&json!("seen"))
    );
    assert!(!out["widened"]["url"].as_str().unwrap().contains("chat_ref"));
    assert_eq!(out["widened"].get("chat").unwrap(), &Value::Null);
    assert!(
        out["widened"]["calls"]
            .as_array()
            .unwrap()
            .contains(&json!("seen"))
    );
    assert!(
        out["widened"]["calls"]
            .as_array()
            .unwrap()
            .contains(&json!("focusTitle"))
    );
}

#[test]
fn the_info_panel_closes_and_the_sidebar_button_shows_every_chat() {
    let out = run_setup_program(
        &HTML,
        FEED,
        FEED_PRELUDE,
        r"(async () => {
    openChangesFeedForChat('info')
    await new Promise(r => setTimeout(r, 0))
    const info = { url: URLS[0], panel: showInfoPanel.value, calls: CALLS.splice(0) }
    openChangesFeed({ type: 'click' })
    await new Promise(r => setTimeout(r, 0))
    console.log(JSON.stringify({ info, sidebar: { url: URLS[1], chat: changesChat.value } }))
})();",
    );
    assert!(
        out["info"]["url"]
            .as_str()
            .unwrap()
            .contains("chat_ref=fakeRefGroupA0000001")
    );
    assert_eq!(out["info"]["panel"], false);
    assert!(
        out["info"]["calls"]
            .as_array()
            .unwrap()
            .contains(&json!("closeInfo"))
    );
    assert!(!out["sidebar"]["url"].as_str().unwrap().contains("chat_ref"));
    assert_eq!(out["sidebar"].get("chat").unwrap(), &Value::Null);
}

#[test]
fn another_chat_s_cards_never_sit_under_the_chip_while_it_loads() {
    let out = run_setup_program(
        &HTML,
        FEED,
        FEED_PRELUDE,
        r"(async () => {
    const card = { kind: 'deleted', chat: { ref: 'fakeRefOtherChat0001' }, message_id: 1 }
    // The feed of every chat is loaded; the chat menu narrows it.
    changesFeed.value = [card]
    changesNextBefore.value = '2026-01-01T00:00:00'
    openChangesFeedForChat('menu')
    await settle()
    // Closed and opened again for the same chat, its cards stay while it reloads.
    changesFeed.value = [card]
    closeChangesFeed(false)
    openChangesFeedForChat('menu')
    await settle()
    // The chip's cross widens it back to every chat.
    widenChangesFeed()
    await settle()
    // Narrowed again, closed, then the sidebar button opens every chat.
    openChangesFeedForChat('info')
    await settle()
    changesFeed.value = [card]
    closeChangesFeed(false)
    openChangesFeed({ type: 'click' })
    await settle()
    console.log(JSON.stringify(FEED_AT_FETCH))
})();",
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| [row.get("cards").unwrap(), row.get("next").unwrap()])
                .collect::<Vec<_>>()
        ),
        json!([[0, null], [1, null], [0, null], [0, null], [0, null]])
    );
}

#[test]
fn closing_the_chat_s_feed_puts_focus_back_on_the_button_that_opened_it() {
    let out = run_setup_program(
        &HTML,
        FEED,
        FEED_PRELUDE,
        r"(async () => {
    mainMenuButton.value = fakeButton('main menu')
    chatMenuButton.value = fakeButton('chat menu')
    infoPanelToggleBtn.value = fakeButton('info button')
    document.activeElement = fakeButton('trigger', false)
    openChangesFeedForChat('menu')
    await settle()
    CALLS.splice(0)
    closeChangesFeed()
    await settle()
    console.log(JSON.stringify(CALLS.filter(c => c.startsWith('focus:'))))
})();",
    );
    assert_eq!(out, json!(["focus:chat menu"]));
    let out = run_setup_program(
        &HTML,
        FEED,
        FEED_PRELUDE,
        r"(async () => {
    mainMenuButton.value = fakeButton('main menu')
    chatMenuButton.value = fakeButton('chat menu')
    infoPanelToggleBtn.value = fakeButton('info button')
    document.activeElement = fakeButton('trigger', false)
    openChangesFeedForChat('info')
    await settle()
    CALLS.splice(0)
    closeChangesFeed()
    await settle()
    console.log(JSON.stringify(CALLS.filter(c => c.startsWith('focus:'))))
})();",
    );
    assert_eq!(out, json!(["focus:info button"]));
    let out = run_setup_program(
        &HTML,
        FEED,
        FEED_PRELUDE,
        r"(async () => {
    mainMenuButton.value = fakeButton('main menu')
    chatMenuButton.value = fakeButton('chat menu')
    infoPanelToggleBtn.value = fakeButton('info button')
    document.activeElement = fakeButton('trigger', true)
    openChangesFeedForChat('menu')
    await settle()
    CALLS.splice(0)
    closeChangesFeed()
    await settle()
    console.log(JSON.stringify(CALLS.filter(c => c.startsWith('focus:'))))
})();",
    );
    assert_eq!(out, json!(["focus:trigger"]));
}

#[test]
fn it_is_unticked_until_the_reader_asks() {
    let out = run_setup_helpers(
        &HTML,
        FILTERS,
        "{ kinds: changesKinds.value, active: changesFilterActive.value, labels: changeKindOptions.value.map(k => k.label) }",
        &[PRELUDE, "Object.assign(STORE, {})\n"].concat(),
    );
    assert_eq!(
        out["kinds"],
        json!({"deleted":true,"edited":true,"transcript":true,"reaction":false})
    );
    assert_eq!(out["active"], false);
    assert_eq!(
        out["labels"],
        json!(["Deleted", "Edited", "Transcripts", "Reactions taken back"])
    );
}

#[test]
fn a_saved_choice_is_kept_and_an_older_save_leaves_it_off() {
    let load = |expression: &str, kinds: Value| {
        let store = dumps(&json!({"changesKinds":dumps(&kinds)}));
        let prelude = format!("{PRELUDE}Object.assign(STORE, {store})\n");
        run_setup_helpers(&HTML, FILTERS, expression, &prelude)
    };
    let saved = json!({"deleted":true,"edited":false,"transcript":true,"reaction":true});
    let out = load(
        "[changesKinds.value, changesFilterActive.value]",
        saved.clone(),
    );
    assert_eq!(out[0], saved);
    assert_eq!(out[1], true);

    let out = load(
        "changesKinds.value",
        json!({"deleted":true,"edited":true,"transcript":false}),
    );
    assert_eq!(
        out,
        json!({"deleted":true,"edited":true,"transcript":false,"reaction":false})
    );
}

#[test]
fn ticking_it_asks_the_server_for_them_and_remembers() {
    let out = run_setup_program(
        &HTML,
        FILTERS,
        &[PRELUDE, "Object.assign(STORE, {})\n"].concat(),
        r"(async () => {
    openChangesFeed({ type: 'click' })
    await settle()
    toggleChangeKind('reaction')
    await settle()
    toggleChangeKind('deleted')
    await settle()
    console.log(JSON.stringify({ urls: URLS.map(params), saved: JSON.parse(STORE.changesKinds) }))
})();",
    );
    assert!(
        !out["urls"][0]
            .as_object()
            .unwrap()
            .contains_key("reactions")
    );
    assert_eq!(out["urls"][1]["reactions"], "true");
    assert_eq!(out["urls"].as_array().unwrap().len(), 2);
    assert_eq!(out["saved"]["reaction"], true);
}

#[test]
fn the_chip_says_how_many_went_and_of_how_many() {
    let out = run_setup_helpers(
        &HTML,
        FILTERS,
        "[changeReactionText({ count: 2, countBefore: 7 }), changeReactionText({ count: 1, countBefore: 1 })]",
        &[PRELUDE, "Object.assign(STORE, {})\n"].concat(),
    );
    assert_eq!(out, json!(["2 of 7", "1"]));
}

#[test]
fn a_chats_feed_opens_on_all_time_whatever_the_feed_remembers() {
    let out = run_setup_program(
        &HTML,
        FILTERS,
        &[
            PRELUDE,
            "Object.assign(STORE, {\"changesPeriod\": \"1\"})\n",
        ]
        .concat(),
        r"(async () => {
    openChangesFeedForChat('menu')
    await settle()
    console.log(JSON.stringify({ since: changesSince.value, url: params(URLS[0]) }))
})();",
    );
    assert_eq!(out["since"], "");
    assert!(!out["url"].as_object().unwrap().contains_key("since"));
    assert_eq!(out["url"]["chat_ref"], "fakeRefGroupA0000001");
}

#[test]
fn a_period_picked_in_a_chats_feed_is_not_remembered() {
    let out = run_setup_program(
        &HTML,
        FILTERS,
        &[
            PRELUDE,
            "Object.assign(STORE, {\"changesPeriod\": \"1\"})\n",
        ]
        .concat(),
        r"(async () => {
    openChangesFeedForChat('menu')
    await settle()
    setChangesPeriod('30')
    await settle()
    const inChat = { since: changesSince.value, stored: STORE.changesPeriod ?? null, hasSince: sinceOf(URLS[1]) !== null }
    widenChangesFeed()
    await settle()
    const widened = { since: changesSince.value, stored: STORE.changesPeriod ?? null }
    // Opened again for the chat: All time again, not the 30 days picked before.
    openChangesFeedForChat('menu')
    await settle()
    console.log(JSON.stringify({ inChat, widened, reopened: changesSince.value }))
})();",
    );
    assert_eq!(
        out["inChat"],
        json!({"since":"30","stored":"1","hasSince":true})
    );
    assert_eq!(out["widened"], json!({"since":"1","stored":"1"}));
    assert_eq!(out["reopened"], "");
}

#[test]
fn the_feed_of_every_chat_still_remembers_its_period() {
    let out = run_setup_program(
        &HTML,
        FILTERS,
        &[
            PRELUDE,
            "Object.assign(STORE, {\"changesPeriod\": \"1\"})\n",
        ]
        .concat(),
        r"(async () => {
    openChangesFeed({ type: 'click' })
    await settle()
    const opened = changesSince.value
    setChangesPeriod('30')
    await settle()
    openChangesFeedForChat('menu')
    await settle()
    widenChangesFeed()
    await settle()
    console.log(JSON.stringify({ opened, stored: STORE.changesPeriod, back: changesSince.value }))
})();",
    );
    assert_eq!(out, json!({"opened":"1","stored":"30","back":"30"}));
}

#[test]
fn the_chat_menu_entry_sits_under_edited_messages() {
    let menu = cut(
        &HTML,
        r#"<div v-if="chatMenuOpen" role="group" :aria-label="t('More actions')""#,
        "toggleExpandAllTranscripts",
    );
    assert!(menu.contains("{{ t('What changed in this chat') }}"));
    before(menu, "openEditedOnly", "openChangesFeedForChat('menu')");
    before(menu, "openChangesFeedForChat('menu')", "exportChat()");
}

#[test]
fn the_chat_menu_button_is_where_focus_returns() {
    before(
        &HTML,
        r#"<button ref="chatMenuButton" type="button" @click="chatMenuOpen = !chatMenuOpen""#,
        "openChangesFeedForChat('menu')",
    );
}

#[test]
fn the_info_panel_row_opens_the_feed_and_the_counts_keep_their_modes() {
    let section = cut(&HTML, r#"<h4 id="info-archive-title""#, "</section>");
    assert!(section.contains(r#"@click="openChangesFeedForChat('info')""#));
    assert!(section.contains(r#"@click="openDeletedOnlyFromInfo""#));
    assert!(section.contains(r#"@click="openEditedOnlyFromInfo""#));
}

#[test]
fn the_feed_shows_the_chat_as_a_chip_that_widens_it() {
    let bar = cut(
        &HTML,
        r#"<div v-if="changesChat" class="deleted-filter-bar""#,
        "</div>",
    );
    assert!(bar.contains(r#"@click="widenChangesFeed""#));
    assert!(bar.contains(r#"aria-pressed="true""#));
    assert!(bar.contains("{{ changesChat.title }}"));
    assert!(
        HTML.contains("t('Nothing changed in this chat {period}', { period: t(period.words) })")
    );
}
