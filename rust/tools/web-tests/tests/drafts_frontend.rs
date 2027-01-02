// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn element(opening: &str, tag: &str) -> &'static str {
    assert_eq!(HTML.matches(opening).count(), 1, "{opening}");
    let start = HTML.find(opening).unwrap();
    let mut at = start;
    let mut depth = 0usize;
    let close = format!("</{tag}>");
    loop {
        let end = at + HTML[at..].find(&close).unwrap();
        let body = &HTML[at..end];
        depth +=
            body.matches(&format!("<{tag} ")).count() + body.matches(&format!("<{tag}>")).count();
        depth = depth.checked_sub(1).unwrap();
        at = end + close.len();
        if depth == 0 {
            return &HTML[start..at];
        }
    }
}

fn run(body: &str) {
    let menu = element(
        r#"<button v-if="userRole === 'master' && drafts.length""#,
        "button",
    );
    let bar = element(r#"<div v-if="chatDrafts.length"#, "div");
    let dialog = element(r#"<div v-if="draftsOpen"#, "div");
    let topic = cut(
        &HTML,
        "                const activeTopicId = () => {\n",
        "\n                }\n",
    );
    let script = cut(
        &HTML,
        "                const drafts = ref([])\n",
        "                // Admin settings takes focus when it opens",
    );
    let page = dumps(&json!(format!("<div>{menu}{bar}{dialog}</div>")));
    let program = [
        r"
const assert = require('node:assert/strict')
const { ref, computed, watch, nextTick } = Vue
globalThis.HTMLElement = class {}
const REQUESTS = [], TOASTS = [], OPENED = [], CONFIRMS = [], COPIED = []
let CONFIRM = true, STATUS = 200, CLIPBOARD = true, HELD = null, DELETING = null
const ROWS = []
let VERSIONS = []
globalThis.document = {
    activeElement: null,
    body: { appendChild: () => {} },
    createElement: () => ({ style: {}, select() { COPIED.push(this.value) }, remove() {} }),
    execCommand: () => true,
}
const navigator = { clipboard: { writeText: async (text) => { if (!CLIPBOARD) throw new Error('no'); COPIED.push(text) } } }
const keyOf = (d) => [d.account_id, d.chat_id, d.top_msg_id, d.saved_peer_id].map(String).join(':')
const fetch = async (url, options = {}) => {
    REQUESTS.push(`${options.method || 'GET'} ${url}`)
    const at = new URL(url, 'http://viewer.invalid')
    const get = (name) => at.searchParams.get(name)
    const slot = ['account_id', 'chat_id', 'top_msg_id', 'saved_peer_id'].map(get).join(':')
    const row = ROWS.findIndex(d => keyOf(d) === slot)
    if (STATUS === 200 && options.method === 'DELETE') ROWS.splice(row, 1)
    const body = at.pathname === '/api/drafts' ? { drafts: ROWS.map(d => ({ ...d })) } : { draft: { ...ROWS[row] }, versions: VERSIONS }
    if (HELD && at.pathname === '/api/drafts/versions') await HELD
    if (options.method === 'DELETE') await DELETING
    return { ok: STATUS === 200, status: STATUS, json: async () => body }
}
const isAuthenticated = ref(true)
const adminSessionEnded = (res) => { if (res.status !== 401) return false; isAuthenticated.value = false; return true }
const userRole = ref('')
const selectedChat = ref(null)
const selectedPaneTopic = ref(null)
const multiAccount = ref(false)
const accountLabel = (id) => `account ${id}`
const mainMenuButton = ref(null)
const mainMenuOpen = ref(false)
const showPinnedOnly = ref(false)
const chatSearchPanelOn = () => false
const closeMainMenu = () => {}
const cycleTabWithin = () => {}
const formatAgo = (time) => `ago(${time})`
const formatDateTitle = (time) => `at(${time})`
const showToast = (text) => { TOASTS.push(text) }
const askConfirm = async (question) => { CONFIRMS.push(question); return CONFIRM }
const openNotificationTarget = async (ref, message) => { OPENED.push([ref, message]) }
const draft = (changes = {}) => ({
    account_id: 1, chat_id: 7, chat_ref: 'one', chat_name: 'Test Chat', top_msg_id: 0, saved_peer_id: 0,
    status: 'active', latest_text: 'a long text', char_count: 11, version_count: 1,
    updated_at: 'T9', cleared_at: null, expires_at: null, reply_to_json: null, ...changes,
})
const version = (id, text, reason, changes = {}) =>
    ({ id, text, reason, char_count: text.length, captured_at: `T${id}`, reply_to_json: null, ...changes })
const settle = async () => { for (let i = 0; i < 20; i++) await nextTick() }
",
        topic,
        "\n}\n",
        script,
        "\nconst root = mount(",
        &page,
        r", () => ({
    t, plural, userRole, drafts, draftsError, draftsOpen, draftsListed, draftView, draftVersionsError,
    draftEntries, draftKey, draftStatus, draftSizeLine, draftMetaLine, chatDrafts, copiedDraft, loadDrafts, openDrafts,
    closeDrafts, backFromDrafts, openDraftVersions, openDraftChat, copyDraft, discardDraft, formatAgo, formatDateTitle,
    showPinnedOnly, chatSearchPanelOn, closeMainMenu, cycleTabWithin,
}))
const text = (n) => (typeof n.text === 'string' && n.tag !== '#comment' ? n.text : '') + n.children.map(text).join('')
const shown = () => text(root).replace(/\s+/g, ' ').trim()
const all = (part) => walk(root).filter(n => String(n.props.class || '').split(' ').includes(part))
const press = async (label, at = 0) => {
    const found = walk(root).filter(n => n.tag === 'button' && (text(n).trim() === label || n.props['aria-label'] === label))
    assert.ok(found[at], `no button ${label} in: ${shown()}`)
    found[at].props.onClick({})
    await settle()
}
",
        ";(async () => {\n",
        body,
        r"
console.log('FINISHED')
})().catch((e) => { console.error(e); process.exit(1) })
",
    ]
    .concat();
    let script = [VUE_RUNTIME.as_str(), &with_i18n_stubs(&program)].concat();
    assert!(run_node_output(&script).contains("FINISHED"));
}

