//! Events that wait in the archive database, on SQLite and PostgreSQL.
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU16, Ordering::Relaxed},
    },
    time::Duration,
};

use ta_db::Database;
use ta_notify::event_webhook::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::{sleep, timeout},
};

/// A receiver that answers every request with the status of the moment.
struct Receiver {
    url: String,
    status: Arc<AtomicU16>,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Receiver {
    async fn start(status: u16) -> Self {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let receiver = Self {
            url: format!("http://{}/event", server.local_addr().unwrap()),
            status: Arc::new(status.into()),
            seen: Arc::default(),
        };
        let (status, seen) = (receiver.status.clone(), receiver.seen.clone());
        tokio::spawn(async move {
            loop {
                let (stream, _) = server.accept().await.unwrap();
                let (status, seen) = (status.clone(), seen.clone());
                tokio::spawn(async move {
                    let mut reader = BufReader::new(stream);
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let line = line.trim().to_ascii_lowercase();
                        if let Some(n) = line.strip_prefix("content-length:") {
                            length = n.trim().parse().unwrap();
                        }
                        if line.is_empty() {
                            break;
                        }
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).await.unwrap();
                    let status = status.load(Relaxed);
                    let body = String::from_utf8(body).unwrap();
                    seen.lock().unwrap().push(format!("{status} {body}"));
                    let head = format!(
                        "HTTP/1.1 {status} x\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                    );
                    let _ = reader.get_mut().write_all(head.as_bytes()).await;
                });
            }
        });
        receiver
    }

    fn answer(&self, status: u16) {
        self.status.store(status, Relaxed);
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }

    fn sender(&self, db: &Database, account: i64, policy: RetryPolicy) -> EventWebhookSender {
        let mut sender = EventWebhookSender::new(WebhookConfig {
            enabled: true,
            url: self.url.clone(),
            events: [
                Event::MessageNew,
                Event::MessageEdited,
                Event::MessageDeleted,
            ]
            .into(),
            body_template: "{event} {account_id} {message_id} {text|raw}".into(),
            ..Default::default()
        })
        .unwrap();
        sender.store_undelivered(db.clone(), account, policy);
        sender
    }
}

const QUICK: RetryPolicy = RetryPolicy {
    keep: Duration::from_secs(3600),
    first_delay: Duration::from_millis(50),
    max_delay: Duration::from_millis(200),
};
/// No retry comes due during a test.
const SLOW: RetryPolicy = RetryPolicy {
    keep: Duration::from_secs(3600),
    first_delay: Duration::from_secs(1800),
    max_delay: Duration::from_secs(1800),
};

fn event(event: Event, account_id: i64, message_id: i64) -> WebhookEvent<'static> {
    WebhookEvent {
        event,
        account_id,
        chat_id: -7,
        message_id,
        chat_title: None,
        sender_id: None,
        sender_name: None,
        date: None,
        text: Some("a\0b \"🎉\""),
        old_text: None,
        new_text: None,
        media_type: None,
        is_outgoing: false,
    }
}

