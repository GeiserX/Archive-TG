// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const BRANCH: &str = "msg.media?.type === 'video_note'";
const PLAYER: &str = r#"class="round-video gif-video cursor-pointer""#;
const RULE: &str = ".message-bubble .round-video {";

#[test]
fn sound_toggle_is_reachable_without_a_mouse() {
    contains(
        excerpt(&HTML, PLAYER, 700),
        &[
            r#"tabindex="0""#,
            r#":aria-label="t(roundVideoHint)""#,
            "@keydown.enter.prevent",
            "@keydown.space.prevent",
        ],
    );
}

#[test]
fn bubble_has_a_branch_for_video_note() {
    contains(&HTML, &[BRANCH, PLAYER]);
}

#[test]
fn branch_precedes_the_generic_file_fallback() {
    before(&HTML, BRANCH, "<!-- Other documents / files -->");
}

#[test]
fn player_uses_the_existing_autoplay_observer() {
    assert!(excerpt(&HTML, BRANCH, 1400).contains("gif-video"));
    assert!(HTML.contains("document.querySelectorAll('.gif-video')"));
}

#[test]
fn circle_outranks_the_bubble_video_rule() {
    assert!(HTML.contains(RULE));
    assert!(!HTML.replace(RULE, "").contains(".round-video {"));
}

#[test]
fn both_axes_use_one_custom_property() {
    contains(
        excerpt(&HTML, RULE, 420),
        &[
            "--round-video-size: min(240px, 60vw);",
            "width: var(--round-video-size);",
            "height: var(--round-video-size);",
            "border-radius: 50%;",
        ],
    );
}

#[test]
fn gallery_badge_counts_what_the_gallery_fetches() {
    let types = one(r"photos: '([^']+)'", &HTML);
    let counts = one(r"photos: \((.*?)\),", &HTML);
    for kind in types.split(',') {
        assert!(
            !kind.is_empty() && counts.contains(&format!("data.{kind}")),
            "{kind}"
        );
    }
}

#[test]
fn round_video_opens_from_a_gallery_tile() {
    let block = excerpt(&HTML, "const openMediaItem = (item) =>", 900);
    assert!(block.contains("item.type === 'video_note'"));
    assert!(!block.contains("jumpToMessage(item)"));
    assert!(
        excerpt(&HTML, "const galleryLightboxList = () =>", 600)
            .contains("m.type === 'video_note'")
    );
}

#[test]
fn round_video_reaches_the_lightbox_only_from_the_gallery() {
    assert!(excerpt(&HTML, "const isLightboxVideo = (msg) => {", 300).contains(BRANCH));
    assert!(!excerpt(&HTML, "const mediaMessages = computed(", 500).contains("video_note"));
}

#[test]
fn broken_round_video_says_so() {
    let body = cut(
        &HTML,
        "const mediaPlaceholder = (msg) => {",
        "\n                }\n",
    );
    contains(
        body,
        &[
            "const missing = !!media.file_path && mediaUnavailable(msg)",
            "if (media.type === 'video_note') {",
            "shape: 'round'",
        ],
    );
    assert!(after(&HTML,"const mediaMissingReason = (msg) => {").contains("if (media.file_path && msg.mediaLoadFailed && media.downloaded !== false) return 'missing'"));
    assert!(HTML.contains("missing: 'missing from the archive disk'"));
    assert!(excerpt(&HTML, BRANCH, 3000).contains(r#"@error="handleMediaError($event, msg)""#));
}

#[test]
fn reply_quote_has_a_human_label() {
    assert!(
        excerpt(&HTML, "const replyMediaLabels = {", 400).contains("video_note: 'Video message',")
    );
}
