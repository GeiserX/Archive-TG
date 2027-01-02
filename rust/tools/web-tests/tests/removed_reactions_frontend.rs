// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const REACTIONS: &[&str] = &[
    "const formatCount = (n) =>",
    "const formatStamp = (iso, withZone = false) =>",
    "const noticedStamp = (sentIso, noticedIso) =>",
    "const removedReactions = (msg) =>",
    "const hasReactionRow = (msg) =>",
    "const removedReactionCount = (msg) =>",
    "const removedReactionsLabel = (msg) =>",
    "const removedReactionBefore = (removed) =>",
    "const removedReactionsKey = (msg) =>",
    "const isRemovedReactionsOpen = (msg) =>",
    "const toggleRemovedReactions = (msg) =>",
    "const removedReactionText = (msg, removed) =>",
    "const removedReactionTitle = (removed) =>",
    "const applyLiveReactions = (msg, reactions) =>",
    "const formatReactionEmoji = (emoji) =>",
];

const PRELUDE: &str = r"
const viewerTimezone = { value: 'UTC' }
const selectedChat = { value: { id: 7, ref: 'r7' } }
const intlDate = (dateStr, options, fallbackFormat = '') => {
  const when = moment.utc(dateStr).tz(viewerTimezone.value)
  return fallbackFormat && when.isValid() ? when.format(fallbackFormat) : ''
}
const openRemovedReactions = { value: {} }
";

#[test]
fn the_row_shows_for_live_or_removed_reactions() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"[{"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}, {"id": 1, "reactions": [], "removed_reactions": [{"emoji": "\ud83d\udc4d", "count": 1, "removed_at": "2026-09-01T10:20:00"}]}, {"id": 2, "reactions": [{"emoji": "\ud83d\udc4d", "count": 1}]}, {"id": 3, "reactions": [], "removed_reactions": []}, {"id": 4}].map(hasReactionRow)"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out, json!([true, true, true, false, false]));
}

#[test]
fn the_toggle_counts_every_reaction_taken_back() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"[removedReactionsLabel({"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}), removedReactionsLabel({"id": 1, "removed_reactions": [{"emoji": "\ud83d\udc4d", "count": 1}]})]"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        out,
        json!(["3 reactions taken back", "1 reaction taken back"])
    );
}

#[test]
fn each_chip_gives_the_count_and_when_the_archive_noticed() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}; return { texts: msg.removed_reactions.map(r => removedReactionText(msg, r)), titles: msg.removed_reactions.map(removedReactionTitle), madrid: (viewerTimezone.value = 'Europe/Madrid', removedReactionText(msg, msg.removed_reactions[0])), bare: removedReactionText(msg, { emoji: '🎉', count: 4 }) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["texts"], json!(["1 · 10:28", "2 · Aug 31, 09:00"]));
    assert_eq!(
        out["titles"],
        json!([
            "😮 1, taken back. The archive noticed on September 1, 2026 at 10:28.",
            "👍 2, taken back. The archive noticed on August 31, 2026 at 09:00."
        ])
    );
    assert_eq!(out["madrid"], "1 · 12:28");
    assert_eq!(out["bare"], "4");
}

#[test]
fn a_partial_drop_reads_n_of_the_count_before() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}; const rows = [{"emoji": "\u2764\ufe0f", "count": 2, "count_before": 7, "removed_at": "2026-09-01T11:14:00", "back_at": null}, {"emoji": "\ud83d\udc4d", "count": 3, "count_before": 3, "removed_at": "2026-09-01T11:14:00", "back_at": null}]; return { texts: rows.map(r => removedReactionText(msg, r)), titles: rows.map(removedReactionTitle) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["texts"], json!(["2 of 7 · 11:14", "3 · 11:14"]));
    assert_eq!(
        out["titles"],
        json!([
            "❤️ 2 of 7, taken back. The archive noticed on September 1, 2026 at 11:14.",
            "👍 3, taken back. The archive noticed on September 1, 2026 at 11:14."
        ])
    );
}

