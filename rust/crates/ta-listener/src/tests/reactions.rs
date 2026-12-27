// SPDX-License-Identifier: GPL-3.0-or-later
//! PostgreSQL ends the connection while a reaction is written. Telegram does
//! not send a reaction again, so the write is repeated until it is stored.
use super::*;
use cluster::{refuse, run};
use driver::Source;
use std::collections::VecDeque;

/// Envelopes in order, as the real receiver gives them. `TRIES`: with its
/// repeats of a failed write, only much faster.
struct Wire<const TRIES: bool> {
    queue: VecDeque<UpdateAndPeers>,
    id: u64,
}

impl<const TRIES: bool> Source for Wire<TRIES> {
    const TIMED_REACTIONS: bool = true;
    const PAUSES: &'static [f64] = if TRIES { &[0.05; 5] } else { &[] };
    async fn batch(&mut self) -> ta_telegram::Result<&UpdateAndPeers> {
        self.queue.front().ok_or(ta_telegram::Error::Stopped)
    }
    fn pending_id(&self) -> u64 {
        self.id
    }
    async fn ack(&mut self) -> ta_telegram::Result<()> {
        self.queue.pop_front();
        self.id += 1;
        Ok(())
    }
}

fn liked(id: i32) -> UpdateAndPeers {
    let count = t::ReactionCount {
        chosen_order: None,
        reaction: t::ReactionEmoji {
            emoticon: "ok".into(),
        }
        .into(),
        count: 1,
    };
    let reactions = t::MessageReactions {
        min: false,
        can_see_list: false,
        reactions_as_tags: false,
        recent_reactions: None,
        top_reactors: None,
        results: vec![count.into()],
    };
    let update = t::UpdateMessageReactions {
        peer: PeerId::user(20).unwrap().into(),
        msg_id: id,
        top_msg_id: None,
        saved_peer_id: None,
        reactions: reactions.into(),
    };
    batch(vec![update.into()], vec![], vec![])
}

/// One start of the process. It ends when the feed is empty, or with an error.
async fn start<const TRIES: bool>(db: &Database, feed: Vec<UpdateAndPeers>) -> usize {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let mut wire = Wire::<TRIES> {
        queue: feed.into(),
        id: 1,
    };
    let mut files = Files;
    let end = l.drive(&mut wire, &mut files, std::future::pending());
    let limit = std::time::Duration::from_secs(60);
    let _ = tokio::time::timeout(limit, end).await.unwrap();
    wire.queue.len()
}

const JOURNAL: &str = "metadata FOR EACH ROW WHEN (NEW.key LIKE 'listener:reaction:%')";
const STORED: &str = "SELECT message_id||' '||emoji||' '||count FROM reactions";
const WAITING: &str =
    "SELECT CAST(count(*) AS TEXT) FROM metadata WHERE key LIKE 'listener:reaction:%'";

/// A person's message 1, and then the server ends the first `cuts` connections
/// that write to this table.
async fn cut(cluster: &Cluster, name: &'static str, table: &str, cuts: usize) -> Database {
    let db = cluster.database(name).await;
    let peer = PeerId::user(20).unwrap();
    let first = new(message(peer.into(), 1, None));
    let first = batch(vec![first], vec![values::user(20, "").into()], vec![]);
    assert_eq!(start::<true>(&db, vec![first]).await, 0);
    run(
        &db,
        &format!(
            "CREATE SEQUENCE cuts;
             CREATE FUNCTION cut() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN
                 IF nextval(''cuts'')<={cuts} THEN PERFORM pg_terminate_backend(pg_backend_pid()); END IF;
                 RETURN NEW; END';
             CREATE TRIGGER cut BEFORE INSERT ON {table} EXECUTE FUNCTION cut()"
        ),
    )
    .await;
    db
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_reaction_outlives_a_lost_connection() {
    let cluster = Cluster::new();
    // Before the reaction is in the journal.
    let db = cut(&cluster, "journal", JOURNAL, 3).await;
    assert_eq!(start::<true>(&db, vec![liked(1)]).await, 0);
    assert_eq!(list(&db, STORED).await, "1 ok 1");
    assert_eq!(list(&db, WAITING).await, "0");
    db.close().await;
    // In the journal, but not yet in its table: the next start stores it.
    let db = cut(&cluster, "table", "reactions FOR EACH ROW", 1).await;
    assert_eq!(start::<true>(&db, vec![liked(1)]).await, 0);
    assert_eq!(list(&db, STORED).await, "");
    assert_eq!(list(&db, WAITING).await, "1");
    assert_eq!(start::<true>(&db, vec![]).await, 0);
    assert_eq!(list(&db, STORED).await, "1 ok 1");
    assert_eq!(list(&db, WAITING).await, "0");
    db.close().await;
    // The control: without a repeat, the same cut loses it.
    let db = cut(&cluster, "control", JOURNAL, 1).await;
    assert_eq!(start::<false>(&db, vec![liked(1)]).await, 1);
    assert_eq!(list(&db, STORED).await, "");
    assert_eq!(list(&db, WAITING).await, "0");
    db.close().await;
}

/// A value that the database refuses is not tried again.
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_refused_reaction_is_written_once() {
    let cluster = Cluster::new();
    let db = cut(&cluster, "refused", "reactions FOR EACH ROW", 0).await;
    refuse(&db, "reactions", "NEW.message_id=1", "22001").await;
    assert_eq!(start::<true>(&db, vec![liked(1)]).await, 0);
    assert_eq!(list(&db, STORED).await, "");
    assert_eq!(list(&db, WAITING).await, "0");
    // Triggers run by name: `cut` counts each try before `refuse` ends it.
    let tries = "SELECT CAST(last_value AS TEXT) FROM cuts";
    assert_eq!(list(&db, tries).await, "1");
    db.close().await;
}
