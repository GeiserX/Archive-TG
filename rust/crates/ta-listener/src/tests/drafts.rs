// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts from the update to the stored versions, on both databases.
use super::*;
use crate::drafts::{DraftOutcome, WAITING};
use chrono::TimeDelta;
use cluster::run;
use ta_telegram::Drafts;

const DRAFT: &str = "A long thought that nobody has sent yet";
const GROUP: i64 = -1_000_000_000_009;

/// All scenarios together are too large for the stack. So each one is boxed, and
/// here, because the caller's frame would have room for every one of them.
#[cfg(unix)]
fn boxed<F: Future>(scenario: fn(Database) -> F, db: Database) -> std::pin::Pin<Box<F>> {
    Box::pin(scenario(db))
}

/// Each scenario runs on both databases.
macro_rules! scenarios {
    ($($name:ident)*) => {
        mod on_sqlite {
            $(#[tokio::test] async fn $name() { super::$name(super::sqlite().await).await })*
        }
        #[cfg(unix)]
        #[tokio::test]
        #[ignore = "needs initdb, pg_ctl and pg_trgm"]
        async fn drafts_on_postgres() {
            let cluster = Cluster::new();
            $(
                let db = cluster.database(stringify!($name)).await;
                boxed($name, db.clone()).await;
                db.close().await;
            )*
        }
    };
}
scenarios! {
    a_live_draft_is_kept_and_its_loss_too
    off_by_default
    versions_follow_the_text
    twenty_versions_keep_the_longest
    a_sent_draft_leaves_nothing
    a_draft_emptied_before_its_message_leaves_nothing
    a_draft_emptied_after_its_message_leaves_nothing
    another_message_leaves_the_draft_alone
    each_topic_has_its_own_draft
    no_filter_lets_an_excluded_draft_in
    each_account_has_its_own_draft
    a_message_takes_only_the_draft_of_its_field
    a_comment_takes_one_draft
    a_reply_in_a_thread_takes_the_draft_of_the_thread
    a_sent_message_takes_no_second_draft_that_is_emptied
    a_sent_message_takes_no_second_draft_that_the_list_lacks
    a_sent_message_that_comes_twice_takes_one_draft
    a_sent_message_that_comes_again_takes_no_later_draft
    a_sent_message_takes_no_second_draft_after_a_restart
    a_message_takes_no_draft_that_was_just_discarded
    a_sent_message_is_forgotten_after_the_retention
    a_forgotten_message_takes_no_other_draft
    a_longer_retention_brings_no_forgotten_message_back
    a_damaged_date_lets_no_message_take_a_draft
    a_message_is_too_old_before_it_is_forgotten
    a_message_older_than_the_draft_is_another_one
    a_draft_emptied_a_second_after_its_message_leaves_nothing
    an_answer_on_its_way_brings_no_sent_draft_back
    an_unrelated_message_hides_no_draft_on_its_way
    an_imported_message_takes_no_newer_draft
    nothing_touches_drafts_while_they_are_off
    a_version_never_outlives_its_draft
    an_active_draft_does_not_expire
    the_list_of_telegram_corrects_the_archive
    a_missing_thread_is_gone_however_many_are_listed
    an_old_list_changes_nothing_newer
    a_draft_that_is_excluded_later_stays
    a_missing_draft_of_a_group_without_a_row
    an_option_changed_in_the_same_second_is_stored
    a_message_after_a_dated_clear_is_another_one
    a_dated_clear_keeps_the_date_of_its_draft
    a_late_draft_does_not_undo_a_dated_clear
    a_date_from_the_list_limits_the_message
    a_dated_clear_takes_only_a_message_just_before_it
    a_stored_draft_waits_until_its_state_is_known
    a_waiting_message_takes_only_the_draft_it_waits_for
    a_waiting_message_that_comes_again_takes_no_other_draft
    a_waiting_message_that_comes_with_another_header_takes_no_other_draft
    a_message_that_waited_without_a_header_takes_no_draft_of_a_thread
    a_waiting_message_explains_no_other_draft_that_is_emptied
    a_message_that_waited_in_vain_takes_no_other_draft
    a_message_waits_as_long_as_the_state_of_its_draft_is_unknown
    a_stale_update_tells_nothing_about_a_stored_draft
    only_the_drafts_of_an_earlier_run_are_tracked
    an_excluded_draft_has_no_known_state
    an_earlier_date_from_the_list_corrects_a_known_one
    a_sent_message_of_an_unknown_type_obeys_the_exclusions
    a_sent_message_takes_no_draft_after_its_chat_was_removed
}

fn on() -> Config {
    config(&[("LISTEN_DRAFTS", "true")])
}

async fn open<'a>(db: &Database, config: &'a Config, owner: i64) -> Listener<'a> {
    Listener::open(db.clone(), config.for_account(1).unwrap(), owner)
        .await
        .unwrap()
}

/// A listener to which Telegram has told the state of every stored draft.
async fn informed<'a>(db: &Database, config: &'a Config, owner: i64) -> Listener<'a> {
    let mut l = open(db, config, owner).await;
    l.unreconciled.slots.clear();
    l
}

fn peer(chat: i64) -> e::Peer {
    PeerId::from_bot_api_dialog_id(chat).unwrap().into()
}

fn text(message: &str, date: i64) -> e::DraftMessage {
    t::DraftMessage {
        no_webpage: false,
        invert_media: false,
        reply_to: None,
        message: message.into(),
        entities: None,
        media: None,
        date: i32::try_from(date).unwrap(),
        effect: None,
        suggested_post: None,
        rich_message: None,
    }
    .into()
}

fn empty() -> e::DraftMessage {
    t::DraftMessageEmpty { date: None }.into()
}

fn emptied(date: i32) -> e::DraftMessage {
    t::DraftMessageEmpty { date: Some(date) }.into()
}

fn in_topic(chat: i64, top: Option<i32>, draft: e::DraftMessage) -> t::UpdateDraftMessage {
    t::UpdateDraftMessage {
        peer: peer(chat),
        top_msg_id: top,
        saved_peer_id: None,
        draft,
    }
}

fn update(chat: i64, draft: e::DraftMessage) -> t::UpdateDraftMessage {
    in_topic(chat, None, draft)
}

fn sent(chat: i64, id: i32, body: &str) -> t::Message {
    let mut m = message(peer(chat), id, None);
    (m.out, m.message) = (true, body.into());
    m.date = i32::try_from(Utc::now().timestamp()).unwrap();
    m
}

/// The header of an answer to message `id`, or of a message in topic `id`.
fn answer(id: i32, forum_topic: bool) -> e::MessageReplyHeader {
    t::MessageReplyHeader {
        reply_to_scheduled: false,
        forum_topic,
        quote: false,
        reply_to_msg_id: Some(id),
        reply_to_peer_id: None,
        reply_from: None,
        reply_media: None,
        reply_to_top_id: None,
        quote_text: None,
        quote_entities: None,
        quote_offset: None,
        todo_item_id: None,
        poll_option: None,
        quote_rich: None,
        reply_to_ephemeral: false,
    }
    .into()
}

async fn live(l: &mut Listener<'_>, updates: Vec<e::Update>) {
    let envelope = batch(updates, vec![], vec![]);
    l.apply(&mut Files, &envelope).await.unwrap();
}

/// One draft update `second` seconds after now.
async fn type_at(l: &mut Listener<'_>, chat: i64, body: &str, second: i64) {
    let at = Utc::now().naive_utc() + TimeDelta::seconds(second);
    let draft = update(chat, text(body, at.and_utc().timestamp()));
    l.draft(&draft, &Peers::new(&[], &[]), at).await.unwrap();
}

async fn drafts(db: &Database) -> String {
    let sql = "SELECT status||':'||latest_text FROM drafts ORDER BY account_id,chat_id,top_msg_id";
    list(db, sql).await
}

async fn versions(db: &Database) -> String {
    let sql = "SELECT reason||':'||text FROM draft_versions ORDER BY captured_at,id";
    list(db, sql).await
}

fn all(list: Vec<t::UpdateDraftMessage>) -> Drafts {
    Drafts {
        drafts: list,
        users: vec![],
        chats: vec![],
    }
}

async fn a_live_draft_is_kept_and_its_loss_too(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let body = "One 😀 \"quoted\" <b>text</b>";
    let e::DraftMessage::Message(mut draft) = text(body, 1_700_000_000) else {
        unreachable!()
    };
    let bold = t::MessageEntityBold {
        offset: 0,
        length: 3,
    };
    draft.entities = Some(vec![bold.into()]);
    let mut reply = vec![0; 4];
    reply.extend(5_i32.to_bytes());
    let reply = t::InputReplyToMessage::from_bytes(&reply).unwrap();
    draft.reply_to = Some(reply.into());
    (draft.no_webpage, draft.invert_media) = (true, true);
    live(&mut l, vec![update(7, draft.into()).into()]).await;
    assert_eq!(drafts(&db).await, format!("active:{body}"));
    assert_eq!(versions(&db).await, format!("initial:{body}"));
    let stored = "SELECT entities_json||reply_to_json||CAST(no_webpage+invert_media AS TEXT)
        ||CAST(char_length AS TEXT) FROM
        (SELECT d.*,v.char_count AS char_length FROM drafts d JOIN draft_versions v ON v.chat_id=d.chat_id) x
        WHERE cleared_at IS NULL AND expires_at IS NULL";
    let expected = r#"[{"_":"MessageEntityBold","offset":0,"length":3}]{"reply_to_msg_id":5,"top_msg_id":null,"quote_text":null}226"#;
    assert_eq!(list(&db, stored).await, expected);
    live(&mut l, vec![update(7, empty()).into()]).await;
    assert_eq!(drafts(&db).await, format!("cleared:{body}"));
    // The newest version has the text already, and both expire together.
    assert_eq!(versions(&db).await, format!("initial:{body}"));
    let together = "SELECT CAST(count(*) AS TEXT) FROM drafts d JOIN draft_versions v
        ON v.expires_at=d.expires_at AND d.cleared_at IS NULL";
    assert_eq!(list(&db, together).await, "1");
    // A second removal finds nothing to do, nor does one of an unknown draft.
    live(
        &mut l,
        vec![update(7, empty()).into(), update(8, empty()).into()],
    )
    .await;
    assert_eq!(drafts(&db).await, format!("cleared:{body}"));
    // The same field is used again.
    type_at(&mut l, 7, "Another", 0).await;
    assert_eq!(drafts(&db).await, "active:Another");
    let reopened = "SELECT status FROM drafts
        WHERE expires_at IS NULL AND cleared_at IS NULL AND entities_json IS NULL";
    assert_eq!(list(&db, reopened).await, "active");
    // Nothing of it is a message.
    let messages = "SELECT CAST(count(*) AS TEXT) FROM messages";
    assert_eq!(list(&db, messages).await, "0");
}

/// The messages of the archive that took a draft, or waited for one in vain.
async fn consumed(db: &Database) -> String {
    let sql = "SELECT CAST(chat_id AS TEXT)||':'||CAST(message_id AS TEXT) FROM draft_consumptions
        ORDER BY chat_id,message_id";
    list(db, sql).await
}

/// The date before which no message takes a draft any more.
async fn floor(db: &Database) -> String {
    let sql = "SELECT value FROM metadata WHERE key='listener_drafts_forgotten_before'";
    list(db, sql).await
}

const NOTHING: &str = "DELETE FROM drafts; DELETE FROM messages; DELETE FROM draft_consumptions;
    DELETE FROM metadata WHERE key='listener_drafts_forgotten_before'";

async fn off_by_default(db: Database) {
    let cfg = config(&[]);
    let mut l = open(&db, &cfg, 100).await;
    live(&mut l, vec![update(7, text(DRAFT, 10)).into()]).await;
    assert_eq!(drafts(&db).await, "");
}

async fn versions_follow_the_text(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    type_at(&mut l, 7, "  \n", 0).await;
    assert_eq!(drafts(&db).await, "");
    type_at(&mut l, 7, "A long", 0).await;
    type_at(&mut l, 7, "A long thought", 10).await;
    assert_eq!(versions(&db).await, "initial:A long");
    type_at(&mut l, 7, DRAFT, 70).await;
    let mut expected = format!("initial:A long,checkpoint:{DRAFT}");
    assert_eq!(versions(&db).await, expected);
    // The text of the last seconds is not in a version yet. The cut keeps it.
    let more = format!("{DRAFT}, and more");
    type_at(&mut l, 7, &more, 75).await;
    type_at(&mut l, 7, "A", 80).await;
    expected += &format!(",before_shrink:{more}");
    assert_eq!(versions(&db).await, expected);
    // The next cut finds the same newest version.
    type_at(&mut l, 7, &more, 85).await;
    type_at(&mut l, 7, "A", 90).await;
    assert_eq!(versions(&db).await, expected);
    let pasted = "p".repeat(400);
    type_at(&mut l, 7, &pasted, 95).await;
    expected += &format!(",growth:{pasted}");
    assert_eq!(versions(&db).await, expected);
    // An update that Telegram sent earlier arrives late.
    let late = update(7, text("late", 1_700_000_000));
    let at = Utc::now().naive_utc() + TimeDelta::seconds(200);
    l.draft(&late, &Peers::new(&[], &[]), at).await.unwrap();
    assert_eq!(drafts(&db).await, format!("active:{pasted}"));
    // The end keeps what no version has.
    type_at(&mut l, 7, "The end", 100).await;
    let at = Utc::now().naive_utc() + TimeDelta::seconds(110);
    let gone = update(7, empty());
    l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
    assert_eq!(versions(&db).await, expected + ",cleared:The end");
}

