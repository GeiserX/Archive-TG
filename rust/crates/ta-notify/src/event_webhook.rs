//! Single-pass templates and bounded delivery for live new-message, edit and deletion events.

mod queue;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, LazyLock, atomic::Ordering::Relaxed},
    time::Duration,
};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::{Captures, Regex};
use reqwest::{
    Method, StatusCode,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, USER_AGENT},
};
use serde::{Serialize, Serializer};
use serde_json::Value;
use ta_db::Database;
use tokio::{
    sync::{
        Semaphore,
        oneshot::{self, error::TryRecvError},
        watch,
    },
    task::{JoinError, JoinSet},
    time::timeout,
};

use crate::{ConfigError, http::Endpoint};
use queue::{Counters, Queue};
pub use queue::{MAX_STORED, RetryPolicy};

pub const DEFAULT_BODY_TEMPLATE: &str = concat!(
    r#"{"event":"{event}","account_id":{account_id},"chat_id":{chat_id},"#,
    r#""chat_title":"{chat_title}","message_id":{message_id},"#,
    r#""sender_id":"{sender_id}","sender_name":"{sender_name}","date":"{date}","#,
    r#""text":"{text}","old_text":"{old_text}","new_text":"{new_text}","#,
    r#""media_type":"{media_type}","is_outgoing":{is_outgoing}}"#,
);
pub const MAX_IN_FLIGHT: usize = 100;
/// The events that waited for a name and are not delivered yet.
pub const MAX_WAITED: usize = 8192;
/// The time to store undelivered events when the sender closes, and then the
/// totals. The listener's own stop has a deadline of 5 s.
const STORE_ON_CLOSE: Duration = Duration::from_millis(1500);
const TOTALS_ON_CLOSE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    JsonEscape,
    UrlEncode,
    Raw,
}

pub fn auto_filter_for(content_type: &str) -> Filter {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "application/x-www-form-urlencoded" => Filter::UrlEncode,
        "application/json" => Filter::JsonEscape,
        _ if mime.ends_with("+json") => Filter::JsonEscape,
        _ => Filter::Raw,
    }
}

/// Replace only ASCII identifier tokens. Values and literal braces are never rescanned.
pub fn render_template(template: &str, context: &Value, auto: Filter) -> String {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\{([A-Za-z_][A-Za-z_0-9]*)(?:\|([A-Za-z_][A-Za-z_0-9]*))?\}").unwrap()
    });
    const ENCODE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    TOKEN
        .replace_all(template, |caps: &Captures<'_>| {
            let value = match &context[&caps[1]] {
                Value::Null => return String::new(),
                Value::String(s) => s.clone(),
                Value::Bool(true) => "True".to_owned(),
                Value::Bool(false) => "False".to_owned(),
                v => v.to_string(),
            };
            let filter = match caps.get(2).map(|m| m.as_str()) {
                Some("jsonescape") => Filter::JsonEscape,
                Some("urlencode") => Filter::UrlEncode,
                Some("raw") => Filter::Raw,
                _ => auto,
            };
            match filter {
                Filter::JsonEscape => {
                    let quoted = Value::String(value).to_string();
                    quoted[1..quoted.len() - 1].to_owned()
                }
                Filter::UrlEncode => utf8_percent_encode(&value, ENCODE).to_string(),
                Filter::Raw => value,
            }
        })
        .into_owned()
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// Opt-in: absent from the default event set.
    MessageNew,
    MessageEdited,
    MessageDeleted,
}

/// Templates render the flag as 0 or 1, never as a JSON or Python boolean.
fn zero_or_one<S: Serializer>(flag: &bool, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u8(u8::from(*flag))
}

/// The caller supplies the prior snapshot for deletions and the new text for edits.
/// It fires `MessageNew` once, only for a row its live insert created.
#[derive(Serialize)]
pub struct WebhookEvent<'a> {
    pub event: Event,
    pub account_id: i64,
    pub chat_id: i64,
    pub message_id: i64,
    pub chat_title: Option<&'a str>,
    pub sender_id: Option<i64>,
    pub sender_name: Option<&'a str>,
    /// ISO-8601 event time.
    pub date: Option<&'a str>,
    pub text: Option<&'a str>,
    pub old_text: Option<&'a str>,
    pub new_text: Option<&'a str>,
    pub media_type: Option<&'a str>,
    #[serde(serialize_with = "zero_or_one")]
    pub is_outgoing: bool,
}

