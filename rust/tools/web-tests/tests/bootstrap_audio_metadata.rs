// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn bubble() -> &'static str {
    cut(
        &HTML,
        r#"v-else-if="isAudioFile(msg)""#,
        "<!-- GIFs / Animations",
    )
}

#[test]
fn the_wrapping_rule_that_makes_nowrap_load_bearing_is_still_there() {
    let rule = cut(&HTML, ".message-bubble {", "}");
    contains(rule, &["overflow-wrap: anywhere;"]);
    contains(bubble(), &[r#"<div class="min-w-0 flex-1">"#]);
}

#[test]
fn every_span_in_the_metadata_row_is_nowrap() {
    let row = cut(
        bubble(),
        r#"class="flex flex-wrap items-center gap-x-1.5 h-[18px] overflow-hidden mt-0.5 text-[13px] leading-[18px] tabular-nums text-tg-meta""#,
        "</div>",
    );
    let spans = matches(r"(<span\b[^>]*>)", row);
    assert!(spans.len() >= 3);
    for span in spans {
        assert!(span.contains("whitespace-nowrap"), "{span}");
    }
}

#[test]
fn the_specific_spans_reported_in_267() {
    contains(
        bubble(),
        &[
            r#"<span v-if="msg.media?.duration" class="whitespace-nowrap">"#,
            r#"<span v-if="isCurrentAudioMessage(msg)" class="text-tg-quote whitespace-nowrap">"#,
            r#"<span v-else-if="noDownload" class="whitespace-nowrap">"#,
            "{{ t(sessionWord === 'link' ? 'playback off for this link' : 'playback off for this login') }}</span>",
        ],
    );
}

#[test]
fn the_filename_span_keeps_its_own_protection() {
    contains(
        bubble(),
        &[
            r#"<div class="voice-title truncate">{{ msg.media?.type === 'voice' ? t('Voice message') : getDocumentDisplayName(msg) }}</div>"#,
        ],
    );
}
