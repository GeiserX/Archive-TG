// SPDX-License-Identifier: GPL-3.0-or-later
//! A history that the user cleared, with DELETION_MODE=hard.
use super::parts::{execute, list};
use super::*;
use std::ops::RangeInclusive;

/// A chat that still has these messages. Every other one is missing.
#[derive(Default)]
struct Chat {
    present: RefCell<BTreeSet<i32>>,
    requests: RefCell<usize>,
    /// The answers of these requests, counted from 1, are errors.
    errors: RefCell<BTreeMap<usize, ReadError>>,
}

impl Chat {
    fn set(&self, ids: impl IntoIterator<Item = i32>) {
        *self.present.borrow_mut() = ids.into_iter().collect();
        *self.requests.borrow_mut() = 0;
    }
}

impl Source for Chat {
    async fn resolve(&self, chat: i64) -> ReadResult<PeerRef> {
        let id = PeerId::from_bot_api_dialog_id(chat).unwrap();
        Ok(id.to_ambient_ref())
    }
    async fn confirm(&self, _: PeerRef, _: &wire::Batch<'_>) -> ReadResult<Option<i32>> {
        Ok(Some(0))
    }
    async fn lookup(&self, _: PeerRef, ids: &[i32], _: bool) -> ReadResult<Messages> {
        *self.requests.borrow_mut() += 1;
        let number = *self.requests.borrow();
        if let Some(error) = self.errors.borrow_mut().remove(&number) {
            return Err(error);
        }
        assert!(ids.len() <= 100);
        let row = |&id: &i32| match self.present.borrow().contains(&id) {
            true => message(id, "text").into(),
            false => empty(id),
        };
        Ok(page(ids.iter().map(row).collect()))
    }
    async fn rich(&self, _: PeerRef, _: i32) -> ReadResult<Messages> {
        unreachable!()
    }
    async fn pins(&self, _: PeerRef) -> ReadResult<Messages> {
        unreachable!()
    }
    async fn reactions(&self, _: PeerRef, _: &[i32]) -> ReadResult<e::Updates> {
        unreachable!()
    }
}

/// Only these messages, all with an old date.
async fn archive(db: &Database, ids: RangeInclusive<i32>) {
    let rows: Vec<String> = ids
        .map(|id| format!("(1,{id},42,'2020-01-01 00:00:00','text',0,0)"))
        .collect();
    execute(
        db,
        format!(
            "DELETE FROM reactions; DELETE FROM messages; DELETE FROM metadata;
             DELETE FROM sync_status;
             INSERT INTO messages(account_id,id,chat_id,date,text,is_outgoing,is_pinned) VALUES {}",
            rows.join(",")
        ),
    )
    .await;
}

/// The rows that are left, and how many of them are marked as deleted.
async fn left(db: &Database) -> String {
    let sql = "SELECT CAST(count(*) AS TEXT)||'/'||CAST(COALESCE(sum(is_deleted),0) AS TEXT)
        FROM messages";
    list(db, sql).await.remove(0)
}

