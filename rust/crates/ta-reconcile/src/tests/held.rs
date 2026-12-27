// SPDX-License-Identifier: GPL-3.0-or-later
//! The archive kept an old text because no version of it could be stored. The
//! cursor of the backup has passed the message, so a later backup asks for it.
use super::parts::{execute, list};
use super::*;

const TEXTS: &str = "SELECT id||' '||text||' '||is_deleted FROM messages
    WHERE account_id=1 AND chat_id=42 ORDER BY id";
const VERSIONS: &str = "SELECT text FROM message_versions";
const HELD: &str = "SELECT key FROM metadata WHERE key LIKE 'held_edit:%' ORDER BY key";
const FIRST: &str = "SELECT value FROM metadata WHERE key='held_edit:1:42:1'";

async fn a_later_backup_stores_a_held_edit(db: Database) {
    let refuse = match db {
        Database::Sqlite(_) => {
            "CREATE TRIGGER no_version BEFORE INSERT ON message_versions
             BEGIN SELECT RAISE(ABORT,'synthetic'); END"
        }
        Database::Postgres(_) => {
            "CREATE FUNCTION no_version() RETURNS trigger LANGUAGE plpgsql
             AS 'BEGIN RAISE EXCEPTION ''synthetic''; END';
             CREATE TRIGGER no_version BEFORE INSERT ON message_versions
             FOR EACH ROW EXECUTE FUNCTION no_version()"
        }
    };
    execute(&db, refuse.into()).await;
    // The edit is of the same second as the one that is stored.
    execute(
        &db,
        "UPDATE messages SET edit_date='2023-11-14 22:13:20.000000' WHERE id=1;
         INSERT INTO metadata(key,value) VALUES
           ('held_edit:1:42:1','2024-01-01T00:00:00.000000'),
           ('held_edit:1:42:2','2024-01-02T00:00:00.000000'),
           ('held_edit:2:42:1','2024-01-01T00:00:00.000000')"
            .into(),
    )
    .await;
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    let retry = async |chats: &[i64], started| crate::held::retry(&store, &s, chats, started).await;
    // A chat that this run did not read, and a try of this same run.
    assert_eq!(retry(&[43], now()).await.unwrap(), 0);
    let early = Time::parse_from_str("2023-01-01T00:00:00", "%FT%T").unwrap();
    assert_eq!(retry(&[42], early).await.unwrap(), 0);
    assert!(s.requests.borrow().is_empty());
    // No answer keeps both.
    for error in [flood(), ReadError::Disconnected] {
        s.lookups.borrow_mut().push_back(Err(error));
        assert_eq!(retry(&[42], now()).await.unwrap(), 0);
    }
    let all = ["held_edit:1:42:1", "held_edit:1:42:2", "held_edit:2:42:1"];
    assert_eq!(list(&db, HELD).await, all);
    // It fails again and waits. Message 2 is gone from Telegram: nothing to
    // wait for, and its row stays.
    s.reply(vec![message(1, "after").into(), empty(2)]);
    assert_eq!(retry(&[42], now()).await.unwrap(), 0);
    assert_eq!(list(&db, TEXTS).await, ["1 before 0", "2 second 0"]);
    assert_eq!(list(&db, HELD).await, [all[0], all[2]]);
    assert!(list(&db, FIRST).await[0].as_str() > "2024-01-02");
    let on = if db.is_postgres() {
        "ON message_versions"
    } else {
        ""
    };
    execute(&db, format!("DROP TRIGGER no_version {on}")).await;
    s.reply(vec![message(1, "after").into()]);
    assert_eq!(retry(&[42], now()).await.unwrap(), 1);
    assert_eq!(list(&db, TEXTS).await, ["1 after 0", "2 second 0"]);
    assert_eq!(list(&db, VERSIONS).await, ["before"]);
    assert_eq!(list(&db, HELD).await, [all[2]]);
    // Nothing asks again.
    assert_eq!(retry(&[42], now()).await.unwrap(), 0);
    assert_eq!(s.requests.borrow().len(), 4);
}

