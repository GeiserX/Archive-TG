// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn refresh(body: &str, scroll: bool) {
    let archived = format!(
        "{};",
        setup_slice(&HTML, "const showArchivedEntry = computed(")
    );
    let mut parts = vec![
        r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const nextTick = fn => Promise.resolve().then(fn);
const WATCHERS = [];
const watch = (source, callback) => { WATCHERS.push({ source, callback }); };
const console = { error: () => {}, log: () => {}, warn: () => {} };
const showToast = () => {};
const isAuthenticated = ref(true);
const chats = ref([]);
const chatsError = ref('');
const chatTotal = ref(0);
const chatOffset = ref(0);
const hasMoreChats = ref(false);
const loadingChats = ref(false);
const loadingMoreChats = ref(false);
const navStack = ref([{ type: 'chatList', filter: 'all' }]);
const currentNav = computed(() => navStack.value[navStack.value.length - 1]);
const searchQuery = ref('');
const searchActive = computed(() => searchQuery.value.trim().length > 0);
const archivedCount = ref(0);
let archivedCountSeq = 0;
const infiniteScrollSentinel = ref({ id: 'first sentinel' });
let infiniteScrollObserver = null;
const OBSERVERS = [];
class IntersectionObserver {
    constructor(callback) { this.callback = callback; this.targets = new Set(); OBSERVERS.push(this); }
    observe(element) { this.targets.add(element); }
    unobserve(element) { this.targets.delete(element); }
    disconnect() { this.targets.clear(); }
}
// Vue swaps the template ref when the sentinel's v-if rebuilds it.
const setSentinel = element => {
    const previous = infiniteScrollSentinel.value;
    infiniteScrollSentinel.value = element;
    for (const { source, callback } of WATCHERS) {
        if (source === infiniteScrollSentinel) callback(element, previous);
    }
};
// Test-controlled server. The count answers later than the list, as it may;
// a test can set the next answer's delay, or null for an answer that never comes.
let MAIN = [];
let ARCHIVED = [];
let FOLDER = [];
let MORE = false;
let COUNT_DELAY = 5;
let LIST_DELAY = 0;
let COUNT_WAIT = null;
let LIST_WAIT = null;
const hold = () => {
    let enter, release;
    const entered = new Promise(resolve => { enter = resolve; });
    const done = new Promise(resolve => { release = resolve; });
    return { entered, release, wait: async () => { enter(); await done; } };
};
const inflight = new Set();
const track = promise => {
    const wrapped = promise.finally(() => inflight.delete(wrapped));
    inflight.add(wrapped);
    return wrapped;
};
const requests = [];
const later = (ms, value) => ms === null ? new Promise(() => {}) : new Promise(resolve => setTimeout(() => resolve(value), ms));
const fetch = async url => {
    requests.push(url);
    if (url === '/api/archived/count') {
        const count = ARCHIVED.length;
        const answer = { ok: true, status: 200, json: async () => ({ count }) };
        if (COUNT_WAIT) {
            const wait = COUNT_WAIT; COUNT_WAIT = null;
            return track(wait().then(() => answer));
        }
        const p = later(COUNT_DELAY, answer);
        return COUNT_DELAY === null ? p : track(p);
    }
    const rows = (url.includes('folder_id=') ? FOLDER : url.includes('archived=true') ? ARCHIVED : MAIN).slice();
    const answer = { ok: true, status: 200, json: async () => ({ chats: rows, total: rows.length, has_more: MORE }) };
    if (LIST_WAIT) {
        const wait = LIST_WAIT; LIST_WAIT = null;
        return track(wait().then(() => answer));
    }
    // A fresh array per answer: loadChats keeps the first page and pushes later ones into it.
    const p = later(LIST_DELAY, answer);
    return LIST_DELAY === null ? p : track(p);
};
const settle = async () => {
    while (inflight.size) {
        await Promise.all([...inflight]);
        await new Promise(resolve => setTimeout(resolve, 0));
    }
    await new Promise(resolve => setTimeout(resolve, 0));
};
const countRequests = () => requests.filter(url => url === '/api/archived/count').length;
const pageRequests = offset => requests.filter(url => url.startsWith('/api/chats?') && url.includes(`offset=${offset}&`)).length;
const fail = error => { process.stderr.write(`${error.stack}\n`); process.exitCode = 1; };
"#,
        extract_const_arrow_function(&HTML, "loadArchivedCount", true),
        extract_const_arrow_function(&HTML, "loadChats", true),
        extract_const_arrow_function(&HTML, "loadMoreChats", false),
        extract_const_arrow_function(&HTML, "folderTab", false),
        &archived,
    ];
    let observer;
    if scroll {
        observer = format!(
            "{};",
            cut(
                &HTML,
                "const setupInfiniteScroll = () =>",
                "// v6.2.0: Navigation functions"
            )
        );
        parts.push(&observer);
    }
    let drive = format!(
        "let __finished = false; process.on('beforeExit', () => {{ if (!__finished) {{ process.stderr.write('test did not finish\\n'); process.exit(1); }} }});\n(async () => {{\n{body}\n__finished = true;\n}})().catch(fail);"
    );
    parts.push(&drive);
    run_node(&parts.join("\n"), None);
}