async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    timeout(Duration::from_secs(20), async {
        while !done().await {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

async fn archive(dir: &tempfile::TempDir) -> Database {
    let url = format!("sqlite:///{}/archive.db", dir.path().display());
    let db = Database::connect(&url).await.unwrap();
    db.migrate().await.unwrap();
    db
}

async fn setting(db: &Database, key: &str) -> Option<String> {
    let sql = "SELECT value FROM app_settings WHERE key=$1";
    match db {
        Database::Sqlite(p) => sqlx::query_scalar(sql).bind(key).fetch_optional(p).await,
        Database::Postgres(p) => sqlx::query_scalar(sql).bind(key).fetch_optional(p).await,
    }
    .unwrap()
}

async fn insert(db: &Database, key: &str, value: &str) {
    let sql = "INSERT INTO app_settings (key,value,updated_at) VALUES ($1,$2,'2026-01-01 00:00:00.000000')";
    match db {
        Database::Sqlite(p) => sqlx::query(sql)
            .bind(key)
            .bind(value)
            .execute(p)
            .await
            .map(|_| ()),
        Database::Postgres(p) => sqlx::query(sql)
            .bind(key)
            .bind(value)
            .execute(p)
            .await
            .map(|_| ()),
    }
    .unwrap();
}

async fn totals(db: &Database, account: i64) -> Option<String> {
    setting(db, &format!("event_webhook.totals.{account}")).await
}

fn stats(sender: &mut EventWebhookSender) -> (u64, u64, u64, u64) {
    let s = sender.stats();
    (
        s.webhook_sent,
        s.webhook_failed,
        s.webhook_dropped,
        s.webhook_pending,
    )
}

/// The receiver is down for longer than the three attempts, then the backup
/// restarts, and then the receiver comes back.
async fn an_outage_and_a_restart_lose_nothing(db: Database) {
    let receiver = Receiver::start(503).await;
    let mut sender = receiver.sender(&db, 1, SLOW);
    sender.fire(&event(Event::MessageNew, 1, 3));
    sender.drain().await;
    let failed = "503 message_new 1 3 a\0b \"🎉\"";
    assert_eq!(receiver.seen(), [failed; 3]);
    assert_eq!(stats(&mut sender), (0, 0, 0, 1));

    // Its edit does not overtake it, although the receiver would take it now.
    receiver.answer(204);
    sender.fire(&event(Event::MessageEdited, 1, 3));
    sender.drain().await;
    assert_eq!(receiver.seen().len(), 3);
    // Another message does not wait.
    sender.fire(&event(Event::MessageNew, 1, 4));
    sender.drain().await;
    assert_eq!(receiver.seen()[3], "204 message_new 1 4 a\0b \"🎉\"");
    assert_eq!(stats(&mut sender), (1, 0, 0, 2));
    sender.close().await;
    let row = "event_webhook.queue.1.-7.3";
    assert!(setting(&db, row).await.is_some());
    let waiting = r#"{"failed":0,"dropped":0,"pending":2}"#;
    assert_eq!(totals(&db, 1).await.as_deref(), Some(waiting));
    drop(sender);

    // The row is due half an hour later. Do not wait for it.
    let due = "UPDATE app_settings SET updated_at='2026-01-01 00:00:00.000000' WHERE key=$1";
    match &db {
        Database::Sqlite(p) => drop(sqlx::query(due).bind(row).execute(p).await.unwrap()),
        Database::Postgres(p) => drop(sqlx::query(due).bind(row).execute(p).await.unwrap()),
    }
    // The other account does not send it.
    let mut other = receiver.sender(&db, 2, QUICK);
    until("the other account starts", async || {
        totals(&db, 2).await.is_some()
    })
    .await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(receiver.seen().len(), 4);
    let mut sender = receiver.sender(&db, 1, QUICK);
    let none = r#"{"failed":0,"dropped":0,"pending":0}"#;
    until("the stored events arrive", async || {
        totals(&db, 1).await.as_deref() == Some(none)
    })
    .await;
    assert_eq!(
        receiver.seen()[4..],
        [
            "204 message_new 1 3 a\0b \"🎉\"",
            "204 message_edited 1 3 a\0b \"🎉\""
        ]
    );
    assert_eq!(setting(&db, row).await, None);
    assert_eq!(stats(&mut sender), (2, 0, 0, 0));
    sender.close().await;
    other.close().await;
}

#[tokio::test]
async fn sqlite_an_outage_and_a_restart_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    an_outage_and_a_restart_lose_nothing(archive(&dir).await).await;
}

#[tokio::test]
#[ignore = "requires a private PostgreSQL socket"]
async fn postgres_an_outage_and_a_restart_lose_nothing() {
    an_outage_and_a_restart_lose_nothing(postgres().await).await;
}

#[tokio::test]
#[ignore = "requires a private PostgreSQL socket"]
async fn postgres_zero_hours_give_up_what_an_earlier_run_left() {
    zero_hours_give_up_what_an_earlier_run_left(postgres().await).await;
}

/// A new archive. The tests that use it take turns.
async fn postgres() -> Database {
    let socket = std::env::var("TA_EVENTS_TEST_SOCKET").unwrap();
    let url = |db| format!("postgresql://fixture@localhost/{db}?host={socket}");
    let Database::Postgres(admin) = Database::connect(&url("postgres")).await.unwrap() else {
        unreachable!()
    };
    for sql in [
        "DROP DATABASE IF EXISTS webhook_retry_test",
        "CREATE DATABASE webhook_retry_test",
    ] {
        sqlx::query(sql).execute(&admin).await.unwrap();
    }
    let db = Database::connect(&url("webhook_retry_test")).await.unwrap();
    db.migrate().await.unwrap();
    db
}

/// A stop does not wait for the attempts that remain, and loses no event.
#[tokio::test]
async fn a_stop_stores_the_events_between_two_attempts() {
    let dir = tempfile::tempdir().unwrap();
    let db = archive(&dir).await;
    let receiver = Receiver::start(500).await;
    let mut sender = receiver.sender(&db, 1, SLOW);
    sender.fire(&event(Event::MessageNew, 1, 3));
    sender.fire(&event(Event::MessageEdited, 1, 3));
    sender.fire(&event(Event::MessageNew, 1, 4));
    until("both messages fail once", async || {
        receiver.seen().len() == 2
    })
    .await;
    timeout(Duration::from_secs(2), sender.close())
        .await
        .unwrap();
    assert_eq!(stats(&mut sender), (0, 0, 0, 3));
    receiver.answer(204);
    // The same sender works again after a close.
    sender.fire(&event(Event::MessageDeleted, 1, 3));
    sender.fire(&event(Event::MessageNew, 1, 5));
    sender.drain().await;
    assert_eq!(receiver.seen()[2..], ["204 message_new 1 5 a\0b \"🎉\""]);
    sender.close().await;
    let row = setting(&db, "event_webhook.queue.1.-7.3").await.unwrap();
    let row: serde_json::Value = serde_json::from_str(&row).unwrap();
    let events = row["events"].as_array().unwrap().iter();
    let events: Vec<_> = events.map(|e| e["event"].as_str().unwrap()).collect();
    assert_eq!(events, ["message_new", "message_edited", "message_deleted"]);
}

#[tokio::test]
async fn an_event_that_grows_too_old_is_given_up_and_counted_over_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let db = archive(&dir).await;
    let old = r#"{"tries":4,"events":[
        {"event":"message_new","body":"old","since":1},
        {"event":"message_edited","body":"young","since":99999999999}]}"#;
    insert(&db, "event_webhook.queue.1.-7.3", old).await;
    insert(
        &db,
        "event_webhook.totals.1",
        r#"{"failed":4,"dropped":2,"pending":9}"#,
    )
    .await;
    let receiver = Receiver::start(500).await;
    let mut sender = receiver.sender(&db, 1, QUICK);
    let wanted = r#"{"failed":5,"dropped":2,"pending":1}"#;
    until("the old event is given up", async || {
        totals(&db, 1).await.as_deref() == Some(wanted)
    })
    .await;
    // It got a last try, and the next event of the message got its first.
    assert_eq!(receiver.seen()[..2], ["500 old", "500 young"]);
    receiver.answer(204);
    until("the young event arrives", async || {
        stats(&mut sender) == (1, 1, 0, 0)
    })
    .await;
    let seen = receiver.seen();
    assert_eq!(seen.iter().filter(|s| s.ends_with("old")).count(), 1);
    assert_eq!(seen.last().unwrap(), "204 young");
    sender.close().await;
}