pub struct WebhookConfig {
    pub enabled: bool,
    pub url: String,
    pub method: String,
    pub headers: HashMap<String, String>,
    pub events: HashSet<Event>,
    pub chat_ids: HashSet<i64>,
    pub body_template: String,
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            method: "POST".into(),
            headers: HashMap::new(),
            events: HashSet::from([Event::MessageEdited, Event::MessageDeleted]),
            chat_ids: HashSet::new(),
            body_template: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WebhookStats {
    pub webhook_sent: u64,
    pub webhook_failed: u64,
    pub webhook_dropped: u64,
    /// The events that wait in the archive database for another try.
    pub webhook_pending: u64,
}

/// The account, the chat and the message id.
type Key = (i64, i64, i64);

/// How a delivery ended.
struct Ended {
    key: Key,
    turn: u64,
}

/// What came of one event.
enum Outcome {
    Sent,
    /// The receiver answered that a retry cannot help.
    Refused(String),
    Unreached(String),
}

pub struct EventWebhookSender {
    endpoint: Option<Endpoint>,
    events: HashSet<Event>,
    chat_ids: HashSet<i64>,
    template: String,
    auto: Filter,
    tasks: JoinSet<Ended>,
    /// The number of the newest delivery.
    turn: u64,
    /// The newest delivery of each message. Its receiver closes when the
    /// delivery ends in any way, and the next one of the message waits for that.
    newest: HashMap<Key, (u64, oneshot::Receiver<()>)>,
    /// One place for each delivery that runs.
    places: Arc<Semaphore>,
    /// One place for each event that waited, until its delivery ends.
    waited: Arc<Semaphore>,
    counters: Arc<Counters>,
    /// None until [`Self::store_undelivered`].
    queue: Option<Arc<Queue>>,
    /// The task that sends the stored events. Dropping the sender ends it.
    retries: JoinSet<()>,
    /// True while the sender closes and its deliveries store what is left.
    closing: watch::Sender<bool>,
}

impl EventWebhookSender {
    pub fn new(config: WebhookConfig) -> Result<Self, ConfigError> {
        let mut auto = Filter::JsonEscape;
        let endpoint = if config.enabled && !config.url.is_empty() {
            let mut headers = HeaderMap::new();
            for (name, value) in config.headers {
                let name = HeaderName::try_from(name).map_err(|_| ConfigError::Header)?;
                let mut value = HeaderValue::try_from(value).map_err(|_| ConfigError::Header)?;
                value.set_sensitive(true);
                headers.insert(name, value);
            }
            // Mirror the application config default even for direct Rust callers.
            let ct = headers
                .entry(CONTENT_TYPE)
                .or_insert(HeaderValue::from_static("application/json; charset=utf-8"));
            auto = auto_filter_for(ct.to_str().map_err(|_| ConfigError::Header)?);
            headers
                .entry(USER_AGENT)
                .or_insert(HeaderValue::from_static(ta_http::USER_AGENT));
            let method = if config.method == "PUT" {
                Method::PUT
            } else {
                Method::POST
            };
            Some(Endpoint::webhook(method, &config.url, headers)?)
        } else {
            None
        };
        Ok(Self {
            endpoint,
            events: config.events,
            chat_ids: config.chat_ids,
            template: if config.body_template.is_empty() {
                DEFAULT_BODY_TEMPLATE.into()
            } else {
                config.body_template
            },
            auto,
            tasks: JoinSet::new(),
            turn: 0,
            newest: HashMap::new(),
            places: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
            waited: Arc::new(Semaphore::new(MAX_WAITED)),
            counters: Arc::default(),
            queue: None,
            retries: JoinSet::new(),
            closing: watch::Sender::new(false),
        })
    }