#[test]
fn an_all_chats_reload_refreshes_the_archived_count_both_ways() {
    refresh(
        r#"
    MAIN = [{ ref: 'Test Chat 1' }]; ARCHIVED = [];
    await loadChats(); await settle();
    assert.equal(archivedCount.value, 0);
    assert.equal(showArchivedEntry.value, false);

    // The last main chat gets archived: the next All Chats reload shows the
    // row beside the empty list, not "No chats yet".
    MAIN = []; ARCHIVED = [{ ref: 'Test Chat 1' }];
    await loadChats(); await settle();
    assert.equal(archivedCount.value, 1, 'count must go up from 0 with the list');
    assert.equal(showArchivedEntry.value, true);

    // Everything is unarchived: the row must go, not lead to an empty list.
    MAIN = [{ ref: 'Test Chat 1' }]; ARCHIVED = [];
    await loadChats(); await settle();
    assert.equal(archivedCount.value, 0, 'count must go back down to 0');
    assert.equal(showArchivedEntry.value, false);
"#,
        false,
    );
}

#[test]
fn the_archived_view_keeps_its_header_count_true() {
    refresh(
        r#"
    // The page loaded with two archived chats; both get unarchived, then the
    // viewer opens Archived Chats: the header must not say "2 chats" above
    // "No archived chats".
    archivedCount.value = 2; ARCHIVED = [];
    navStack.value.push({ type: 'chatList', filter: 'archived' });
    const before = countRequests();
    await loadChats();
    assert.equal(archivedCount.value, 0, 'the archived list total is the count');
    assert.equal(countRequests(), before, 'the archived list already carries the count');
"#,
        false,
    );
}

#[test]
fn a_late_count_answer_cannot_overwrite_a_newer_one() {
    refresh(
        r"
    ARCHIVED = [{ ref: 'Test Chat 1' }];
    await loadChats(); await settle();
    assert.equal(archivedCount.value, 1);

    // Two All Chats reloads overlap and everything is unarchived between
    // them; the older count answer arrives last.
    const staleCount = hold();
    COUNT_WAIT = staleCount.wait;
    const olderReload = loadChats();
    await staleCount.entered;
    ARCHIVED = [];
    const newerCount = hold();
    COUNT_WAIT = newerCount.wait;
    await loadChats();
    await newerCount.entered;
    newerCount.release();
    staleCount.release();
    await olderReload;
    await settle();
    assert.equal(archivedCount.value, 0, 'the older count answer must not win');

    // The same with the archived list's total: Archived Chats opens (slow),
    // the viewer goes back, a chat is archived meanwhile, and the stale total lands last.
    const staleList = hold();
    LIST_WAIT = staleList.wait;
    navStack.value.push({ type: 'chatList', filter: 'archived' });
    const olderArchived = loadChats();
    await staleList.entered;
    navStack.value.pop();
    ARCHIVED = [{ ref: 'Test Chat 1' }];
    const freshCount = hold();
    COUNT_WAIT = freshCount.wait;
    await loadChats();
    await freshCount.entered;
    freshCount.release();
    await new Promise(resolve => setTimeout(resolve, 0));
    assert.equal(archivedCount.value, 1, 'the newer count must land first');
    staleList.release();
    await olderArchived;
    await settle();
    assert.equal(archivedCount.value, 1, 'the stale archived total must not win');
",
        false,
    );
}

#[test]
fn a_hanging_count_does_not_hold_the_chat_list() {
    refresh(
        r"
    // fetch has no timeout: a count that never answers must not keep the
    // list on its spinner.
    MAIN = [{ ref: 'Test Chat 1' }]; COUNT_DELAY = null;
    const painted = await Promise.race([loadChats().then(() => true), later(100, false)]);
    assert.ok(painted, 'loadChats must not wait for the count');
    assert.equal(loadingChats.value, false);
    assert.deepEqual(chats.value, [{ ref: 'Test Chat 1' }]);
",
        false,
    );
}

