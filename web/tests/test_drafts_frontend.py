"""The owner's unsent drafts (LISTEN_DRAFTS): the menu row, the bar in a chat and the dialog.

A draft is a text its author never sent, so the page asks for drafts and shows
them for the owner alone. The shipped markup is rendered here with the shipped
functions; only ``fetch``, the clipboard and the confirmation are stand-ins.
"""

import json

import pytest
from page import INDEX_HTML
from test_frontend_audit_fixes import with_i18n_stubs
from test_linked_message_frontend import _VUE_RUNTIME
from test_sidebar_status_frontend import _run_node_output

HTML = INDEX_HTML.read_text(encoding="utf-8")


def _element(opening: str, tag: str) -> str:
    """One element of the template with everything inside it."""
    start = HTML.index(opening)
    assert HTML.count(opening) == 1, opening
    depth, at = 0, start
    while True:
        close = HTML.index(f"</{tag}>", at)
        depth += HTML.count(f"<{tag} ", at, close) + HTML.count(f"<{tag}>", at, close) - 1
        at = close + len(tag) + 3
        if depth == 0:
            return HTML[start:at]


MENU_ROW = _element("""<button v-if="userRole === 'master' && drafts.length\"""", "button")
BAR = _element('<div v-if="chatDrafts.length', "div")
DIALOG = _element('<div v-if="draftsOpen', "div")
_START = HTML.index("                const drafts = ref([])\n")
SCRIPT = HTML[_START : HTML.index("                // Admin settings takes focus when it opens", _START)]
_TOPIC = HTML.index("                const activeTopicId = () => {\n")
TOPIC = HTML[_TOPIC : HTML.index("\n                }\n", _TOPIC)] + "\n}\n"

PRELUDE = (
    """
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
"""
    + TOPIC
    + SCRIPT
    + """
const root = mount("""
    + json.dumps(f"<div>{MENU_ROW}{BAR}{DIALOG}</div>")
    + """, () => ({
    t, plural, userRole, drafts, draftsError, draftsOpen, draftsListed, draftView, draftVersionsError,
    draftEntries, draftKey, draftStatus, draftSizeLine, draftMetaLine, chatDrafts, copiedDraft, loadDrafts, openDrafts,
    closeDrafts, backFromDrafts, openDraftVersions, openDraftChat, copyDraft, discardDraft, formatAgo, formatDateTitle,
    showPinnedOnly, chatSearchPanelOn, closeMainMenu, cycleTabWithin,
}))
const text = (n) => (typeof n.text === 'string' && n.tag !== '#comment' ? n.text : '') + n.children.map(text).join('')
const shown = () => text(root).replace(/\\s+/g, ' ').trim()
const all = (part) => walk(root).filter(n => String(n.props.class || '').split(' ').includes(part))
const press = async (label, at = 0) => {
    const found = walk(root).filter(n => n.tag === 'button' && (text(n).trim() === label || n.props['aria-label'] === label))
    assert.ok(found[at], `no button ${label} in: ${shown()}`)
    found[at].props.onClick({})
    await settle()
}
"""
)


def _run(body: str) -> None:
    program = (
        PRELUDE
        + ";(async () => {\n"
        + body
        + "\nconsole.log('FINISHED')\n})().catch((e) => { console.error(e); process.exit(1) })\n"
    )
    assert "FINISHED" in _run_node_output(_VUE_RUNTIME + with_i18n_stubs(program))


@pytest.mark.parametrize("role", ["", "viewer", "token"])
def test_only_the_owner_asks_for_drafts_and_sees_them(role: str) -> None:
    _run(
        f"""
        ROWS.push(draft())
        userRole.value = {json.dumps(role)}
        selectedChat.value = {{ ref: 'one' }}
        await settle()
        await loadDrafts()
        assert.deepEqual(REQUESTS, [], 'nobody else asks')
        // Even rows and an open dialog left from an earlier sign-in stay hidden.
        drafts.value = [draft()]
        draftsOpen.value = true
        await settle()
        assert.equal(shown(), '')
        """
    )


def test_the_owner_loses_the_drafts_with_the_session() -> None:
    _run(
        """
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
        """
    )


def test_no_drafts_leave_the_page_as_it_was() -> None:
    _run(
        """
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
        """
    )


def test_the_menu_row_counts_the_drafts_and_the_bar_is_of_the_open_chat() -> None:
    _run(
        """
        ROWS.push(
            draft({ status: 'cleared', version_count: 3 }),
            draft({ chat_id: 8, chat_ref: 'two', latest_text: 'elsewhere' }),
            draft({ account_id: 2, chat_id: 7, chat_ref: 'three', latest_text: 'other account' }))
        userRole.value = 'master'
        await settle()
        assert.equal(shown(), 'Drafts3', 'no bar without a chat')
        selectedChat.value = { ref: 'one' }
        await settle()
        const bar = () => text(all('draft-bar')[0]).replace(/\\s+/g, ' ').trim()
        assert.equal(bar(), 'Lost draft · 11 characters · 3 versions Updated ago(T9) VersionsCopyDiscard'.replace('versions Updated', 'versionsUpdated').replace(') V', ')V'))
        selectedChat.value = { ref: 'two' }
        await settle()
        assert.ok(bar().startsWith('Saved draft · 11 characters · 1 version'))
        selectedChat.value = { ref: 'four' }
        await settle()
        assert.equal(all('draft-bar').length, 0)
        """
    )


