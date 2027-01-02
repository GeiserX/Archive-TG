// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn no_video_element_fetches_its_file_when_drawn() {
    let code = without_comments(&re("(?s)<!--.*?-->").replace_all(&HTML, ""));
    let tags = matches(r"(<video\b[^>]*>)", &code);
    for tag in tags {
        assert!(
            tag.contains("data-src") || tag.contains("lightboxMedia"),
            "{tag}"
        );
    }
    assert!(!HTML.contains(r#"<source :src="getMediaUrl"#));
}

#[test]
fn chat_video_draws_a_lazy_still() {
    let branch = excerpt(
        &HTML,
        r#"<div v-else-if="msg.media?.type === 'video'">"#,
        3500,
    );
    assert!(branch.contains(r#"<img v-if="!videoStillFailed(msg)""#));
    assert!(branch.contains(r#":src="videoStillUrl(msg)""#));
    assert!(branch.contains(r#"loading="lazy""#));
    assert!(branch.contains(r#"@error="failVideoStill(msg)""#));
    assert!(branch.contains(r#"d="M8 5v14l11-7z""#));
}

#[test]
fn album_video_draws_a_lazy_still_and_a_tile_without_one() {
    let branch = excerpt(
        &HTML,
        "<!-- A video is its still (videoStillUrl), never a <video>. -->",
        800,
    );
    assert!(branch.contains(r#":src="videoStillUrl(albumMsg)""#));
    assert!(branch.contains(r#"loading="lazy""#));
    assert!(branch.contains(r#"@error="failVideoStill(albumMsg)""#));
    assert!(branch.contains(r#"<div v-else-if="albumMsg.media?.type === 'video'" class="w-full h-full bg-tg-n700"></div>"#));
}

#[test]
fn info_panel_video_draws_a_small_still() {
    let branch = excerpt(&HTML, r#"<img v-else-if="isVideoMedia(mediaMsg)"#, 400);
    assert!(branch.contains(r#":src="videoStillUrl(mediaMsg)""#));
    assert!(branch.contains(r#"@error="failVideoStill(mediaMsg)""#));
}

fn still(program: &str) {
    let block = cut(
        &HTML,
        "                const failedVideoStills = ref(new Set())\n",
        "                const noteNaturalSize = (msg, width, height) => {\n",
    );
    run_node(
        &[
            r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const getMediaUrl = msg => msg.media?.url || '';
const requests = [];
let status = 206;
let fail = false;
let cancelled = 0;
const fetch = async (url, init) => {
    requests.push([url, init?.headers?.Range]);
    if (fail) throw new TypeError('NetworkError');
    return { status, body: { cancel: async () => { cancelled++ } } };
};
"#,
            block,
            "\n(async () => {\n",
            program,
            "\n})().catch(e => { console.error(e); process.exit(1) });",
        ]
        .concat(),
        None,
    );
}

cases!(
    still,
    still_url_takes_the_thumbnail_lane(concat!(
        r"
        const msg = { media: { url: '/media/r1/5_video?v=2' } };
        assert.equal(videoStillUrl(msg), '/media/thumb/320/r1/5_video?v=2');
",
        "        "
    )),
    failed_still_keeps_the_play_mark_when_the_file_is_there(concat!(
        r"
        const msg = { media: { url: '/media/r1/5_video' } };
        assert.equal(videoStillFailed(msg), false);
        await failVideoStill(msg);
        assert.equal(videoStillFailed(msg), true);
        // One byte of the file, and the response is let go at once.
        assert.deepEqual(requests, [['/media/r1/5_video', 'bytes=0-0']]);
        assert.equal(cancelled, 1);
        assert.equal(msg.mediaLoadFailed, undefined);
        // A second error (the info panel's still) asks nothing more.
        await failVideoStill(msg);
        assert.equal(requests.length, 1);
",
        "        "
    )),
    failed_still_of_a_gone_file_takes_the_missing_placeholder(concat!(
        r"
        status = 404;
        const msg = { media: { url: '/media/r1/6_video' } };
        await failVideoStill(msg);
        assert.equal(msg.mediaLoadFailed, true);
",
        "        "
    )),
    failed_still_offline_stays_a_play_mark(concat!(
        r"
        fail = true;
        const msg = { media: { url: '/media/r1/7_video' } };
        await failVideoStill(msg);
        assert.equal(videoStillFailed(msg), true);
        assert.equal(msg.mediaLoadFailed, undefined);
",
        "        "
    )),
    still_failures_are_kept_per_file(concat!(
        r"
        const a = { media: { url: '/media/r1/8_video' } };
        const b = { media: { url: '/media/r1/9_video' } };
        await failVideoStill(a);
        assert.equal(videoStillFailed(a), true);
        assert.equal(videoStillFailed(b), false);
",
        "        "
    )),
);