async fn twenty_versions_keep_the_longest(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    for step in 0..30 {
        let body = match step {
            3 => format!("step {step} {}", "x".repeat(240)),
            _ => format!("step {step}"),
        };
        type_at(&mut l, 7, &body, step * 61).await;
    }
    let kept = "SELECT substr(text,1,7) FROM draft_versions ORDER BY captured_at,id";
    let kept = list(&db, kept).await;
    let expected: Vec<_> = std::iter::once("step 3 ".to_owned())
        .chain((11..30).map(|step| format!("step {step}")))
        .collect();
    assert_eq!(kept, expected.join(","));
}

async fn a_sent_draft_leaves_nothing(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let long = "One sentence that is part of a very long text. ".repeat(110);
    for (id, body) in [
        (1, DRAFT.to_owned()),
        (2, DRAFT.replace("nobody", "noboddy")),
        (3, long[..4096].to_owned()),
    ] {
        type_at(&mut l, 7, if id == 3 { &long } else { DRAFT }, 0).await;
        assert_ne!(drafts(&db).await, "", "{id}");
        let updates = vec![new(sent(7, id, &body)), update(7, empty()).into()];
        live(&mut l, updates).await;
        assert_eq!(drafts(&db).await, "", "{id}");
        assert_eq!(versions(&db).await, "", "{id}");
    }
    // Also when new messages are not stored.
    let cfg = config(&[("LISTEN_DRAFTS", "true"), ("LISTEN_NEW_MESSAGES", "false")]);
    let mut l = open(&db, &cfg, 100).await;
    type_at(&mut l, 7, DRAFT, 0).await;
    live(&mut l, vec![new(sent(7, 4, DRAFT))]).await;
    assert_eq!(drafts(&db).await, "");
}

async fn a_draft_emptied_before_its_message_leaves_nothing(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    type_at(&mut l, 7, DRAFT, 0).await;
    live(&mut l, vec![update(7, empty()).into()]).await;
    assert_eq!(drafts(&db).await, format!("cleared:{DRAFT}"));
    live(&mut l, vec![new(sent(7, 1, DRAFT))]).await;
    assert_eq!(drafts(&db).await, "");
    assert_eq!(versions(&db).await, "");
    // Much later, the same words are another message.
    type_at(&mut l, 7, DRAFT, -90).await;
    let gone = update(7, empty());
    let at = Utc::now().naive_utc() - TimeDelta::seconds(80);
    run(&db, "DELETE FROM messages").await;
    l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
    live(&mut l, vec![new(sent(7, 2, DRAFT))]).await;
    assert_eq!(drafts(&db).await, format!("cleared:{DRAFT}"));
}

async fn a_draft_emptied_after_its_message_leaves_nothing(db: Database) {
    // Another program stored the message, so no update told of it.
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    live(&mut l, vec![new(sent(7, 1, DRAFT))]).await;
    type_at(&mut l, 7, DRAFT, -5).await;
    live(&mut l, vec![update(7, empty()).into()]).await;
    assert_eq!(drafts(&db).await, "");
    // A message of last week does not take the draft of today away.
    type_at(&mut l, 7, DRAFT, 0).await;
    run(&db, "UPDATE messages SET date='2020-01-01 00:00:00.000000'").await;
    live(&mut l, vec![update(7, empty()).into()]).await;
    assert_eq!(drafts(&db).await, format!("cleared:{DRAFT}"));
}

async fn another_message_leaves_the_draft_alone(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let long = DRAFT.repeat(50);
    type_at(&mut l, 7, &long, 0).await;
    let mut received = sent(7, 2, &long);
    received.out = false;
    let mut old = sent(7, 3, &long);
    old.date -= 3600;
    let other = sent(8, 4, &long);
    let updates = [sent(7, 1, "ok"), received, old, other];
    live(&mut l, updates.map(new).to_vec()).await;
    assert_eq!(drafts(&db).await, format!("active:{long}"));
}

/// The supergroup `GROUP`.
fn room() -> e::Chat {
    let mut bytes = vec![0; 8];
    bytes.extend(9_i64.to_bytes());
    bytes.extend("Room".to_owned().to_bytes());
    bytes.extend(e::ChatPhoto::Empty.to_bytes());
    bytes.extend(1_i32.to_bytes());
    let mut group = t::Channel::from_bytes(&bytes).unwrap();
    group.megagroup = true;
    e::Chat::Channel(group)
}

async fn each_topic_has_its_own_draft(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let topic = |top| in_topic(GROUP, top, text(DRAFT, 1_700_000_000));
    let saved = |id| {
        let mut draft = topic(None);
        draft.saved_peer_id = Some(peer(id));
        draft
    };
    // The kind of the group decides if it is archived.
    let chats = vec![room()];
    let updates = vec![topic(None).into(), topic(Some(5)).into(), saved(21).into()];
    let envelope = batch(updates, vec![], chats.clone());
    l.apply(&mut Files, &envelope).await.unwrap();
    let slots = "SELECT CAST(top_msg_id AS TEXT)||'/'||CAST(saved_peer_id AS TEXT) FROM drafts
        ORDER BY top_msg_id,saved_peer_id";
    assert_eq!(list(&db, slots).await, "0/0,0/21,5/0");
    let mut m = sent(GROUP, 30, DRAFT);
    m.reply_to = Some(answer(5, true));
    let envelope = batch(vec![new(m)], vec![], chats);
    l.apply(&mut Files, &envelope).await.unwrap();
    assert_eq!(list(&db, slots).await, "0/0,0/21");
}

/// Each filter holds for a live draft and for one that only the complete list
/// has. Every check starts with a listener that saw no change yet: the list
/// skips the drafts that changed since its request.
async fn no_filter_lets_an_excluded_draft_in(db: Database) {
    let named = |id, name: &str| {
        let mut user = values::user(id, "");
        user.first_name = Some(name.into());
        e::User::User(user)
    };
    let users = vec![named(7, "Ana"), named(8, "Secret club")];
    let both = [7, 8].map(|chat| update(chat, text(DRAFT, 1_700_000_000)));
    let chats = "SELECT CAST(chat_id AS TEXT) FROM drafts ORDER BY chat_id";
    for (filter, kept) in [
        (("GLOBAL_EXCLUDE_CHAT_IDS", "8"), "7"),
        (("PRIVATE_EXCLUDE_CHAT_IDS", "8"), "7"),
        (("PRIVATE_INCLUDE_FOLDER_IDS", "1"), "7"),
        (("EXCLUDE_CHAT_TITLE_PATTERNS", "Secret*"), "7"),
        (("SKIP_TOPIC_IDS", "8:1"), "7"),
        // Without a filter both are kept, so each line above can fail.
        (("CHAT_TYPES", "private"), "7,8"),
    ] {
        let cfg = config(&[("LISTEN_DRAFTS", "true"), filter]);
        let folder = ta_config::FolderIncludeSnapshot {
            private_ids: [7].into(),
            ..Default::default()
        };
        let account = cfg.for_account(1).unwrap();
        account.update_folder_resolved_chat_ids(folder);
        let mut l = open(&db, &cfg, 100).await;
        let mut complete = all(both.to_vec());
        complete.users = users.clone();
        let at = Utc::now().naive_utc();
        l.apply_drafts(&complete, at).await.unwrap();
        assert_eq!(list(&db, chats).await, kept, "list, {filter:?}");
        run(&db, "DELETE FROM drafts").await;
        let mut l = open(&db, &cfg, 100).await;
        let updates = both.clone().map(e::Update::from).to_vec();
        let envelope = batch(updates, users.clone(), vec![]);
        l.apply(&mut Files, &envelope).await.unwrap();
        assert_eq!(list(&db, chats).await, kept, "live, {filter:?}");
        run(&db, "DELETE FROM drafts").await;
    }
}

async fn each_account_has_its_own_draft(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let mut other = open(&db, &cfg, 200).await;
    for l in [&mut l, &mut other] {
        type_at(l, 7, DRAFT, 0).await;
    }
    // One account sends its text. The other one still has it.
    live(&mut l, vec![new(sent(7, 1, DRAFT))]).await;
    let accounts = "SELECT CAST(account_id AS TEXT) FROM drafts";
    assert_eq!(list(&db, accounts).await, other.account_id().to_string());
    let accounts = "SELECT CAST(account_id AS TEXT) FROM draft_versions";
    assert_eq!(list(&db, accounts).await, other.account_id().to_string());
}

/// The fields of Saved Messages: the main one, and those of two chats inside.
const SAVED: i64 = 100;
const FIELDS: &str = "SELECT CAST(chat_id AS TEXT)||'/'||CAST(top_msg_id AS TEXT)||'/'
    ||CAST(saved_peer_id AS TEXT)||':'||status FROM drafts ORDER BY chat_id,top_msg_id,saved_peer_id";

/// The same text a minute ago in several fields: `(chat, topic, inner chat)`.
async fn type_same(l: &mut Listener<'_>, fields: &[(i64, Option<i32>, Option<i64>)]) {
    let at = Utc::now().naive_utc() - TimeDelta::seconds(60);
    for (chat, top, inner) in fields {
        let mut draft = in_topic(*chat, *top, text(DRAFT, at.and_utc().timestamp()));
        draft.saved_peer_id = inner.map(peer);
        l.draft(&draft, &Peers::new(&[], &[]), at).await.unwrap();
    }
}

/// Another program stores this message, and then Telegram lists no draft.
async fn reconcile_after(db: &Database, m: t::Message) {
    let off = config(&[]);
    live(&mut open(db, &off, SAVED).await, vec![new(m)]).await;
    let cfg = on();
    let mut l = open(db, &cfg, SAVED).await;
    let at = Utc::now().naive_utc();
    l.apply_drafts(&all(vec![]), at).await.unwrap();
}

async fn a_message_takes_only_the_draft_of_its_field(db: Database) {
    let cfg = on();
    let same = [
        (SAVED, None, None),
        (SAVED, None, Some(21)),
        (SAVED, None, Some(22)),
    ];
    for (inner, live_left, list_left) in [
        (
            None,
            "100/0/21:active,100/0/22:active",
            "100/0/21:cleared,100/0/22:cleared",
        ),
        // Telegram files the owner's own notes under the owner.
        (
            Some(SAVED),
            "100/0/21:active,100/0/22:active",
            "100/0/21:cleared,100/0/22:cleared",
        ),
        (
            Some(21),
            "100/0/0:active,100/0/22:active",
            "100/0/0:cleared,100/0/22:cleared",
        ),
        (
            Some(23),
            "100/0/0:active,100/0/21:active,100/0/22:active",
            "100/0/0:cleared,100/0/21:cleared,100/0/22:cleared",
        ),
    ] {
        let mut m = sent(SAVED, 1, DRAFT);
        m.saved_peer_id = inner.map(peer);
        let mut l = open(&db, &cfg, SAVED).await;
        type_same(&mut l, &same).await;
        live(&mut l, vec![new(m.clone())]).await;
        assert_eq!(list(&db, FIELDS).await, live_left, "live {inner:?}");
        run(&db, NOTHING).await;
        type_same(&mut l, &same).await;
        reconcile_after(&db, m).await;
        assert_eq!(list(&db, FIELDS).await, list_left, "list {inner:?}");
        run(&db, NOTHING).await;
    }
}

async fn a_comment_takes_one_draft(db: Database) {
    // Outside a forum, a comment and an answer in the main field look the same.
    let cfg = on();
    let mut m = sent(SAVED, 9, DRAFT);
    m.reply_to = Some(answer(5, false));
    let mut l = open(&db, &cfg, SAVED).await;
    let same = [(SAVED, None, None), (SAVED, Some(5), None)];
    type_same(&mut l, &same).await;
    live(&mut l, vec![new(m.clone())]).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    m.id = 10;
    live(&mut l, vec![new(m.clone())]).await;
    assert_eq!(list(&db, FIELDS).await, "");
    run(&db, "DELETE FROM messages").await;
    type_same(&mut l, &same).await;
    m.id = 11;
    reconcile_after(&db, m).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:cleared");
}

