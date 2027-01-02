// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const SNAPSHOTS: &[&str] = &[
    "const formatStamp = (iso, withZone = false) =>",
    "const noticedStamp = (sentIso, noticedIso) =>",
    "const pollKindLabel = (poll) =>",
    "const currentPoll = (msg) =>",
    "const currentPreview = (msg) =>",
    "const snapshotNote = (msg, kind) =>",
    "const snapshotTitle = (msg, kind) =>",
    "const pollVotesText = (msg) =>",
    "const getPollPercentage = (msg, answer) =>",
];

const PRELUDE: &str = r"const intlDate = (dateStr, options, fallbackFormat = '') => {
  const when = moment.utc(dateStr).tz(viewerTimezone.value)
  return fallbackFormat && when.isValid() ? when.format(fallbackFormat) : ''
}
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
";

#[test]
fn the_poll_shows_its_newest_results_and_reads_final_once_closed() {
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"(() => { const m = {"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": true}, "preview": {"payload": {"url": "https://example.com", "title": "New title"}, "observed_at": "2026-03-02T08:05:00", "source": "sync", "count": 1, "differs_from_first": true}}}; const p = currentPoll(m); return [pollKindLabel(p), pollVotesText(m), p.answers.map(a => getPollPercentage(m, a))] })()"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(out, json!(["Final results", "10 votes", [20, 80]]));
}

#[test]
fn without_snapshots_the_first_capture_is_drawn_as_before() {
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"(() => { const m = {"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {}}; const p = currentPoll(m); return [pollKindLabel(p), pollVotesText(m), p.answers.map(a => getPollPercentage(m, a)), currentPreview(m).title, snapshotNote(m, 'poll')] })()"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(
        out,
        json!(["Anonymous poll", "4 votes", [75, 25], "Old title", ""])
    );
}

#[test]
fn a_state_holding_the_results_alone_keeps_the_question_and_answers() {
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"(() => { const m = {"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"results": {"total_voters": 1, "results": [{"option": "AQ==", "voters": 1}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": true}}}; const p = currentPoll(m); return [p.question, p.answers.length, pollVotesText(m), pollKindLabel(p)] })()"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(
        out,
        json!(["Demo question?", 2, "1 vote", "Anonymous poll"])
    );
}

#[test]
fn the_preview_card_shows_the_newest_fields() {
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"currentPreview({"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": true}, "preview": {"payload": {"url": "https://example.com", "title": "New title"}, "observed_at": "2026-03-02T08:05:00", "source": "sync", "count": 1, "differs_from_first": true}}}).title"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(out, "New title");
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"currentPreview({"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": true}, "preview": {"payload": {"url": "https://example.com", "title": "New title"}, "observed_at": "2026-03-02T08:05:00", "source": "sync", "count": 1, "differs_from_first": true}}}).title"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(out, "New title");
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        "currentPreview({raw_data: {}, snapshots: {}})",
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(out, json!(null));
}

#[test]
fn the_note_names_when_the_archive_saw_the_state() {
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"[snapshotNote({"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": true}, "preview": {"payload": {"url": "https://example.com", "title": "New title"}, "observed_at": "2026-03-02T08:05:00", "source": "sync", "count": 1, "differs_from_first": true}}}, 'poll'), snapshotNote({"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": true}, "preview": {"payload": {"url": "https://example.com", "title": "New title"}, "observed_at": "2026-03-02T08:05:00", "source": "sync", "count": 1, "differs_from_first": true}}}, 'preview')]"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(out, json!(["updated 10:12", "updated Mar 2, 08:05"]));
}

#[test]
fn no_note_when_the_newest_state_matches_the_first_capture() {
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"[snapshotNote({"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": false}}}, 'poll'), snapshotTitle({"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": false}}}, 'poll')]"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(out, json!(["", ""]));
}

#[test]
fn the_tooltip_gives_the_full_time_and_keeps_the_first_capture() {
    let out = run_setup_helpers(
        &HTML,
        SNAPSHOTS,
        r#"snapshotTitle({"id": 5, "date": "2026-03-01T09:00:00", "raw_data": {"poll": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": false, "public_voters": false, "quiz": false, "results": {"total_voters": 4, "results": [{"option": "AA==", "voters": 3}, {"option": "AQ==", "voters": 1}]}}, "webpage": {"url": "https://example.com", "title": "Old title"}}, "snapshots": {"poll": {"payload": {"question": "Demo question?", "answers": [{"text": "Answer A", "option": "AA=="}, {"text": "Answer B", "option": "AQ=="}], "closed": true, "public_voters": false, "quiz": false, "results": {"total_voters": 10, "results": [{"option": "AA==", "voters": 2}, {"option": "AQ==", "voters": 8}]}}, "observed_at": "2026-03-01T10:12:00", "source": "listener", "count": 2, "differs_from_first": true}, "preview": {"payload": {"url": "https://example.com", "title": "New title"}, "observed_at": "2026-03-02T08:05:00", "source": "sync", "count": 1, "differs_from_first": true}}}, 'poll')"#,
        &[
            MOMENT.as_str(),
            &["\nconst viewerTimezone = { value: 'UTC' }\n", PRELUDE].concat(),
        ]
        .concat(),
    );
    assert_eq!(
        out,
        "These results as the archive saw it on March 1, 2026 at 10:12 (UTC). The first capture is kept and differs."
    );
}

#[test]
fn the_bubble_reads_the_newest_state_and_never_raw_data_directly() {
    let poll = cut(
        &HTML,
        r#"<div v-if="currentPoll(msg)" class="poll"#,
        "</ul>",
    );
    let preview = cut(
        &HTML,
        r#"<div v-if="currentPreview(msg)" class="link-preview"#,
        "<img",
    );
    for block in [poll, preview] {
        excludes(block, &["raw_data", "v-html"]);
        assert!(block.contains("snapshotNote(msg,"));
    }
    assert!(!re(r#"msg\.raw_data\??\.(poll|webpage)"#).is_match(&HTML));
}

#[test]
fn the_note_uses_the_time_colour_token() {
    let poll = cut(
        &HTML,
        r#"<div v-if="currentPoll(msg)" class="poll"#,
        "</ul>",
    );
    let preview = cut(
        &HTML,
        r#"<div v-if="currentPreview(msg)" class="link-preview"#,
        "<img",
    );
    assert!(preview.contains(r#"class="snapshot-note text-tg-meta""#));
    assert!(poll.contains(r#"<div class="poll-kind text-tg-meta">"#));
}
