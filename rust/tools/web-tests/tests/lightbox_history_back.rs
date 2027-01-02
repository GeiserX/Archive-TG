// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const PRELUDE: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const watched = [];
const watch = (source, cb) => watched.push({ source, cb });
const historyCalls = { pushes: 0, backs: 0, states: [] };
// A session history like Chromium's: one list of entries and the one the page
// is on. history.back() is asynchronous, and its target is fixed when it is
// called: a pushState before the popstate arrives does not move it.
const entries = [{ state: null, url: 'http://localhost/' }];
let entryIndex = 0;
const pendingBacks = [];
let leftApp = false;
let popstateHandler = null;
const window = {
    history: {
        get state() { return entries[entryIndex].state; },
        pushState(state, title, url) {
            const next = url ? new URL(url, location.href).href : location.href;
            entries.splice(entryIndex + 1);
            entries.push({ state, url: next });
            entryIndex += 1;
            historyCalls.pushes += 1;
            historyCalls.states.push(state);
        },
        replaceState(state, title, url) {
            const next = url ? new URL(url, location.href).href : location.href;
            entries[entryIndex] = { state, url: next };
        },
        back() {
            historyCalls.backs += 1;
            pendingBacks.push(entryIndex - 1);
        },
    },
    addEventListener(type, fn) {
        if (type === 'popstate') popstateHandler = fn;
    },
};
const location = { get href() { return entries[entryIndex].url; } };
const history = window.history;
const goTo = (target) => {
    if (target < 0) { leftApp = true; return; }
    if (target >= entries.length) return;
    entryIndex = target;
    popstateHandler({ state: entries[entryIndex].state });
};
// The popstate events of the page's own history.back() calls arrive.
const deliverHistory = () => {
    while (pendingBacks.length) goTo(pendingBacks.shift());
};
// The reader presses Back (or Forward) once the page is idle.
const pressBack = () => { deliverHistory(); goTo(entryIndex - 1); deliverHistory(); };
const pressForward = () => { deliverHistory(); goTo(entryIndex + 1); deliverHistory(); };
const confirmState = ref(null);
const settleConfirm = (v) => { confirmState.value = null; };
const lightboxOpen = ref(false);
const messageMenu = ref(null);
const closeMessageMenu = () => { messageMenu.value = null; };
const showDatePickerModal = ref(false);
const showExportModal = ref(false);
const showAdminPanel = ref(false);
const draftsOpen = ref(false);
const backFromDrafts = () => { draftsOpen.value = false; };
const versionsMessage = ref(null);
const senderInfoMessage = ref(null);
const showMediaGallery = ref(false);
const showInfoPanel = ref(false);
const chatSearchOpen = ref(false);
const messageSearchQuery = ref('');
const deletedOnly = ref(false);
const editedOnly = ref(false);
const chatMenuOpen = ref(false);
const changesFilterOpen = ref(false);
const selectedChat = ref(null);
const selectedPaneTopic = ref(null);
const selectedMessage = ref(null);
const searchQuery = ref('');
const searchActive = computed(() => searchQuery.value.trim().length > 0);
const showPinnedOnly = ref(false);
const showChangesFeed = ref(false);
const mainMenuOpen = ref(false);
const mainMenuPage = ref('main');
const navStack = ref([{ type: 'chatList', filter: 'all' }]);
const currentNav = computed(() => navStack.value[navStack.value.length - 1]);
const closeLightbox = () => { lightboxOpen.value = false; };
const closeDatePicker = () => { showDatePickerModal.value = false; };
const closeVersionsPanel = () => { versionsMessage.value = null; };
const closeSenderInfo = () => { senderInfoMessage.value = null; };
const closePinnedView = () => { showPinnedOnly.value = false; };
const closeInfoPanel = () => { showInfoPanel.value = false; };
const closeChangesFeed = () => { showChangesFeed.value = false; };
const closeMainMenu = () => { mainMenuOpen.value = false; };
const openMainMenuPage = (page) => { mainMenuPage.value = page; };
const closeChatSearch = async () => {
    chatSearchOpen.value = false;
    messageSearchQuery.value = '';
    deletedOnly.value = false;
    editedOnly.value = false;
};
const CLEAR_SEARCH_CALLS = [];
const clearSearch = (options = {}) => { CLEAR_SEARCH_CALLS.push(options); searchQuery.value = ''; };
const stopMessageRefresh = () => {};
const closeChat = () => { selectedChat.value = null; };
const navigateBack = () => {
    if (navStack.value.length > 1) navStack.value.pop();
};
const navigateBackToChats = () => {
    navStack.value = [navStack.value[0]];
};
const runAppWatch = () => {
    const watcher = watched[0];
    watcher.cb(watcher.source.value);
};
"#;

