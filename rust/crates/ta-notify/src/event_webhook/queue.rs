//! Events that did not arrive wait in the archive database. A background task
//! sends them again until they arrive or grow too old, also after a restart.
//!
//! The rows live in `app_settings`, so an archive needs no migration. Each
//! message has one row with its events in order, and `updated_at` holds the
//! time of its next try. One more row holds the totals that the viewer shows.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sqlx::types::chrono::Utc;
use ta_db::{Database, Stamp};
use tokio::{sync::Mutex, task::JoinSet};

use super::{Outcome, attempt};
use crate::http::Endpoint;

/// The events that wait in the archive database at most, for each account.
pub const MAX_STORED: u64 = 8192;
/// The messages that the background task tries at once.
const AT_ONCE: i64 = 10;
/// The log name of the module above.
const LOG: &str = "ta_notify::event_webhook";

const HOURS: &str = "EVENT_WEBHOOK_RETRY_HOURS";
const MAX_SECONDS: &str = "EVENT_WEBHOOK_RETRY_MAX_SECONDS";

/// How long, and how often, an event that did not arrive is sent again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// An event older than this is given up. Zero stores no events.
    pub keep: Duration,
    /// The wait before the first retry. It doubles after each failure.
    pub first_delay: Duration,
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            keep: Duration::from_secs(24 * 3600),
            first_delay: Duration::from_secs(30),
            max_delay: Duration::from_secs(15 * 60),
        }
    }
}

impl RetryPolicy {
    /// Read `EVENT_WEBHOOK_RETRY_HOURS` and `EVENT_WEBHOOK_RETRY_MAX_SECONDS`.
    pub fn from_env() -> Self {
        Self::from_lookup(|key| ta_config::environment::var(key).ok())
    }

    /// An invalid value logs a warning and keeps its default.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let number = |key: &str| {
            let value = get(key)?;
            let value = value.trim();
            if value.is_empty() {
                return None;
            }
            let number = ta_config::integer(key, value).ok();
            let number = number.and_then(|n| u32::try_from(n).ok());
            if number.is_none() {
                log::warn!(target: LOG, "{key} needs a whole number from 0 up, using the default");
            }
            number.map(u64::from)
        };
        let mut policy = Self::default();
        if let Some(hours) = number(HOURS) {
            policy.keep = Duration::from_secs(hours * 3600);
        }
        if let Some(seconds) = number(MAX_SECONDS) {
            policy.max_delay = Duration::from_secs(seconds).max(policy.first_delay);
        }
        policy
    }

    /// The wait after this many failed retries in the queue.
    fn delay(&self, tries: u32) -> Duration {
        let factor = 1 << tries.min(20);
        self.first_delay.saturating_mul(factor).min(self.max_delay)
    }
}

/// The counts since this sender started, but `pending` also has older events.
#[derive(Default)]
pub(super) struct Counters {
    pub sent: AtomicU64,
    pub failed: AtomicU64,
    pub dropped: AtomicU64,
    pub pending: AtomicU64,
    /// The events with a delivery that has not ended.
    pub flying: AtomicU64,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Totals {
    failed: u64,
    dropped: u64,
    pending: u64,
}

struct Stored {
    /// The totals of earlier runs.
    before: Totals,
    /// The totals in the database.
    written: Option<Totals>,
}

#[derive(Serialize, Deserialize)]
struct Waiting {
    event: String,
    body: String,
    /// Unix time in seconds.
    since: i64,
}

#[derive(Default, Serialize, Deserialize)]
struct Row {
    tries: u32,
    events: VecDeque<Waiting>,
}

macro_rules! read {
    ($db:expr, $method:ident, $sql:expr $(, $arg:expr)* $(,)?) => {
        match &$db {
            Database::Sqlite(pool) => sqlx::query_as($sql)$(.bind($arg))*.$method(pool).await,
            Database::Postgres(pool) => sqlx::query_as($sql)$(.bind($arg))*.$method(pool).await,
        }
    };
}

// One write. It waits for a locked SQLite file, as the archive's own writes do.
macro_rules! run {
    ($db:expr, $sql:expr $(, $arg:expr)* $(,)?) => {
        match &$db {
            Database::Sqlite(pool) => {
                let mut tx = ta_db::begin_write(pool).await?;
                sqlx::query($sql)$(.bind($arg))*.execute(&mut *tx).await?;
                tx.commit().await?;
            }
            Database::Postgres(pool) => {
                sqlx::query($sql)$(.bind($arg))*.execute(pool).await?;
            }
        }
    };
}

pub(super) struct Queue {
    db: Database,
    /// The keys of this account's rows start with this.
    rows: String,
    /// The key of this account's totals. The viewer reads it.
    totals: String,
    policy: RetryPolicy,
    counters: Arc<Counters>,
    /// None until the first read. Every change of a row holds the lock.
    stored: Mutex<Option<Stored>>,
}

impl Queue {
    pub fn new(db: Database, account: i64, policy: RetryPolicy, counters: Arc<Counters>) -> Self {
        Self {
            db,
            rows: format!("event_webhook.queue.{account}."),
            totals: format!("event_webhook.totals.{account}"),
            policy,
            counters,
            stored: Mutex::new(None),
        }
    }

