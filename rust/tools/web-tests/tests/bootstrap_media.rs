// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn gif_observer_watcher_is_shallow_and_ordered() {
    assert!(!re(r"deep\s*:\s*true").is_match(&HTML));
    let watcher = re(concat!(
        r"watch\(\[sortedMessages, mediaRevision\], \(\) => \{\s*nextTick\(\(\) => \{\s*",
        r"if \(!gifObserver\) setupGifObserver\(\)\s*",
        r"document\.querySelectorAll\('\.gif-video'\)\.forEach\(video => \{\s*",
        r"gifObserver\.observe\(video\)"
    ))
    .find(&HTML)
    .unwrap()
    .start();
    for source in ["const sortedMessages", "const mediaRevision"] {
        assert!(HTML.find(source).unwrap() < watcher);
    }
}

#[test]
fn in_place_media_merge_bumps_the_gif_watchers_revision() {
    let out = run_setup_program(
        &HTML,
        &["const upsertMessages = (incomingMessages, { updateExisting = true } = {}) =>"],
        r"
const messages = { value: [] }
const mediaRevision = { value: 0 }
const messageWindowIsContiguous = { value: true }
const appendKeepsWindowContiguous = () => true
const messageIdKey = (msg) => (msg && msg.id != null ? String(msg.id) : null)
",
        r"
(() => {
    messages.value = [{ id: 1, text: 'clip', media: null, reactions: [] }]
    const after = []

    upsertMessages([{ id: 1, text: 'clip', media: { type: 'animation', url: '/m/1' }, reactions: [] }])
    after.push(mediaRevision.value)   // media arrived -> 1

    upsertMessages([{ id: 1, text: 'clip edited', media: { type: 'animation', url: '/m/1' }, reactions: [] }])
    after.push(mediaRevision.value)   // structurally identical media -> still 1

    upsertMessages([{ id: 2, text: 'new row', media: null, reactions: [] }])
    after.push(mediaRevision.value)   // new row, no merge -> still 1

    upsertMessages([{ id: 1, text: 'clip edited', media: { type: 'animation', url: '/m/1?v=2' }, reactions: [] }])
    after.push(mediaRevision.value)   // media really changed -> 2

    console.log(JSON.stringify(after))
})();
",
    );
    assert_eq!(out, json!([1, 1, 1, 2]));
}

#[test]
fn parse_telegram_link_recognizes_both_forms_and_rejects_noise() {
    let out = run_setup_program(
        &HTML,
        &["const parseTelegramLink = "],
        "",
        r"
(() => {
    const results = [
        parseTelegramLink('https://t.me/c/1234567890/42'),
        parseTelegramLink('t.me/c/1234567890/42?single'),
        parseTelegramLink('https://t.me/durov/100'),
        parseTelegramLink('t.me/Some_Channel/7#comment'),
        parseTelegramLink('hello world'),
        parseTelegramLink('t.me/c/notanumber/42'),
        parseTelegramLink(''),
        parseTelegramLink(null),
    ]
    console.log(JSON.stringify(results))
})();
",
    );
    assert_eq!(
        out,
        json!([
            {"markedId": -1001234567890_i64, "username": null, "messageId": 42},
            {"markedId": -1001234567890_i64, "username": null, "messageId": 42},
            {"markedId": null, "username": "durov", "messageId": 100},
            {"markedId": null, "username": "Some_Channel", "messageId": 7},
            null,
            null,
            null,
            null
        ])
    );
}