const GUARD_START: &str = "                // ---- App Back / browser history";

const GUARD_END: &str = "                return {";

fn guard_script(body: &str, history: &str) -> String {
    [
        PRELUDE,
        &search_predicates(&HTML),
        history,
        cut(&HTML, GUARD_START, GUARD_END),
        body,
        r"
const fail = (error) => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
};
Promise.resolve().then(async () => {
    // body runs above; nothing to await unless a test needs it
}).catch(fail);
",
    ]
    .join("\n")
}

#[test]
fn lightbox_video_plays_inline_on_a_phone() {
    assert!(
        cut(&HTML, "<!-- Video -->", "<!-- Media Info -->")
            .contains("controls autoplay playsinline")
    );
    assert!(!HTML.contains("webkit-playsinline"));
}

#[test]
fn one_guard_covers_a_chat_gallery_and_lightbox_in_order() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
runAppWatch();
assert.equal(historyCalls.pushes, 1, 'opening a chat should arm exactly one guard');

showMediaGallery.value = true;
runAppWatch();
assert.equal(historyCalls.pushes, 1, 'a gallery must reuse the open guard');

lightboxOpen.value = true;
runAppWatch();
assert.equal(historyCalls.pushes, 1, 'a lightbox must reuse the open guard');

pressBack();  // Back: lightbox
assert.equal(lightboxOpen.value, false);
assert.equal(historyCalls.pushes, 2, 'the guard is re-armed while the chat remains');
assert.equal(showMediaGallery.value, true);

pressBack();  // Back: gallery
assert.equal(showMediaGallery.value, false);
assert.equal(historyCalls.pushes, 3);

pressBack();  // Back: chat
assert.equal(selectedChat.value, null);
assert.equal(historyCalls.pushes, 3, 'the last view must not re-arm a guard');

pressBack();  // Back at root: no app view to close, so it leaves
assert.equal(leftApp, true);
assert.equal(historyCalls.pushes, 3);
assert.equal(historyCalls.backs, 0);
",
            "",
        ),
        None,
    );
}

#[test]
fn in_app_close_keeps_the_guard_until_the_last_view_closes() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
runAppWatch();
showMediaGallery.value = true;
runAppWatch();
assert.equal(historyCalls.pushes, 1);

// Closing the gallery while the chat remains must not pop the guard.
showMediaGallery.value = false;
runAppWatch();
assert.equal(historyCalls.backs, 0);
assert.equal(appGuardActive, true);

// Closing the last view drops the guard with one history.back().
selectedChat.value = null;
runAppWatch();
assert.equal(historyCalls.backs, 1);
assert.equal(appGuardActive, false);
assert.equal(appGuardClosing, true);

deliverHistory();  // the echo from our own history.back()
assert.equal(appGuardClosing, false);
assert.equal(historyCalls.backs, 1, 'the echo must not drop a second entry');
",
            "",
        ),
        None,
    );
}

#[test]
fn back_closes_a_root_modal_without_rearming() {
    run_node(
        &guard_script(
            r"
showAdminPanel.value = true;
runAppWatch();
assert.equal(historyCalls.pushes, 1);

pressBack();
assert.equal(showAdminPanel.value, false);
assert.equal(historyCalls.pushes, 1, 'nothing remained, so no new guard');
assert.equal(historyCalls.backs, 0);
",
            "",
        ),
        None,
    );
}

#[test]
fn back_order_is_lightbox_gallery_info_chat() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
showInfoPanel.value = true;
showMediaGallery.value = true;
lightboxOpen.value = true;
runAppWatch();
assert.equal(historyCalls.pushes, 1);

pressBack();  // lightbox
assert.equal(lightboxOpen.value, false);
pressBack();  // gallery
assert.equal(showMediaGallery.value, false);
pressBack();  // info panel
assert.equal(showInfoPanel.value, false);
pressBack();  // chat
assert.equal(selectedChat.value, null);
assert.equal(historyCalls.pushes, 4);
",
            "",
        ),
        None,
    );
}

#[test]
fn search_and_pinned_views_are_backable() {
    run_node(
        &guard_script(
            r"
searchQuery.value = 'holiday';
runAppWatch();
assert.equal(historyCalls.pushes, 1);
pressBack();
assert.equal(searchQuery.value, '', 'Back must clear the chat-list search');
assert.equal(historyCalls.pushes, 1, 'root has no guard to re-arm');

selectedChat.value = { ref: 'c1' };
showPinnedOnly.value = true;
runAppWatch();
assert.equal(historyCalls.pushes, 2);
pressBack();
assert.equal(showPinnedOnly.value, false);
assert.equal(historyCalls.pushes, 3, 'the chat is still open');
pressBack();
assert.equal(selectedChat.value, null);
assert.equal(historyCalls.pushes, 3);
",
            "",
        ),
        None,
    );
}

