// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FAILED_STUBS: &str = r"
const ref = (value) => ({ value });
const t = (key) => key;
const mediaMissingWords = (msg) => msg.mediaLoadFailed && msg.media.file_path ? 'Missing from the archive disk' : 'Not downloaded yet';
";
fn run(body: &str, prelude: &str) {
    let found = [
        ("fileIsGone", false),
        ("flagFailedMedia", true),
        ("handleImageError", false),
        ("handleMediaError", false),
    ]
    .into_iter()
    .filter(|(name, _)| HTML.contains(&format!("const {name} = ")))
    .map(|(name, async_fn)| extract_const_arrow_function(&HTML, name, async_fn))
    .collect::<Vec<_>>();
    assert!(!found.is_empty());
    run_node(
        &[
            "\"use strict\";\n",
            prelude,
            r"
const assert = require('node:assert/strict');
const requests = [];
let answer = async () => ({ status: 206 });
globalThis.fetch = (url, init) => { requests.push([url, init?.headers?.Range]); return answer(url); };
const console = { error: () => {} };
const messages = { value: [] };
const getMediaUrl = (msg) => msg.media?.url || '';
const photo = (url, id = 1) => ({ id, media: { type: 'photo', file_path: 'a.jpg', url } });
const settle = () => new Promise((resolve) => setImmediate(resolve));
",
            "const goneFiles = new Map();\n",
            &found.join(";\n"),
            ";\n(async () => {\n",
            body,
            "\n})().catch((e) => { process.stderr.write(String(e.stack)); process.exit(1); });\n",
        ]
        .concat(),
        None,
    );
}
fn only_a_404_says_missing(handler: &str, answer: &str, missing: bool) {
    let body = concat!(
        r"
        answer = async () => ANSWER;
        const msg = photo('/media/r1/5_photo');
        assert.equal(requests.length, 0);
        HANDLER({ target: {} }, msg);
        await settle();
        assert.equal(!!msg.mediaLoadFailed, MISSING);
        assert.equal(!!msg.mediaPreviewFailed, FAILED);
        assert.deepEqual(requests, [['/media/r1/5_photo', 'bytes=0-0']]);
",
        "        "
    )
    .replace("ANSWER", answer)
    .replace("HANDLER", handler)
    .replace("MISSING", &missing.to_string())
    .replace("FAILED", &(!missing).to_string());
    run(&body, "");
}

cases!(
    only_a_404_says_missing,
    image_404("handleImageError", "({ status: 404 })", true),
    image_200("handleImageError", "({ status: 200 })", false),
    image_206("handleImageError", "({ status: 206 })", false),
    image_416("handleImageError", "({ status: 416 })", false),
    image_401("handleImageError", "({ status: 401 })", false),
    image_403("handleImageError", "({ status: 403 })", false),
    image_503("handleImageError", "({ status: 503 })", false),
    image_offline(
        "handleImageError",
        "{ throw new TypeError('offline') }",
        false
    ),
    media_404("handleMediaError", "({ status: 404 })", true),
    media_200("handleMediaError", "({ status: 200 })", false),
    media_206("handleMediaError", "({ status: 206 })", false),
    media_416("handleMediaError", "({ status: 416 })", false),
    media_401("handleMediaError", "({ status: 401 })", false),
    media_403("handleMediaError", "({ status: 403 })", false),
    media_503("handleMediaError", "({ status: 503 })", false),
    media_offline(
        "handleMediaError",
        "{ throw new TypeError('offline') }",
        false
    )
);