/// The main field and a comment thread, with the same text in both.
const BOTH: [(i64, Option<i32>, Option<i64>); 2] = [(SAVED, None, None), (SAVED, Some(5), None)];

/// A message in comment thread 5 that answers message 9 of that thread.
fn comment(id: i32) -> t::Message {
    let mut m = sent(SAVED, id, DRAFT);
    let mut header = answer(9, false);
    if let e::MessageReplyHeader::Header(header) = &mut header {
        header.reply_to_top_id = Some(5);
    }
    m.reply_to = Some(header);
    m
}

async fn empty_field(l: &mut Listener<'_>, top: Option<i32>) {
    live(l, vec![in_topic(SAVED, top, empty()).into()]).await;
}

async fn a_reply_in_a_thread_takes_the_draft_of_the_thread(db: Database) {
    let (cfg, off) = (on(), config(&[]));
    let mut l = open(&db, &cfg, SAVED).await;
    type_same(&mut l, &BOTH).await;
    live(&mut l, vec![new(comment(10))]).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    run(&db, "DELETE FROM drafts; DELETE FROM messages").await;
    // From here on only the stored message tells where it was written.
    type_same(&mut l, &BOTH).await;
    reconcile_after(&db, comment(11)).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:cleared");
    run(&db, "DELETE FROM drafts; DELETE FROM messages").await;
    type_same(&mut l, &BOTH).await;
    live(&mut open(&db, &off, SAVED).await, vec![new(comment(12))]).await;
    empty_field(&mut l, None).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:cleared,100/5/0:active");
    empty_field(&mut l, Some(5)).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:cleared");
}

/// The draft of the main field is lost, with its version, and both expire.
async fn main_field_is_lost(db: &Database) {
    assert_eq!(list(db, FIELDS).await, "100/0/0:cleared");
    let kept = "SELECT v.reason||':'||v.text FROM drafts d JOIN draft_versions v
        ON v.chat_id=d.chat_id AND v.top_msg_id=d.top_msg_id AND v.expires_at=d.expires_at";
    assert_eq!(list(db, kept).await, format!("initial:{DRAFT}"));
}

async fn a_sent_message_takes_no_second_draft_that_is_emptied(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    type_same(&mut l, &BOTH).await;
    live(&mut l, vec![new(comment(10))]).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    empty_field(&mut l, None).await;
    main_field_is_lost(&db).await;
    // The same when an emptied field finds the message first.
    run(&db, "DELETE FROM drafts; DELETE FROM messages").await;
    type_same(&mut l, &BOTH).await;
    let off = config(&[]);
    live(&mut open(&db, &off, SAVED).await, vec![new(comment(11))]).await;
    empty_field(&mut l, Some(5)).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    empty_field(&mut l, None).await;
    main_field_is_lost(&db).await;
}

async fn a_sent_message_takes_no_second_draft_that_the_list_lacks(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    type_same(&mut l, &BOTH).await;
    live(&mut l, vec![new(comment(10))]).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    // The next request goes out, so no change counts any more.
    l.drafts = crate::drafts::Lists::default();
    let at = Utc::now().naive_utc();
    l.apply_drafts(&all(vec![]), at).await.unwrap();
    main_field_is_lost(&db).await;
}

async fn a_sent_message_that_comes_twice_takes_one_draft(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    type_same(&mut l, &BOTH).await;
    for _ in 0..2 {
        live(&mut l, vec![new(comment(10))]).await;
        assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    }
}

async fn a_sent_message_that_comes_again_takes_no_later_draft(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let mut m = sent(7, 1, DRAFT);
    m.date -= 10;
    type_at(&mut l, 7, DRAFT, -12).await;
    live(&mut l, vec![new(m.clone())]).await;
    assert_eq!(drafts(&db).await, "");
    // The same words again, in the second of the message. They are lost soon
    // after it, so the dates alone do not tell.
    let again = update(7, text(DRAFT, m.date.into()));
    live(&mut l, vec![again.into()]).await;
    let gone = t::DraftMessageEmpty {
        date: Some(m.date + 6),
    };
    live(&mut l, vec![update(7, gone.into()).into()]).await;
    let lost = format!("cleared:{DRAFT}");
    assert_eq!(drafts(&db).await, lost);
    live(&mut l, vec![new(m.clone())]).await;
    assert_eq!(drafts(&db).await, lost);
    live(&mut informed(&db, &cfg, 100).await, vec![new(m)]).await;
    assert_eq!(drafts(&db).await, lost);
    assert_eq!(versions(&db).await, format!("initial:{DRAFT}"));
    assert_eq!(consumed(&db).await, "7:1");
}

async fn a_sent_message_takes_no_second_draft_after_a_restart(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    type_same(&mut l, &BOTH).await;
    live(&mut l, vec![new(comment(10))]).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    drop(l);
    let mut l = open(&db, &cfg, SAVED).await;
    let at = Utc::now().naive_utc();
    l.apply_drafts(&all(vec![]), at).await.unwrap();
    main_field_is_lost(&db).await;
    assert_eq!(consumed(&db).await, "100:10");
}

/// The owner discards the draft in the viewer while its message arrives. The
/// viewer has the lock first.
async fn a_message_takes_no_draft_that_was_just_discarded(db: Database) {
    // A database in memory has one connection, so nobody can hold its lock.
    let dir = tempfile::tempdir().unwrap();
    let db = match db {
        Database::Sqlite(_) => {
            let url = format!("sqlite:///{}/archive.db", dir.path().display());
            let db = Database::connect(&url).await.unwrap();
            db.migrate().await.unwrap();
            db
        }
        db => db,
    };
    let (cfg, off) = (on(), config(&[]));
    type_at(&mut open(&db, &cfg, 100).await, 7, DRAFT, -60).await;
    let m = sent(7, 1, DRAFT);
    live(&mut open(&db, &off, 100).await, vec![new(m.clone())]).await;
    // The request goes out now, so no change counts yet.
    let mut l = informed(&db, &cfg, 100).await;
    let then = Utc::now().timestamp() - 60;
    let answer = all(vec![update(7, text(DRAFT, then))]);
    let at = Utc::now().naive_utc();
    let nobody = Peers::new(&[], &[]);
    macro_rules! discard {
        ($tx:ident) => {{
            let late = async {
                // The listener now waits for the lock.
                tokio::time::sleep(Duration::from_millis(300)).await;
                for sql in ["DELETE FROM draft_versions", "DELETE FROM drafts"] {
                    sqlx::query(sql).execute(&mut *$tx).await.unwrap();
                }
                $tx.commit().await.unwrap();
            };
            tokio::join!(l.draft_sent(&m, &nobody, at), late).0.unwrap();
        }};
    }
    match &db {
        Database::Sqlite(p) => {
            let mut tx = ta_db::begin_write(p).await.unwrap();
            discard!(tx);
        }
        Database::Postgres(p) => {
            let mut tx = p.begin().await.unwrap();
            let lock = "SELECT id FROM accounts WHERE id=1 FOR UPDATE";
            sqlx::query(lock).execute(&mut *tx).await.unwrap();
            discard!(tx);
        }
    }
    assert_eq!(drafts(&db).await, "");
    // The message changed nothing, so the answer on its way is still news.
    l.apply_drafts(&answer, at).await.unwrap();
    assert_eq!(drafts(&db).await, format!("active:{DRAFT}"));
    assert_eq!(consumed(&db).await, "");
    // The next list lacks the draft, and the message can still take it.
    l.drafts = crate::drafts::Lists::default();
    l.apply_drafts(&all(vec![]), at).await.unwrap();
    assert_eq!(drafts(&db).await, "");
    assert_eq!(consumed(&db).await, "7:1");
}

async fn a_sent_message_is_forgotten_after_the_retention(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    type_at(&mut l, 7, DRAFT, 0).await;
    live(&mut l, vec![new(sent(7, 1, DRAFT))]).await;
    for (days, left) in [(6, "7:1"), (8, "")] {
        let now = Utc::now().naive_utc() + TimeDelta::days(days);
        l.draft_sweeper().sweep(now).await;
        assert_eq!(consumed(&db).await, left, "{days}");
    }
}

/// The main field and thread 5 have the same text, and the comment took the
/// draft of the thread. Then the sweep forgets that.
async fn a_forgotten_message_takes_no_other_draft(db: Database) {
    let cfg = on();
    let mut found = vec![];
    for path in ["live", "list", "empty"] {
        let mut l = open(&db, &cfg, SAVED).await;
        type_same(&mut l, &BOTH[1..]).await;
        // The other draft is as old, but the listener got it a day later. So
        // its version is still there after the sweep.
        let now = Utc::now();
        let main = update(SAVED, text(DRAFT, now.timestamp() - 60));
        let at = now.naive_utc() + TimeDelta::days(1);
        l.draft(&main, &Peers::new(&[], &[]), at).await.unwrap();
        assert_eq!(list(&db, FIELDS).await, "100/0/0:active,100/5/0:active");
        let m = comment(10);
        live(&mut l, vec![new(m.clone())]).await;
        assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
        assert_eq!(consumed(&db).await, "100:10");
        let later = now + TimeDelta::days(7) + TimeDelta::hours(1);
        let _clock = ta_clock::fix(later);
        l.draft_sweeper().sweep(later.naive_utc()).await;
        assert_eq!(consumed(&db).await, "", "{path}");
        // These came before the sweep and had to wait.
        let at = now.naive_utc() + TimeDelta::days(6);
        l.drafts = crate::drafts::Lists::default();
        if path == "live" {
            live(&mut l, vec![new(m)]).await;
        } else if path == "list" {
            l.apply_drafts(&all(vec![]), at).await.unwrap();
        } else {
            let gone = t::DraftMessageEmpty {
                date: Some(m.date + 1),
            };
            let gone = update(SAVED, gone.into());
            l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
        }
        let (fields, kept) = (list(&db, FIELDS).await, versions(&db).await);
        found.push(format!("{path}: {fields} {kept}"));
        run(&db, NOTHING).await;
    }
    let expected = [
        format!("live: 100/0/0:active initial:{DRAFT}"),
        format!("list: 100/0/0:cleared initial:{DRAFT}"),
        format!("empty: 100/0/0:cleared initial:{DRAFT}"),
    ];
    assert_eq!(found, expected);
}