#[tokio::test]
async fn a_refused_event_is_not_stored_and_zero_hours_store_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = archive(&dir).await;
    let receiver = Receiver::start(404).await;
    let mut sender = receiver.sender(&db, 1, QUICK);
    sender.fire(&event(Event::MessageNew, 1, 3));
    sender.drain().await;
    assert_eq!(stats(&mut sender), (0, 1, 0, 0));
    sender.close().await;
    // A stored event that the receiver refuses ends too.
    let row = r#"{"tries":1,"events":[{"event":"message_new","body":"x","since":99999999999}]}"#;
    insert(&db, "event_webhook.queue.1.-7.4", row).await;
    let mut sender = receiver.sender(&db, 1, QUICK);
    let wanted = r#"{"failed":2,"dropped":0,"pending":0}"#;
    until("the stored event is refused", async || {
        totals(&db, 1).await.as_deref() == Some(wanted)
    })
    .await;
    sender.close().await;

    receiver.answer(500);
    let off = RetryPolicy {
        keep: Duration::ZERO,
        ..QUICK
    };
    let mut sender = receiver.sender(&db, 2, off);
    sender.fire(&event(Event::MessageNew, 2, 3));
    until("the first attempt", async || receiver.seen().len() == 3).await;
    sender.close().await;
    assert_eq!(stats(&mut sender), (0, 1, 0, 0));
    assert_eq!(setting(&db, "event_webhook.queue.2.-7.3").await, None);
    let wanted = r#"{"failed":1,"dropped":0,"pending":0}"#;
    assert_eq!(totals(&db, 2).await.as_deref(), Some(wanted));
}