fn only_the_owner_asks_for_drafts_and_sees_them(role: &str) {
    run(&concat!(
        r"
        ROWS.push(draft())
        userRole.value = __JSON_DUMPS_ROLE__
        selectedChat.value = { ref: 'one' }
        await settle()
        await loadDrafts()
        assert.deepEqual(REQUESTS, [], 'nobody else asks')
        // Even rows and an open dialog left from an earlier sign-in stay hidden.
        drafts.value = [draft()]
        draftsOpen.value = true
        await settle()
        assert.equal(shown(), '')
",
        "        "
    )
    .replace("__JSON_DUMPS_ROLE__", &dumps(&json!(role))));
}

cases!(
    only_the_owner_asks_for_drafts_and_sees_them,
    signed_out(""),
    viewer("viewer"),
    token("token")
);

#[test]
fn the_owner_loses_the_drafts_with_the_session() {
    run(concat!(
        r"
        ROWS.push(draft())
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        openDrafts()
        await settle()
        assert.ok(shown().includes('a long text'))
        userRole.value = ''
        await settle()
        assert.equal(shown(), '')
        assert.deepEqual([drafts.value, draftsOpen.value, draftView.value], [[], false, null])
        // An answer that arrives after the sign-out is dropped.
        userRole.value = 'master'
        await nextTick()
        userRole.value = ''
        await settle()
        assert.deepEqual(drafts.value, [])
        // A 401 ends the session like everywhere else.
        STATUS = 401
        userRole.value = 'master'
        await settle()
        assert.equal(isAuthenticated.value, false)
",
        "        "
    ));
}

#[test]
fn no_drafts_leave_the_page_as_it_was() {
    run(concat!(
        r"
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        assert.deepEqual(REQUESTS, ['GET /api/drafts'])
        assert.equal(shown(), '')
        // Neither does an archive that cannot answer.
        STATUS = 503
        await loadDrafts()
        await settle()
        assert.equal(shown(), '')
",
        "        "
    ));
}

