// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn lightbox() -> &'static str {
    cut(&HTML, r#"<div v-if="lightboxOpen""#, "<!-- Media Info -->")
}
fn player_tag(media_type: &str) -> &'static str {
    let tags: Vec<_> = re(r#"<(?:img|video) v-(?:else-)?if="[^"]*"[^>]*>"#)
        .find_iter(lightbox())
        .map(|m| m.as_str())
        .collect();
    assert!(!tags.is_empty());
    let checks = tags
        .iter()
        .map(|tag| format!("() => !!({})", one(r#"if="([^"]+)""#, tag)))
        .collect::<Vec<_>>()
        .join(", ");
    let program = [
        format!(
            "const lightboxMedia = {{ media: {{ type: {} }} }};",
            dumps(&json!(media_type))
        )
        .as_str(),
        "const isImageDocument = () => false;",
        extract_const_arrow_function(&HTML, "isLightboxImage", false),
        extract_const_arrow_function(&HTML, "isLightboxVideo", false),
        &format!("process.stdout.write(String([{checks}].findIndex((check) => check())));"),
    ]
    .join("\n");
    let index = run_node_output(&program).parse::<usize>().unwrap();
    let tag = tags[index];
    assert!(tag.starts_with("<video"), "{tag}");
    tag
}
fn has(tag: &str, attribute: &str) -> bool {
    re(&format!(r"\s{attribute}[\s>]")).is_match(tag)
}

#[test]
fn space_right_after_opening_pauses_and_keeps_the_viewer_open() {
    run_lightbox(concat!(
        r"
        press(' ');
        assert.equal(lightboxOpen.value, true, 'Space closed the viewer');
        assert.equal(video.paused, true);
        press(' ');
        assert.equal(video.paused, false);
",
        "        "
    ));
}

#[test]
fn a_photo_still_opens_with_close_focused() {
    run_lightbox(concat!(
        r"
        lightboxVideo.value = null;
        showLightbox(); await nextTick(() => {}); await nextTick(() => {});
        assert.equal(document.activeElement, closeButton);
        assert.equal(press('k').prevented, false, 'a photo has no player keys');
",
        "        "
    ));
}

#[test]
fn space_is_left_to_a_focused_button_and_to_the_browser_player() {
    run_lightbox(concat!(
        r"
        assert.equal(press(' ', video).prevented, false);
        assert.equal(video.paused, false, 'the viewer toggled too');
        press(' ', closeButton);
        assert.equal(lightboxOpen.value, false, 'Space on Close must close');
",
        "        "
    ));
}

#[test]
fn k_j_l_m_and_f_drive_the_video() {
    run_lightbox(concat!(
        r"
        press('k'); assert.equal(video.paused, true, 'K did not pause');
        press('K'); assert.equal(video.paused, false, 'K did not play');
        press('l'); assert.equal(video.currentTime, 40, 'L did not go forward 10 seconds');
        press('j'); press('j'); assert.equal(video.currentTime, 20, 'J did not go back 10 seconds');
        press('m'); assert.equal(video.muted, true, 'M did not mute');
        press('m'); assert.equal(video.muted, false, 'M did not unmute');
        press('f'); assert.equal(document.fullscreenElement, video, 'F did not enter fullscreen');
        press('f'); assert.equal(document.fullscreenElement, null, 'F did not leave fullscreen');
        // They also work with the browser's player focused, after a click on it.
        press('k', video); assert.equal(video.paused, true);
",
        "        "
    ));
}

#[test]
fn browser_shortcuts_and_the_viewer_keys_stay() {
    run_lightbox(concat!(
        r"
        for (const modifier of ['ctrlKey', 'metaKey', 'altKey']) {
            for (const key of ['k', 'j', 'l', 'm', 'f']) {
                assert.equal(press(key, dialog, { [modifier]: true }).prevented, false, modifier + ' ' + key);
            }
        }
        assert.deepEqual([video.paused, video.muted, video.currentTime, document.fullscreenElement], [false, false, 30, null]);
        press('ArrowLeft'); press('ArrowRight');
        assert.deepEqual(steps, ['prev', 'next']);
        press('Escape');
        assert.equal(lightboxOpen.value, false);
",
        "        "
    ));
}

#[test]
fn a_swipe_down_closes_a_video() {
    run_lightbox(concat!(
        r"
        swipe(10, 60); assert.equal(lightboxOpen.value, true, 'a short drag closed the video');
        swipe(5, -200); assert.equal(lightboxOpen.value, true, 'a swipe up closed the video');
        swipe(0, 200, caption); assert.equal(lightboxOpen.value, true, 'scrolling the caption closed the video');
        document.fullscreenElement = video;
        swipe(0, 200); assert.equal(lightboxOpen.value, true, 'a swipe closed the fullscreen video');
        document.fullscreenElement = null;
        swipe(-120, 20); swipe(120, 20);
        assert.deepEqual(steps, ['next', 'prev'], 'a sideways swipe no longer moves');
        swipe(10, 200); assert.equal(lightboxOpen.value, false, 'a swipe down did not close the video');
",
        "        "
    ));
}

#[test]
fn a_swipe_down_leaves_a_photo_open() {
    run_lightbox(
        "lightboxVideo.value = null; swipe(10, 200); assert.equal(lightboxOpen.value, true);",
    );
}

#[test]
fn going_from_a_photo_to_a_video_takes_focus_off_close() {
    let start = HTML.find("watch(lightboxMedia, async () => {").unwrap();
    let end = "\n                })";
    let watcher = &HTML[start..start + HTML[start..].find(end).unwrap() + end.len()];
    run_lightbox(
        &[
            r"let onMedia; const lightboxMedia = ref({}); const watch = (source, run) => { onMedia = run; };
const lightboxCaptionOpen = ref(false), lightboxCaptionClamped = ref(false), lightboxCaptionEl = ref(null);
",
            watcher,
            concat!(
                r"
        closeButton.focus();
        await onMedia();
        press(' ');
        assert.equal(lightboxOpen.value, true, 'Space closed the viewer');
        assert.equal(video.paused, true);
        // Focus the reader put on another control stays there.
        caption.focus();
        await onMedia();
        assert.equal(document.activeElement, caption);
",
                "        "
            ),
        ]
        .concat(),
    );
}

#[test]
fn shift_tab_from_the_dialog_stays_inside_it() {
    run_node(
        &[
            concat!(
                r"
        const assert = require('node:assert/strict');
        const document = { activeElement: null };
        const control = () => ({ focus() { document.activeElement = this; }, getClientRects: () => [{}] });
        const [first, last] = [control(), control()];
        const dialog = { querySelectorAll: () => [first, last], contains: () => true };
",
                "        "
            ),
            extract_const_arrow_function(&HTML, "cycleTabWithin", false),
            concat!(
                r"
        document.activeElement = dialog;
        cycleTabWithin(dialog, { key: 'Tab', shiftKey: true, preventDefault() {} });
        assert.equal(document.activeElement, last, 'Shift+Tab left the viewer');
",
                "        "
            ),
        ]
        .concat(),
        None,
    );
}

#[test]
fn a_gif_loops_silently_without_a_player_bar() {
    let gif = player_tag("animation");
    for attr in ["autoplay", "loop", "muted", "playsinline"] {
        assert!(has(gif, attr), "{attr}");
    }
    assert!(!has(gif, "controls"));
}

#[test]
fn a_video_after_a_gif_is_another_element_with_its_sound_on() {
    for kind in ["video", "video_note"] {
        let video = player_tag(kind);
        assert_ne!(video, player_tag("animation"));
        assert!(!has(video, "muted"));
        assert!(!has(video, "loop"));
    }
}

#[test]
fn a_click_pauses_a_video_and_a_click_beside_it_closes_the_viewer() {
    let video = player_tag("video");
    assert!(has(video, "controls"));
    assert!(video.contains(r#"@click.stop="lightboxDialog.focus()""#));
    assert!(player_tag("animation").contains(r#"@click.stop="toggleLightboxVideo""#));
    let backdrop = lightbox().split_once(">\n").unwrap().0;
    assert!(backdrop.contains(r#"@click.self="closeLightbox()""#));
}
