// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts from the update to the stored versions, on both databases.
use super::*;
use chrono::TimeDelta;
use cluster::run;
use ta_telegram::Drafts;

const DRAFT: &str = "A long thought that nobody has sent yet";
const GROUP: i64 = -1_000_000_000_009;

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
                $name(db.clone()).await;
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
    excluded_chats_and_other_accounts
    an_active_draft_does_not_expire
    the_list_of_telegram_corrects_the_archive
    an_old_list_changes_nothing_newer
}

fn on() -> Config {
    config(&[("LISTEN_DRAFTS", "true")])
}

async fn open<'a>(db: &Database, config: &'a Config, owner: i64) -> Listener<'a> {
    Listener::open(db.clone(), config.for_account(1).unwrap(), owner)
        .await
        .unwrap()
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
        ON v.expires_at=d.expires_at AND d.cleared_at=d.updated_at";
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
    type_at(&mut l, 7, DRAFT, 0).await;
    live(&mut l, vec![update(7, empty()).into()]).await;
    assert_eq!(drafts(&db).await, "");
    // A message of last week does not take the draft of today away.
    type_at(&mut l, 7, DRAFT, 0).await;
    run(&db, "UPDATE messages SET created_at='2026-01-01 00:00:00'").await;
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
    let mut bytes = vec![0; 8];
    bytes.extend(9_i64.to_bytes());
    bytes.extend("Room".to_owned().to_bytes());
    bytes.extend(e::ChatPhoto::Empty.to_bytes());
    bytes.extend(1_i32.to_bytes());
    let mut group = t::Channel::from_bytes(&bytes).unwrap();
    group.megagroup = true;
    let chats = vec![e::Chat::Channel(group)];
    let updates = vec![topic(None).into(), topic(Some(5)).into(), saved(21).into()];
    let envelope = batch(updates, vec![], chats.clone());
    l.apply(&mut Files, &envelope).await.unwrap();
    let slots = "SELECT CAST(top_msg_id AS TEXT)||'/'||CAST(saved_peer_id AS TEXT) FROM drafts
        ORDER BY top_msg_id,saved_peer_id";
    assert_eq!(list(&db, slots).await, "0/0,0/21,5/0");
    let mut m = sent(GROUP, 30, DRAFT);
    let header = t::MessageReplyHeader {
        reply_to_scheduled: false,
        forum_topic: true,
        quote: false,
        reply_to_msg_id: Some(5),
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
    };
    m.reply_to = Some(header.into());
    let envelope = batch(vec![new(m)], vec![], chats);
    l.apply(&mut Files, &envelope).await.unwrap();
    assert_eq!(list(&db, slots).await, "0/0,0/21");
}

async fn excluded_chats_and_other_accounts(db: Database) {
    let cfg = config(&[
        ("LISTEN_DRAFTS", "true"),
        ("GLOBAL_EXCLUDE_CHAT_IDS", "8"),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "Secret*"),
    ]);
    let mut l = open(&db, &cfg, 100).await;
    let mut other = open(&db, &cfg, 200).await;
    let named = |id, name: &str| {
        let mut user = values::user(id, "");
        user.first_name = Some(name.into());
        e::User::User(user)
    };
    let updates = [7, 8, 9].map(|chat| update(chat, text(DRAFT, 1_700_000_000)).into());
    let users = vec![named(7, "Ana"), named(8, "Bob"), named(9, "Secret club")];
    let envelope = batch(updates.to_vec(), users.clone(), vec![]);
    l.apply(&mut Files, &envelope).await.unwrap();
    other.apply(&mut Files, &envelope).await.unwrap();
    let chats = "SELECT CAST(chat_id AS TEXT) FROM drafts ORDER BY account_id";
    assert_eq!(list(&db, chats).await, "7,7");
    // The complete list obeys the same rules.
    let mut list_of = all([7, 8, 9]
        .map(|chat| update(chat, text(DRAFT, 1_700_000_000)))
        .to_vec());
    list_of.users = users;
    let at = Utc::now().naive_utc();
    l.apply_drafts(&list_of, at).await.unwrap();
    assert_eq!(list(&db, chats).await, "7,7");
    // One account sends its text. The other one still has it.
    live(&mut l, vec![new(sent(7, 1, DRAFT))]).await;
    let accounts = "SELECT CAST(account_id AS TEXT) FROM drafts";
    assert_eq!(list(&db, accounts).await, other.account_id().to_string());
    let accounts = "SELECT CAST(account_id AS TEXT) FROM draft_versions";
    assert_eq!(list(&db, accounts).await, other.account_id().to_string());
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
    // The list names no topic, so it does not say that this one is gone.
    let expected =
        format!("active:written elsewhere,active:longer now,cleared:{DRAFT} 9,active:{DRAFT}");
    assert_eq!(drafts(&db).await, expected);
    let kept = "SELECT reason FROM draft_versions WHERE chat_id=7 ORDER BY id";
    assert_eq!(list(&db, kept).await, "initial,checkpoint");
    // Again, and nothing changes.
    let before = list(&db, "SELECT CAST(updated_at AS TEXT) FROM drafts").await;
    let later = at + TimeDelta::seconds(600);
    l.apply_drafts(&list_of, later).await.unwrap();
    let after = list(&db, "SELECT CAST(updated_at AS TEXT) FROM drafts").await;
    assert_eq!(before, after);
    // Now it names one, but not this one.
    let topics = all(vec![in_topic(10, Some(6), text("other topic", now))]);
    l.apply_drafts(&topics, later).await.unwrap();
    let status = "SELECT status FROM drafts ORDER BY chat_id,top_msg_id";
    assert_eq!(
        list(&db, status).await,
        "cleared,cleared,cleared,cleared,active"
    );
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
    let list = tokio::select! {
        () = requests => unreachable!(),
        list = lists.answers.recv() => list.unwrap(),
    };
    assert_eq!(list.drafts.len(), 1);
    assert_eq!(start.elapsed(), crate::drafts::REFRESH);
    let lines = log.take();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("Could not read the drafts from Telegram"));
}