#[test]
fn a_reaction_that_came_back_says_when() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}; const rows = [{"emoji": "\ud83d\ude2e", "count": 1, "count_before": 1, "removed_at": "2026-09-01T11:08:00", "back_at": "2026-09-01T11:12:00"}, {"emoji": "\ud83d\ude2e", "count": 1, "count_before": 1, "removed_at": "2026-09-01T11:08:00", "back_at": "2026-09-02T08:00:00"}]; return { texts: rows.map(r => removedReactionText(msg, r)), title: removedReactionTitle(rows[0]) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        out["texts"],
        json!(["1 · 11:08, back 11:12", "1 · 11:08, back Sep 2, 08:00"])
    );
    assert_eq!(
        out["title"],
        "😮 1, taken back. The archive noticed on September 1, 2026 at 11:08. It came back on September 1, 2026 at 11:12."
    );
}

#[test]
fn the_toggle_opens_and_closes_one_message() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}; const other = { id: 6, chat_id: 7 }; const seen = []; seen.push(isRemovedReactionsOpen(msg)); toggleRemovedReactions(msg); seen.push(isRemovedReactionsOpen(msg), isRemovedReactionsOpen(other)); toggleRemovedReactions(msg); seen.push(isRemovedReactionsOpen(msg)); return seen })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out, json!([false, true, false, false]));
}

#[test]
fn an_emoji_that_leaves_the_live_set_joins_the_list_first() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}; applyLiveReactions(msg, []); return { live: msg.reactions.map(r => [r.emoji, r.count]), removed: msg.removed_reactions.map(r => [r.emoji, r.count, typeof r.removed_at]), before: msg.removed_reactions.map(r => r.count_before ?? null), back: msg.removed_reactions.map(r => typeof r.back_at) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["live"], json!([]));
    assert_eq!(
        out["removed"],
        json!([
            ["❤️", 5, "string"],
            ["😮", 1, "string"],
            ["👍", 2, "string"]
        ])
    );
}

#[test]
fn an_emoji_that_comes_back_stays_in_the_list_with_its_return() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}; applyLiveReactions(msg, [{"emoji": "\u2764\ufe0f", "count": 5}, {"emoji": "\ud83d\ude2e", "count": 3}]); return { live: msg.reactions.map(r => [r.emoji, r.count]), removed: msg.removed_reactions.map(r => [r.emoji, r.count, typeof r.removed_at]), before: msg.removed_reactions.map(r => r.count_before ?? null), back: msg.removed_reactions.map(r => typeof r.back_at) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["live"], json!([["❤️", 5], ["😮", 3]]));
    assert_eq!(
        out["removed"],
        json!([["😮", 1, "string"], ["👍", 2, "string"]])
    );
    assert_eq!(out["back"], json!(["string", "undefined"]));
}

#[test]
fn a_count_that_falls_but_stays_is_a_partial_drop() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "chat_id": 7, "date": "2026-09-01T10:20:00", "reactions": [{"emoji": "\u2764\ufe0f", "count": 5, "user_ids": []}], "removed_reactions": [{"emoji": "\ud83d\ude2e", "count": 1, "removed_at": "2026-09-01T10:28:00"}, {"emoji": "\ud83d\udc4d", "count": 2, "removed_at": "2026-08-31T09:00:00"}]}; applyLiveReactions(msg, [{"emoji": "\u2764\ufe0f", "count": 3}]); return { live: msg.reactions.map(r => [r.emoji, r.count]), removed: msg.removed_reactions.map(r => [r.emoji, r.count, typeof r.removed_at]), before: msg.removed_reactions.map(r => r.count_before ?? null), back: msg.removed_reactions.map(r => typeof r.back_at) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["live"], json!([["❤️", 3]]));
    assert_eq!(
        out["removed"],
        json!([
            ["❤️", 2, "string"],
            ["😮", 1, "string"],
            ["👍", 2, "string"]
        ])
    );
    assert_eq!(out["before"], json!([5, null, null]));
}

#[test]
fn a_partial_drop_that_rises_again_is_not_a_return() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 5, "reactions": [{"emoji": "\u2764\ufe0f", "count": 5}], "removed_reactions": [{"emoji": "\u2764\ufe0f", "count": 2, "count_before": 7, "removed_at": "2026-09-01T10:20:00", "back_at": null}]}; applyLiveReactions(msg, [{"emoji": "\u2764\ufe0f", "count": 6}]); return { live: msg.reactions.map(r => [r.emoji, r.count]), removed: msg.removed_reactions.map(r => [r.emoji, r.count, typeof r.removed_at]), before: msg.removed_reactions.map(r => r.count_before ?? null), back: msg.removed_reactions.map(r => typeof r.back_at) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["removed"], json!([["❤️", 2, "string"]]));
    assert_eq!(out["back"], json!(["object"]));
}

