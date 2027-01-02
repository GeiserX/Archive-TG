// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn a_failed_load_does_not_look_like_loading() {
    assert_eq!(HTML.matches(r#"class="pane-note is-error""#).count(), 5);
    contains(&HTML, &[".pane-note.is-error {"]);
    contains(
        cut(&HTML, r#"@click="retryNewerMessages""#, ">"),
        &["min-h-[40px]"],
    );
}

#[test]
fn the_info_panel_counts_what_the_archive_kept() {
    contains(
        &HTML,
        &[
            r#"<button v-if="chatStats.deleted_messages > 0" type="button" class="tg-row" @click="openDeletedOnlyFromInfo""#,
            r#"<button v-if="chatStats.edited_messages > 0" type="button" class="tg-row" @click="openEditedOnlyFromInfo""#,
        ],
    );
    let status = &HTML[HTML
        .find(r#"<div v-if="infoPanelMessage.is_deleted" class="tg-fact">"#)
        .unwrap()..];
    let status = status
        .split_once("</div>\n                            </div>")
        .unwrap()
        .0;
    contains(
        status,
        &["text-tg-deleted", "The archive kept this message."],
    );
    let aside = &HTML[HTML
        .find(r#"<aside v-if="showInfoPanel && selectedChat" id="info-panel""#)
        .unwrap()..];
    excludes(
        aside.split_once("</aside>").unwrap().0,
        &["bg-tg-danger/15"],
    );
}

#[test]
fn search_fields_keep_16px_and_40px_on_a_phone() {
    let translation = re(r"t\('([^']*)'\)");
    let aria = re(r#"aria-label="([^"]*)""#);
    let mut fields = 0;
    for input in re(r#"<input\b(?:[^>"']|"[^"]*"|'[^']*')*>"#).find_iter(&HTML) {
        let tag = input.as_str();
        let Some(label) = translation.captures(tag).or_else(|| aria.captures(tag)) else {
            continue;
        };
        let name = &label[1];
        if !name.starts_with("Search") && !name.starts_with("Filter") {
            continue;
        }
        fields += 1;
        let class = one(r#"\bclass="([^"]*)""#, tag);
        let classes = class.split_whitespace().collect::<Vec<_>>();
        for required in ["text-base", "h-10"] {
            assert!(classes.contains(&required), "{name} {class}");
        }
        for forbidden in ["text-sm", "text-xs", "h-9"] {
            assert!(!classes.contains(&forbidden), "{name} {class}");
        }
    }
    assert!(fields >= 3);
}

#[test]
fn a_media_only_picture_keeps_its_top_edge() {
    contains(
        &HTML,
        &[".message-bubble .media-block.is-edge:first-child {"],
    );
    let rule_start = HTML
        .find(".message-bubble.bubble-media-only .media-block,\n")
        .unwrap();
    let rule = cut(
        &HTML,
        ".message-bubble.bubble-media-only .media-block,\n",
        "}",
    );
    contains(
        rule,
        &[
            ".message-bubble.bubble-media-only .media-block.is-edge:first-child {",
            "margin: 0;",
        ],
    );
    assert!(
        HTML.find(".message-bubble .media-block.is-edge:first-child {")
            .unwrap()
            < rule_start
    );
}

#[test]
fn only_a_drawn_picture_stands_without_a_frame() {
    let result = run_setup_program(
        &HTML,
        &[
            "const stickerKind = (msg) =>",
            "const canPlaySticker = (msg) =>",
            "const rendersAsPicture = (msg) =>",
        ],
        r"const getDocumentDisplayName = (msg) => msg.name || '';
const stickerSupport = { tgs: true, webm: false };
const hasTranscriptButton = (msg) => Boolean(msg.transcribable);
const isTranscriptExpanded = (msg) => Boolean(msg.open);
const transcriptStatus = (msg) => msg.status || 'idle';
const mediaUnavailable = (msg) => !!msg.mediaLoadFailed || msg.media?.downloaded === false;
",
        r"const cases = {
  sticker: { media: { type: 'sticker' }, name: 'a.webp' },
  animatedSticker: { media: { type: 'sticker' }, name: 'a.tgs' },
  videoStickerUnplayable: { media: { type: 'sticker' }, name: 'a.webm' },
  round: { media: { type: 'video_note' }, transcribable: true },
  roundOpen: { media: { type: 'video_note' }, transcribable: true, open: true },
  roundError: { media: { type: 'video_note' }, transcribable: true, status: 'error' },
  roundFailed: { media: { type: 'video_note' }, mediaLoadFailed: true },
  roundMarked: { media: { type: 'video_note', downloaded: false } },
  video: { media: { type: 'video' } },
  videoOpen: { media: { type: 'video' }, transcribable: true, open: true },
};
console.log(JSON.stringify(Object.fromEntries(Object.entries(cases).map(([k, m]) => [k, rendersAsPicture(m)]))))",
    );
    assert_eq!(
        result,
        json!({
            "sticker": true,
            "animatedSticker": true,
            "videoStickerUnplayable": false,
            "round": true,
            "roundOpen": false,
            "roundError": false,
            "roundFailed": false,
            "roundMarked": false,
            "video": true,
            "videoOpen": false
        })
    );
    let only = &HTML[HTML
        .find("const isMediaOnlyMessage = (msg, index) =>")
        .unwrap()..];
    let only = only.split_once("\n                }\n").unwrap().0;
    contains(only, &["if (!rendersAsPicture(msg)) return false"]);
}

#[test]
fn an_incoming_video_keeps_its_time_off_the_transcript_button() {
    let rule = cut(
        &HTML,
        ".message-bubble.bubble-media-only.bubble-in:has(.transcript-btn--overlay) .message-meta {",
        "}",
    );
    contains(rule, &["left: 6px;", "right: auto;"]);
    contains(&HTML, &[r#"class="transcript-region mt-2">"#]);
    let region = &HTML[HTML
        .find(".message-bubble .media-block.is-edge .transcript-region {")
        .unwrap()..];
    contains(
        region.split_once("}").unwrap().0,
        &["padding: 0 var(--tg-bubble-pad-x);"],
    );
}