    /// Store the events of this account that do not arrive in the archive
    /// database, and send them again as the policy says. This starts with the
    /// events that an earlier run left. A sender that is off stores nothing.
    pub fn store_undelivered(&mut self, db: Database, account_id: i64, policy: RetryPolicy) {
        if self.endpoint.is_some() {
            let queue = Queue::new(db, account_id, policy, self.counters.clone());
            self.queue = Some(Arc::new(queue));
            self.start_retries();
        }
    }

    /// A sender that closed starts them again with its next event.
    fn start_retries(&mut self) {
        if self.retries.is_empty()
            && let (Some(queue), Some(endpoint)) = (&self.queue, &self.endpoint)
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let run = queue.clone().run(endpoint.clone());
            self.retries.spawn_on(run, &runtime);
        }
    }

    pub fn wants(&self, event: Event, chat_id: i64) -> bool {
        self.endpoint.is_some()
            && self.events.contains(&event)
            && (self.chat_ids.is_empty() || self.chat_ids.contains(&chat_id))
    }

    /// Enqueue without waiting for network I/O. A missing Tokio runtime counts
    /// as a delivery failure, leaving the archive operation unaffected.
    pub fn fire(&mut self, event: &WebhookEvent<'_>) {
        self.fire_in_order(std::slice::from_ref(event), false);
    }