#[test]
fn the_menu_row_counts_the_drafts_and_the_bar_is_of_the_open_chat() {
    run(concat!(
        r"
        ROWS.push(
            draft({ status: 'cleared', version_count: 3 }),
            draft({ chat_id: 8, chat_ref: 'two', latest_text: 'elsewhere' }),
            draft({ account_id: 2, chat_id: 7, chat_ref: 'three', latest_text: 'other account' }))
        userRole.value = 'master'
        await settle()
        assert.equal(shown(), 'Drafts3', 'no bar without a chat')
        selectedChat.value = { ref: 'one' }
        await settle()
        const bar = () => text(all('draft-bar')[0]).replace(/\s+/g, ' ').trim()
        assert.equal(bar(), 'Lost draft · 11 characters · 3 versions Updated ago(T9) VersionsCopyDiscard'.replace('versions Updated', 'versionsUpdated').replace(') V', ')V'))
        selectedChat.value = { ref: 'two' }
        await settle()
        assert.ok(bar().startsWith('Saved draft · 11 characters · 1 version'))
        selectedChat.value = { ref: 'four' }
        await settle()
        assert.equal(all('draft-bar').length, 0)
",
        "        "
    ));
}

#[test]
fn a_topic_shows_its_own_draft() {
    run(concat!(
        r#"
        ROWS.push(draft({ top_msg_id: 5, latest_text: 'five' }), draft({ latest_text: 'general' }))
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        const texts = () => chatDrafts.value.map(d => d.latest_text)
        // "All messages" is a pane of its own, with the id 'all'.
        for (const [topic, expected] of [[5, ['five']], [1, ['general']], [6, []], ['all', ['five', 'general']]]) {
            selectedPaneTopic.value = { id: topic }
            await settle()
            assert.deepEqual(texts(), expected)
        }
        selectedPaneTopic.value = null
        assert.deepEqual(texts(), ['five', 'general'])
        await settle()
        await press('All drafts')
        assert.equal(all('draft-row').length, 2)
"#,
        "        "
    ));
}

#[test]
fn the_dialog_lists_every_draft_with_its_state() {
    run(concat!(
        r"
        multiAccount.value = true
        ROWS.push(draft({ latest_text: '<img src=x onerror=alert(1)>' }),
            draft({ chat_id: 8, chat_ref: null, chat_name: '8', status: 'cleared', expires_at: 'T20' }))
        userRole.value = 'master'
        await settle()
        openDrafts()
        await settle()
        const rows = all('draft-row').map(row => text(row).replace(/\s+/g, ' ').trim())
        assert.equal(rows[0], 'Test ChatActiveaccount 1 · 11 characters · 1 version · ago(T9)<img src=x onerror=alert(1)>Open chatVersionsCopyDiscard')
        // The archive has no row for the second chat, so there is nothing to open.
        assert.equal(rows[1], '8Clearedaccount 1 · 11 characters · 1 version · ago(T9) · Kept until at(T20)a long textVersionsCopyDiscard')
        // The text stays text: the page never makes HTML of it.
        assert.equal(walk(root).filter(n => n.tag === 'img' || n.props.innerHTML != null).length, 0)
        await press('Open chat')
        assert.deepEqual(OPENED, [['one', null]])
        assert.equal(draftsOpen.value, false)
",
        "        "
    ));
}

#[test]
fn the_versions_run_newest_first_with_their_tags() {
    run(concat!(
        r"
        VERSIONS = [version(4, 'short', 'checkpoint'), version(3, 'x'.repeat(20), 'before_shrink', { reply_to_json: { reply_to_msg_id: 12 } }),
            version(2, 'y'.repeat(20), 'growth'), version(1, 'x', 'initial')]
        ROWS.push(draft({ version_count: 4 }))
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        await press('Versions')
        assert.deepEqual(REQUESTS.at(-1), 'GET /api/drafts/versions?account_id=1&chat_id=7&top_msg_id=0&saved_peer_id=0')
        assert.deepEqual(draftEntries.value.map(e => [e.text.slice(0, 5), e.tags.join('+'), e.when]), [
            ['a lon', 'Latest', 'T9'], ['short', 'Checkpoint', 'T4'], ['xxxxx', 'Longest+Before shrink', 'T3'],
            ['yyyyy', 'Growth', 'T2'], ['x', 'First', 'T1'],
        ])
        assert.ok(shown().includes('Reply to message 12'))
        // The current text is not shown twice when it is the newest version.
        ROWS[0].latest_text = 'short'
        ROWS[0].status = 'cleared'
        VERSIONS[0].reason = 'cleared'
        await openDraftVersions(ROWS[0])
        assert.deepEqual(draftEntries.value.map(e => e.tags.join('+')), ['Latest+Cleared', 'Longest+Before shrink', 'Growth', 'First'])
        // Opened from the bar, Back leaves the dialog.
        await press('Back')
        assert.equal(draftsOpen.value, false)
        // Opened from the list, Back returns to the list.
        openDrafts()
        await settle()
        await press('Versions', 1)
        assert.ok(draftView.value)
        await press('Back')
        assert.deepEqual([draftsOpen.value, draftView.value], [true, null])
",
        "        "
    ));
}