#[tokio::test]
async fn a_later_backup_stores_an_edit_that_was_held() {
    let (db, _) = fixture().await;
    a_later_backup_stores_a_held_edit(db).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_later_backup_stores_an_edit_that_was_held_on_postgres() {
    let (_cluster, db) = postgres::cluster().await;
    execute(&db, super::parts::CHAT.into()).await;
    execute(
        &db,
        "INSERT INTO messages(account_id,id,chat_id,date,text,is_outgoing,is_pinned) VALUES
         (1,1,42,'2020-01-01','before',0,0),(1,2,42,'2020-01-01','second',0,0)"
            .into(),
    )
    .await;
    a_later_backup_stores_a_held_edit(db.clone()).await;
    db.close().await;
}

/// The check for edits holds an edit too, and its window can pass the message.
#[tokio::test]
async fn an_edit_that_the_check_holds_waits_for_a_later_backup() {
    let (db, p) = fixture().await;
    sqlx::raw_sql(
        "CREATE TRIGGER no_version BEFORE INSERT ON message_versions
         BEGIN SELECT RAISE(ABORT,'synthetic'); END",
    )
    .execute(&p)
    .await
    .unwrap();
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    s.reply(vec![
        message(2, "second").into(),
        message(1, "after").into(),
    ]);
    run(&store, &s, &config(), vec![42], false).await.unwrap();
    assert_eq!(list(&db, HELD).await, ["held_edit:1:42:1"]);
}

async fn a_failing_chat_leaves_room_for_the_next(db: Database) {
    let refuse = match db {
        Database::Sqlite(_) => {
            "CREATE TRIGGER no_text BEFORE UPDATE ON messages WHEN NEW.chat_id=42
             BEGIN SELECT RAISE(ABORT,'synthetic'); END"
        }
        Database::Postgres(_) => {
            "CREATE FUNCTION no_text() RETURNS trigger LANGUAGE plpgsql
             AS 'BEGIN RAISE EXCEPTION ''synthetic''; END';
             CREATE TRIGGER no_text BEFORE UPDATE ON messages FOR EACH ROW
             WHEN (NEW.chat_id=42) EXECUTE FUNCTION no_text()"
        }
    };
    execute(&db, refuse.into()).await;
    // More than one run asks for, all older than the one of the other chat.
    execute(
        &db,
        "WITH RECURSIVE n(id) AS (SELECT 1 UNION ALL SELECT id+1 FROM n WHERE id<550)
         INSERT INTO metadata(key,value)
           SELECT 'held_edit:1:42:'||id,'2024-01-01T00:00:00.000000' FROM n;
         INSERT INTO metadata(key,value)
           VALUES('held_edit:1:43:1','2024-01-02T00:00:00.000000')"
            .into(),
    )
    .await;
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    let retry = async || crate::held::retry(&store, &s, &[42, 43], now()).await;
    // Every message comes, and the first batch fails. It takes every place.
    let ids = 1..=550;
    s.reply(ids.map(|id| message(id, "after").into()).collect());
    assert_eq!(retry().await.unwrap(), 0);
    assert_eq!(s.requests.borrow().len(), 1);
    // Now there is a place for the other chat. No answer also costs one chat.
    s.lookups
        .borrow_mut()
        .push_back(Err(ReadError::Disconnected));
    let mut other = message(1, "after");
    other.peer_id = PeerId::user(43).unwrap().into();
    s.reply(vec![other.into()]);
    assert_eq!(retry().await.unwrap(), 1);
    const OTHER: &str = "SELECT text FROM messages WHERE account_id=1 AND chat_id=43 AND id=1";
    assert_eq!(list(&db, OTHER).await, ["after"]);
    // Nothing is lost, and a newer time of another try stays.
    assert_eq!(list(&db, HELD).await.len(), 550);
    let before = list(&db, FIRST).await;
    store.postpone(42, &[(1, "older".into())]).await.unwrap();
    assert_eq!(list(&db, FIRST).await, before);
    store.postpone(42, &[(1, before[0].clone())]).await.unwrap();
    assert!(list(&db, FIRST).await > before);
}

/// The backup held the first text of an empty row. Such a message can have no
/// edit date.
async fn a_first_text_needs_no_edit_date(db: Database) {
    execute(
        &db,
        "UPDATE messages SET text='',edit_date=NULL WHERE id=1;
         UPDATE messages SET raw_data='[]' WHERE id=2;
         INSERT INTO metadata(key,value) VALUES
           ('held_edit:1:42:1','2024-01-01T00:00:00.000000'),
           ('held_edit:1:42:2','2024-01-01T00:00:00.000000')"
            .into(),
    )
    .await;
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    let mut first = message(1, "whole");
    first.edit_date = None;
    s.reply(vec![first.into(), message(2, "after").into()]);
    let edited = crate::held::retry(&store, &s, &[42], now()).await;
    assert_eq!(edited.unwrap(), 1);
    assert_eq!(list(&db, TEXTS).await, ["1 whole 0", "2 second 0"]);
    const DATED: &str = "SELECT text FROM messages WHERE edit_date IS NOT NULL";
    assert!(list(&db, DATED).await.is_empty());
    // The damaged row was not tried, so its mark stays, behind all others.
    assert_eq!(list(&db, HELD).await, ["held_edit:1:42:2"]);
    const SECOND: &str = "SELECT value FROM metadata WHERE key='held_edit:1:42:2'";
    assert!(list(&db, SECOND).await[0].as_str() > "2024-01-02");
}

#[tokio::test]
async fn a_chat_whose_held_edits_fail_leaves_room_for_the_next() {
    a_failing_chat_leaves_room_for_the_next(fixture().await.0).await;
}

#[tokio::test]
async fn a_held_first_text_is_stored_without_an_edit_date() {
    a_first_text_needs_no_edit_date(fixture().await.0).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn held_edits_that_fail_or_have_no_date_on_postgres() {
    let (_cluster, db) = postgres::cluster().await;
    execute(&db, super::parts::CHAT.into()).await;
    execute(
        &db,
        "INSERT INTO chats(account_id,id,ref,type,last_synced_message_id) VALUES(1,43,'third','private',0);
         INSERT INTO messages(account_id,id,chat_id,date,text,is_outgoing,is_pinned) VALUES
         (1,1,42,'2020-01-01','before',0,0),(1,2,42,'2020-01-01','second',0,0),
         (1,1,43,'2020-01-01','before',0,0)"
            .into(),
    )
    .await;
    a_failing_chat_leaves_room_for_the_next(db.clone()).await;
    execute(
        &db,
        "DROP TRIGGER no_text ON messages; DELETE FROM metadata WHERE key LIKE 'held_edit:%';
         DELETE FROM messages WHERE chat_id=43"
            .into(),
    )
    .await;
    a_first_text_needs_no_edit_date(db.clone()).await;
    db.close().await;
}