def test_a_topic_shows_its_own_draft() -> None:
    _run(
        """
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
        """
    )


def test_the_dialog_lists_every_draft_with_its_state() -> None:
    _run(
        """
        multiAccount.value = true
        ROWS.push(draft({ latest_text: '<img src=x onerror=alert(1)>' }),
            draft({ chat_id: 8, chat_ref: null, chat_name: '8', status: 'cleared', expires_at: 'T20' }))
        userRole.value = 'master'
        await settle()
        openDrafts()
        await settle()
        const rows = all('draft-row').map(row => text(row).replace(/\\s+/g, ' ').trim())
        assert.equal(rows[0], 'Test ChatActiveaccount 1 · 11 characters · 1 version · ago(T9)<img src=x onerror=alert(1)>Open chatVersionsCopyDiscard')
        // The archive has no row for the second chat, so there is nothing to open.
        assert.equal(rows[1], '8Clearedaccount 1 · 11 characters · 1 version · ago(T9) · Kept until at(T20)a long textVersionsCopyDiscard')
        // The text stays text: the page never makes HTML of it.
        assert.equal(walk(root).filter(n => n.tag === 'img' || n.props.innerHTML != null).length, 0)
        await press('Open chat')
        assert.deepEqual(OPENED, [['one', null]])
        assert.equal(draftsOpen.value, false)
        """
    )


def test_the_versions_run_newest_first_with_their_tags() -> None:
    _run(
        """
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
        """
    )


def test_a_new_reply_target_with_the_same_text_is_the_latest() -> None:
    _run(
        """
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
        """
    )


def test_opening_the_menu_finds_the_first_draft_of_another_chat() -> None:
    _run(
        """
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
        """
    )


@pytest.mark.parametrize("clipboard", ["true", "false"])
def test_copy_takes_the_whole_text_and_says_so(clipboard: str) -> None:
    """A plain-http page has no clipboard API; the older command copies there."""
    _run(
        f"""
        CLIPBOARD = {clipboard}
        const long = 'word '.repeat(1000)
        ROWS.push(draft({{ latest_text: long }}))
        userRole.value = 'master'
        selectedChat.value = {{ ref: 'one' }}
        await settle()
        await press('Copy')
        assert.deepEqual(COPIED, [long])
        assert.deepEqual(TOASTS, ['Draft copied'])
        assert.ok(shown().includes('Copied'), 'the button confirms it')
        clearTimeout(copiedDraftTimer)
        """
    )


def test_discard_asks_first_and_then_deletes_that_draft_alone() -> None:
    _run(
        """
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
        """
    )


@pytest.mark.parametrize("listed", ["true", "false"])
@pytest.mark.parametrize(
    "other",
    ["account_id: 2", "chat_id: 8, chat_ref: 'two'", "top_msg_id: 5", "saved_peer_id: -3"],
)
def test_a_late_discard_leaves_another_open_draft(other: str, listed: str) -> None:
    """The owner goes on to another draft before the archive answers."""
    _run(
        f"""
        const listed = {listed}
        ROWS.push(draft(), draft({{ {other}, latest_text: 'another text' }}))
        userRole.value = 'master'
        selectedChat.value = {{ ref: 'one' }}
        await settle()
        openDrafts()
        await settle()
        await press('Versions', listed ? walk(root).filter(n => n.tag === 'button' && text(n).trim() === 'Versions').length - 2 : 0)
        let release
        DELETING = new Promise(done => {{ release = done }})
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
        """
    )


def test_a_live_signal_reads_the_drafts_again() -> None:
    """The frame has no text, so the page asks; several frames are one request."""
    start = HTML.index("case 'draft_update':")
    assert "draftsChanged()" in HTML[start : HTML.index("break", start)]
    _run(
        """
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
        """
    )


@pytest.mark.parametrize("listed", ["true", "false"])
def test_a_draft_that_disappears_leaves_the_versions(listed: str) -> None:
    """It was sent, discarded or deleted. The page then holds its text no longer."""
    _run(
        f"""
        const listed = {listed}
        VERSIONS = [version(1, 'a long text', 'initial')]
        ROWS.push(draft(), draft({{ chat_id: 8, chat_ref: 'two', latest_text: 'elsewhere' }}))
        userRole.value = 'master'
        selectedChat.value = {{ ref: 'one' }}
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
        """
    )


def test_a_late_answer_does_not_bring_a_gone_draft_back() -> None:
    _run(
        """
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
        """
    )
