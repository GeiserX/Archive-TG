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
    absence(db, TimeDelta::hours(hours), TimeDelta::zero()).await;
}

/// The mark that the listener leaves: it went away and was back so long ago.
async fn absence(db: &Database, since: TimeDelta, back: TimeDelta) {
    let ago = |time: TimeDelta| (Utc::now() - time).to_rfc3339();
    let (since, back) = (ago(since), ago(back));
    execute(
        db,
        format!(
            "INSERT INTO metadata(key,value) VALUES('listener_away_since','{since} {back}')
             ON CONFLICT(key) DO UPDATE SET value=excluded.value"
        ),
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

/// Two chats with a message of today and one of three days ago each.
async fn two_chats() -> Database {
    let (db, _) = fixture().await;
    execute(&db, "DELETE FROM reactions; DELETE FROM messages".into()).await;
    for (chat, id, days) in [(42, 12, 0), (42, 11, 3), (43, 22, 0), (43, 21, 3)] {
        let date = (now() - TimeDelta::days(days)).format("%F %T%.6f");
        execute(
            &db,
            format!(
                "INSERT INTO messages(account_id,id,chat_id,date,text,is_outgoing,is_pinned)
                 VALUES(1,{id},{chat},'{date}','text',0,0)"
            ),
        )
        .await;
    }
    db
}

/// A backup of both chats. It returns the messages of each request.
async fn both(db: &Database, days: &str, replies: Vec<ReadResult<e::Updates>>) -> Vec<Vec<i32>> {
    let store = Store::new(db, 1, 10).await.unwrap();
    let s = Synthetic::default();
    // The second request for a batch that failed.
    for _ in replies
        .iter()
        .filter(|r| matches!(r, Err(e) if !matches!(e, ReadError::Flood { .. })))
    {
        s.lookups
            .borrow_mut()
            .push_back(Err(ReadError::Disconnected));
    }
    s.updates.borrow_mut().extend(replies);
    let cfg = quiet(&[("REACTION_RESWEEP_DAYS", days)]);
    run(&store, &s, &cfg, vec![42, 43], false).await.unwrap();
    assert!(s.updates.borrow().is_empty() && s.lookups.borrow().is_empty());
    s.asked.take()
}

fn lost() -> ReadResult<e::Updates> {
    Err(ReadError::Disconnected)
}

/// The window is a day longer at the next run. That run still goes on with the
/// chats that are left.
#[tokio::test]
async fn a_longer_window_keeps_the_progress_of_the_check() {
    let db = two_chats().await;
    let day = TimeDelta::days(4) - TimeDelta::seconds(2);
    absence(&db, day, TimeDelta::zero()).await;
    let asked = both(&db, "0", vec![liked(12, 1), Err(flood())]).await;
    assert_eq!(asked, [[12, 11], [22, 21]]);
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    let asked = both(&db, "0", vec![liked(22, 1)]).await;
    assert_eq!(asked, [[22, 21]]);
    assert!(list(&db, MARK).await.is_empty());
}

/// What the first run read misses the reactions of the second absence.
#[tokio::test]
async fn another_absence_starts_the_check_again() {
    let db = two_chats().await;
    absence(&db, TimeDelta::days(4), TimeDelta::hours(5)).await;
    both(&db, "0", vec![liked(12, 1), Err(flood())]).await;
    absence(&db, TimeDelta::days(4), TimeDelta::zero()).await;
    let asked = both(&db, "0", vec![liked(12, 2), liked(22, 1)]).await;
    assert_eq!(asked, [[12, 11], [22, 21]]);
    assert!(list(&db, MARK).await.is_empty());
}

/// The tries end a week after the listener was back, however long it was away.
#[tokio::test]
async fn a_long_absence_does_not_end_the_tries_at_once() {
    let db = two_chats().await;
    let long = TimeDelta::days(90);
    absence(&db, long, TimeDelta::zero()).await;
    both(&db, "0", vec![lost(), liked(22, 1)]).await;
    assert_eq!(list(&db, MARK).await, ["listener_away_since"]);
    // Only the chat that failed.
    let asked = both(&db, "0", vec![liked(12, 1)]).await;
    assert_eq!(asked, [[12, 11]]);
    assert!(list(&db, MARK).await.is_empty());
    // By now no message in the window is older than the return.
    absence(&db, long, TimeDelta::days(8)).await;
    both(&db, "0", vec![lost(), lost()]).await;
    assert!(list(&db, MARK).await.is_empty());
}

/// The regular re-sweep of one day would never read the message of three days
/// ago again. The chat that failed keeps the longer window, and the other one
/// keeps its regular re-sweep.
#[tokio::test]
async fn a_failed_chat_keeps_the_window_of_the_absence() {
    let db = two_chats().await;
    absence(&db, TimeDelta::days(4), TimeDelta::zero()).await;
    let asked = both(&db, "1", vec![lost(), liked(22, 1)]).await;
    assert_eq!(asked, [[12, 11], [22, 21]]);
    assert_eq!(list(&db, MARK).await, ["listener_away_since"]);
    for reply in [lost(), liked(11, 1)] {
        assert_eq!(list(&db, MARK).await, ["listener_away_since"]);
        let asked = both(&db, "1", vec![reply, liked(22, 2)]).await;
        assert_eq!(asked, [vec![12, 11], vec![22]]);
    }
    assert!(list(&db, MARK).await.is_empty());
    let asked = both(&db, "1", vec![lost(), liked(22, 3)]).await;
    assert_eq!(asked, [[12], [22]]);
    // A regular window that is as long as that of the absence needs no mark.
    absence(&db, TimeDelta::hours(5), TimeDelta::zero()).await;
    both(&db, "2", vec![lost(), liked(22, 4)]).await;
    assert!(list(&db, MARK).await.is_empty());
}