#[test]
fn a_new_reply_target_with_the_same_text_is_the_latest() {
    run(concat!(
        r"
        VERSIONS = [version(1, 'a long text', 'initial', { reply_to_json: { reply_to_msg_id: 10 } })]
        ROWS.push(draft({ reply_to_json: { reply_to_msg_id: 20 } }))
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        await press('Versions')
        const entries = () => draftEntries.value.map(e => [e.replyTo, e.when, e.latest])
        assert.deepEqual(entries(), [[20, 'T9', true], [10, 'T1', false]])
        assert.ok(shown().includes('Reply to message 20'))
        // The same target is the same state, so it is shown once.
        ROWS[0].reply_to_json = { reply_to_msg_id: 10 }
        await openDraftVersions(ROWS[0])
        assert.deepEqual(entries(), [[10, 'T1', true]])
",
        "        "
    ));
}

#[test]
fn opening_the_menu_finds_the_first_draft_of_another_chat() {
    run(concat!(
        r"
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        // No live signal comes for a chat that is not open.
        ROWS.push(draft({ chat_id: 8, chat_ref: 'two' }))
        REQUESTS.length = 0
        mainMenuOpen.value = true
        await settle()
        assert.deepEqual(REQUESTS, ['GET /api/drafts'])
        assert.equal(shown(), 'Drafts1')
        mainMenuOpen.value = false
        await settle()
        assert.equal(REQUESTS.length, 1, 'closing it asks nothing')
        userRole.value = 'viewer'
        mainMenuOpen.value = true
        await settle()
        assert.equal(REQUESTS.length, 1, 'nobody else asks')
",
        "        "
    ));
}

#[test]
fn discard_asks_first_and_then_deletes_that_draft_alone() {
    run(concat!(
        r"
        ROWS.push(draft({ top_msg_id: 5, saved_peer_id: -3 }), draft({ status: 'cleared' }))
        userRole.value = 'master'
        await settle()
        openDrafts()
        await settle()
        CONFIRM = false
        await press('Discard')
        assert.equal(CONFIRMS.length, 1)
        assert.ok(CONFIRMS[0].body.includes('Telegram still holds this draft'))
        assert.ok(CONFIRMS[0].body.includes('While draft listening is on and running'), 'no promise without it')
        assert.ok(!REQUESTS.some(r => r.startsWith('DELETE')), 'Cancel deletes nothing')
        CONFIRM = true
        STATUS = 503
        await press('Discard')
        assert.deepEqual(TOASTS, ['Could not discard the draft'])
        assert.equal(drafts.value.length, 2, 'a refused request removes no row')
        STATUS = 200
        await press('Discard')
        assert.equal(REQUESTS.at(-1), 'DELETE /api/drafts?account_id=1&chat_id=7&top_msg_id=5&saved_peer_id=-3')
        assert.deepEqual(drafts.value.map(d => d.top_msg_id), [0])
        // Out of its versions, back to the list, which is then empty.
        await press('Versions')
        await press('Discard draft')
        assert.ok(CONFIRMS.at(-1).body.includes('cannot be undone'))
        assert.equal(draftView.value, null)
        assert.ok(shown().includes('The archive holds no drafts.'))
",
        "        "
    ));
}

#[test]
fn a_late_answer_does_not_bring_a_gone_draft_back() {
    run(concat!(
        r"
        VERSIONS = [version(1, 'a long text', 'initial')]
        ROWS.push(draft())
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        let release
        HELD = new Promise(done => { release = done })
        await press('Versions')
        assert.deepEqual(draftVersions.value, [], 'the answer is on its way')
        ROWS.length = 0
        await loadDrafts()
        release()
        await settle()
        assert.deepEqual([draftView.value, draftVersions.value, draftsOpen.value], [null, [], false])
        assert.equal(shown(), '')
",
        "        "
    ));
}

fn copy_takes_the_whole_text_and_says_so(clipboard: &str) {
    run(&concat!(
        r"
        CLIPBOARD = __CLIPBOARD__
        const long = 'word '.repeat(1000)
        ROWS.push(draft({ latest_text: long }))
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        await press('Copy')
        assert.deepEqual(COPIED, [long])
        assert.deepEqual(TOASTS, ['Draft copied'])
        assert.ok(shown().includes('Copied'), 'the button confirms it')
        clearTimeout(copiedDraftTimer)
",
        "        "
    )
    .replace("__CLIPBOARD__", clipboard));
}