#[test]
fn a_file_is_asked_for_once_after_a_clear_answer() {
    run(
        concat!(
            r"
        for (const status of [404, 206, 503, 0]) {
            requests.length = 0;
            answer = async () => {
                if (!status) throw new TypeError('offline');
                return { status, ok: status === 206 };
            };
            const url = `/media/r1/${status}_photo`;
            const first = photo(url), again = photo(url), later = photo(url);
            handleImageError({ target: {} }, first);
            handleImageError({ target: {} }, again);
            await settle();
            // The chat was opened again: new rows, the same file.
            handleImageError({ target: {} }, later);
            await settle();
            // An error or no answer settles nothing, so the new row asks again.
            assert.equal(requests.length, [404, 206].includes(status) ? 1 : 2);
            for (const row of [first, again, later]) assert.equal(!!row.mediaLoadFailed, status === 404);
        }
",
            "        "
        ),
        "",
    );
}

#[test]
fn the_answer_reaches_the_rows_that_show_the_file_now() {
    run(
        concat!(
            r"
        let reply;
        answer = () => new Promise((resolve) => { reply = resolve; });
        const old = photo('/media/r1/5_photo'), edited = photo('/media/r1/6_photo');
        handleImageError({ target: {} }, old);
        const fresh = photo('/media/r1/5_photo'), other = photo('/media/r1/7_photo');
        messages.value = [fresh, other];
        reply({ status: 206 });
        await settle();
        assert.equal(fresh.mediaPreviewFailed, true, 'a row that a jump replaced stays blank');
        assert.equal(other.mediaPreviewFailed, undefined);
        // An edit gave the row another file before the answer came.
        handleImageError({ target: {} }, edited);
        edited.media = { type: 'photo', url: '/media/r1/6_photo?v=2' };
        reply({ status: 404 });
        await settle();
        assert.equal(edited.mediaLoadFailed, undefined, 'the new file took the old one\'s answer');
",
            "        "
        ),
        "",
    );
}

#[test]
fn a_link_card_picture_asks_nothing() {
    run(
        concat!(
            r"
        const target = { style: {} };
        handleImageError({ target }, { media: { type: 'webpage', url: '/media/r1/5_webpage' } });
        await settle();
        assert.equal(target.style.display, 'none');
        assert.equal(requests.length, 0);
",
            "        "
        ),
        "",
    );
}