#[test]
fn a_message_without_a_list_gets_one() {
    let out = run_setup_helpers(
        &HTML,
        REACTIONS,
        r#"(() => { const msg = {"id": 1, "reactions": [{"emoji": "\ud83d\udc4d", "count": 1}]}; applyLiveReactions(msg, null); return { live: msg.reactions.map(r => [r.emoji, r.count]), removed: msg.removed_reactions.map(r => [r.emoji, r.count, typeof r.removed_at]), before: msg.removed_reactions.map(r => r.count_before ?? null), back: msg.removed_reactions.map(r => typeof r.back_at) } })()"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["live"], json!([]));
    assert_eq!(out["removed"], json!([["👍", 1, "string"]]));
}

fn row_markup() -> &'static str {
    cut(
        &HTML,
        r#"<span v-if="hasReactionRow(msg)" class="message-reactions">"#,
        "<!-- Metadata -->",
    )
}

#[test]
fn the_toggle_is_a_button_reachable_by_keyboard_and_touch() {
    let toggle = cut(row_markup(), "<button", "</button>");
    assert!(toggle.contains(r#"type="button""#));
    assert!(toggle.contains(r#"@click.stop="toggleRemovedReactions(msg)""#));
    assert!(toggle.contains(":aria-expanded="));
    assert!(toggle.contains(r#":aria-label="removedReactionsLabel(msg)""#));
    assert!(toggle.contains("hit-40"));
    assert!(toggle.contains("focus-visible:ring-2"));
}

#[test]
fn the_toggle_shows_only_when_reactions_went() {
    let row = row_markup();
    assert!(row.contains(r#"<button v-if="removedReactions(msg).length > 0" type="button""#));
}

#[test]
fn the_list_stays_folded_until_the_toggle_opens_it() {
    let row = row_markup();
    assert!(
        row.contains(r#"v-if="removedReactions(msg).length > 0 && isRemovedReactionsOpen(msg)""#)
    );
    assert!(row.contains(r#":aria-expanded="isRemovedReactionsOpen(msg) ? 'true' : 'false'""#));
}

#[test]
fn the_list_follows_the_toggle_and_speaks_each_chip() {
    let row = row_markup();
    before(row, "reaction-removed-toggle", "reaction-removed-list");
    assert!(row.contains(r#"v-for="removed in removedReactions(msg)""#));
    assert!(row.contains(r#"<span class="sr-only">{{ removedReactionTitle(removed) }}</span>"#));
}

#[test]
fn every_layout_rule_that_asked_for_reactions_asks_for_the_row() {
    assert!(!HTML.contains("msg.reactions?.length"));
    assert!(!HTML.contains("msg.reactions && msg.reactions.length"));
    assert!(HTML.matches("hasReactionRow(msg)").count() >= 4);
}

#[test]
fn a_live_frame_goes_through_the_same_rule() {
    let handler = cut(&HTML, "case 'reaction':", "messages.value.find");
    let start = HTML.find(handler).unwrap();
    let end = start + handler.len();
    let handler = &HTML[start..end + HTML[end..].find("break").unwrap()];
    assert!(handler.contains("applyLiveReactions(reactionMsg, data.reactions)"));
}

const TOGGLE: &str = ".message-bubble .reaction-chip.reaction-removed-toggle,";

#[test]
fn the_chips_are_quieter_than_the_live_ones() {
    let rule = cut(&HTML, TOGGLE, "}");
    assert!(rule.contains("background: none;"));
    assert!(rule.contains("color: rgb(var(--tg-meta));"));
    assert!(rule.contains("dashed"));
}

#[test]
fn a_removed_emoji_is_faded() {
    let rule = cut(&HTML, ".reaction-removed .reaction-emoji {", "}");
    assert!(one(r"opacity:\s*([0-9.]+);", rule).parse::<f64>().unwrap() < 1.);
    assert!(rule.contains("grayscale("));
}

#[test]
fn hover_never_fills_the_toggle() {
    let css = cut(&HTML, TOGGLE, ".reaction-removed .reaction-emoji");
    let backgrounds: Vec<_> = css
        .lines()
        .filter(|l| l.contains("background"))
        .map(str::trim)
        .collect();
    assert_eq!(backgrounds, ["background: none;"]);
    assert!(
        cut(css, "reaction-removed-toggle:hover", "}")
            .contains("border-color: rgb(var(--tg-meta));")
    );
}