    /// Enqueue the events of one message as one delivery. Each event waits
    /// until the one before it has arrived or failed for good, also when that
    /// one came with an earlier call. Other messages do not wait. Events that
    /// `waited` for a name can come all at once. Then they take turns, up to
    /// [`MAX_WAITED`] of them.
    pub fn fire_in_order(&mut self, events: &[WebhookEvent<'_>], waited: bool) {
        let wanted = |e: &&WebhookEvent<'_>| self.wants(e.event, e.chat_id);
        let events: Vec<_> = events.iter().filter(wanted).collect();
        if events.is_empty() {
            return;
        }
        let key = (
            events[0].account_id,
            events[0].chat_id,
            events[0].message_id,
        );
        let count = events.len() as u64;
        self.reap();
        let room = waited.then(|| self.waited.clone().try_acquire_many_owned(count as u32));
        let full = match &room {
            Some(room) => room.is_err(),
            None => self.tasks.len() >= MAX_IN_FLIGHT,
        };
        if full {
            self.counters.dropped.fetch_add(count, Relaxed);
            let flying = self.tasks.len();
            log::debug!("Event webhook dropped: {flying} deliveries already in flight");
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            self.counters.failed.fetch_add(count, Relaxed);
            return;
        };
        let Some(endpoint) = self.endpoint.clone() else {
            return;
        };
        let render = |event| {
            let context = serde_json::to_value(event).expect("only primitive event fields");
            let body = render_template(&self.template, &context, self.auto);
            let kind = context["event"].as_str().unwrap_or_default();
            (kind.to_owned(), body)
        };
        let mut left: VecDeque<_> = events.into_iter().map(render).collect();
        self.start_retries();
        let queue = self.queue.clone();
        let counters = self.counters.clone();
        let mut closing = self.closing.subscribe();
        counters.flying.fetch_add(count, Relaxed);
        let places = self.places.clone();
        self.turn += 1;
        let turn = self.turn;
        let (done, ended) = oneshot::channel::<()>();
        let before = self.newest.insert(key, (turn, ended));
        let delivery = async move {
            let _done = done;
            let _room = room;
            // Before it takes a place: the delivery it waits for needs one too.
            if let Some((_, before)) = before {
                let _ = before.await;
            }
            let message = (key.1, key.2);
            let behind = match &queue {
                Some(queue) => tokio::select! {
                    biased;
                    _ = closing.wait_for(|closing| *closing) => true,
                    held = queue.holds(message) => held,
                },
                None => false,
            };
            if !behind {
                let _place = places.acquire().await;
                while let Some((event, body)) = left.front() {
                    let outcome = tokio::select! {
                        biased;
                        _ = closing.wait_for(|closing| *closing) => break,
                        outcome = deliver(&endpoint, event, body) => outcome,
                    };
                    let counter = match outcome {
                        Outcome::Sent => &counters.sent,
                        // Its later events wait behind it in the database.
                        Outcome::Unreached(_) if queue.is_some() => break,
                        _ => &counters.failed,
                    };
                    counter.fetch_add(1, Relaxed);
                    counters.flying.fetch_sub(1, Relaxed);
                    left.pop_front();
                }
            }
            if let Some(queue) = queue.filter(|_| !left.is_empty()) {
                let count = left.len() as u64;
                queue.park(message, left).await;
                counters.flying.fetch_sub(count, Relaxed);
            }
            Ended { key, turn }
        };
        self.tasks.spawn_on(delivery, &runtime);
    }

    fn record(&mut self, result: Result<Ended, JoinError>) {
        match result {
            Ok(ended) => {
                // A newer delivery of the message keeps its own entry.
                if self
                    .newest
                    .get(&ended.key)
                    .is_some_and(|n| n.0 == ended.turn)
                {
                    self.newest.remove(&ended.key);
                }
            }
            Err(e) if e.is_cancelled() => (),
            Err(_) => {
                self.counters.failed.fetch_add(1, Relaxed);
                self.newest
                    .retain(|_, (_, ended)| ended.try_recv() == Err(TryRecvError::Empty));
                log::warn!("Event webhook delivery task failed: panic");
            }
        }
    }

    fn reap(&mut self) {
        while let Some(result) = self.tasks.try_join_next() {
            self.record(result);
        }
    }

    pub fn stats(&mut self) -> WebhookStats {
        self.reap();
        WebhookStats {
            webhook_sent: self.counters.sent.load(Relaxed),
            webhook_failed: self.counters.failed.load(Relaxed),
            webhook_dropped: self.counters.dropped.load(Relaxed),
            webhook_pending: self.counters.pending.load(Relaxed),
        }
    }

    /// Wait for deliveries, including their attempts that remain. Events that
    /// wait in the archive database stay there.
    pub async fn drain(&mut self) {
        while let Some(result) = self.tasks.join_next().await {
            self.record(result);
        }
    }

    /// End outstanding work without waiting out the backoffs. Events that did
    /// not arrive go to the archive database, if the sender has one.
    pub async fn close(&mut self) {
        self.retries.shutdown().await;
        if self.queue.is_some() {
            self.closing.send_replace(true);
            let _ = timeout(STORE_ON_CLOSE, self.drain()).await;
        }
        self.tasks.abort_all();
        self.drain().await;
        self.newest.clear();
        let lost = self.counters.flying.swap(0, Relaxed);
        if let Some(queue) = &self.queue {
            // Without a queue the caller asked to forget them.
            self.counters.dropped.fetch_add(lost, Relaxed);
            let _ = timeout(TOTALS_ON_CLOSE, queue.save_totals()).await;
            self.closing.send_replace(false);
        }
    }
}

/// Up to three attempts, a few seconds apart.
async fn deliver(endpoint: &Endpoint, event: &str, body: &str) -> Outcome {
    let mut outcome = attempt(endpoint, body).await;
    for delay in [1, 4] {
        if !matches!(outcome, Outcome::Unreached(_)) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(delay)).await;
        outcome = attempt(endpoint, body).await;
    }
    match &outcome {
        Outcome::Sent => log::debug!("Event webhook delivered ({event})"),
        Outcome::Refused(reason) | Outcome::Unreached(reason) => {
            log::warn!("Event webhook delivery failed ({event}: {reason})");
        }
    }
    outcome
}

async fn attempt(endpoint: &Endpoint, body: &str) -> Outcome {
    match endpoint.send_headers(body).await {
        Ok(status) if status.is_success() => Outcome::Sent,
        Ok(status) => {
            let reason = format!("HTTP {}", status.as_u16());
            if status == StatusCode::TOO_MANY_REQUESTS || status.as_u16() >= 500 {
                Outcome::Unreached(reason)
            } else {
                Outcome::Refused(reason)
            }
        }
        Err(kind) => Outcome::Unreached(kind.to_owned()),
    }
}