async fn a_cleared_history_keeps_its_rows(db: Database) {
    let store = Store::new(&db, 1, 10).await.unwrap();
    let hard = |pairs: &[(&str, &str)]| {
        let fixed = [("SYNC_DELETIONS_EDITS", "true"), ("DELETION_MODE", "hard")];
        Config::from_map(pairs.iter().copied().chain(fixed)).unwrap()
    };
    let cfg = hard(&[]);
    let chat = Chat::default();
    let check = async |cfg: &Config| {
        let log = ta_say::capture();
        let changes = run(&store, &chat, cfg, vec![42], false).await.unwrap();
        let mut lines = log.take();
        lines.retain(|line| line.contains("Clear history"));
        (changes, lines)
    };
    let warning = |count| {
        format!(
            "WARNING - telegram_archive.telegram_backup - Most messages of 1 chat(s) are gone from Telegram at once, as after \"Clear history\". DELETION_MODE=hard did not remove them: {count} message(s) stay in the archive, marked as deleted"
        )
    };
    // A new message comes after the history is cleared.
    archive(&db, 1..=251).await;
    chat.set([251]);
    let (changes, lines) = check(&cfg).await;
    assert_eq!(changes.deleted, 250);
    assert_eq!(left(&db).await, "251/250");
    assert_eq!(lines, [warning(250)]);
    // Nothing is left to say or to remove.
    let (changes, lines) = check(&cfg).await;
    assert_eq!((changes.deleted, lines.len()), (0, 0));
    assert_eq!(left(&db).await, "251/250");
    // Single deletions still remove the rows, also the first message.
    archive(&db, 1..=251).await;
    chat.set((2..=251).filter(|id| ![5, 100, 101, 250].contains(id)));
    let (changes, lines) = check(&cfg).await;
    assert_eq!((changes.deleted, lines.len()), (5, 0));
    assert_eq!(left(&db).await, "246/0");
    // So does the first message of a very short chat.
    archive(&db, 1..=2).await;
    chat.set([2]);
    check(&cfg).await;
    assert_eq!(left(&db).await, "1/0");
    // The messages after the cleared part follow the mode.
    archive(&db, 1..=251).await;
    chat.set((200..=251).filter(|id| *id != 240));
    let (_, lines) = check(&cfg).await;
    assert_eq!(left(&db).await, "250/199");
    assert_eq!(lines, [warning(199)]);
    // Without the sample nothing is known, so nothing is removed.
    for (error, floods) in [(ReadError::Disconnected, 0), (flood(), 1)] {
        archive(&db, 1..=251).await;
        chat.set([251]);
        // The first batch fails, and each other one is only gone messages.
        let failed = (1..=6).map(|n| (n, ReadError::Disconnected));
        *chat.errors.borrow_mut() = failed.collect();
        chat.errors.borrow_mut().remove(&1);
        chat.errors.borrow_mut().insert(2, error);
        check(&cfg).await;
        assert_eq!(left(&db).await, "251/0", "{floods}");
        chat.errors.borrow_mut().clear();
    }
    // The rotation needs more than one run. All of them decide alike, also when
    // more new messages than old ones are left.
    archive(&db, 1..=600).await;
    chat.set(301..=600);
    let some = hard(&[
        ("SYNC_DELETIONS_EDITS_DAYS", "1"),
        ("SYNC_DELETIONS_EDITS_OLDER_PER_RUN", "100"),
    ]);
    execute(
        &db,
        "DELETE FROM messages WHERE id BETWEEN 501 AND 600".into(),
    )
    .await;
    for _ in 0..6 {
        check(&some).await;
    }
    assert_eq!(left(&db).await, "500/300");
    // The batch at the boundary fails. The next batch must still detect
    // the smallest majority, even between two of the evenly spaced samples.
    for cleared in [303, 304] {
        archive(&db, 1..=604).await;
        chat.set(cleared + 1..=604);
        chat.errors.borrow_mut().insert(4, ReadError::Disconnected);
        check(&cfg).await;
        check(&cfg).await;
        assert_eq!(left(&db).await, format!("604/{cleared}"));
    }
    // The default mode asks nothing more.
    archive(&db, 1..=250).await;
    chat.set([250]);
    let soft = config();
    check(&soft).await;
    assert_eq!(left(&db).await, "250/249");
    assert_eq!(*chat.requests.borrow(), 3);
}

#[tokio::test]
async fn a_cleared_history_keeps_its_rows_in_hard_mode() {
    let (db, _) = fixture().await;
    a_cleared_history_keeps_its_rows(db).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_cleared_history_keeps_its_rows_in_hard_mode_on_postgres() {
    let (_cluster, db) = postgres::cluster().await;
    execute(&db, super::parts::CHAT.into()).await;
    a_cleared_history_keeps_its_rows(db.clone()).await;
    db.close().await;
}
