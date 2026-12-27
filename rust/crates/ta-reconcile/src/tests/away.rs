// SPDX-License-Identifier: GPL-3.0-or-later
//! The listener was away, and Telegram does not repeat reactions. One backup
//! reads those of the recent messages.
use super::parts::{execute, list};
use super::*;

/// Telegram's answer for one message of chat 42.
fn liked(id: i32, count: i32) -> ReadResult<e::Updates> {
    let update = t::UpdateMessageReactions {
        peer: PeerId::user(42).unwrap().into(),
        msg_id: id,
        top_msg_id: None,
        saved_peer_id: None,
        reactions: reactions(false, &[count]),
    };
    Ok(t::Updates {
        updates: vec![update.into()],
        users: vec![],
        chats: vec![],
        date: 0,
        seq: 0,
    }
    .into())
}

fn quiet(pairs: &[(&str, &str)]) -> Config {
    let delay = ("REACTION_RESWEEP_BATCH_DELAY_SECONDS", "0");
    Config::from_map(pairs.iter().copied().chain([delay])).unwrap()
}

async fn away(db: &Database, hours: i64) {
    let since = (Utc::now() - TimeDelta::hours(hours)).to_rfc3339();
    execute(
        db,
        format!("INSERT INTO metadata(key,value) VALUES('listener_away_since','{since}')"),
    )
    .await;
}

const MARK: &str = "SELECT key FROM metadata WHERE key LIKE 'listener_away_since%'";
const COUNTS: &str = "SELECT CAST(message_id AS TEXT)||'='||CAST(count AS TEXT) FROM reactions
    WHERE account_id=1 AND chat_id=42 AND removed_at IS NULL AND message_id>=10 ORDER BY 1";

/// Messages of today, of three days ago and of 30 days ago.
async fn one_backup_reads_the_reactions(db: Database) {
    for (id, days) in [(12, 0), (11, 3), (10, 30)] {
        let date = (now() - TimeDelta::days(days)).format("%F %T%.6f");
        execute(
            &db,
            format!(
                "INSERT INTO messages(account_id,id,chat_id,date,text,is_outgoing,is_pinned)
                 VALUES(1,{id},42,'{date}','text',0,0)"
            ),
        )
        .await;
    }
    let store = Store::new(&db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    let answer = |reply| s.updates.borrow_mut().push_back(reply);
    let backup = async |cfg: &Config| run(&store, &s, cfg, vec![42], false).await.unwrap();
    let nothing: [&str; 0] = [];
    // The listener was not away, or nobody wants reactions: no request.
    backup(&quiet(&[])).await;
    away(&db, 5).await;
    backup(&quiet(&[("LISTEN_REACTIONS", "false")])).await;
    assert_eq!(list(&db, COUNTS).await, nothing);
    assert_eq!(list(&db, MARK).await, ["listener_away_since"]);
    // A FloodWait and a failed request leave the check to the next backup.
    answer(Err(flood()));
    assert_eq!(backup(&quiet(&[])).await.deferred, 1);
    assert_eq!(list(&db, MARK).await, ["listener_away_since"]);
    answer(Err(ReadError::Disconnected));
    s.lookups
        .borrow_mut()
        .push_back(Err(ReadError::Disconnected));
    assert_eq!(backup(&quiet(&[])).await.failed_batches, 1);
    assert_eq!(list(&db, MARK).await, ["listener_away_since"]);
    // It reads the recent messages only, once.
    answer(liked(12, 4));
    let log = ta_say::capture();
    backup(&quiet(&[])).await;
    assert_eq!(
        log.take(),
        [
            "INFO - telegram_archive.telegram_backup - The listener was away: checking once the reactions on messages of the last 2 day(s)"
        ]
    );
    assert_eq!(list(&db, COUNTS).await, ["12=4"]);
    assert_eq!(list(&db, MARK).await, nothing);
    backup(&quiet(&[])).await;
    assert!(s.updates.borrow().is_empty() && s.lookups.borrow().is_empty());
    // A longer absence looks back further, and at most a week.
    away(&db, 24 * 90).await;
    answer(liked(11, 5));
    backup(&quiet(&[])).await;
    // An answer for a message that was not asked for changes nothing.
    away(&db, 24 * 90).await;
    answer(liked(10, 6));
    backup(&quiet(&[])).await;
    assert_eq!(list(&db, COUNTS).await, ["11=5", "12=4"]);
    // A longer regular re-sweep keeps its days.
    away(&db, 5).await;
    answer(liked(10, 6));
    backup(&quiet(&[("REACTION_RESWEEP_DAYS", "60")])).await;
    assert_eq!(list(&db, COUNTS).await, ["10=6", "11=5", "12=4"]);
    assert_eq!(list(&db, MARK).await, nothing);
    assert!(s.updates.borrow().is_empty());
}

#[tokio::test]
async fn one_backup_reads_the_reactions_of_an_absence() {
    let (db, _) = fixture().await;
    // The messages of the fixture are for other tests.
    execute(&db, "DELETE FROM reactions; DELETE FROM messages".into()).await;
    one_backup_reads_the_reactions(db).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn one_backup_reads_the_reactions_of_an_absence_on_postgres() {
    let (_cluster, db) = postgres::cluster().await;
    execute(&db, super::parts::CHAT.into()).await;
    one_backup_reads_the_reactions(db.clone()).await;
    db.close().await;
}