/// The sweep forgot the message with a retention of 7 days. Then the listener
/// starts with a longer one, for which the message is not too old.
async fn a_longer_retention_brings_no_forgotten_message_back(db: Database) {
    let cfg = on();
    let mut found = vec![];
    let mut expected = vec![];
    for days in ["14", "36500"] {
        let longer = config(&[("LISTEN_DRAFTS", "true"), ("DRAFT_RETENTION_DAYS", days)]);
        for (path, status) in [
            ("live", "active"),
            ("list", "cleared"),
            ("empty", "cleared"),
        ] {
            let mut l = open(&db, &cfg, SAVED).await;
            type_same(&mut l, &BOTH[1..]).await;
            // As old as the other draft, but its version outlives the sweep.
            let now = Utc::now();
            let main = update(SAVED, text(DRAFT, now.timestamp() - 60));
            let at = now.naive_utc() + TimeDelta::days(2);
            l.draft(&main, &Peers::new(&[], &[]), at).await.unwrap();
            let m = comment(10);
            live(&mut l, vec![new(m.clone())]).await;
            assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
            assert_eq!(consumed(&db).await, "100:10");
            let later = now + TimeDelta::days(8);
            let _clock = ta_clock::fix(later);
            l.draft_sweeper().sweep(later.naive_utc()).await;
            assert_eq!(consumed(&db).await, "");
            let before = floor(&db).await;
            drop(l);
            let mut l = informed(&db, &longer, SAVED).await;
            // This sweep forgets less than the last one.
            let took = "INSERT INTO draft_consumptions(account_id,chat_id,message_id,consumed_at)
                VALUES(1,7,1,'1900-01-01 00:00:00.000000')";
            run(&db, took).await;
            l.draft_sweeper().sweep(later.naive_utc()).await;
            assert_eq!(consumed(&db).await, "", "{days}");
            assert_eq!(floor(&db).await, before, "{days}");
            let at = later.naive_utc();
            if path == "live" {
                live(&mut l, vec![new(m)]).await;
            } else if path == "list" {
                l.apply_drafts(&all(vec![]), at).await.unwrap();
            } else {
                let gone = t::DraftMessageEmpty {
                    date: Some(m.date + 1),
                };
                let gone = update(SAVED, gone.into());
                l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
            }
            let (fields, kept) = (list(&db, FIELDS).await, versions(&db).await);
            found.push(format!("{days} {path}: {fields} {kept}"));
            expected.push(format!("{days} {path}: 100/0/0:{status} initial:{DRAFT}"));
            if path == "live" {
                // A message that the sweep cannot have forgotten still counts.
                let mut m = sent(SAVED, 11, DRAFT);
                m.date += 2 * 86_400;
                live(&mut l, vec![new(m)]).await;
                assert_eq!(list(&db, FIELDS).await, "", "{days}");
            }
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

async fn a_damaged_date_lets_no_message_take_a_draft(db: Database) {
    let cfg = on();
    for value in ["'x'", "NULL"] {
        let damaged = format!(
            "INSERT INTO metadata(key,value) VALUES('listener_drafts_forgotten_before',{value})"
        );
        run(&db, &damaged).await;
        let mut l = open(&db, &cfg, SAVED).await;
        type_same(&mut l, &BOTH[..1]).await;
        live(&mut l, vec![new(sent(SAVED, 10, DRAFT))]).await;
        assert_eq!(list(&db, FIELDS).await, "100/0/0:active", "{value}");
        empty_field(&mut l, None).await;
        main_field_is_lost(&db).await;
        run(&db, NOTHING).await;
    }
}

/// Seconds from the moment at which the message is exactly as old as the
/// retention. No sweep before that moment opens a gap.
async fn a_message_is_too_old_before_it_is_forgotten(db: Database) {
    let cfg = on();
    let clock = |m: &t::Message, second| {
        let date = chrono::DateTime::from_timestamp(m.date.into(), 0).unwrap();
        date + TimeDelta::days(7) + TimeDelta::seconds(second)
    };
    for (ahead, sweep, again) in [
        (0, 0, 0),
        (0, 1, 1),
        (0, 70, 70),
        // The clock was set back after the sweep.
        (0, 30, -30),
        // Telegram's clock is ahead of ours.
        (90, -20, -20),
    ] {
        let mut l = open(&db, &cfg, SAVED).await;
        type_same(&mut l, &BOTH).await;
        let mut m = comment(10);
        m.date += ahead;
        live(&mut l, vec![new(m.clone())]).await;
        assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
        let now = clock(&m, sweep).naive_utc();
        l.draft_sweeper().sweep(now).await;
        let _clock = ta_clock::fix(clock(&m, again));
        live(&mut l, vec![new(m)]).await;
        let left = list(&db, FIELDS).await;
        assert_eq!(left, "100/0/0:active", "{ahead} {sweep} {again}");
        run(&db, NOTHING).await;
    }
    // One that took nothing yet counts for exactly the retention.
    for (second, left) in [(-1, ""), (0, ""), (1, "100/0/0:active")] {
        let mut l = open(&db, &cfg, SAVED).await;
        type_same(&mut l, &BOTH[..1]).await;
        let m = sent(SAVED, 10, DRAFT);
        let _clock = ta_clock::fix(clock(&m, second));
        live(&mut l, vec![new(m)]).await;
        assert_eq!(list(&db, FIELDS).await, left, "{second}");
        run(&db, NOTHING).await;
    }
}

/// Telegram dates messages and drafts with one clock. Only a draft without a
/// date is compared with ours, and then a minute of difference is allowed.
async fn a_message_older_than_the_draft_is_another_one(db: Database) {
    let (cfg, off) = (on(), config(&[]));
    let mut found = vec![];
    for path in ["list", "empty", "live"] {
        for (second, dated) in [
            (-30, true),
            (-10, true),
            (-1, true),
            (0, true),
            (1, true),
            (-10, false),
        ] {
            type_at(&mut open(&db, &cfg, SAVED).await, 7, DRAFT, 0).await;
            let saved = "SELECT CAST(draft_date AS TEXT) FROM drafts";
            let saved = list(&db, saved).await;
            let saved = chrono::NaiveDateTime::parse_from_str(&saved, "%F %T%.f").unwrap();
            if !dated {
                run(&db, "UPDATE drafts SET draft_date=NULL").await;
            }
            let mut m = sent(7, 1, DRAFT);
            m.date = i32::try_from(saved.and_utc().timestamp() + second).unwrap();
            let mut l = informed(&db, &cfg, SAVED).await;
            let at = Utc::now().naive_utc();
            if path == "live" {
                live(&mut l, vec![new(m)]).await;
            } else {
                live(&mut open(&db, &off, SAVED).await, vec![new(m)]).await;
            }
            if path == "list" {
                l.apply_drafts(&all(vec![]), at).await.unwrap();
            } else if path == "empty" {
                let gone = update(7, empty());
                l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
            }
            let left = list(&db, "SELECT status FROM drafts").await;
            found.push(format!("{path} {second} {dated}: {left}"));
            run(&db, NOTHING).await;
        }
    }
    let expected = [
        "list -30 true: cleared",
        "list -10 true: cleared",
        "list -1 true: cleared",
        "list 0 true: ",
        "list 1 true: ",
        "list -10 false: ",
        "empty -30 true: cleared",
        "empty -10 true: cleared",
        "empty -1 true: cleared",
        "empty 0 true: ",
        "empty 1 true: ",
        "empty -10 false: ",
        "live -30 true: active",
        "live -10 true: active",
        "live -1 true: active",
        "live 0 true: ",
        "live 1 true: ",
        "live -10 false: ",
    ];
    assert_eq!(found, expected);
}

async fn a_draft_emptied_a_second_after_its_message_leaves_nothing(db: Database) {
    // Telegram empties the draft of a message that it just dated, and this
    // update comes first. The draft then has the date at which it was emptied.
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    for (id, second, left) in [(1, 1, ""), (2, 30, "cleared")] {
        type_at(&mut l, 7, DRAFT, -5).await;
        let m = sent(7, id, DRAFT);
        let gone = t::DraftMessageEmpty {
            date: Some(m.date + second),
        };
        live(&mut l, vec![update(7, gone.into()).into(), new(m)]).await;
        let status = "SELECT status FROM drafts";
        assert_eq!(list(&db, status).await, left, "{second}");
    }
}

async fn an_unrelated_message_hides_no_draft_on_its_way(db: Database) {
    let cfg = on();
    // The request goes out now. The archive does not have the draft yet.
    let mut l = open(&db, &cfg, 100).await;
    let then = Utc::now().timestamp() - 60;
    let answer = all(vec![update(7, text(DRAFT, then))]);
    live(&mut l, vec![new(sent(7, 1, "ok"))]).await;
    let at = Utc::now().naive_utc();
    l.apply_drafts(&answer, at).await.unwrap();
    assert_eq!(drafts(&db).await, format!("active:{DRAFT}"));
    assert_eq!(versions(&db).await, format!("initial:{DRAFT}"));
}

async fn an_answer_on_its_way_brings_no_sent_draft_back(db: Database) {
    let cfg = on();
    type_at(&mut open(&db, &cfg, 100).await, 7, DRAFT, -60).await;
    // The request goes out now, so no change counts yet. Telegram answers with
    // the draft, and before the answer is stored the message goes out.
    let mut l = informed(&db, &cfg, 100).await;
    let then = Utc::now().timestamp() - 60;
    let answer = all(vec![update(7, text(DRAFT, then))]);
    live(&mut l, vec![new(sent(7, 1, DRAFT))]).await;
    assert_eq!(drafts(&db).await, "");
    let at = Utc::now().naive_utc();
    l.apply_drafts(&answer, at).await.unwrap();
    assert_eq!(drafts(&db).await, "");
    assert_eq!(versions(&db).await, "");
}

async fn an_imported_message_takes_no_newer_draft(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    let mut old = sent(7, 1, DRAFT);
    old.date -= 365 * 86_400;
    type_at(&mut l, 7, DRAFT, -5).await;
    reconcile_after(&db, old).await;
    // Its row is new, its date is not.
    let day = "SELECT CASE WHEN created_at>date THEN 'late' ELSE 'live' END FROM messages";
    assert_eq!(list(&db, day).await, "late");
    assert_eq!(drafts(&db).await, format!("cleared:{DRAFT}"));
    assert_eq!(versions(&db).await, format!("initial:{DRAFT}"));
    // The same when Telegram empties the draft while the listener runs.
    type_at(&mut l, 7, DRAFT, 0).await;
    live(&mut l, vec![update(7, empty()).into()]).await;
    assert_eq!(drafts(&db).await, format!("cleared:{DRAFT}"));
}

/// The requests and deletions beside the updates, until `done` or a second.
async fn work(db: &Database, config: &Config, done: &str) -> (String, usize) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = AtomicUsize::new(0);
    let mock = ta_telegram::mock::Mock::new(|_: &[u8]| {
        calls.fetch_add(1, Ordering::Relaxed);
        Err((400, "SYNTHETIC".into()))
    });
    let l = open(db, config, 100).await;
    let work = l.draft_work(mock.backup());
    let beside = async {
        if let Some(work) = work {
            work.await;
        }
        std::future::pending::<()>().await;
    };
    let until = async {
        while drafts(db).await != done {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        () = beside => unreachable!(),
        () = until => {}
        () = tokio::time::sleep(Duration::from_secs(1)) => {}
    }
    let left = format!("{}|{}", drafts(db).await, versions(db).await);
    (left, calls.load(Ordering::Relaxed))
}

async fn nothing_touches_drafts_while_they_are_off(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let month = 30 * 86_400;
    type_at(&mut l, 7, DRAFT, -month).await;
    let at = Utc::now().naive_utc() - TimeDelta::seconds(month - 60);
    let gone = update(7, empty());
    l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
    let took = "INSERT INTO draft_consumptions(account_id,chat_id,message_id,consumed_at)
        VALUES(1,7,1,'2020-01-01 00:00:00.000000')";
    run(&db, took).await;
    let kept = format!("cleared:{DRAFT}|initial:{DRAFT}");
    let off = config(&[]);
    assert_eq!(work(&db, &off, "").await, (kept, 0));
    assert_eq!(consumed(&db).await, "7:1");
    assert_eq!(floor(&db).await, "");
    // The same rows and the same work, with the setting on.
    let (left, calls) = work(&db, &cfg, "").await;
    assert_eq!((left.as_str(), calls), ("|", 1));
    assert_eq!(consumed(&db).await, "");
    assert_ne!(floor(&db).await, "");
}

async fn a_version_never_outlives_its_draft(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    type_at(&mut l, 7, DRAFT, 0).await;
    type_at(&mut l, 8, DRAFT, 0).await;
    run(&db, "DELETE FROM drafts WHERE chat_id=7").await;
    let left = "SELECT CAST(chat_id AS TEXT) FROM draft_versions";
    assert_eq!(list(&db, left).await, "8");
    let orphan = "INSERT INTO draft_versions(account_id,chat_id,text,char_count,reason,captured_at,expires_at)
        VALUES(1,7,'x',1,'initial','2026-01-01 00:00:00','2026-01-08 00:00:00')";
    let refused = match &db {
        Database::Sqlite(p) => sqlx::query(orphan).execute(p).await.map(drop),
        Database::Postgres(p) => sqlx::query(orphan).execute(p).await.map(drop),
    };
    let refused = refused.unwrap_err();
    let kind = refused.as_database_error().unwrap().kind();
    assert_eq!(kind, sqlx::error::ErrorKind::ForeignKeyViolation);
}

async fn an_active_draft_does_not_expire(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let day = 86_400;
    type_at(&mut l, 7, "first words", -8 * day).await;
    type_at(&mut l, 7, "later words", -6 * day).await;
    type_at(&mut l, 8, "an old text", -30 * day).await;
    l.draft_sweeper().sweep(Utc::now().naive_utc()).await;
    let kept = "active:later words,active:an old text";
    assert_eq!(drafts(&db).await, kept);
    assert_eq!(versions(&db).await, "checkpoint:later words");
    let at = Utc::now().naive_utc() - TimeDelta::days(2);
    let gone = update(7, empty());
    l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
    for (days, left) in [
        (4, "cleared:later words,active:an old text"),
        (6, "active:an old text"),
    ] {
        let now = Utc::now().naive_utc() + TimeDelta::days(days);
        l.draft_sweeper().sweep(now).await;
        assert_eq!(drafts(&db).await, left);
    }
    assert_eq!(versions(&db).await, "");
}

async fn the_list_of_telegram_corrects_the_archive(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    for chat in [7, 8, 9] {
        type_at(&mut l, chat, &format!("{DRAFT} {chat}"), -3600).await;
    }
    let at = Utc::now().naive_utc();
    let topic = in_topic(10, Some(5), text(DRAFT, 1_700_000_000));
    l.draft(&topic, &Peers::new(&[], &[]), at).await.unwrap();
    // Meanwhile 8 was sent, and 9 was removed.
    live(&mut l, vec![new(sent(8, 1, "hi"))]).await;
    let text_of_8 = format!("UPDATE messages SET text='{DRAFT} 8.'");
    run(&db, &text_of_8).await;
    // A new start: nothing changed since the request.
    let mut l = open(&db, &cfg, 100).await;
    let now = at.and_utc().timestamp();
    let list_of = all(vec![
        update(5, text("  ", now)),
        update(6, text("written elsewhere", now)),
        update(7, text("longer now", now)),
        update(11, empty()),
    ]);
    l.apply_drafts(&list_of, at).await.unwrap();
    let expected =
        format!("active:written elsewhere,active:longer now,cleared:{DRAFT} 9,cleared:{DRAFT}");
    assert_eq!(drafts(&db).await, expected);
    let kept = "SELECT reason FROM draft_versions WHERE chat_id=7 ORDER BY id";
    assert_eq!(list(&db, kept).await, "initial,checkpoint");
    // Again, and nothing changes.
    let before = list(&db, "SELECT CAST(updated_at AS TEXT) FROM drafts").await;
    let later = at + TimeDelta::seconds(600);
    l.apply_drafts(&list_of, later).await.unwrap();
    let after = list(&db, "SELECT CAST(updated_at AS TEXT) FROM drafts").await;
    assert_eq!(before, after);
}

async fn a_missing_thread_is_gone_however_many_are_listed(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    let same = [
        (10, Some(5), None),
        (11, Some(5), None),
        (11, Some(6), None),
        (SAVED, None, Some(21)),
    ];
    type_same(&mut l, &same).await;
    let now = Utc::now();
    for (listed, expected) in [
        // A draft in an unrelated chat, and in another topic of the same one.
        (
            vec![(11, 5), (11, 6)],
            "10/5/0:cleared,11/5/0:active,11/6/0:active,100/0/21:cleared",
        ),
        (
            vec![(11, 6)],
            "10/5/0:cleared,11/5/0:cleared,11/6/0:active,100/0/21:cleared",
        ),
        // The last one disappears, and the list names no thread at all.
        (
            vec![],
            "10/5/0:cleared,11/5/0:cleared,11/6/0:cleared,100/0/21:cleared",
        ),
    ] {
        let mut l = open(&db, &cfg, SAVED).await;
        let listed = listed
            .into_iter()
            .map(|(chat, top)| in_topic(chat, Some(top), text(DRAFT, now.timestamp())));
        let list_of = all(listed.collect());
        l.apply_drafts(&list_of, now.naive_utc()).await.unwrap();
        assert_eq!(list(&db, FIELDS).await, expected);
    }
}

async fn an_old_list_changes_nothing_newer(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let now = Utc::now();
    // The answer was on its way while 7 was removed and 8 was written.
    type_at(&mut l, 7, DRAFT, -5).await;
    live(&mut l, vec![update(7, empty()).into()]).await;
    type_at(&mut l, 8, DRAFT, 0).await;
    let list_of = all(vec![update(7, text(DRAFT, now.timestamp()))]);
    l.apply_drafts(&list_of, now.naive_utc()).await.unwrap();
    let expected = format!("cleared:{DRAFT},active:{DRAFT}");
    assert_eq!(drafts(&db).await, expected);
}

/// A filter can exclude a chat or a topic that has a stored draft. Its message
/// is then in no archive, so the draft stays, whether new messages are stored or
/// not. The last two lines exclude nothing, so each other line can fail.
async fn a_draft_that_is_excluded_later_stays(db: Database) {
    let named = format!(
        "INSERT INTO chats(account_id,id,ref,type,title,first_name,last_synced_message_id) VALUES
            (1,7,'seven','private',NULL,'Secret club',0),(1,{GROUP},'nine','supergroup','Room',NULL,0)"
    );
    run(&db, &named).await;
    let (group, topic) = (GROUP.to_string(), format!("{GROUP}:5"));
    let (mut found, mut expected) = (vec![], vec![]);
    for (filter, chat, top, excluded) in [
        (("GLOBAL_EXCLUDE_CHAT_IDS", "7"), 7, None, true),
        (("PRIVATE_EXCLUDE_CHAT_IDS", "7"), 7, None, true),
        (("EXCLUDE_CHAT_TITLE_PATTERNS", "Secret*"), 7, None, true),
        (("SKIP_TOPIC_IDS", "7:1"), 7, None, true),
        (("GROUPS_EXCLUDE_CHAT_IDS", &group), GROUP, Some(5), true),
        (("SKIP_TOPIC_IDS", &topic), GROUP, Some(5), true),
        (("SKIP_TOPIC_IDS", "7:5"), 7, None, false),
        (("GLOBAL_EXCLUDE_CHAT_IDS", "8"), GROUP, Some(5), false),
    ] {
        for new_messages in ["true", "false"] {
            for path in ["sent", "list"] {
                let at = Utc::now().naive_utc() - TimeDelta::seconds(60);
                let draft = in_topic(chat, top, text(DRAFT, at.and_utc().timestamp()));
                let before = on();
                let mut l = open(&db, &before, SAVED).await;
                l.draft(&draft, &Peers::new(&[], &[]), at).await.unwrap();
                assert_eq!(drafts(&db).await, format!("active:{DRAFT}"));
                let cfg = config(&[
                    ("LISTEN_DRAFTS", "true"),
                    ("LISTEN_NEW_MESSAGES", new_messages),
                    filter,
                ]);
                let mut l = informed(&db, &cfg, SAVED).await;
                if path == "sent" {
                    let mut m = sent(chat, 1, DRAFT);
                    m.reply_to = top.map(|top| answer(top, true));
                    live(&mut l, vec![new(m)]).await;
                } else {
                    let at = Utc::now().naive_utc();
                    l.apply_drafts(&all(vec![]), at).await.unwrap();
                }
                let case = format!("{filter:?} {new_messages} {path}");
                let (left, kept) = (drafts(&db).await, versions(&db).await);
                found.push(format!("{case}: {left} {kept}"));
                expected.push(match (excluded, path) {
                    (true, _) => format!("{case}: active:{DRAFT} initial:{DRAFT}"),
                    (false, "sent") => format!("{case}:  "),
                    (false, _) => format!("{case}: cleared:{DRAFT} initial:{DRAFT}"),
                });
                run(&db, NOTHING).await;
            }
        }
    }
    assert_eq!(found, expected);
}

/// A chat that only has a draft has no row. When the draft is gone, the list
/// does not describe the chat either, so nothing tells its type.
async fn a_missing_draft_of_a_group_without_a_row(db: Database) {
    let group = GROUP.to_string();
    for (filter, left) in [
        (("GROUPS_EXCLUDE_CHAT_IDS", group.as_str()), "active"),
        (("CHANNELS_EXCLUDE_CHAT_IDS", group.as_str()), "active"),
        (("GLOBAL_EXCLUDE_CHAT_IDS", group.as_str()), "active"),
        (("GROUPS_EXCLUDE_CHAT_IDS", "-5"), "cleared"),
    ] {
        let before = on();
        let mut l = open(&db, &before, SAVED).await;
        let draft = in_topic(GROUP, None, text(DRAFT, 1_700_000_000));
        let envelope = batch(vec![draft.into()], vec![], vec![room()]);
        l.apply(&mut Files, &envelope).await.unwrap();
        let cfg = config(&[("LISTEN_DRAFTS", "true"), filter]);
        let mut l = open(&db, &cfg, SAVED).await;
        let at = Utc::now().naive_utc();
        l.apply_drafts(&all(vec![]), at).await.unwrap();
        assert_eq!(drafts(&db).await, format!("{left}:{DRAFT}"), "{filter:?}");
        run(&db, NOTHING).await;
    }
}

/// Telegram dates a draft in whole seconds, so two changes can have one date.
async fn an_option_changed_in_the_same_second_is_stored(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let stored = "SELECT CAST(no_webpage AS TEXT)||CAST(invert_media AS TEXT) FROM drafts";
    for (no_webpage, invert_media, expected) in [
        (false, false, "00"),
        (true, false, "10"),
        (true, true, "11"),
        (false, true, "01"),
        (false, false, "00"),
    ] {
        let e::DraftMessage::Message(mut draft) = text(DRAFT, 1_700_000_000) else {
            unreachable!()
        };
        (draft.no_webpage, draft.invert_media) = (no_webpage, invert_media);
        let same = update(7, draft.into());
        live(&mut l, vec![same.clone().into()]).await;
        assert_eq!(list(&db, stored).await, expected);
        // The same state again changes nothing.
        let changed = "SELECT CAST(updated_at AS TEXT) FROM drafts";
        let before = list(&db, changed).await;
        live(&mut l, vec![same.into()]).await;
        assert_eq!(list(&db, changed).await, before);
    }
    assert_eq!(versions(&db).await, format!("initial:{DRAFT}"));
}

/// Seconds from the moment at which Telegram emptied the draft. Its message
/// came at that moment or just before. Without that moment, the time at which
/// the message arrives decides.
async fn a_message_after_a_dated_clear_is_another_one(db: Database) {
    let (cfg, off) = (on(), config(&[]));
    let (mut found, mut expected) = (vec![], vec![]);
    for path in ["message last", "message first"] {
        for (second, dated, left) in [
            (-16, true, "cleared"),
            (-15, true, ""),
            (0, true, ""),
            (1, true, "cleared"),
            (30, true, "cleared"),
            (30, false, ""),
        ] {
            let mut l = open(&db, &cfg, 100).await;
            type_at(&mut l, 7, DRAFT, -90).await;
            let at = Utc::now().naive_utc() - TimeDelta::seconds(40);
            let date = i32::try_from(at.and_utc().timestamp()).unwrap();
            let gone = t::DraftMessageEmpty {
                date: dated.then_some(date),
            };
            let gone = update(7, gone.into());
            let mut m = sent(7, 1, DRAFT);
            m.date = date + second;
            if path == "message first" {
                live(&mut open(&db, &off, 100).await, vec![new(m.clone())]).await;
            }
            l.draft(&gone, &Peers::new(&[], &[]), at).await.unwrap();
            if path == "message last" {
                live(&mut l, vec![new(m)]).await;
            }
            let status = list(&db, "SELECT status FROM drafts").await;
            found.push(format!("{path} {second} {dated}: {status}"));
            expected.push(format!("{path} {second} {dated}: {left}"));
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

/// Seconds after 12:00:00 in the next tests: Telegram saved the draft at 10 and
/// emptied it at 12.
const SAVED_AT: i32 = 10;
const EMPTIED_AT: i32 = 12;

/// 12:00:00 is just now, so the messages arrive soon after the draft is gone.
fn noon() -> i32 {
    i32::try_from(Utc::now().timestamp()).unwrap() - 45
}

fn sent_at(date: i32) -> t::Message {
    let mut m = sent(7, 1, DRAFT);
    m.date = date;
    m
}

/// The message must not be older than the draft, nor newer than its end,
/// whichever of them arrives first.
async fn a_dated_clear_keeps_the_date_of_its_draft(db: Database) {
    let (cfg, off) = (on(), config(&[]));
    let (mut found, mut expected) = (vec![], vec![]);
    for path in ["message last", "message first"] {
        for (second, left) in [
            (5, "cleared"),
            (9, "cleared"),
            (SAVED_AT, ""),
            (11, ""),
            (EMPTIED_AT, ""),
            (13, "cleared"),
            (40, "cleared"),
        ] {
            let noon = noon();
            let mut l = open(&db, &cfg, 100).await;
            let draft = text(DRAFT, (noon + SAVED_AT).into());
            live(&mut l, vec![update(7, draft).into()]).await;
            let m = sent_at(noon + second);
            if path == "message first" {
                live(&mut open(&db, &off, 100).await, vec![new(m.clone())]).await;
            }
            live(&mut l, vec![update(7, emptied(noon + EMPTIED_AT)).into()]).await;
            if path == "message last" {
                live(&mut l, vec![new(m)]).await;
            }
            let status = list(&db, "SELECT status FROM drafts").await;
            found.push(format!("{path} {second}: {status}"));
            expected.push(format!("{path} {second}: {left}"));
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

async fn a_late_draft_does_not_undo_a_dated_clear(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let noon = noon();
    for (draft, left) in [
        (text(DRAFT, (noon + SAVED_AT).into()), "active"),
        (emptied(noon + EMPTIED_AT), "cleared"),
        (text("late", (noon + 11).into()), "cleared"),
        (text("new", (noon + 13).into()), "active"),
    ] {
        live(&mut l, vec![update(7, draft).into()]).await;
        assert_eq!(list(&db, "SELECT status FROM drafts").await, left);
    }
    assert_eq!(drafts(&db).await, "active:new");
}

/// Seconds after the draft was saved. Telegram emptied it at 60, and the archive
/// already has the message. The list and the live update count the same one.
async fn a_dated_clear_takes_only_a_message_just_before_it(db: Database) {
    let (cfg, off) = (on(), config(&[]));
    let (mut found, mut expected) = (vec![], vec![]);
    for path in ["list", "live"] {
        for (second, lost) in [(44, true), (45, false), (60, false), (61, true)] {
            let noon = i32::try_from(Utc::now().timestamp()).unwrap() - 90;
            let mut l = open(&db, &cfg, 100).await;
            let draft = text(DRAFT, noon.into());
            live(&mut l, vec![update(7, draft).into()]).await;
            let m = sent_at(noon + second);
            live(&mut open(&db, &off, 100).await, vec![new(m)]).await;
            let gone = update(7, emptied(noon + 60));
            if path == "live" {
                live(&mut l, vec![gone.into()]).await;
            } else {
                l.drafts = crate::drafts::Lists::default();
                let at = Utc::now().naive_utc();
                l.apply_drafts(&all(vec![gone]), at).await.unwrap();
            }
            let left = format!("{}|{}", drafts(&db).await, versions(&db).await);
            found.push(format!("{path} {second}: {left}"));
            expected.push(match lost {
                true => format!("{path} {second}: cleared:{DRAFT}|initial:{DRAFT}"),
                false => format!("{path} {second}: |"),
            });
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

/// The listener starts again with a draft that it stored at 0 seconds. A message
/// with the same text comes before Telegram told what became of the draft.
async fn a_stored_draft_waits_until_its_state_is_known(db: Database) {
    let before = on();
    let (mut found, mut expected) = (vec![], vec![]);
    let active = |noon: i32| Some(text(DRAFT, noon.into()));
    for (new_messages, stored) in [("true", "active"), ("false", "active"), ("true", "cleared")] {
        let cfg = config(&[
            ("LISTEN_DRAFTS", "true"),
            ("LISTEN_NEW_MESSAGES", new_messages),
        ]);
        for (case, second, lost) in [
            // Telegram emptied it at 10 seconds, so a message at 40 is another one.
            ("list, emptied", 40, true),
            ("live, emptied", 40, true),
            ("list, emptied", 5, false),
            ("live, emptied", 5, false),
            ("list, gone", 5, false),
            ("live, gone", 5, false),
            ("list, active", 40, false),
            ("live, active", 40, false),
        ] {
            let noon = noon();
            let mut l = open(&db, &before, 100).await;
            let draft = update(7, active(noon).unwrap());
            live(&mut l, vec![draft.into()]).await;
            if stored == "cleared" {
                live(&mut l, vec![update(7, empty()).into()]).await;
            }
            let mut l = open(&db, &cfg, 100).await;
            // Telegram can send a message twice.
            for _ in 0..2 {
                live(&mut l, vec![new(sent_at(noon + second))]).await;
            }
            let name = format!("{new_messages} {stored} {case} {second}");
            let left = format!("{}|{}", drafts(&db).await, versions(&db).await);
            assert_eq!(left, format!("{stored}:{DRAFT}|initial:{DRAFT}"), "{name}");
            assert_eq!(consumed(&db).await, "", "{name}");

            let (path, state) = case.split_once(", ").unwrap();
            let state = match state {
                "emptied" => Some(emptied(noon + 10)),
                "active" => active(noon),
                _ if path == "live" => Some(empty()),
                _ => None,
            };
            let told = state.map(|state| update(7, state));
            if path == "live" {
                live(&mut l, vec![told.unwrap().into()]).await;
            } else {
                let list_of = all(told.into_iter().collect());
                let at = Utc::now().naive_utc();
                l.apply_drafts(&list_of, at).await.unwrap();
            }
            let left = format!("{}|{}", drafts(&db).await, versions(&db).await);
            found.push(format!("{name}: {left} {}", consumed(&db).await));
            expected.push(match lost {
                true => format!("{name}: cleared:{DRAFT}|initial:{DRAFT} 7:1"),
                false => format!("{name}: | 7:1"),
            });
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

const MAIN_VERSIONS: &str = "SELECT reason||':'||text FROM draft_versions
    WHERE top_msg_id=0 ORDER BY captured_at,id";

/// The listener starts again with the same text in thread 5 and in the main field.
/// A message waits for the draft of the thread, and the owner can discard that one
/// in the viewer. Telegram then tells that the draft of the main field is still
/// there, so the message takes the draft of the thread or none.
async fn a_waiting_message_takes_only_the_draft_it_waits_for(db: Database) {
    let cfg = on();
    let (mut found, mut expected) = (vec![], vec![]);
    for path in ["list", "live"] {
        for discarded in [true, false] {
            let name = format!("{path}, discarded: {discarded}");
            let mut l = open(&db, &cfg, SAVED).await;
            type_at(&mut l, SAVED, "old", -200).await;
            type_same(&mut l, &BOTH).await;
            let mut l = open(&db, &cfg, SAVED).await;
            live(&mut l, vec![new(comment(10))]).await;
            assert_eq!(l.unreconciled.waiting.len(), 1, "{name}");
            let both = "100/0/0:active,100/5/0:active";
            assert_eq!(list(&db, FIELDS).await, both, "{name}");
            if discarded {
                run(&db, "DELETE FROM drafts WHERE top_msg_id=5").await;
            }
            let then = Utc::now().timestamp() - 30;
            let main = update(SAVED, text(DRAFT, then));
            if path == "list" {
                let at = Utc::now().naive_utc();
                l.apply_drafts(&all(vec![main]), at).await.unwrap();
            } else {
                live(&mut l, vec![main.into()]).await;
                // The draft of the thread still has no known state.
                let waits = usize::from(!discarded);
                assert_eq!(l.unreconciled.waiting.len(), waits, "{name}");
                empty_field(&mut l, Some(5)).await;
            }
            assert!(l.unreconciled.waiting.is_empty(), "{name}");
            let fields = list(&db, FIELDS).await;
            let kept = list(&db, MAIN_VERSIONS).await;
            found.push(format!("{name}: {fields}|{kept}|{}", consumed(&db).await));
            expected.push(format!(
                "{name}: 100/0/0:active|initial:old,checkpoint:{DRAFT}|100:10"
            ));
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

/// The same start. The main field has a known state when the owner discards the
/// draft of the thread, and then Telegram sends the waiting message again.
async fn a_waiting_message_that_comes_again_takes_no_other_draft(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    type_at(&mut l, SAVED, "old", -200).await;
    type_same(&mut l, &BOTH).await;
    let mut l = open(&db, &cfg, SAVED).await;
    let m = comment(10);
    live(&mut l, vec![new(m.clone())]).await;
    let then = Utc::now().timestamp() - 30;
    live(&mut l, vec![update(SAVED, text(DRAFT, then)).into()]).await;
    assert_eq!(l.unreconciled.waiting.len(), 1);
    run(&db, "DELETE FROM drafts WHERE top_msg_id=5").await;
    live(&mut l, vec![new(m)]).await;
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    let kept = format!("initial:old,checkpoint:{DRAFT}");
    assert_eq!(list(&db, MAIN_VERSIONS).await, kept);
    assert_eq!(consumed(&db).await, "100:10");
    assert!(l.unreconciled.waiting.is_empty());
}

/// The same start. One delivery of the message names the thread, and another has no
/// reply header. Both fields count, whichever delivery comes first. The owner
/// discards the draft that the message waits for, and the other field keeps its
/// draft with all versions, however often the message comes then.
async fn a_waiting_message_that_comes_with_another_header_takes_no_other_draft(db: Database) {
    let cfg = on();
    let named = comment(10);
    let mut bare = named.clone();
    bare.reply_to = None;
    let (mut found, mut expected) = (vec![], vec![]);
    for (first, again, gone, kept) in [(&named, &bare, 5, 0), (&bare, &named, 0, 5)] {
        for told in ["message again", "live"] {
            let name = format!("waits for {gone}, {told}");
            let mut l = open(&db, &cfg, SAVED).await;
            type_at(&mut l, SAVED, "old", -200).await;
            type_same(&mut l, &BOTH).await;
            let mut l = open(&db, &cfg, SAVED).await;
            live(&mut l, vec![new(first.clone())]).await;
            let state = text(DRAFT, i64::from(named.date) - 30);
            let other = in_topic(SAVED, Some(kept), state);
            live(&mut l, vec![other.into()]).await;
            if told == "live" {
                live(&mut l, vec![new(again.clone())]).await;
            }
            assert_eq!(l.unreconciled.waiting.len(), 1, "{name}");
            let discard = format!("DELETE FROM drafts WHERE top_msg_id={gone}");
            run(&db, &discard).await;
            if told == "live" {
                empty_field(&mut l, Some(gone)).await;
            } else {
                live(&mut l, vec![new(again.clone())]).await;
            }
            assert!(l.unreconciled.waiting.is_empty(), "{name}");
            let took = consumed(&db).await;
            for m in [&bare, &named] {
                live(&mut l, vec![new(m.clone())]).await;
            }
            let fields = list(&db, FIELDS).await;
            let left = format!(
                "SELECT reason||':'||text FROM draft_versions
                 WHERE top_msg_id={kept} ORDER BY captured_at,id"
            );
            let left = list(&db, &left).await;
            found.push(format!("{name}: {took}|{fields}|{left}"));
            let left = match kept {
                0 => format!("initial:old,checkpoint:{DRAFT}"),
                _ => format!("initial:{DRAFT}"),
            };
            expected.push(format!("{name}: 100:10|100/{kept}/0:active|{left}"));
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

/// The same text in both fields again, and the thread has an earlier version. The
/// message comes without a reply header, so it waits for the draft of the main
/// field. The owner discards that one, and the message waits no more. Only then it
/// comes with its reply header. The thread keeps its draft with all versions.
async fn a_message_that_waited_without_a_header_takes_no_draft_of_a_thread(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    let at = Utc::now().naive_utc() - TimeDelta::seconds(200);
    let old = in_topic(SAVED, Some(5), text("old", at.and_utc().timestamp()));
    l.draft(&old, &Peers::new(&[], &[]), at).await.unwrap();
    type_same(&mut l, &BOTH).await;
    let mut l = open(&db, &cfg, SAVED).await;
    let named = comment(10);
    let mut bare = named.clone();
    bare.reply_to = None;
    live(&mut l, vec![new(bare)]).await;
    let state = text(DRAFT, i64::from(named.date) - 30);
    live(&mut l, vec![in_topic(SAVED, Some(5), state).into()]).await;
    let waits = l.unreconciled.bound(SAVED, 10);
    assert_eq!(waits.map(|slot| slot.top), Some(0));
    run(&db, "DELETE FROM drafts WHERE top_msg_id=0").await;
    empty_field(&mut l, None).await;
    assert!(l.unreconciled.waiting.is_empty());
    let took = consumed(&db).await;
    live(&mut l, vec![new(named)]).await;
    let (fields, kept) = (list(&db, FIELDS).await, versions(&db).await);
    assert_eq!(
        format!("{took}|{fields}|{kept}"),
        format!("100:10|100/5/0:active|initial:old,checkpoint:{DRAFT}")
    );
    assert!(l.unreconciled.waiting.is_empty());
}

/// The same start. The owner discards the draft of the thread, and Telegram then
/// tells that it emptied the main field at the second of the waiting message.
async fn a_waiting_message_explains_no_other_draft_that_is_emptied(db: Database) {
    let cfg = on();
    let (mut found, mut expected) = (vec![], vec![]);
    for path in ["list", "live"] {
        let mut l = open(&db, &cfg, SAVED).await;
        type_at(&mut l, SAVED, "old", -200).await;
        type_same(&mut l, &BOTH).await;
        let mut l = open(&db, &cfg, SAVED).await;
        let m = comment(10);
        let gone = update(SAVED, emptied(m.date));
        live(&mut l, vec![new(m)]).await;
        assert_eq!(l.unreconciled.waiting.len(), 1, "{path}");
        run(&db, "DELETE FROM drafts WHERE top_msg_id=5").await;
        if path == "list" {
            let at = Utc::now().naive_utc();
            l.apply_drafts(&all(vec![gone]), at).await.unwrap();
        } else {
            live(&mut l, vec![gone.into()]).await;
        }
        assert!(l.unreconciled.waiting.is_empty(), "{path}");
        let fields = list(&db, FIELDS).await;
        let kept = list(&db, MAIN_VERSIONS).await;
        found.push(format!("{path}: {fields}|{kept}|{}", consumed(&db).await));
        expected.push(format!(
            "{path}: 100/0/0:cleared|initial:old,checkpoint:{DRAFT}|100:10"
        ));
        run(&db, NOTHING).await;
    }
    assert_eq!(found, expected);
}

/// The same start. The draft of the thread is gone when its state is known: the
/// owner discarded it, or Telegram emptied it before the message was sent. So the
/// message waits no more. Whatever comes then, the main field keeps its draft.
async fn a_message_that_waited_in_vain_takes_no_other_draft(db: Database) {
    let cfg = on();
    let (mut found, mut expected) = (vec![], vec![]);
    for (gone, told) in [
        ("discarded", "live"),
        ("discarded", "list"),
        ("discarded", "message again"),
        ("emptied", "live"),
        ("emptied", "list"),
    ] {
        for then in ["message again", "live", "list", "restart"] {
            let name = format!("{gone}, {told}, {then}");
            let mut l = open(&db, &cfg, SAVED).await;
            type_at(&mut l, SAVED, "old", -200).await;
            type_same(&mut l, &BOTH).await;
            let mut l = open(&db, &cfg, SAVED).await;
            let m = comment(10);
            live(&mut l, vec![new(m.clone())]).await;
            let main = update(SAVED, text(DRAFT, i64::from(m.date) - 30));
            let mut states = vec![main.clone()];
            if gone == "emptied" {
                states.push(in_topic(SAVED, Some(5), emptied(m.date - 20)));
            }
            if told == "message again" {
                live(&mut l, vec![main.clone().into()]).await;
            }
            assert_eq!(l.unreconciled.waiting.len(), 1, "{name}");
            if gone == "discarded" {
                run(&db, "DELETE FROM drafts WHERE top_msg_id=5").await;
            }
            let at = Utc::now().naive_utc();
            match told {
                "live" => live(&mut l, states.into_iter().map(Into::into).collect()).await,
                "list" => l.apply_drafts(&all(states), at).await.unwrap(),
                _ => live(&mut l, vec![new(m.clone())]).await,
            }
            assert!(l.unreconciled.waiting.is_empty(), "{name}");

            // The next request goes out, so no change counts any more.
            l.drafts = crate::drafts::Lists::default();
            let ends = update(SAVED, emptied(m.date));
            match then {
                "message again" => live(&mut l, vec![new(m)]).await,
                "live" => live(&mut l, vec![ends.into()]).await,
                "list" => l.apply_drafts(&all(vec![ends]), at).await.unwrap(),
                _ => {
                    l = open(&db, &cfg, SAVED).await;
                    live(&mut l, vec![new(m)]).await;
                    l.apply_drafts(&all(vec![main]), at).await.unwrap();
                }
            }
            let fields = list(&db, FIELDS).await;
            let kept = list(&db, MAIN_VERSIONS).await;
            found.push(format!("{name}: {fields}|{kept}|{}", consumed(&db).await));
            let main = match then {
                "live" | "list" => "cleared",
                _ => "active",
            };
            let thread = match gone {
                "emptied" => ",100/5/0:cleared",
                _ => "",
            };
            expected.push(format!(
                "{name}: 100/0/0:{main}{thread}|initial:old,checkpoint:{DRAFT}|100:10"
            ));
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

/// The draft of the thread was emptied just before the start. The message comes
/// again so late that it no longer fits, but the state of the draft is still not
/// known. So it goes on waiting, and takes that draft in the end.
async fn a_message_waits_as_long_as_the_state_of_its_draft_is_unknown(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, SAVED).await;
    type_same(&mut l, &BOTH).await;
    empty_field(&mut l, Some(5)).await;
    let mut l = open(&db, &cfg, SAVED).await;
    let m = comment(10);
    live(&mut l, vec![new(m.clone())]).await;
    let main = update(SAVED, text(DRAFT, i64::from(m.date) - 30));
    live(&mut l, vec![main.into()]).await;
    let late = Utc::now().naive_utc() + TimeDelta::seconds(90);
    for _ in 0..2 {
        let peers = Peers::new(&[], &[]);
        l.draft_sent(&m, &peers, late).await.unwrap();
        assert_eq!(l.unreconciled.waiting.len(), 1);
        assert_eq!(list(&db, FIELDS).await, "100/0/0:active,100/5/0:cleared");
        assert_eq!(consumed(&db).await, "");
    }
    empty_field(&mut l, Some(5)).await;
    assert!(l.unreconciled.waiting.is_empty());
    assert_eq!(list(&db, FIELDS).await, "100/0/0:active");
    assert_eq!(consumed(&db).await, "100:10");
}

/// Telegram saved the stored draft at `SAVED_AT`. An update with an earlier date
/// comes late, after a message with the same text. It deletes nothing, and the
/// message goes on waiting for the real state.
async fn a_stale_update_tells_nothing_about_a_stored_draft(db: Database) {
    let cfg = on();
    let (mut found, mut expected) = (vec![], vec![]);
    for stored in ["active", "cleared"] {
        for stale in ["empty", "text"] {
            for (path, state) in [
                ("list", "active"),
                ("live", "active"),
                ("list", "emptied"),
                ("live", "emptied"),
            ] {
                let name = format!("{stored} {stale} {path} {state}");
                let noon = noon();
                let active = || text(DRAFT, (noon + SAVED_AT).into());
                let mut l = open(&db, &cfg, 100).await;
                live(&mut l, vec![update(7, active()).into()]).await;
                if stored == "cleared" {
                    live(&mut l, vec![update(7, empty()).into()]).await;
                }
                let mut l = open(&db, &cfg, 100).await;
                live(&mut l, vec![new(sent_at(noon + 40))]).await;
                let late = match stale {
                    "empty" => emptied(noon + 5),
                    _ => text("an older text", (noon + 5).into()),
                };
                live(&mut l, vec![update(7, late).into()]).await;
                let left = format!("{}|{}", drafts(&db).await, versions(&db).await);
                let kept = format!("{stored}:{DRAFT}|initial:{DRAFT}");
                assert_eq!(left, kept, "{name}");
                assert_eq!(consumed(&db).await, "", "{name}");
                assert_eq!(l.unreconciled.slots.len(), 1, "{name}");
                assert_eq!(l.unreconciled.waiting.len(), 1, "{name}");

                // Emptied before the message, so the message is another one.
                let told = match state {
                    "active" => update(7, active()),
                    _ => update(7, emptied(noon + EMPTIED_AT)),
                };
                if path == "live" {
                    live(&mut l, vec![told.into()]).await;
                } else {
                    let at = Utc::now().naive_utc();
                    l.apply_drafts(&all(vec![told]), at).await.unwrap();
                }
                let left = format!("{}|{}", drafts(&db).await, versions(&db).await);
                found.push(format!("{name}: {left} {}", consumed(&db).await));
                expected.push(match state {
                    "active" => format!("{name}: | 7:1"),
                    _ => format!("{name}: cleared:{DRAFT}|initial:{DRAFT} 7:1"),
                });
                assert!(l.unreconciled.slots.is_empty(), "{name}");
                assert!(l.unreconciled.waiting.is_empty(), "{name}");
                run(&db, NOTHING).await;
            }
        }
    }
    assert_eq!(found, expected);
}

/// The listener runs for months, so what it tracks can only shrink.
async fn only_the_drafts_of_an_earlier_run_are_tracked(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    for chat in [7, 8, 9] {
        type_at(&mut l, chat, DRAFT, -5).await;
    }
    assert_eq!(l.unreconciled.slots.len(), 0);
    let mut l = open(&db, &cfg, 100).await;
    for chat in 20..40 {
        type_at(&mut l, chat, DRAFT, 0).await;
        let end = match chat % 2 {
            0 => new(sent(chat, 1, DRAFT)),
            _ => update(chat, empty()).into(),
        };
        live(&mut l, vec![end]).await;
        assert_eq!(l.unreconciled.slots.len(), 3, "{chat}");
    }
    run(&db, "DELETE FROM drafts WHERE chat_id>=20").await;
    type_at(&mut l, 7, DRAFT, 0).await;
    assert_eq!(l.unreconciled.slots.len(), 2);
    // The owner discards 8 in the viewer, while a message waits for its state.
    live(&mut l, vec![new(sent(8, 1, DRAFT))]).await;
    assert_eq!(l.unreconciled.waiting.len(), 1);
    run(&db, "DELETE FROM drafts WHERE chat_id=8").await;
    let now = Utc::now();
    let list_of = all(vec![update(7, text(DRAFT, now.timestamp()))]);
    l.apply_drafts(&list_of, now.naive_utc()).await.unwrap();
    assert_eq!(l.unreconciled.slots.len(), 0);
    assert_eq!(l.unreconciled.waiting.len(), 0);
    let expected = format!("active:{DRAFT},cleared:{DRAFT}");
    assert_eq!(drafts(&db).await, expected);
    // A new draft there is known, and its message takes it at once.
    type_at(&mut l, 8, DRAFT, 0).await;
    live(&mut l, vec![new(sent(8, 2, DRAFT))]).await;
    assert_eq!(drafts(&db).await, expected);
    assert_eq!(l.unreconciled.slots.len(), 0);
}

/// A title excludes the group, so nothing that Telegram tells of its draft counts,
/// not even for a draft with a known end. Later the group has another title.
async fn an_excluded_draft_has_no_known_state(db: Database) {
    let named = |title: &str| {
        let e::Chat::Channel(mut group) = room() else {
            unreachable!()
        };
        group.title = title.into();
        vec![e::Chat::Channel(group)]
    };
    let noon = noon();
    let before = on();
    let mut l = open(&db, &before, SAVED).await;
    let draft = update(GROUP, text(DRAFT, (noon + SAVED_AT).into()));
    let gone = update(GROUP, emptied(noon + EMPTIED_AT));
    let envelope = batch(vec![draft.into(), gone.into()], vec![], named("Room"));
    l.apply(&mut Files, &envelope).await.unwrap();
    let cfg = config(&[
        ("LISTEN_DRAFTS", "true"),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "Room"),
    ]);
    let mut l = open(&db, &cfg, SAVED).await;
    let elsewhere = || update(GROUP, text("written elsewhere", (noon + 30).into()));
    let envelope = batch(vec![elsewhere().into()], vec![], named("Room"));
    for list_of in [vec![], vec![elsewhere()]] {
        l.apply(&mut Files, &envelope).await.unwrap();
        // The next request goes out, so no change counts any more.
        l.drafts = crate::drafts::Lists::default();
        let list_of = Drafts {
            chats: named("Room"),
            ..all(list_of)
        };
        let at = Utc::now().naive_utc();
        l.apply_drafts(&list_of, at).await.unwrap();
        assert_eq!(drafts(&db).await, format!("cleared:{DRAFT}"));
        assert_eq!(l.unreconciled.slots.len(), 1);
    }
    let mut m = sent(GROUP, 1, DRAFT);
    m.date = noon + 11;
    let envelope = batch(vec![new(m)], vec![], named("Hall"));
    l.apply(&mut Files, &envelope).await.unwrap();
    assert_eq!(drafts(&db).await, format!("cleared:{DRAFT}"));
    assert_eq!(l.unreconciled.waiting.len(), 1);
    let list_of = Drafts {
        chats: named("Hall"),
        ..all(vec![elsewhere()])
    };
    let at = Utc::now().naive_utc();
    l.apply_drafts(&list_of, at).await.unwrap();
    assert_eq!(drafts(&db).await, "active:written elsewhere");
    assert_eq!(l.unreconciled.slots.len(), 0);
    assert_eq!(l.unreconciled.waiting.len(), 0);
}

/// Telegram lists the draft as empty, with the date of that. The archive can
/// already know that it is gone, but not when.
async fn a_date_from_the_list_limits_the_message(db: Database) {
    let cfg = on();
    let (mut found, mut expected) = (vec![], vec![]);
    for path in ["list", "list after a clear", "update after a clear"] {
        for (second, left) in [(5, "cleared"), (11, ""), (40, "cleared")] {
            let noon = noon();
            let mut l = open(&db, &cfg, 100).await;
            let draft = text(DRAFT, (noon + SAVED_AT).into());
            live(&mut l, vec![update(7, draft).into()]).await;
            if path != "list" {
                live(&mut l, vec![update(7, empty()).into()]).await;
            }
            let gone = update(7, emptied(noon + EMPTIED_AT));
            if path == "update after a clear" {
                live(&mut l, vec![gone.into()]).await;
            } else {
                // The next request goes out, so no change counts any more.
                l.drafts = crate::drafts::Lists::default();
                let at = Utc::now().naive_utc();
                l.apply_drafts(&all(vec![gone]), at).await.unwrap();
            }
            let status = "SELECT status FROM drafts";
            assert_eq!(list(&db, status).await, "cleared");
            live(&mut l, vec![new(sent_at(noon + second))]).await;
            let status = list(&db, status).await;
            found.push(format!("{path} {second}: {status}"));
            expected.push(format!("{path} {second}: {left}"));
            run(&db, NOTHING).await;
        }
    }
    assert_eq!(found, expected);
}

/// The archive has a date for the end of the draft, and the list has another one.
/// Only an earlier one counts. It changes neither the expiry nor the versions.
async fn an_earlier_date_from_the_list_corrects_a_known_one(db: Database) {
    const KNOWN: i32 = 20;
    let (cfg, excluded) = (
        on(),
        config(&[("LISTEN_DRAFTS", "true"), ("GLOBAL_EXCLUDE_CHAT_IDS", "7")]),
    );
    let kept =
        "SELECT CAST(d.expires_at AS TEXT)||CAST(d.updated_at AS TEXT)||CAST(v.expires_at AS TEXT)
        FROM drafts d JOIN draft_versions v ON v.chat_id=d.chat_id";
    for (case, listed, end) in [
        ("list", Some(EMPTIED_AT), EMPTIED_AT),
        ("list", Some(KNOWN), KNOWN),
        ("list", Some(KNOWN + 1), KNOWN),
        ("list", None, KNOWN),
        // Before the draft was saved, so it is the end of another one.
        ("list", Some(SAVED_AT - 1), KNOWN),
        ("changed since the request", Some(EMPTIED_AT), KNOWN),
        ("excluded", Some(EMPTIED_AT), KNOWN),
    ] {
        let name = format!("{case} {listed:?}");
        let noon = noon();
        let mut l = open(&db, &cfg, 100).await;
        let draft = text(DRAFT, (noon + SAVED_AT).into());
        live(&mut l, vec![update(7, draft).into()]).await;
        live(&mut l, vec![update(7, emptied(noon + KNOWN)).into()]).await;
        let before = list(&db, kept).await;
        assert_ne!(before, "", "{name}");

        let date = listed.map(|second| noon + second);
        let gone = update(7, t::DraftMessageEmpty { date }.into());
        let later = Utc::now().naive_utc() + TimeDelta::seconds(600);
        // Only the first listener saw a change after the last request.
        let other = if case == "excluded" { &excluded } else { &cfg };
        let mut other = open(&db, other, 100).await;
        let reader = match case {
            "changed since the request" => &mut l,
            _ => &mut other,
        };
        reader.apply_drafts(&all(vec![gone]), later).await.unwrap();
        let stored = wire::date(noon + end).format("%F %T%.6f");
        let dated = format!("SELECT status FROM drafts WHERE cleared_at='{stored}'");
        assert_eq!(list(&db, &dated).await, "cleared", "{name}");
        assert_eq!(list(&db, kept).await, before, "{name}");

        // Sent after the earlier date, and before the later one.
        live(&mut l, vec![new(sent_at(noon + 15))]).await;
        let (draft, version) = if end == EMPTIED_AT {
            (format!("cleared:{DRAFT}"), format!("initial:{DRAFT}"))
        } else {
            Default::default()
        };
        assert_eq!(drafts(&db).await, draft, "{name}");
        assert_eq!(versions(&db).await, version, "{name}");
        run(&db, NOTHING).await;
    }
    // The same date again is no news for the viewer, and neither is a later one.
    let noon = noon();
    let mut l = open(&db, &cfg, 100).await;
    let draft = text(DRAFT, (noon + SAVED_AT).into());
    live(&mut l, vec![update(7, draft).into()]).await;
    live(&mut l, vec![update(7, emptied(noon + KNOWN)).into()]).await;
    let slot = crate::drafts::Slot {
        chat: 7,
        top: 0,
        peer: 0,
    };
    for (second, outcome) in [
        (KNOWN, DraftOutcome::Current),
        (EMPTIED_AT, DraftOutcome::Changed),
        (EMPTIED_AT, DraftOutcome::Current),
        (KNOWN, DraftOutcome::Current),
        (SAVED_AT - 1, DraftOutcome::Stale),
    ] {
        let (date, at) = (wire::date(noon + second), Utc::now().naive_utc());
        let told = l
            .clear_draft(slot, Some(date), TimeDelta::days(7), at)
            .await;
        assert_eq!(told.unwrap(), outcome, "{second}");
    }
}

/// A supergroup that only has a draft has no row, and an update does not always
/// describe its chat. The first message then stores a row without a type.
async fn a_sent_message_of_an_unknown_type_obeys_the_exclusions(db: Database) {
    let group = GROUP.to_string();
    let include = ("GLOBAL_INCLUDE_CHAT_IDS", group.as_str());
    let (mut found, mut expected) = (vec![], vec![]);
    for (filters, left) in [
        (
            vec![include, ("GROUPS_EXCLUDE_CHAT_IDS", group.as_str())],
            "active",
        ),
        (
            vec![include, ("CHANNELS_EXCLUDE_CHAT_IDS", group.as_str())],
            "active",
        ),
        // The archive does not get the message of a chat that can be a channel.
        (vec![("CHAT_TYPES", "groups")], "active"),
        // Nothing excludes the chat, so each line above can fail.
        (vec![include], ""),
    ] {
        for new_messages in ["true", "false"] {
            for before in ["nothing", "a message", "a message and a restart"] {
                let all = on();
                let mut l = open(&db, &all, SAVED).await;
                let draft = in_topic(GROUP, None, text(DRAFT, 1_700_000_000));
                let envelope = batch(vec![draft.into()], vec![], vec![room()]);
                l.apply(&mut Files, &envelope).await.unwrap();
                let mut pairs = vec![
                    ("LISTEN_DRAFTS", "true"),
                    ("LISTEN_NEW_MESSAGES", new_messages),
                ];
                pairs.extend(&filters);
                let cfg = config(&pairs);
                let mut l = informed(&db, &cfg, SAVED).await;
                if before != "nothing" {
                    live(&mut l, vec![new(sent(GROUP, 1, "ok"))]).await;
                }
                if before == "a message and a restart" {
                    l = informed(&db, &cfg, SAVED).await;
                }
                live(&mut l, vec![new(sent(GROUP, 2, DRAFT))]).await;
                let status = list(&db, "SELECT status FROM drafts").await;
                let case = format!("{filters:?} {new_messages} {before}");
                found.push(format!("{case}: {status}"));
                expected.push(format!("{case}: {left}"));
                run(&db, NOTHING).await;
                run(&db, "DELETE FROM chats").await;
            }
        }
    }
    assert_eq!(found, expected);
}

/// EXCLUDE_DELETE_EXISTING removed the chat and left what its message took, as
/// ta-capture tests it. The chat is included again, and Telegram sends the
/// message again.
async fn a_sent_message_takes_no_draft_after_its_chat_was_removed(db: Database) {
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    let m = sent(7, 1, DRAFT);
    for (forget, left) in [
        ("", format!("active:{DRAFT}")),
        // Without that row the message takes the draft, so the row decides.
        ("DELETE FROM draft_consumptions;", String::new()),
    ] {
        type_at(&mut l, 7, DRAFT, -5).await;
        live(&mut l, vec![new(m.clone())]).await;
        assert_eq!(drafts(&db).await, "");
        assert_eq!(consumed(&db).await, "7:1");
        let removed = format!("DELETE FROM messages; DELETE FROM chats; {forget}");
        run(&db, &removed).await;
        l = open(&db, &cfg, 100).await;
        type_at(&mut l, 7, DRAFT, -5).await;
        live(&mut l, vec![new(m.clone())]).await;
        assert_eq!(drafts(&db).await, left, "{forget}");
        run(&db, NOTHING).await;
    }
}

/// The listener asks at the start and stores the answer beside the updates.
#[tokio::test(start_paused = true)]
async fn a_failed_request_waits_for_the_next_one() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = AtomicUsize::new(0);
    let mock = ta_telegram::mock::Mock::new(|request: &[u8]| {
        let expected = ta_telegram::tl::functions::messages::GetAllDrafts {}.to_bytes();
        assert_eq!(request, expected);
        if calls.fetch_add(1, Ordering::Relaxed) == 0 {
            return Err((400, "SYNTHETIC".into()));
        }
        Ok(e::Updates::from(t::Updates {
            updates: vec![update(7, text(DRAFT, 1_700_000_000)).into()],
            users: vec![],
            chats: vec![],
            date: 1,
            seq: 0,
        })
        .to_bytes())
    });
    let mut lists = crate::drafts::Lists::default();
    let requests = lists.requests(mock.backup());
    let log = ta_say::capture();
    let start = tokio::time::Instant::now();
    let answer = tokio::select! {
        () = requests => unreachable!(),
        answer = lists.answers.recv() => answer.unwrap(),
    };
    assert_eq!(answer.0.drafts.len(), 1);
    assert_eq!(start.elapsed(), crate::drafts::REFRESH);
    let lines = log.take();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("Could not read the drafts from Telegram"));
}

/// Telegram refuses its list for hours, and no update tells the state of the draft.
/// Every message with its text waits, but only the newest ones stay in memory.
#[tokio::test]
async fn few_messages_wait_while_every_request_fails() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    const HOURS: i32 = 4;
    const MESSAGES: i32 = 100;
    let db = sqlite().await;
    let cfg = on();
    type_at(&mut open(&db, &cfg, 100).await, 7, DRAFT, -60).await;
    let mut l = open(&db, &cfg, 100).await;
    let calls = AtomicUsize::new(0);
    let mock = ta_telegram::mock::Mock::new(|_: &[u8]| {
        calls.fetch_add(1, Ordering::Relaxed);
        Err((400, "SYNTHETIC".into()))
    });
    let log = ta_say::capture();
    let requests = l.drafts.requests(mock.backup());
    tokio::pin!(requests);
    for hour in 0..HOURS {
        tokio::time::pause();
        let next = tokio::time::timeout(crate::drafts::REFRESH, &mut requests);
        assert!(next.await.is_err());
        tokio::time::resume();
        for id in hour * MESSAGES + 1..=(hour + 1) * MESSAGES {
            live(&mut l, vec![new(sent(7, id, &format!("{DRAFT} {id}")))]).await;
            let expected = usize::try_from(id).unwrap().min(WAITING);
            assert_eq!(l.unreconciled.waiting.len(), expected, "{id}");
        }
    }
    assert!(calls.load(Ordering::Relaxed) >= 4);
    let refused = |line: &&String| line.contains("Could not read the drafts from Telegram");
    let refused = log.take().iter().filter(refused).count();
    assert_eq!(refused, calls.load(Ordering::Relaxed));
    assert!(l.drafts.answers.try_recv().is_err());
    let left = HOURS * MESSAGES - i32::try_from(WAITING).unwrap() + 1;
    let waiting = l.unreconciled.waiting.iter().map(|m| m.id);
    assert!(waiting.eq(i64::from(left)..=i64::from(HOURS * MESSAGES)));
    assert_eq!(drafts(&db).await, format!("active:{DRAFT}"));
    // The state comes at last. One message takes the draft, and none waits. The
    // archive remembers each one that still waited, and none that left before.
    let then = Utc::now().timestamp() - 30;
    live(&mut l, vec![update(7, text(DRAFT, then)).into()]).await;
    assert_eq!(drafts(&db).await, "");
    let settled: Vec<_> = (left..=HOURS * MESSAGES)
        .map(|id| format!("7:{id}"))
        .collect();
    assert_eq!(settled.len(), WAITING);
    assert_eq!(consumed(&db).await, settled.join(","));
    assert!(l.unreconciled.waiting.is_empty());
}

/// One envelope takes longer than the time between two requests. The answer that
/// waits for it is older than what the envelope changed.
#[tokio::test]
async fn an_answer_that_waits_long_brings_no_sent_draft_back() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let db = sqlite().await;
    let cfg = on();
    let mut l = open(&db, &cfg, 100).await;
    type_at(&mut l, 7, DRAFT, -60).await;
    let then = Utc::now().timestamp() - 60;
    let calls = AtomicUsize::new(0);
    let mock = ta_telegram::mock::Mock::new(|_: &[u8]| {
        calls.fetch_add(1, Ordering::Relaxed);
        Ok(e::Updates::from(t::Updates {
            updates: vec![update(7, text(DRAFT, then)).into()],
            users: vec![],
            chats: vec![],
            date: 1,
            seq: 0,
        })
        .to_bytes())
    });
    let requests = l.drafts.requests(mock.backup());
    tokio::pin!(requests);
    let soon = Duration::from_millis(100);
    assert!(tokio::time::timeout(soon, &mut requests).await.is_err());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    live(&mut l, vec![new(sent(7, 1, DRAFT))]).await;
    assert_eq!(drafts(&db).await, "");
    // The next request is due while the first answer waits, and again while the
    // listener stores it.
    let long = crate::drafts::REFRESH * 2;
    tokio::time::pause();
    assert!(tokio::time::timeout(long, &mut requests).await.is_err());
    let answer = l.drafts.answers.recv().await.unwrap();
    assert!(tokio::time::timeout(long, &mut requests).await.is_err());
    tokio::time::resume();
    let at = Utc::now().naive_utc();
    l.apply_drafts(&answer.0, at).await.unwrap();
    assert_eq!(drafts(&db).await, "");
    assert_eq!(versions(&db).await, "");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    // The answer is stored, so the next request goes out.
    drop(answer);
    assert!(tokio::time::timeout(soon, &mut requests).await.is_err());
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}
