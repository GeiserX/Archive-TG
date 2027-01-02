// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn changes_badge_reports_failure_and_recovers() {
    run_node(
        &[
            r"
const assert = require('node:assert/strict')
const ref = value => ({ value })
const changesKinds = ref({ reaction: false })
const currentUsername = ref('Test User')
const localStorage = { getItem: () => null }
let fetch = async () => ({ ok: false, status: 500 })
",
            cut(&HTML, "const changesSeenKey =", "const markChangesSeen ="),
            r"
;(async () => {
    await checkNewChanges()
    assert.equal(typeof changesBadgeError !== 'undefined' && changesBadgeError.value,
                 'Could not load the changes.', 'HTTP 500 must show a badge error')
    fetch = async () => ({ ok: true, json: async () => ({
        changes: [{ kind: 'edited', message_id: 123456789, date: '2026-01-01' }]
    }) })
    await checkNewChanges()
    assert.equal(changesBadgeError.value, '')
    assert.equal(changesUnseenCount.value, 1)
})().catch(error => { console.error(error); process.exitCode = 1 })
",
        ]
        .concat(),
        None,
    );
    assert!(HTML.contains(r#"v-if="changesBadgeError""#));
}

#[test]
fn reading_the_feed_supersedes_pending_badge_requests() {
    run_node(
        &[
            r"
const assert = require('node:assert/strict')
const ref = value => ({ value })
const changesKinds = ref({ reaction: false })
const currentUsername = ref('Test User')
const moment = { utc: date => ({ date, isAfter: other => date > other.date }) }
const changesFeed = ref([{ date: '2026-01-02' }])
const localStorage = { getItem: () => null, setItem: () => {} }
let finish
const fetch = () => new Promise(resolve => { finish = resolve })
",
            cut(&HTML, "const changesSeenKey =", "const changesTitle ="),
            r"
;(async () => {
    for (const ok of [false, true]) {
        const pending = checkNewChanges()
        markChangesSeen()
        finish({ ok, status: ok ? 200 : 500, json: async () => ({
            changes: [{ kind: 'edited', message_id: 123456789, date: '2026-01-01' }]
        }) })
        await pending
        assert.equal(changesBadgeError.value, '', 'stale badge failure resurfaced')
        assert.equal(changesUnseenCount.value, 0, 'stale badge success resurfaced')
        assert.equal(changesUnseen.value, false)
        assert.equal(changesLatestDate.value, '2026-01-02')
    }
    const current = checkNewChanges()
    finish({ ok: false, status: 500 })
    await current
    assert.equal(changesBadgeError.value, 'Could not load the changes.')
})().catch(error => { console.error(error); process.exitCode = 1 })
",
        ]
        .concat(),
        None,
    );
}