#[test]
fn pages_and_folders_do_not_refetch_the_count() {
    refresh(
        r"
    MAIN = Array.from({ length: 50 }, (_, i) => ({ ref: `Test Chat ${i}` })); MORE = true;
    await loadChats(); await settle();
    assert.equal(countRequests(), 1);

    await loadChats(true); await settle();
    assert.equal(countRequests(), 1, 'a next page is not a reload');

    navStack.value.push({ type: 'chatList', filter: { folderId: 7 } });
    await loadChats(); await settle();
    assert.equal(countRequests(), 1, 'a folder view has no Archived Chats row');
",
        false,
    );
}

#[test]
fn a_folder_tab_uses_opaque_ref_with_legacy_fallback() {
    refresh(
        r"
    navStack.value.push({ type: 'chatList', filter: { folderRef: 'folder-a', folderId: 2 } });
    await loadChats(); await settle();
    navStack.value.push({ type: 'chatList', filter: { folderId: 2, folderAccountId: null } });
    await loadChats(); await settle();
    const lists = requests.filter(url => url.startsWith('/api/chats?'));
    assert.ok(lists[0].includes('&folder=folder-a') && !lists[0].includes('folder_id='), lists[0]);
    assert.ok(lists[1].includes('&folder_id=2') && !lists[1].includes('folder_account_id'), lists[1]);
    assert.notEqual(folderTab({ ref: 'folder-a' }), folderTab({ ref: 'folder-b' }), 'the two tabs need distinct keys');
    assert.equal(folderTab({ ref: 'folder-a' }), folderTab({ ref: 'folder-a' }));
    assert.equal(folderTab({ id: 2 }), folderTab({ id: 2, account_id: 1 }));
",
        false,
    );
}

#[test]
fn a_search_of_only_spaces_still_loads_the_next_page() {
    refresh(
        r"
    MAIN = Array.from({ length: 50 }, (_, i) => ({ ref: `Test Chat ${i}` })); MORE = true;
    await loadChats();
    setupInfiniteScroll(); await settle();
    const observer = OBSERVERS[OBSERVERS.length - 1];

    // A real query hides the main list: no next page from either entry.
    searchQuery.value = 'x';
    loadMoreChats(); observer.callback([{ isIntersecting: true }]); await settle();
    assert.equal(pageRequests(50), 0, 'a real search must not page the main list');

    // Spaces only is not a search: the main list shows, so it must page.
    searchQuery.value = '   ';
    observer.callback([{ isIntersecting: true }]); await settle();
    assert.equal(pageRequests(50), 1, 'the observer must load the next page');
    loadMoreChats(); await settle();
    assert.equal(pageRequests(100), 1, 'loadMoreChats must load the next page');
",
        true,
    );
}

#[test]
fn the_observer_follows_a_rebuilt_sentinel() {
    refresh(
        r"
    // A sentinel swap before the observer exists must not throw.
    setSentinel({ id: 'early sentinel' });
    MAIN = Array.from({ length: 50 }, (_, i) => ({ ref: `Test Chat ${i}` })); MORE = true;
    await loadChats();
    setupInfiniteScroll(); await settle();
    const observer = OBSERVERS[OBSERVERS.length - 1];
    assert.ok(observer.targets.has(infiniteScrollSentinel.value));

    // A reload or a search removes the sentinel and builds a new element.
    const old = infiniteScrollSentinel.value;
    setSentinel(null);
    const rebuilt = { id: 'rebuilt sentinel' };
    setSentinel(rebuilt);
    assert.ok(observer.targets.has(rebuilt), 'the observer must watch the rebuilt sentinel');
    assert.ok(!observer.targets.has(old), 'the removed sentinel is no longer watched');
",
        true,
    );
}

#[test]
fn the_sentinel_and_the_notification_prompt_follow_the_trimmed_search() {
    let sentinel = one(
        r#"<div v-if="([^"]*)"\s+ref="infiniteScrollSentinel""#,
        &HTML,
    );
    let prompt = one(
        r#"<div v-if="([^"]*)"\s+class="chat-row notify-prompt"#,
        &HTML,
    );
    let script = [
        "const out = [];\nfor (const q of ",
        &dumps(&json!(["", "   ", "x"])),
        r") {
  const searchQuery = q; const searchActive = q.trim().length > 0;
  const hasMoreChats = true; const notificationPromptVisible = true; const currentNav = { filter: 'all' };
  out.push([Boolean(",
        &sentinel,
        "), Boolean(",
        &prompt,
        r")]);
}
require('node:assert/strict').deepEqual(out, [[true, true], [true, true], [false, false]]);
",
    ]
    .concat();
    run_node(&script, None);
}