cases!(
    copy_takes_the_whole_text_and_says_so,
    available("true"),
    unavailable("false")
);

fn a_late_discard_leaves_another_open_draft(other: &str, listed: &str) {
    run(&concat!(
        r"
        const listed = __LISTED__
        ROWS.push(draft(), draft({ __OTHER__, latest_text: 'another text' }))
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        openDrafts()
        await settle()
        await press('Versions', listed ? walk(root).filter(n => n.tag === 'button' && text(n).trim() === 'Versions').length - 2 : 0)
        let release
        DELETING = new Promise(done => { release = done })
        await press('Discard draft')
        assert.ok(REQUESTS.at(-1).startsWith('DELETE '))
        await press('Back')
        if (!listed) closeDrafts()
        const [second] = ROWS
        await openDraftVersions(second)
        await settle()
        assert.ok(shown().includes('another text'))
        release()
        await settle()
        assert.deepEqual(TOASTS, ['Draft discarded'])
        assert.deepEqual(drafts.value.map(d => d.latest_text), ['another text'])
        assert.ok(draftView.value, 'the other draft stays open')
        assert.equal(draftKey(draftView.value), draftKey(second))
        assert.equal(draftsOpen.value, true)
        assert.ok(shown().includes('another text'))
        // Its own discard still closes it.
        await press('Discard draft')
        assert.deepEqual([draftView.value, draftsOpen.value], [null, listed])
",
        "        "
    )
    .replace("__LISTED__", listed)
    .replace("__OTHER__", other));
}

cases!(
    a_late_discard_leaves_another_open_draft,
    account_listed("account_id: 2", "true"),
    account_unlisted("account_id: 2", "false"),
    chat_listed("chat_id: 8, chat_ref: 'two'", "true"),
    chat_unlisted("chat_id: 8, chat_ref: 'two'", "false"),
    topic_listed("top_msg_id: 5", "true"),
    topic_unlisted("top_msg_id: 5", "false"),
    saved_peer_listed("saved_peer_id: -3", "true"),
    saved_peer_unlisted("saved_peer_id: -3", "false")
);

#[test]
fn a_live_signal_reads_the_drafts_again() {
    assert!(cut(&HTML, "case 'draft_update':", "break").contains("draftsChanged()"));
    run(concat!(
        r"
        ROWS.push(draft())
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        await press('Versions')
        REQUESTS.length = 0
        ROWS[0].latest_text = 'a newer text'
        for (let i = 0; i < 3; i++) draftsChanged()
        await new Promise(done => setTimeout(done, 600))
        await settle()
        assert.deepEqual(REQUESTS, ['GET /api/drafts',
            'GET /api/drafts/versions?account_id=1&chat_id=7&top_msg_id=0&saved_peer_id=0'])
        assert.equal(draftEntries.value[0].text, 'a newer text')
",
        "        "
    ));
}

fn a_draft_that_disappears_leaves_the_versions(listed: &str) {
    run(&concat!(
        r"
        const listed = __LISTED__
        VERSIONS = [version(1, 'a long text', 'initial')]
        ROWS.push(draft(), draft({ chat_id: 8, chat_ref: 'two', latest_text: 'elsewhere' }))
        userRole.value = 'master'
        selectedChat.value = { ref: 'one' }
        await settle()
        if (listed) openDrafts()
        await settle()
        await press('Versions', listed ? 1 : 0)
        assert.equal(draftEntries.value[0].text, 'a long text')
        // Another draft disappears: this one stays open.
        const other = ROWS.pop()
        await loadDrafts()
        assert.ok(draftView.value)
        ROWS.splice(0, 1, other)
        REQUESTS.length = 0
        draftsChanged()
        await new Promise(done => setTimeout(done, 600))
        await settle()
        assert.deepEqual(REQUESTS, ['GET /api/drafts'], 'nobody asks for its versions')
        assert.deepEqual([draftView.value, draftVersions.value, draftsOpen.value], [null, [], listed])
        assert.ok(!shown().includes('a long text'))
",
        "        "
    )
    .replace("__LISTED__", listed));
}

cases!(
    a_draft_that_disappears_leaves_the_versions,
    listed("true"),
    unlisted("false")
);