fn draw(body: &str) {
    let block = cut(
        &HTML,
        r#"<div v-if="(msg.media?.file_path && !mediaUnavailable(msg)"#,
        "<!-- The message body: the text, the link card and the reactions,",
    );
    run(
        body,
        &[
            VUE_RUNTIME.as_str(),
            "const TEMPLATE = ",
            &dumps(&json!(block)),
            ";\n",
            r"
const draw = (msg, noDownload = false) => {
    const known = {
        msg, noDownload, index: 0, t: (key) => key, getMediaUrl, formatBytes: (n) => `${n} B`,
        mediaUnavailable: (m) => !!m.mediaLoadFailed, isMetadataOnlyMedia: () => false, isLockedAudio: () => false,
        isFirstInAlbum: (m) => !!m.album, getAlbumForMessage: (m) => m.album, isAudioFile: () => false,
        isImageDocument: (m) => (m.media.mime_type || '').startsWith('image/'), stickerKind: () => 'image',
        mediaDownloadUrl: (url) => `${url}?download=1`, getDocumentDisplayName: (m) => m.media.file_name,
        mediaSummaryLine: (media) => `${media.file_size} B`, MEDIA_TYPE_WORDS: { photo: 'Photo', sticker: 'Sticker' },
        hasTranscriptButton: () => false,
    };
    // Vue's own markers (__v_...) and a promise's then must read as absent.
    const absent = (k) => typeof k === 'symbol' || k.startsWith('__') || k === 'then';
    const read = (o, k) => k in o || absent(k) ? o[k] : () => '';
    const root = mount(TEMPLATE, () => new Proxy(known, {
        get: read,
        getOwnPropertyDescriptor: (o, k) => ({ configurable: true, enumerable: true, writable: true, value: read(o, k) }),
    }));
    const nodes = walk(root);
    return {
        text: nodes.map((n) => n.tag === '#comment' ? '' : n.text).join(' ').replace(/\s+/g, ' ').trim(),
        links: nodes.filter((n) => n.tag === 'a').map((n) => n.props.href),
        previews: nodes.filter((n) => ['img', 'video'].includes(n.tag)).length,
        buttons: nodes.filter((n) => n.tag === 'button').length,
    };
};
",
        ]
        .concat(),
    );
}
fn failed_preview(kind: &str, mime: &str) {
    draw(
        &[
            "\n        const media = { type: '",
            kind,
            "', mime_type: '",
            mime,
            concat!(r"', file_name: 'sample.bin', file_path: 'x', file_size: 62, url: '/media/r1/5_x' };
        assert.equal(draw({ id: 5, media }).previews, 1, 'a file that loads keeps its preview');
        const row = draw({ id: 5, media, mediaPreviewFailed: true });
        assert.equal(row.previews, 0);
        assert.match(row.text, /sample\.bin/);
        assert.match(row.text, /· 62 B/);
        assert.deepEqual(row.links, ['/media/r1/5_x?download=1']);
        assert.deepEqual(draw({ id: 5, media, mediaPreviewFailed: true }, true).links, ['#'], 'a login without downloads got a link');
", "        "),
        ]
        .concat(),
    );
}
cases!(
    failed_preview,
    document_svg("document", "image/svg+xml"),
    document_heic("document", "image/heic"),
    photo("photo", "image/jpeg"),
    animation("animation", "video/mp4"),
    video_note("video_note", "video/mp4"),
    sticker("sticker", "image/webp")
);

#[test]
fn an_album_tile_that_failed_still_opens_the_lightbox() {
    draw(concat!(
        r"
        const tile = (id, more) => ({ ...photo(`/media/r1/${id}_photo`, id), ...more });
        const album = [tile(1), tile(2, { mediaPreviewFailed: true }), tile(3, { mediaLoadFailed: true })];
        const row = draw({ ...album[0], album });
        assert.equal(row.previews, 1);
        assert.equal(row.buttons, 2, 'the missing picture alone has nothing to open');
",
        "        "
    ));
}

fn lightbox(status: u16, words: &str) {
    let mut parts = Vec::new();
    let fail = if HTML.contains("const failLightboxImage = ") {
        parts.push(extract_const_arrow_function(
            &HTML,
            "failLightboxImage",
            true,
        ));
        "failLightboxImage"
    } else {
        "() => {}"
    };
    parts.push(extract_const_arrow_function(&HTML, "lightboxPrev", false));
    parts.push(extract_const_arrow_function(&HTML, "lightboxNext", true));
    let picture = cut(
        after(&HTML, r#"<div v-if="lightboxOpen""#),
        "<!-- Image -->",
        "<!-- GIF: a silent loop",
    );
    let setup = concat!(
        "let lightboxSelectionSeq = 0; ",
        "const lightboxMedia = Vue.ref(photo('/media/r1/5_photo')), ",
        "lightboxFailed = Vue.ref('');\n"
    );
    let body = [
        FAILED_STUBS,
        &format!("answer = async () => ({{ status: {status}, ok: {status} === 206 }});\n"),
        setup,
        &parts.join("\n"),
        r"
        const known = { lightboxMedia, lightboxFailed, getMediaUrl, t, isLightboxImage: () => true, lightboxImageStyle: null, lightboxImage: null };
        for (const name of ['toggleLightboxZoom', 'onLightboxWheel', 'onLightboxPointerDown', 'onLightboxPointerMove', 'onLightboxPointerUp', 'onLightboxPointerCancel']) known[name] = () => {};
        known.failLightboxImage =",
        " ",
        fail,
        ";\n        const root = mount(",
        &dumps(&json!(picture)),
        r", () => known);
        const picture = () => walk(root).find((n) => n.tag === 'img');
        const text = () => walk(root).map((n) => n.tag === '#comment' ? '' : n.text || '').join(' ').trim();
        const shown = lightboxMedia.value;
        await picture().props.onError?.({});
        await settle();
        await Vue.nextTick();
        assert.equal(text(),",
        " ",
        &dumps(&json!(words)),
        r", 'the viewer shows a broken picture and no word');
        assert.equal(picture(), undefined);
        // Next: another picture starts clean, and a late answer is not about it.
        const late = failLightboxImage(shown);
        lightboxMedia.value = photo('/media/r1/6_photo', 6);
        lightboxFailed.value = '';
        await late;
        await Vue.nextTick();
        assert.equal(text(), '');
        assert.ok(picture());
        const reopened = lightboxMedia.value;
        const pending = failLightboxImage(reopened);
        const lightboxList = Vue.ref([shown, reopened]), lightboxIndex = Vue.ref(1);
        const resetLightboxZoom = () => {};
        lightboxPrev();
        await lightboxNext();
        assert.equal(lightboxMedia.value, reopened);
        await pending;
        assert.equal(lightboxFailed.value, '', 'a previous selection failed the reopened photo');
",
        "        ",
    ]
    .concat();
    run(&body, &VUE_RUNTIME);
}
cases!(
    lightbox,
    missing_picture(404, "Missing from the archive disk"),
    unreadable_picture(206, "Could not open the file")
);

#[test]
fn another_picture_clears_what_the_last_one_said() {
    assert!(HTML.contains("watch(lightboxMedia, () => { lightboxFailed.value = '' })"));
}

#[test]
fn a_gallery_tile_of_a_lost_file_says_so() {
    let state = if HTML.contains("const missingTiles = ") {
        cut(&HTML, "const missingTiles = ", "const openMedia = (msg) =>")
    } else {
        ""
    };
    let tile = format!(
        "{}</button>",
        cut(
            &HTML,
            "<button v-for=\"item in mediaGalleryItems\" :key=\"item.id\" type=\"button\"\n",
            "</button>"
        )
    );
    let stubs = FAILED_STUBS.replace(
        "const ref = (value) => ({ value });",
        "const { ref, watch } = Vue;",
    );
    let body = [
        stubs.as_str(),
        concat!(
            r"
        const item = (id) => ({ id, type: 'photo', file_path: 'p', media_url: `/media/r1/${id}_photo`, thumb_url: `/thumb/${id}` });
        const mediaGalleryItems = ref([item(5), item(6)]), failedThumbs = ref(new Set());
        answer = async (url) => ({ status: url.includes('/5_') ? 404 : 206, ok: !url.includes('/5_') });
",
            "        "
        ),
        state,
        concat!(
            r"
        const known = {
            mediaGalleryItems, t, formatMediaDate: () => '', isThumbAdmitted: () => true, thumbFailed: (id) => failedThumbs.value.has(id),
            failThumb: (id) => { failedThumbs.value = new Set([...failedThumbs.value, id]); }, settleThumb: () => {}, openMediaItem: () => {},
",
            "            "
        ),
        if state.is_empty() {
            ""
        } else {
            "tileMissingWords,"
        },
        "\n        };\n        const root = mount(\x60<div>\x24{",
        &dumps(&json!(tile)),
        concat!(
            r"}</div>`, () => known);
        const tiles = () => walk(root).filter((n) => n.tag === 'button');
        const text = (n) => walk(n).map((c) => c.tag === '#comment' ? '' : c.text || '').join(' ').trim();
        for (const tile of tiles()) walk(tile).find((n) => n.tag === 'img').props.onError({});
        await Vue.nextTick();
        await settle();
        await Vue.nextTick();
        assert.equal(text(tiles()[0]), 'Missing from the archive disk', 'a lost file is an empty tile');
        assert.match(tiles()[0].props['aria-label'], /Missing from the archive disk/);
        assert.equal(text(tiles()[1]), '', 'the file is there: only its small picture failed');
",
            "        "
        ),
    ]
    .concat();
    run(&body, &VUE_RUNTIME);
}