    fn key(&self, (chat, message): (i64, i64)) -> String {
        format!("{}{chat}.{message}", self.rows)
    }

    /// The first call reads what earlier runs left.
    async fn load<'a>(&self, stored: &'a mut Option<Stored>) -> sqlx::Result<&'a mut Stored> {
        if stored.is_none() {
            let written: Option<Totals> = self
                .value(&self.totals)
                .await?
                .and_then(|v| serde_json::from_str(&v).ok());
            let rows: Vec<(String,)> = read!(
                self.db,
                fetch_all,
                "SELECT value FROM app_settings WHERE substr(key,1,length($1))=$1",
                &self.rows
            )?;
            let events = |(value,): &(String,)| match serde_json::from_str::<Row>(value) {
                Ok(row) => row.events.len() as u64,
                Err(_) => 0,
            };
            let pending = rows.iter().map(events).sum();
            self.counters.pending.store(pending, Relaxed);
            *stored = Some(Stored {
                before: written.unwrap_or_default(),
                written,
            });
        }
        Ok(stored.as_mut().expect("just set"))
    }

    async fn value(&self, key: &str) -> sqlx::Result<Option<String>> {
        let row: Option<(String,)> = read!(
            self.db,
            fetch_optional,
            "SELECT value FROM app_settings WHERE key=$1",
            key
        )?;
        Ok(row.map(|(value,)| value))
    }

    /// A value that does not parse holds nothing to send.
    async fn row(&self, key: &str) -> sqlx::Result<Option<Row>> {
        let value = self.value(key).await?;
        Ok(value.map(|v| serde_json::from_str(&v).unwrap_or_default()))
    }

    /// Store the row, and when to try it next.
    async fn write(&self, key: &str, row: &Row, wait: Duration) -> sqlx::Result<()> {
        let value = serde_json::to_string(row).expect("only primitive fields");
        self.upsert(key, &value, Stamp((Utc::now() + wait).naive_utc()))
            .await
    }

    async fn upsert(&self, key: &str, value: &str, at: Stamp) -> sqlx::Result<()> {
        run!(
            self.db,
            "INSERT INTO app_settings (key,value,updated_at) VALUES ($1,$2,$3)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
            key,
            value,
            at
        );
        Ok(())
    }

    /// Whether earlier events of the message still wait. While the database
    /// does not answer nobody knows, so this waits for its answer.
    pub async fn holds(&self, message: (i64, i64)) -> bool {
        // None of the stored events goes out.
        if self.policy.keep.is_zero() {
            return false;
        }
        loop {
            if let Ok(held) = self.look(message).await {
                return held;
            }
            tokio::time::sleep(self.pause()).await;
        }
    }

    async fn look(&self, message: (i64, i64)) -> sqlx::Result<bool> {
        let mut stored = self.stored.lock().await;
        self.load(&mut stored).await?;
        // Usually nothing waits, and this reads no database.
        Ok(self.counters.pending.load(Relaxed) > 0
            && self.value(&self.key(message)).await?.is_some())
    }

    /// The time between two looks into the database.
    fn pause(&self) -> Duration {
        self.policy.first_delay.min(Duration::from_secs(5))
    }

    /// Store events behind those of their message that already wait.
    pub async fn park(&self, message: (i64, i64), events: VecDeque<(String, String)>) {
        let count = events.len() as u64;
        if self.policy.keep.is_zero() {
            self.counters.failed.fetch_add(count, Relaxed);
            return;
        }
        match self.store(message, events).await {
            Ok(true) => {}
            Ok(false) => {
                self.counters.dropped.fetch_add(count, Relaxed);
                log::debug!(target: LOG, "Event webhook dropped: {MAX_STORED} events already wait");
            }
            Err(e) => {
                self.counters.failed.fetch_add(count, Relaxed);
                let e = ta_db::describe_sqlx_error(&e);
                log::warn!(target: LOG, "Event webhook could not store an event for a retry: {e}");
            }
        }
    }

    async fn store(
        &self,
        message: (i64, i64),
        events: VecDeque<(String, String)>,
    ) -> sqlx::Result<bool> {
        let mut stored = self.stored.lock().await;
        self.load(&mut stored).await?;
        let count = events.len() as u64;
        if self.counters.pending.load(Relaxed) + count > MAX_STORED {
            return Ok(false);
        }
        let key = self.key(message);
        let since = Utc::now().timestamp();
        let events = events
            .into_iter()
            .map(|(event, body)| Waiting { event, body, since });
        if let Some(mut row) = self.row(&key).await? {
            row.events.extend(events);
            let value = serde_json::to_string(&row).expect("only primitive fields");
            // The next try of the row keeps its time.
            run!(
                self.db,
                "UPDATE app_settings SET value=$2 WHERE key=$1",
                &key,
                &value
            );
        } else {
            let row = Row {
                tries: 0,
                events: events.collect(),
            };
            self.write(&key, &row, self.policy.delay(0)).await?;
        }
        self.counters.pending.fetch_add(count, Relaxed);
        Ok(true)
    }

    /// Tell the viewer the totals when they changed.
    pub async fn save_totals(&self) -> sqlx::Result<()> {
        let mut stored = self.stored.lock().await;
        let stored = self.load(&mut stored).await?;
        let now = Totals {
            failed: stored.before.failed + self.counters.failed.load(Relaxed),
            dropped: stored.before.dropped + self.counters.dropped.load(Relaxed),
            pending: self.counters.pending.load(Relaxed),
        };
        if stored.written != Some(now) {
            let value = serde_json::to_string(&now).expect("only primitive fields");
            let at = Stamp(Utc::now().naive_utc());
            self.upsert(&self.totals, &value, at).await?;
            stored.written = Some(now);
        }
        Ok(())
    }

    /// Send what is due until the sender closes.
    pub async fn run(self: Arc<Self>, endpoint: Endpoint) {
        let mut failing = false;
        loop {
            match self.turn(&endpoint).await {
                Ok(()) => failing = false,
                Err(e) if !std::mem::replace(&mut failing, true) => {
                    let e = ta_db::describe_sqlx_error(&e);
                    log::warn!(target: LOG, "Event webhook retries wait for the archive database: {e}");
                }
                Err(_) => {}
            }
            tokio::time::sleep(self.pause()).await;
        }
    }

    async fn turn(self: &Arc<Self>, endpoint: &Endpoint) -> sqlx::Result<()> {
        self.save_totals().await?;
        loop {
            let due: Vec<(String,)> = read!(
                self.db,
                fetch_all,
                "SELECT key FROM app_settings
                 WHERE substr(key,1,length($1))=$1 AND (updated_at<=$2 OR $4)
                 ORDER BY updated_at LIMIT $3",
                &self.rows,
                Stamp(Utc::now().naive_utc()),
                AT_ONCE,
                // Without retries, every stored event ends now.
                self.policy.keep.is_zero()
            )?;
            let mut tries = JoinSet::new();
            for (key,) in due {
                tries.spawn(self.clone().retry(endpoint.clone(), key));
            }
            // One that fails does not cut off the others.
            let results = tries.join_all().await;
            self.save_totals().await?;
            let ended = results.into_iter().collect::<sqlx::Result<Vec<_>>>()?;
            // While no event ends, the rest of the queue waits.
            if !ended.contains(&true) {
                return Ok(());
            }
        }
    }

    /// Send the events of one message in order until one does not arrive.
    /// Returns whether one of them ended.
    async fn retry(self: Arc<Self>, endpoint: Endpoint, key: String) -> sqlx::Result<bool> {
        let (mut next, mut wait) = {
            let _stored = self.stored.lock().await;
            let Some(mut row) = self.row(&key).await? else {
                return Ok(false);
            };
            if row.events.is_empty() {
                self.delete(&key).await?;
                return Ok(false);
            }
            if self.policy.keep.is_zero() {
                self.delete(&key).await?;
                let count = row.events.len() as u64;
                self.counters.pending.fetch_sub(count, Relaxed);
                for event in &row.events {
                    self.given_up(&event.event, "retries are off")
                        .fetch_add(1, Relaxed);
                }
                return Ok(true);
            }
            // Before the request: a database that takes no write must not
            // make the receiver get the same event again and again.
            row.tries = row.tries.saturating_add(1);
            self.reschedule(&key, row).await?
        };
        let mut ended = false;
        loop {
            let counter = match attempt(&endpoint, &next.body).await {
                Outcome::Sent => {
                    log::debug!(target: LOG, "Event webhook delivered ({})", next.event);
                    &self.counters.sent
                }
                Outcome::Refused(reason) => self.given_up(&next.event, &reason),
                Outcome::Unreached(reason) => {
                    let end = next
                        .since
                        .saturating_add_unsigned(self.policy.keep.as_secs());
                    let again = Utc::now()
                        .timestamp()
                        .saturating_add_unsigned(wait.as_secs());
                    if again <= end {
                        return Ok(ended);
                    }
                    self.given_up(&next.event, &reason)
                }
            };
            let _stored = self.stored.lock().await;
            // Later events of the message can have come meanwhile.
            let mut row = self.row(&key).await?.unwrap_or_default();
            let waited = row.events.pop_front().is_some();
            let following = if row.events.is_empty() {
                self.delete(&key).await?;
                None
            } else {
                // The next event gets its first attempt now.
                row.tries = 0;
                Some(self.reschedule(&key, row).await?)
            };
            // The event ends only now. Until its row has changed it still
            // waits, and it goes out again.
            if waited {
                self.counters.pending.fetch_sub(1, Relaxed);
            }
            counter.fetch_add(1, Relaxed);
            ended = true;
            let Some(following) = following else {
                return Ok(true);
            };
            (next, wait) = following;
        }
    }

    /// Store when to try the row after the coming try. Returns its first event
    /// and that wait. The row must hold an event.
    async fn reschedule(&self, key: &str, mut row: Row) -> sqlx::Result<(Waiting, Duration)> {
        let wait = self.policy.delay(row.tries);
        self.write(key, &row, wait).await?;
        Ok((row.events.pop_front().expect("an event"), wait))
    }

    async fn delete(&self, key: &str) -> sqlx::Result<()> {
        run!(self.db, "DELETE FROM app_settings WHERE key=$1", key);
        Ok(())
    }

    fn given_up(&self, event: &str, reason: &str) -> &AtomicU64 {
        log::warn!(target: LOG, "Event webhook given up ({event}: {reason})");
        &self.counters.failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durable_retry_delay_doubles_after_each_retry_until_the_cap() {
        let policy = RetryPolicy::default();
        for (retries, seconds) in [(0, 30), (1, 60), (2, 120), (5, 900), (u32::MAX, 900)] {
            assert_eq!(policy.delay(retries), Duration::from_secs(seconds));
        }
    }
}