#[test]
fn chat_header_back_closes_the_gallery_before_the_chat() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
showMediaGallery.value = true;
runAppWatch();
assert.equal(historyCalls.pushes, 1);

closeChatFromHeader();
assert.equal(showMediaGallery.value, false);
assert.equal(selectedChat.value, null);
runAppWatch();
assert.equal(historyCalls.backs, 1, 'the last view closed, so the guard is dropped');
",
            "",
        ),
        None,
    );
}

#[test]
fn every_view_in_the_back_table_arms_the_guard_and_back_closes_it() {
    run_node(
        &guard_script(
            r"
const chat = () => { selectedChat.value = { ref: 'c1' }; };
const OPENERS = [
    ['confirm', () => { confirmState.value = { action: 'Delete' }; }],
    ['lightbox', () => { lightboxOpen.value = true; }],
    ['message menu', () => { chat(); messageMenu.value = { msg: { id: 1 } }; }],
    ['main menu', () => { mainMenuOpen.value = true; }],
    ['chat menu', () => { chat(); chatMenuOpen.value = true; }],
    ['what changed filter', () => { showChangesFeed.value = true; changesFilterOpen.value = true; }],
    ['date picker', () => { chat(); showDatePickerModal.value = true; }],
    ['export', () => { chat(); showExportModal.value = true; }],
    ['drafts', () => { draftsOpen.value = true; }],
    ['admin panel', () => { showAdminPanel.value = true; }],
    ['edit history', () => { chat(); versionsMessage.value = { id: 1 }; }],
    ['sender info', () => { chat(); senderInfoMessage.value = { id: 1 }; }],
    ['gallery', () => { chat(); showMediaGallery.value = true; }],
    ['info panel', () => { chat(); showInfoPanel.value = true; }],
    ['chat search', () => { chat(); chatSearchOpen.value = true; }],
    ['pinned view', () => { chat(); showPinnedOnly.value = true; }],
    ['what changed', () => { showChangesFeed.value = true; }],
    ['topic', () => { chat(); navStack.value = [navStack.value[0], { type: 'topics' }, { type: 'chat', topicId: 7 }]; }],
    ['chat', () => { chat(); }],
    ['topic list', () => { navStack.value = [navStack.value[0], { type: 'topics' }]; }],
    ['chat-list search', () => { searchQuery.value = 'holiday'; }],
    ['archived chats', () => { navStack.value = [navStack.value[0], { type: 'chatList', filter: 'archived' }]; }],
];
assert.equal(OPENERS.length, appBackViews.length, 'every table entry needs an opener here');
const reset = () => {
    confirmState.value = null; lightboxOpen.value = false; mainMenuOpen.value = false;
    chatMenuOpen.value = false; changesFilterOpen.value = false;
    deletedOnly.value = false; editedOnly.value = false;
    mainMenuPage.value = 'main'; showDatePickerModal.value = false; showExportModal.value = false;
    showAdminPanel.value = false; draftsOpen.value = false; versionsMessage.value = null;
    senderInfoMessage.value = null; showMediaGallery.value = false; showInfoPanel.value = false;
    chatSearchOpen.value = false; messageSearchQuery.value = ''; searchQuery.value = '';
    showPinnedOnly.value = false; showChangesFeed.value = false; selectedChat.value = null;
    navStack.value = [{ type: 'chatList', filter: 'all' }];
};
reset();
assert.equal(hasAppBack.value, false, 'nothing is open at the root');
assert.equal(handleAppBack(), false);
OPENERS.forEach(([name, open], index) => {
    reset();
    open();
    assert.equal(hasAppBack.value, true, `${name} must arm the guard`);
    assert.equal(topAppBackView(), appBackViews[index], `${name} must be entry ${index}`);
    assert.equal(handleAppBack(), true, `${name}: Back closes something`);
    assert.notEqual(topAppBackView(), appBackViews[index], `${name} must close on Back`);
});
",
            "",
        ),
        None,
    );
}

#[test]
fn a_view_that_opens_while_the_guard_drops_gets_a_new_guard() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
runAppWatch();
selectedChat.value = null;
runAppWatch();
assert.equal(historyCalls.backs, 1, 'closing the last view drops the guard');
selectedChat.value = { ref: 'c2' };
runAppWatch();
deliverHistory();
assert.equal(window.history.state && window.history.state.tgAppGuard, true, 'the open chat needs a guard entry');
assert.equal(appGuardActive, true);