#[tokio::test]
async fn a_full_queue_drops_the_new_event_and_counts_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = archive(&dir).await;
    let one = r#"{"event":"message_edited","body":"x","since":99999999999}"#;
    let events = vec![one; MAX_STORED as usize].join(",");
    let row = format!(r#"{{"tries":1,"events":[{events}]}}"#);
    insert(&db, "event_webhook.queue.1.-7.3", &row).await;
    let receiver = Receiver::start(500).await;
    let mut sender = receiver.sender(&db, 1, SLOW);
    sender.fire(&event(Event::MessageEdited, 1, 3));
    sender.drain().await;
    assert_eq!(stats(&mut sender), (0, 0, 1, MAX_STORED));
    sender.close().await;
    let wanted = format!(r#"{{"failed":0,"dropped":1,"pending":{MAX_STORED}}}"#);
    assert_eq!(totals(&db, 1).await, Some(wanted));
}

/// Without the stored time of its next try, a row would go out again at once.
#[tokio::test]
async fn a_database_that_takes_no_write_repeats_no_request() {
    let dir = tempfile::tempdir().unwrap();
    let db = archive(&dir).await;
    let row = r#"{"tries":1,"events":[{"event":"message_new","body":"x","since":99999999999}]}"#;
    insert(&db, "event_webhook.queue.1.-7.3", row).await;
    insert(&db, "event_webhook.queue.1.-7.4", "not json").await;
    let Database::Sqlite(pool) = &db else {
        unreachable!()
    };
    sqlx::raw_sql(
        "CREATE TRIGGER refuse BEFORE UPDATE ON app_settings
         WHEN OLD.key LIKE 'event_webhook.queue.%'
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(pool)
    .await
    .unwrap();
    let receiver = Receiver::start(204).await;
    let mut sender = receiver.sender(&db, 1, QUICK);
    // A row that does not parse goes away and stops nothing.
    until("the retries run", async || {
        setting(&db, "event_webhook.queue.1.-7.4").await.is_none()
    })
    .await;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(receiver.seen(), [""; 0]);
    sqlx::raw_sql("DROP TRIGGER refuse")
        .execute(pool)
        .await
        .unwrap();
    until("the event arrives", async || {
        stats(&mut sender) == (1, 0, 0, 0)
    })
    .await;
    assert_eq!(receiver.seen(), ["204 x"]);
    sender.close().await;
}

#[test]
fn the_policy_reads_two_settings_and_keeps_defaults_for_the_rest() {
    let read = |hours: &'static str, seconds: &'static str| {
        let policy = RetryPolicy::from_lookup(|key| {
            Some(
                match key {
                    "EVENT_WEBHOOK_RETRY_HOURS" => hours,
                    "EVENT_WEBHOOK_RETRY_MAX_SECONDS" => seconds,
                    _ => panic!("{key}"),
                }
                .to_owned(),
            )
        });
        (policy.keep.as_secs() / 3600, policy.max_delay.as_secs())
    };
    assert_eq!(RetryPolicy::from_lookup(|_| None), RetryPolicy::default());
    assert_eq!(read("", " "), (24, 900));
    assert_eq!(read("72", " 3600 "), (72, 3600));
    // The delay never ends below the first one.
    assert_eq!(read("0", "0"), (0, 30));
    assert_eq!(read("-1", "1.5"), (24, 900));
}

async fn execute(db: &Database, sql: &'static str) {
    match db {
        Database::Sqlite(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
        Database::Postgres(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
    }
    .unwrap();
}

/// The receiver takes the event, but the archive cannot delete the row. The
/// event still waits then, and it ends once.
#[tokio::test]
async fn an_event_ends_only_when_its_row_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let db = archive(&dir).await;
    let row = r#"{"tries":1,"events":[{"event":"message_new","body":"x","since":99999999999}]}"#;
    insert(&db, "event_webhook.queue.1.-7.3", row).await;
    execute(
        &db,
        "CREATE TRIGGER refuse BEFORE DELETE ON app_settings
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .await;
    let receiver = Receiver::start(204).await;
    let mut sender = receiver.sender(&db, 1, QUICK);
    until("the event goes out again", async || {
        receiver.seen().len() >= 3
    })
    .await;
    assert_eq!(stats(&mut sender), (0, 0, 0, 1));
    execute(&db, "DROP TRIGGER refuse").await;
    until("the row goes away", async || {
        setting(&db, "event_webhook.queue.1.-7.3").await.is_none()
    })
    .await;
    until("the event ends", async || {
        stats(&mut sender) == (1, 0, 0, 0)
    })
    .await;
    // The queue still takes an event.
    receiver.answer(503);
    sender.fire(&event(Event::MessageNew, 1, 4));
    sender.drain().await;
    assert_eq!(stats(&mut sender), (1, 0, 0, 1));
    sender.close().await;
}

/// An earlier event can wait, but the archive does not answer. The edit goes
/// out only after that event.
#[tokio::test]
async fn an_edit_waits_until_the_archive_can_tell_what_is_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = archive(&dir).await;
    let row =
        r#"{"tries":0,"events":[{"event":"message_new","body":"first","since":99999999999}]}"#;
    insert(&db, "event_webhook.queue.1.-7.3", row).await;
    execute(&db, "ALTER TABLE app_settings RENAME TO away").await;
    let receiver = Receiver::start(204).await;
    let mut sender = receiver.sender(&db, 1, QUICK);
    sender.fire(&event(Event::MessageEdited, 1, 3));
    // A stop does not wait for the archive.
    let mut stopped = receiver.sender(&db, 2, QUICK);
    stopped.fire(&event(Event::MessageEdited, 2, 3));
    sleep(Duration::from_millis(300)).await;
    timeout(Duration::from_secs(2), stopped.close())
        .await
        .unwrap();
    assert_eq!(stats(&mut stopped), (0, 1, 0, 0));
    assert_eq!(receiver.seen(), [""; 0]);
    execute(&db, "ALTER TABLE away RENAME TO app_settings").await;
    until("both events arrive", async || {
        stats(&mut sender) == (2, 0, 0, 0)
    })
    .await;
    let edited = "204 message_edited 1 3 a\0b \"🎉\"";
    assert_eq!(receiver.seen(), ["204 first", edited]);
    sender.close().await;
}

/// The operator turned the retries off while events waited. None of them goes
/// out, whether it is due or not.
async fn zero_hours_give_up_what_an_earlier_run_left(db: Database) {
    for message in [3, 4] {
        let key = format!("event_webhook.queue.1.-7.{message}");
        let one = r#"{"event":"message_new","body":"old","since":99999999999}"#;
        insert(
            &db,
            &key,
            &format!(r#"{{"tries":1,"events":[{one},{one}]}}"#),
        )
        .await;
    }
    execute(
        &db,
        "UPDATE app_settings SET updated_at='2999-01-01 00:00:00.000000'
         WHERE key='event_webhook.queue.1.-7.4'",
    )
    .await;
    let receiver = Receiver::start(204).await;
    let off = RetryPolicy {
        keep: Duration::ZERO,
        ..QUICK
    };
    let mut sender = receiver.sender(&db, 1, off);
    let wanted = r#"{"failed":4,"dropped":0,"pending":0}"#;
    until("the stored events are given up", async || {
        totals(&db, 1).await.as_deref() == Some(wanted)
    })
    .await;
    assert_eq!(stats(&mut sender), (0, 4, 0, 0));
    assert_eq!(receiver.seen(), [""; 0]);
    for message in [3, 4] {
        let key = format!("event_webhook.queue.1.-7.{message}");
        assert_eq!(setting(&db, &key).await, None);
    }
    // A new event still has its own attempts.
    sender.fire(&event(Event::MessageNew, 1, 3));
    sender.drain().await;
    assert_eq!(receiver.seen(), ["204 message_new 1 3 a\0b \"🎉\""]);
    sender.close().await;
}

#[tokio::test]
async fn sqlite_zero_hours_give_up_what_an_earlier_run_left() {
    let dir = tempfile::tempdir().unwrap();
    zero_hours_give_up_what_an_earlier_run_left(archive(&dir).await).await;
}
