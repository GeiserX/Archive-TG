// SPDX-License-Identifier: GPL-3.0-or-later
//! Texts of which only a part arrived. A later backup asks for the rest.
use super::*;
use serde_json::json;

fn rich(id: i32, text: &str, part: bool) -> t::Message {
    let mut m = message(id, "");
    let text = t::TextPlain { text: text.into() }.into();
    m.rich_message = Some(
        t::RichMessage {
            rtl: false,
            part,
            photos: vec![],
            documents: vec![],
            blocks: vec![t::PageBlockParagraph { text }.into()],
        }
        .into(),
    );
    m
}

pub(super) async fn execute(db: &Database, sql: String) {
    let sql = sqlx::AssertSqlSafe(sql);
    match db {
        Database::Sqlite(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
        Database::Postgres(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
    }
    .unwrap();
}

pub(super) async fn list(db: &Database, sql: &'static str) -> Vec<String> {
    match db {
        Database::Sqlite(p) => sqlx::query_scalar(sql).fetch_all(p).await,
        Database::Postgres(p) => sqlx::query_scalar(sql).fetch_all(p).await,
    }
    .unwrap()
}

const TEXTS: &str = "SELECT text FROM messages WHERE account_id=1 AND id>=10 ORDER BY id";
const WAITING: &str = "SELECT key FROM metadata WHERE key LIKE 'rich_part:%' ORDER BY key";

/// Messages from 10 on, as an earlier release stored the start of their text.
async fn stored(db: &Database, count: i32) {
    for id in 10..10 + count {
        let mut raw = json!({"rich_message": ta_capture::rich_message(
            rich(id, "The north", true).rich_message.as_ref().unwrap()), "keep": 1});
        raw["entities"] = json!([]);
        // The spacing of the backup and that of the check for edits.
        let raw = match id % 2 {
            0 => ta_backup::archive_json(&raw),
            _ => raw.to_string(),
        };
        execute(
            db,
            format!(
                "INSERT INTO messages(account_id,id,chat_id,date,text,edit_date,is_outgoing,is_pinned,raw_data)
                 VALUES(1,{id},42,'2020-01-01 00:00:00','The north','2023-11-14 22:13:20.000000',0,0,'{raw}')"
            ),
        )
        .await;
    }
}

async fn later(store: &Store<'_>, s: &Synthetic) -> usize {
    rich::finish_parts(store, s, &[42], now()).await.unwrap()
}

async fn a_later_backup_completes_a_text(db: Database) {
    stored(&db, 2).await;
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    let answer = |reply| s.rich.borrow_mut().push_back(reply);
    let whole = |id| Ok(page(vec![rich(id, "The north lot", false).into()]));
    // A chat that this run did not read is not asked about.
    assert_eq!(
        rich::finish_parts(&store, &s, &[43], now()).await.unwrap(),
        0
    );
    // The flood ends the requests of this run. The next run goes on.
    answer(Err(flood()));
    assert_eq!(later(&store, &s).await, 0);
    assert_eq!(list(&db, TEXTS).await, ["The north", "The north"]);
    // One request fails. It does not keep the other from its text.
    answer(Err(ReadError::Disconnected));
    answer(whole(11));
    assert_eq!(later(&store, &s).await, 1);
    assert_eq!(list(&db, TEXTS).await, ["The north", "The north lot"]);
    assert_eq!(list(&db, WAITING).await, ["rich_part:1:42:10"]);
    // Another edit, another start and one more part are not its rest.
    let mut edited = rich(10, "The north lot", false);
    edited.edit_date = Some(1_700_000_001);
    for other in [
        edited,
        rich(10, "The south lot", false),
        rich(10, "The north lot", true),
        message(10, "The north lot"),
    ] {
        answer(Ok(page(vec![other.into()])));
        assert_eq!(later(&store, &s).await, 0);
        assert_eq!(list(&db, TEXTS).await, ["The north", "The north lot"]);
    }
    // What this same run already tried waits for the next one.
    let before = now() - TimeDelta::hours(1);
    assert_eq!(
        rich::finish_parts(&store, &s, &[42], before).await.unwrap(),
        0
    );
    answer(whole(10));
    assert_eq!(later(&store, &s).await, 1);
    assert_eq!(list(&db, TEXTS).await, ["The north lot", "The north lot"]);
    assert_eq!(list(&db, WAITING).await, [""; 0]);
    let raw = "SELECT raw_data FROM messages WHERE account_id=1 AND id>=10";
    for raw in list(&db, raw).await {
        let raw: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(raw["rich_message"].is_object());
        // A whole text has no such flag.
        assert_ne!(raw["rich_message"]["part"], true);
        assert_eq!(raw["keep"], 1);
    }
    // The rest of a text is no new version of it, and nothing asks again.
    let versions = "SELECT CAST(count(*) AS TEXT) FROM message_versions";
    assert_eq!(list(&db, versions).await, ["0"]);
    assert_eq!(later(&store, &s).await, 0);
    assert!(s.rich.borrow().is_empty());
}

#[tokio::test]
async fn a_later_backup_completes_a_text_that_arrived_in_part() {
    let (db, _) = fixture().await;
    a_later_backup_completes_a_text(db).await;
}

#[cfg(unix)]
pub(super) const CHAT: &str = "UPDATE accounts SET telegram_user_id=10 WHERE id=1;
    INSERT INTO chats(account_id,id,ref,type,last_synced_message_id) VALUES (1,42,'first','private',0)";

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_later_backup_completes_a_text_that_arrived_in_part_on_postgres() {
    let (_cluster, db) = postgres::cluster().await;
    execute(&db, CHAT.into()).await;
    a_later_backup_completes_a_text(db.clone()).await;
    db.close().await;
}

/// The database refuses one whole text. That holds back none of the others.
#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_refused_text_does_not_hold_back_the_others_on_postgres() {
    let (_cluster, db) = postgres::cluster().await;
    execute(&db, CHAT.into()).await;
    stored(&db, 2).await;
    execute(
        &db,
        "CREATE FUNCTION no_text() RETURNS trigger LANGUAGE plpgsql
         AS 'BEGIN RAISE EXCEPTION ''synthetic'' USING ERRCODE=''22021''; END';
         CREATE TRIGGER no_text BEFORE UPDATE ON messages
         FOR EACH ROW WHEN (NEW.id=10) EXECUTE FUNCTION no_text()"
            .into(),
    )
    .await;
    let store = Store::new(&db, 1, 10).await.unwrap();
    // The refused text comes first.
    store.parts().await.unwrap();
    store
        .save_meta("rich_part:1:42:11", "2024-01-01T00:00:00.000000".into())
        .await
        .unwrap();
    let s = Synthetic::default();
    for id in [10, 11] {
        let whole = page(vec![rich(id, "The north lot", false).into()]);
        s.rich.borrow_mut().push_back(Ok(whole));
    }
    assert_eq!(later(&store, &s).await, 1);
    assert_eq!(list(&db, TEXTS).await, ["The north", "The north lot"]);
    // It waits behind the others for the next run.
    let last = "SELECT key FROM metadata WHERE key LIKE 'rich_part:%' AND value<>''";
    assert_eq!(list(&db, last).await, ["rich_part:1:42:10"]);
    db.close().await;
}

/// One run asks for 50 texts. Those that fail go behind the others.
#[tokio::test]
async fn a_run_asks_for_a_limited_number_of_texts() {
    let (db, _) = fixture().await;
    stored(&db, 60).await;
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    for _ in 0..50 {
        s.rich.borrow_mut().push_back(Err(ReadError::Disconnected));
    }
    assert_eq!(later(&store, &s).await, 0);
    assert!(s.rich.borrow().is_empty());
    let first =
        "SELECT CAST(count(*) AS TEXT) FROM metadata WHERE key LIKE 'rich_part:%' AND value=''";
    assert_eq!(list(&db, first).await, ["10"]);
    for _ in 0..50 {
        s.rich.borrow_mut().push_back(Err(ReadError::Disconnected));
    }
    assert_eq!(later(&store, &s).await, 0);
    assert_eq!(list(&db, first).await, ["0"]);
}

/// The check for edits stores a part when its own request fails.
#[tokio::test]
async fn an_edit_that_arrived_in_part_waits_for_its_rest() {
    let (db, _) = fixture().await;
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    s.rich.borrow_mut().push_back(Err(flood()));
    s.reply(vec![empty(2), rich(1, "The north", true).into()]);
    s.access.borrow_mut().push_back(Ok(false));
    run(&store, &s, &config(), vec![42], false).await.unwrap();
    assert_eq!(list(&db, WAITING).await, ["rich_part:1:42:1"]);
    let whole = page(vec![rich(1, "The north lot", false).into()]);
    s.rich.borrow_mut().push_back(Ok(whole));
    assert_eq!(later(&store, &s).await, 1);
    let text = "SELECT text FROM messages WHERE account_id=1 AND chat_id=42 AND id=1";
    assert_eq!(list(&db, text).await, ["The north lot"]);
}