pressBack();
assert.equal(selectedChat.value, null, 'Back closes the chat');
assert.equal(leftApp, false, 'Back must not leave the archive while a chat is open');
",
            "",
        ),
        None,
    );
}

#[test]
fn a_reload_on_a_guard_entry_steps_off_it() {
    run_node(
        &guard_script(
            r"
deliverHistory();
assert.ok(!(window.history.state && window.history.state.tgAppGuard), 'the page steps off the old guard entry');
assert.equal(appGuardActive, false);

selectedChat.value = { ref: 'c1' };
runAppWatch();
pressBack();
assert.equal(selectedChat.value, null);
assert.equal(leftApp, false);
pressBack();
assert.equal(leftApp, true, 'with nothing open, Back leaves the archive at once');
",
            "entries.push({ state: { tgAppGuard: true } });\nentryIndex = 1;",
        ),
        None,
    );
}

#[test]
fn forward_onto_a_guard_entry_steps_off_it() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
runAppWatch();
pressBack();
assert.equal(selectedChat.value, null);
assert.equal(leftApp, false);

pressForward();  // back onto the guard entry, with no view open
assert.ok(!(window.history.state && window.history.state.tgAppGuard), 'the page steps off a guard entry no view owns');
pressBack();
assert.equal(leftApp, true, 'Back leaves the archive at once');
",
            "",
        ),
        None,
    );
}

#[test]
fn back_from_a_search_hit_returns_to_the_results() {
    run_node(
        &guard_script(
            r"
searchQuery.value = 'holiday';
runAppWatch();
selectedChat.value = { ref: 'c1' };
runAppWatch();
assert.equal(historyCalls.pushes, 1);

pressBack();
assert.equal(selectedChat.value, null, 'the first Back closes the chat');
assert.equal(searchQuery.value, 'holiday', 'the results stay for the reader');
assert.equal(leftApp, false);

pressBack();
assert.equal(searchQuery.value, '', 'the next Back clears the search');
assert.deepEqual(CLEAR_SEARCH_CALLS, [{ keepFocus: false }], 'clearing must not focus the field');

pressBack();
assert.equal(leftApp, true);
",
            "",
        ),
        None,
    );
}

#[test]
fn back_from_a_topic_shows_the_topic_list_then_the_chat_list() {
    run_node(
        &guard_script(
            r"
const forum = { ref: 'f1', is_forum: true };
navStack.value.push({ type: 'topics', chatRef: 'f1' });
runAppWatch();
navStack.value.push({ type: 'chat', chatRef: 'f1', topicId: 7 });
selectedChat.value = forum;
runAppWatch();
// A second topic picked from the list pushes its own entry.
navStack.value.push({ type: 'chat', chatRef: 'f1', topicId: 9 });
assert.equal(historyCalls.pushes, 1);

pressBack();
assert.equal(selectedChat.value, null, 'the topic pane closes, so the topic list shows');
assert.equal(currentNav.value.type, 'topics', 'the topic list stays');
assert.equal(leftApp, false);

pressBack();
assert.equal(navStack.value.length, 1, 'the next Back shows the chat list');
assert.equal(leftApp, false);

pressBack();
assert.equal(leftApp, true);
",
            "",
        ),
        None,
    );
}

#[test]
fn the_header_arrow_in_a_topic_shows_the_topic_list() {
    run_node(
        &guard_script(
            r"
navStack.value.push({ type: 'topics', chatRef: 'f1' });
navStack.value.push({ type: 'chat', chatRef: 'f1', topicId: 7 });
selectedChat.value = { ref: 'f1', is_forum: true };
showMediaGallery.value = true;
runAppWatch();

closeChatFromHeader();
assert.equal(showMediaGallery.value, false);
assert.equal(selectedChat.value, null);
assert.equal(currentNav.value.type, 'topics');
runAppWatch();
assert.equal(historyCalls.backs, 0, 'the topic list still holds the guard');
",
            "",
        ),
        None,
    );
}

#[test]
fn back_clears_a_folded_chat_filter_before_the_chat() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
deletedOnly.value = true;
runAppWatch();
pressBack();
assert.equal(deletedOnly.value, false);
assert.ok(selectedChat.value, 'the chat stays open');
pressBack();
assert.equal(selectedChat.value, null);
",
            "",
        ),
        None,
    );
}

