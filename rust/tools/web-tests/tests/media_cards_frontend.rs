// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn placeholder_names_the_reason() {
    let reasons = cut(&HTML, "const MISSING_REASONS = {", "}");
    let which = cut(
        &HTML,
        "const mediaMissingReason = (msg) => {",
        "\n                }\n",
    );
    let body = cut(
        &HTML,
        "const mediaPlaceholder = (msg) => {",
        "\n                }\n",
    );
    assert!(reasons.contains("oversize: 'over the download limit'"));
    assert!(reasons.contains("filtered: 'skipped by the media filter'"));
    assert!(reasons.contains("pending: 'not downloaded yet'"));
    assert!(!HTML.contains("Will download on next backup"));
    assert!(which.contains("if (media.skip_reason === 'oversize') return 'oversize'"));
    assert!(which.contains("if (media.skip_reason === 'filtered') return 'filtered'"));
    assert!(which.contains("return 'pending'"));
    assert!(body.contains("const reason = t(MISSING_REASONS[kind])"));
    assert!(HTML.contains("statusData.media.skipped"));
}

#[test]
fn the_placeholder_reason_branches_do_not_depend_on_the_session() {
    let body = cut(
        &HTML,
        "const mediaMissingReason = (msg) => {",
        "\n                }\n",
    );
    let hidden = "if (media.no_download) return 'hidden'";
    before(body, "media.skip_reason === 'oversize'", hidden);
    before(body, "media.skip_reason === 'filtered'", hidden);
}

fn source(name: &str) -> &'static str {
    let marker = format!("const {name} = ");
    let line = const_line(&HTML, name);
    if line.ends_with('{') {
        setup_function(&HTML, &marker)
    } else if line.ends_with('[') {
        let body = cut(&HTML, &marker, "])");
        let start = HTML.find(body).unwrap();
        &HTML[start..start + body.len() + 2]
    } else {
        line
    }
}

#[test]
fn a_failed_load_of_a_row_marked_for_a_new_download_is_not_downloaded_yet() {
    let cases = json!({
    "marked": {"file_path": "a.mp4", "downloaded": false},
    "kept": {"file_path": "a.mp4", "downloaded": true},
    "older_payload": {"file_path": "a.mp4"},
    "no_path": {"downloaded": false},
    "oversize": {"downloaded": false, "skip_reason": "oversize"}
    });
    let script = [
        "\n",
        setup_function(&HTML, "const mediaMissingReason = (msg) => {"),
        "\nconst cases = ",
        &dumps(&cases),
        r"
const out = {}
for (const [name, media] of Object.entries(cases)) {
    out[name] = mediaMissingReason({ media, mediaLoadFailed: !!media.file_path })
}
console.log(JSON.stringify(out))
",
    ]
    .concat();
    assert_eq!(
        parse_json(&run_node_output(&script)),
        json!({"marked": "pending", "kept": "missing", "older_payload": "missing", "no_path": "pending", "oversize": "oversize"})
    );
}

#[test]
fn a_row_marked_for_a_new_download_shows_its_placeholder_before_any_load() {
    let cases = json!({
    "video_marked": {"type": "video", "file_path": "a.mp4", "downloaded": false},
    "audio_marked": {"type": "audio", "file_path": "a.m4a", "mime_type": "audio/mp4", "downloaded": false},
    "voice_marked": {"type": "voice", "file_path": "a.ogg", "downloaded": false},
    "video_kept": {"type": "video", "file_path": "a.mp4", "downloaded": true},
    "older_payload": {"type": "video", "file_path": "a.mp4"},
    "marked_then_oversize": {"type": "video", "file_path": "a.mp4", "downloaded": false, "skip_reason": "oversize"}
    });
    let sources = [
        "mediaUnavailable",
        "mediaMissingReason",
        "mediaPlaceholder",
        "MISSING_REASONS",
        "STICKER_REASONS",
    ]
    .map(source)
    .join("\n");
    let script = [
        r"
const METADATA_ONLY_TYPES = new Set()
const MEDIA_TYPE_WORDS = { video: 'Video', audio: 'Audio', voice: 'Voice message' }
const sessionWord = { value: 'login' }
const t = (key) => key
const formatBytes = (n) => `${n} B`
const getExtendedMediaChip = () => null
const isLockedAudio = () => false
const getMediaDisplayName = (media) => media.file_name
",
        &sources,
        "\nconst cases = ",
        &dumps(&cases),
        r"
const out = {}
for (const [name, media] of Object.entries(cases)) {
    const msg = { media, mediaLoadFailed: false }
    const ph = mediaPlaceholder(msg)
    out[name] = [mediaUnavailable(msg), ph ? ph.kind : null]
}
console.log(JSON.stringify(out))
",
    ]
    .concat();
    assert_eq!(
        parse_json(&run_node_output(&script)),
        json!({
        "video_marked": [true, "pending"],
        "audio_marked": [true, "pending"],
        "voice_marked": [true, "pending"],
        "video_kept": [false, null],
        "older_payload": [false, null],
        "marked_then_oversize": [true, "oversize"]
        })
    );
}

#[test]
fn card_renders_from_raw_data_and_guards_the_scheme() {
    let card = between(&HTML, r#"v-if="currentPreview(msg)""#, "</div>\n\n");
    assert!(HTML.contains(r#"v-if="currentPreview(msg)""#));
    assert!(HTML.contains("const currentPreview = (msg) => msg?.snapshots?.preview?.payload || msg?.raw_data?.webpage || null"));
    assert!(HTML.contains(r#"v-if="isHttpUrl(currentPreview(msg).url)""#));
    assert!(HTML.contains(r#"const isHttpUrl = (url) => /^https?:\/\//i.test(url || '')"#));
    assert!(!card.contains("v-html"));
}

#[test]
fn card_shows_downloaded_image_and_generic_block_excludes_webpage() {
    assert!(HTML.contains("msg.media?.type === 'webpage' && msg.media?.file_path"));
    assert!(HTML.contains("if (!media?.type || media.type === 'webpage') return null"));
    assert!(HTML.contains("if (!media.file_path && getExtendedMediaChip(msg)) return null"));
}

#[test]
fn the_shipped_page_declares_the_flags() {
    assert!(HTML.contains("__VIEWER_MEDIA_OPEN__"));
}

#[test]
fn a_voice_row_has_no_width_floor_on_a_phone() {
    let css = re(r"(?s)/\*.*?\*/").replace_all(HTML.split_once(r#"<div id="app""#).unwrap().0, "");
    let floors = re(r"(@media [^{]*\{)?\s*\.message-bubble \.voice-row \{\s*min-width: ([^;]+);");
    let found: Vec<_> = floors
        .captures_iter(&css)
        .map(|m| (m.get(1).map(|s| s.as_str()), m.get(2).unwrap().as_str()))
        .collect();
    assert_eq!(found, [(Some("@media (min-width: 640px) {"), "280px")]);
}