#[test]
fn a_topic_list_hidden_behind_a_chat_closes_after_the_chat() {
    run_node(
        &guard_script(
            r"
selectedChat.value = { ref: 'c1' };
navStack.value = [navStack.value[0], { type: 'topics', chatRef: 'f1' }];
runAppWatch();

pressBack();
assert.equal(selectedChat.value, null, 'Back closes the chat on screen');
assert.equal(currentNav.value.type, 'topics', 'the topic list shows under it');

pressBack();
assert.equal(currentNav.value.type, 'chatList');
assert.equal(leftApp, false);
pressBack();
assert.equal(leftApp, true);
",
            "",
        ),
        None,
    );
}

#[test]
fn closing_a_chat_closes_its_panels_and_stops_its_refresh() {
    run_node(
        &[
            r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const CALLS = [];
const noteViewPick = () => CALLS.push('noteViewPick');
const saveCurrentChatPosition = () => CALLS.push(['save', selectedChat.value.ref, selectedPaneTopic.value.id]);
const selectedChat = ref({ ref: 'c1' });
const selectedPaneTopic = ref({ id: 7 });
const selectedMessage = ref({ id: 42 });
const showMediaGallery = ref(true);
const showInfoPanel = ref(true);
const showPinnedOnly = ref(true);
const chatSearchOpen = ref(true);
const messageSearchQuery = ref('');
const deletedOnly = ref(false);
const editedOnly = ref(false);
const closeInfoPanel = () => { CALLS.push('closeInfoPanel'); showInfoPanel.value = false; };
const closePinnedView = () => { CALLS.push('closePinnedView'); showPinnedOnly.value = false; };
// Closing the chat ends its search without running one.
const dropChatSearch = () => { CALLS.push('dropChatSearch'); chatSearchOpen.value = false; };
let messageSearchDebounceTimer = null;
const resetPendingMediaNotice = () => {};
const stopMessageRefresh = () => CALLS.push('stopMessageRefresh');
let chatVersion = 0;
const loading = ref(true);
"#,
            &search_predicates(&HTML),
            setup_slice(&HTML, "const closeChat = () =>"),
            r"
closeChat();
assert.equal(selectedChat.value, null);
assert.equal(selectedPaneTopic.value, null);
assert.equal(selectedMessage.value, null);
assert.equal(showMediaGallery.value, false);
assert.equal(showInfoPanel.value, false);
assert.equal(showPinnedOnly.value, false);
assert.equal(chatSearchOpen.value, false);
assert.deepEqual(CALLS, [['save', 'c1', 7], 'noteViewPick', 'closeInfoPanel', 'closePinnedView', 'dropChatSearch', 'stopMessageRefresh']);
assert.equal(chatVersion, 1, 'the loads of the closed chat discard themselves');
assert.equal(loading.value, false);
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn the_more_actions_menu_closes_when_a_phone_width_hides_it() {
    run_node(
        &[
            r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const QUERIES = {};
const window = {
    matchMedia: (query) => ({ addEventListener: (type, fn) => { QUERIES[query] = fn; } }),
};
"#,
            setup_slice(&HTML, "const chatMenuOpen = ref(false)"),
            r"
const narrow = QUERIES['(max-width: 639px)'];
assert.ok(narrow, 'the menu follows the width that hides its button');
chatMenuOpen.value = true;
narrow({ matches: false });  // wider again: nothing to close
assert.equal(chatMenuOpen.value, true);
narrow({ matches: true });
assert.equal(chatMenuOpen.value, false);
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn closing_a_chat_clears_a_folded_chat_filter() {
    run_node(
        &[
            r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const CALLS = [];
const noteViewPick = () => {};
const saveCurrentChatPosition = () => {};
const selectedChat = ref({ ref: 'c1' });
const selectedPaneTopic = ref(null);
const selectedMessage = ref(null);
const showMediaGallery = ref(false);
const showInfoPanel = ref(false);
const showPinnedOnly = ref(false);
const chatSearchOpen = ref(false);
const deletedOnly = ref(true);
const messageSearchQuery = ref('');
const editedOnly = ref(false);
const closeInfoPanel = () => {};
const closePinnedView = () => {};
const dropChatSearch = () => { CALLS.push('dropChatSearch'); deletedOnly.value = false; };
let messageSearchDebounceTimer = null;
const resetPendingMediaNotice = () => {};
const stopMessageRefresh = () => {};
let chatVersion = 0;
const loading = ref(false);
"#,
            &search_predicates(&HTML),
            setup_slice(&HTML, "const closeChat = () =>"),
            r"
closeChat();
assert.deepEqual(CALLS, ['dropChatSearch']);
assert.equal(deletedOnly.value, false);
",
        ]
        .join("\n"),
        None,
    );
}
