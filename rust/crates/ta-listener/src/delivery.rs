// SPDX-License-Identifier: GPL-3.0-or-later
//! Optional post-commit delivery. Offline callers never resolve HTTP endpoints.
use crate::{
    Error, Hook, Listener, NotificationType, RealtimeConfig, Result,
    media::Attachment,
    names::LIMIT,
    wire::{Message, Peers},
};
use chrono::NaiveDateTime;
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use ta_db::{Database, clean};
use ta_jobs::{
    Runner,
    transcription::{DrainSettings, ProviderOptions, TranscriptionClient, is_transcribable},
};
use ta_notify::{
    event_webhook::{
        EventWebhookSender, MAX_WAITED, RetryPolicy, WebhookConfig, WebhookEvent, WebhookStats,
    },
    realtime::RealtimeNotifier,
};
use ta_telegram::{Event, UpdateAndPeers, classify, tl::enums as tl};
use tokio::{
    sync::{Mutex, Semaphore, mpsc},
    task::JoinSet,
    time::timeout,
};

// The same bound as an HTTP viewer push, which 9.x also gives 5 seconds.
const VIEWER_PUSH: Duration = Duration::from_secs(5);
/// The viewer events that wait at most.
const PUSHES: usize = 512;
/// The live transcriptions of one account that wait or run at most.
const TRANSCRIPTIONS: usize = 32;
/// How many of them run at the same time.
const AT_ONCE: usize = 3;

/// The events for the viewer. One task sends them in order beside the updates,
/// so a viewer that does not answer delays no message.
#[derive(Default)]
struct Pushes {
    queue: Option<mpsc::Sender<(i64, NotificationType, i64, Value)>>,
    task: JoinSet<()>,
    /// The queue was full, and the log says so.
    full: bool,
}

impl Pushes {
    fn send(
        &mut self,
        realtime: &Arc<RealtimeNotifier>,
        event: (i64, NotificationType, i64, Value),
    ) {
        let queue = self.queue.get_or_insert_with(|| {
            let (queue, mut events) = mpsc::channel(PUSHES);
            let realtime = realtime.clone();
            self.task.spawn(async move {
                while let Some((account, kind, chat, data)) = events.recv().await {
                    let push = realtime.notify(kind, chat, Some(account), data);
                    let _ = timeout(VIEWER_PUSH, push).await;
                }
            });
            queue
        });
        if queue.try_send(event).is_ok() {
            self.full &= queue.capacity() < PUSHES / 2;
        } else if !std::mem::replace(&mut self.full, true) {
            ta_say::say!(
                Warn,
                "listener",
                "The viewer takes live updates too slowly. {PUSHES} are waiting, so new ones are skipped. The archive has them all: reload the viewer page to see them."
            );
        }
    }
}

/// Where events go. The lookup of names shares it.
#[derive(Default)]
pub(super) struct Outlet {
    pub local: Option<tokio::sync::broadcast::Sender<Value>>,
    pub realtime: Option<Arc<RealtimeNotifier>>,
    pushes: Pushes,
    /// None without delivery, and while the listener closes it.
    pub hooks: Option<EventWebhookSender>,
    /// Events, by chat and message id, that wait for the sender's name: that of
    /// a new message, then those of its edits and deletion. At most as many as
    /// the sender takes at once.
    pub held: Vec<((i64, i64), Notice)>,
}

impl Outlet {
    pub fn send(&mut self, account: i64, kind: NotificationType, chat: i64, data: Value) {
        if let Some(tx) = &self.local {
            let _ = tx.send(json!({"type":kind,"account_id":account,"data":data}));
        }
        if let Some(realtime) = &self.realtime {
            self.pushes.send(realtime, (account, kind, chat, data));
        }
    }

    /// The lookup of the sender's name ended, with or without one.
    pub fn named(&mut self, key: (i64, i64), name: Option<&str>) {
        for (_, notice) in self.held.iter_mut().filter(|(k, _)| *k == key) {
            let message = &mut notice.message;
            message.unnamed = false;
            message.sender_name = message.sender_name.take().or(name.map(str::to_owned));
        }
        self.settle(key);
    }

    /// The request for the rest of a text ended, with or without it. Without
    /// the name of one, all requests for this message did.
    pub fn completed(&mut self, key: (i64, i64), cut: Option<&str>, text: Option<&str>) {
        for (_, notice) in self.held.iter_mut().filter(|(k, _)| *k == key) {
            let message = &mut notice.message;
            if message.cut.is_none() || (cut.is_some() && message.cut.as_deref() != cut) {
                continue;
            }
            message.cut = None;
            if let Some(text) = text {
                let edited = notice.event == Hook::MessageEdited;
                let old = if edited {
                    &mut notice.new_text
                } else {
                    &mut message.text
                };
                *old = Some(text.to_owned());
            }
        }
        self.settle(key);
    }

    /// Send the events of this message once none waits for a name or a text.
    fn settle(&mut self, key: (i64, i64)) {
        let mut waiting = self.held.iter().filter(|(k, _)| *k == key);
        if !waiting.any(|(_, n)| n.message.waits()) {
            self.release(key, true);
        }
    }

    /// Send the events of this message that wait, in order. The name goes into
    /// those that have none. `waited` is false for an event that did not wait.
    fn release(&mut self, key: (i64, i64), waited: bool) {
        let waiting: Vec<_> = self.held.extract_if(.., |(k, _)| *k == key).collect();
        let Some(hooks) = &mut self.hooks else { return };
        let mut names = waiting
            .iter()
            .map(|(_, n)| n.message.sender_name.as_deref());
        let name = names.find_map(|name| name);
        let mut events = Vec::new();
        for (_, notice) in &waiting {
            let edited = notice.event == Hook::MessageEdited;
            let (text, new_text) = (notice.message.text.as_deref(), notice.new_text.as_deref());
            events.push(WebhookEvent {
                event: notice.event,
                account_id: notice.account,
                chat_id: key.0,
                message_id: key.1,
                chat_title: Some(&notice.title),
                sender_id: notice.message.sender_id,
                sender_name: notice.message.sender_name.as_deref().or(name),
                date: notice.message.date.as_deref(),
                text: if edited { new_text } else { text },
                old_text: text.filter(|_| edited),
                new_text,
                media_type: notice.message.media_type.as_deref(),
                is_outgoing: notice.message.outgoing,
            });
        }
        hooks.fire_in_order(&events, waited);
    }
}

pub(super) struct Notice {
    event: Hook,
    account: i64,
    title: String,
    message: Before,
    new_text: Option<String>,
}

#[derive(Default)]
pub(super) struct Before {
    pub sender_id: Option<i64>,
    pub sender_name: Option<String>,
    pub text: Option<String>,
    pub media_type: Option<String>,
    pub outgoing: bool,
    pub date: Option<String>,
    /// A lookup of the sender's name follows.
    pub unnamed: bool,
    /// The text arrived cut, and this request for the rest of it follows.
    pub cut: Option<String>,
}

impl Before {
    fn waits(&self) -> bool {
        self.unnamed || self.cut.is_some()
    }
}

/// The messages whose event for a new message is out. Beside the start of this
/// listener, they tell which message only a backup has stored since: that one
/// is in the archive, and its event did not fire yet.
struct Announced {
    since: NaiveDateTime,
    messages: IndexMap<(i64, i64), NaiveDateTime>,
}

/// The messages that [`Announced`] knows by name.
const NAMED: usize = 10_000;

impl Announced {
    fn new(since: NaiveDateTime) -> Self {
        Self {
            since,
            messages: IndexMap::new(),
        }
    }

    fn note(&mut self, message: (i64, i64)) {
        self.messages.insert(message, ta_clock::now().naive_utc());
        // A message that is forgotten counts as one from before the start, and
        // so does every older one: no event fires twice.
        while self.messages.len() > NAMED {
            if let Some((_, at)) = self.messages.shift_remove_index(0) {
                self.since = self.since.max(at);
            }
        }
    }

    fn missed(&self, message: (i64, i64), stored: NaiveDateTime) -> bool {
        stored > self.since && !self.messages.contains_key(&message)
    }
}

pub(super) struct Delivery {
    announced: Announced,
    audio: Option<Arc<Audio>>,
    tasks: JoinSet<()>,
    disabled: Vec<DisabledDelivery>,
}

struct Audio {
    account: i64,
    runner: Runner,
    settings: DrainSettings,
    /// In the order of arrival, a task gets a place and then a free client.
    places: Semaphore,
    clients: [Mutex<TranscriptionClient>; AT_ONCE],
}

impl Audio {
    /// A place means that at least one client is free.
    async fn client(&self) -> tokio::sync::MutexGuard<'_, TranscriptionClient> {
        match self.clients.iter().find_map(|c| c.try_lock().ok()) {
            Some(client) => client,
            None => self.clients[0].lock().await,
        }
    }
}

impl Delivery {
    // Bound both the retained tasks and concurrent uploads. A busy or stopped
    // worker leaves downloaded media eligible for the scheduled drain.
    pub(super) fn download(&mut self, storage: String, media: &Value) {
        let Some(audio) = &self.audio else { return };
        let Some(kind) = media["type"].as_str() else {
            return;
        };
        if !audio.settings.types.iter().any(|t| t == kind)
            || !is_transcribable(kind, media["mime_type"].as_str())
        {
            return;
        }
        while self.tasks.try_join_next().is_some() {}
        if self.tasks.len() >= TRANSCRIPTIONS {
            return;
        }
        let audio = audio.clone();
        self.tasks.spawn(async move {
            // The runner itself sends no file twice, also beside a drain.
            let _place = audio.places.acquire().await;
            let mut client = audio.client().await;
            if let Err(error) = audio
                .runner
                .download(audio.account, &storage, &mut client, &audio.settings)
                .await
            {
                ta_say::say!(Warn, "listener", "Immediate transcription failed: {error}");
            }
        });
    }
}

/// Optional delivery that [`Listener::with_delivery`] turned off because its
/// settings cannot build a client. Archive capture continues without it.
/// The message names the settings to check and never their values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisabledDelivery {
    EventWebhook,
    ViewerPush,
    Transcription,
}

impl std::fmt::Display for DisabledDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::EventWebhook => {
                "Event webhook disabled: check EVENT_WEBHOOK_URL and EVENT_WEBHOOK_HEADERS"
            }
            Self::ViewerPush => "Viewer push disabled: check VIEWER_HOST and VIEWER_PORT",
            Self::Transcription => {
                "Immediate transcription disabled: check the TRANSCRIPTION_* settings and SSL_CERT_FILE"
            }
        })
    }
}

fn transcription(t: &ta_config::Transcription) -> Option<TranscriptionClient> {
    let options = ProviderOptions {
        provider: serde_json::from_value(json!(t.provider)).ok()?,
        preset: serde_json::from_value(json!(t.preset)).ok()?,
        model: t.model.clone(),
        language: t.language.clone(),
        diarize: t.diarize,
        hotwords: t.hotwords.clone(),
        callback_url: Some(t.callback_url.clone()).filter(|s| !s.is_empty()),
    };
    TranscriptionClient::new(&t.url, &t.api_key, options).ok()
}

impl Listener<'_> {
    /// Enable the configured event webhook and immediate transcription, and
    /// route viewer frames through the archive pool or SQLite HTTP push.
    /// The database connection, never the environment, selects the backend.
    ///
    /// Every part is optional and best effort. A part whose settings passed
    /// config validation but cannot build a client is turned off instead of
    /// failing, so it never stops archive capture. [`Self::disabled_delivery`]
    /// lists those parts for the caller to report.
    pub fn with_delivery(mut self, mut viewer: RealtimeConfig) -> Result<Self> {
        let mut disabled = Vec::new();
        let realtime = Arc::new(match &self.db {
            Database::Postgres(pool) => RealtimeNotifier::postgres(pool.clone()),
            Database::Sqlite(pool) => {
                viewer.db_type = "sqlite".into();
                let options = pool.connect_options();
                let path = options.get_filename();
                viewer.database_url = if path.is_absolute() {
                    format!("sqlite:///{}", path.display())
                } else {
                    String::new()
                };
                RealtimeNotifier::new(viewer).unwrap_or_else(|_| {
                    disabled.push(DisabledDelivery::ViewerPush);
                    RealtimeNotifier::disabled()
                })
            }
        });
        let cfg = self.config.base;
        let hook = &cfg.event_webhook;
        let mut hooks = EventWebhookSender::new(WebhookConfig {
            enabled: hook.enabled,
            url: hook.url.clone(),
            method: hook.method.clone(),
            headers: hook.headers.clone().into_iter().collect(),
            events: hook
                .events
                .iter()
                .filter_map(|event| match event.as_str() {
                    "message_new" => Some(Hook::MessageNew),
                    "message_edited" => Some(Hook::MessageEdited),
                    "message_deleted" => Some(Hook::MessageDeleted),
                    _ => None,
                })
                .collect(),
            chat_ids: hook.chat_ids.iter().copied().collect(),
            body_template: hook.body_template.clone(),
        })
        .or_else(|_| {
            disabled.push(DisabledDelivery::EventWebhook);
            // A disabled sender has no endpoint to validate.
            EventWebhookSender::new(WebhookConfig::default())
        })
        .map_err(|_| Error::Delivery)?;
        hooks.store_undelivered(
            self.db.clone(),
            self.account_id().into(),
            RetryPolicy::from_env(),
        );
        let t = &cfg.transcription;
        let clients = if t.enabled && !t.url.is_empty() {
            let clients: Option<Vec<_>> = (0..AT_ONCE).map(|_| transcription(t)).collect();
            if clients.is_none() {
                disabled.push(DisabledDelivery::Transcription);
            }
            clients.and_then(|clients| clients.try_into().ok())
        } else {
            None
        };
        let audio = clients.map(|clients: [_; AT_ONCE]| {
            Arc::new(Audio {
                account: self.account_id().into(),
                runner: Runner::new(self.db.clone(), &cfg.media_path)
                    .with_notifier(realtime.clone()),
                settings: DrainSettings {
                    types: t.types.iter().cloned().collect(),
                    max_seconds: Some(t.max_seconds.max(0) as u64),
                    max_upload_mb: t.max_upload_mb_set.then_some(t.max_upload_mb.max(0) as u64),
                    ..Default::default()
                },
                places: Semaphore::new(AT_ONCE),
                clients: clients.map(Mutex::new),
            })
        });
        self.outlet().realtime = Some(realtime);
        self.outlet().hooks = Some(hooks);
        self.delivery = Some(Delivery {
            announced: Announced::new(self.opened.at),
            audio,
            tasks: JoinSet::new(),
            disabled,
        });
        Ok(self)
    }

    /// Optional delivery parts that [`Self::with_delivery`] turned off.
    pub fn disabled_delivery(&self) -> &[DisabledDelivery] {
        match &self.delivery {
            Some(d) => &d.disabled,
            None => &[],
        }
    }

    pub(super) fn emit(&self, kind: NotificationType, chat: i64, data: Value) {
        let account = i64::from(self.account_id());
        self.outlet().send(account, kind, chat, data);
    }

    pub(super) fn wants(&self, event: Hook, chat: i64) -> bool {
        let outlet = self.outlet();
        outlet.hooks.as_ref().is_some_and(|h| h.wants(event, chat))
    }

    /// Queue an event, or let it wait and return true. An unnamed sender's new
    /// message waits for the lookup, and a cut text for its rest. Later events
    /// of that message wait behind it.
    pub(super) async fn webhook(
        &mut self,
        event: Hook,
        key: (i64, i64),
        message: Before,
        new_text: Option<&str>,
    ) -> bool {
        let Ok(title) = self.chat_title(key.0).await else {
            return false;
        };
        if event == Hook::MessageNew
            && let Some(delivery) = &mut self.delivery
        {
            delivery.announced.note(key);
        }
        let notice = Notice {
            event,
            account: self.account_id().into(),
            title,
            message,
            new_text: new_text.map(str::to_owned),
        };
        let mut outlet = self.outlet();
        // A full wait takes no new message, but still the events of one that waits.
        let held = outlet.held.iter().any(|(k, _)| *k == key);
        let limit = if held { MAX_WAITED - 1 } else { LIMIT };
        let waits = (held || notice.message.waits()) && outlet.held.len() < limit;
        outlet.held.push((key, notice));
        if !waits {
            outlet.release(key, held);
        }
        waits
    }

    /// Fire the event of each new message here that a backup stored before this
    /// listener could. The insert that fires it in every other case finds the
    /// row there and does nothing.
    pub(super) async fn announce_stored(&mut self, batch: &UpdateAndPeers) -> Result<()> {
        if self.delivery.is_none() || !self.config.base.listener.listen_new_messages {
            return Ok(());
        }
        let peers = Peers::new(&batch.1, &batch.2);
        for (update, _) in &batch.0 {
            let Event::New(tl::Message::Message(m)) = classify(update) else {
                continue;
            };
            let msg = Message::Regular(m);
            let key @ (chat, id) = (msg.chat(), msg.id());
            if !self.wants(Hook::MessageNew, chat)
                || !self.allows(chat, peers.kind(chat))
                || self.skip(chat, msg.topic())
            {
                continue;
            }
            const STORED: &str = "SELECT created_at,sender_name,text FROM messages
                WHERE account_id=$1 AND chat_id=$2 AND id=$3 AND is_deleted=0";
            type Row = (Option<NaiveDateTime>, Option<String>, Option<String>);
            let account = self.account_id();
            let row: Option<Row> = match &self.db {
                Database::Sqlite(p) => {
                    let row = sqlx::query_as(STORED).bind(account).bind(chat).bind(id);
                    row.fetch_optional(p).await?
                }
                Database::Postgres(p) => {
                    let row = sqlx::query_as(STORED).bind(account).bind(chat).bind(id);
                    row.fetch_optional(p).await?
                }
            };
            let Some((Some(created), name, whole)) = row else {
                continue;
            };
            let announced = self.delivery.as_ref().map(|d| &d.announced);
            if !announced.is_some_and(|a| a.missed(key, created)) {
                continue;
            }
            let mut new = msg.snapshot(&peers, self.owner);
            clean::json(self.db.is_postgres(), &mut new);
            let field = |field| new[field].as_str().map(str::to_owned);
            let cut = new["text_may_be_truncated"] == true;
            let limit = self.config.base.media.max_filename_bytes.max(1) as usize;
            let kind = Attachment::from_message(msg, limit).map(|file| file.kind);
            let message = Before {
                sender_id: new["sender_id"].as_i64(),
                sender_name: field("sender_name").or(name.filter(|name| !name.is_empty())),
                // The backup asks for the whole of a long text.
                text: if cut { whole } else { field("text") },
                media_type: kind.or_else(|| msg.metadata_kind()).map(str::to_owned),
                outgoing: new["is_outgoing"] == 1,
                date: Some(msg.date().format("%FT%T+00:00").to_string()),
                unnamed: false,
                cut: None,
            };
            self.webhook(Hook::MessageNew, key, message, None).await;
        }
        Ok(())
    }

    pub fn webhook_stats(&mut self) -> WebhookStats {
        let mut outlet = self.outlet();
        outlet.hooks.as_mut().map(|h| h.stats()).unwrap_or_default()
    }

    /// Called by drive on all exits. Standalone apply/recover callers can
    /// finish fast deliveries too, without waiting on stalled services.
    pub async fn close_delivery(&mut self) {
        let (hooks, mut pushes) = {
            let mut outlet = self.outlet();
            while let Some(&(key, _)) = outlet.held.first() {
                outlet.release(key, true);
            }
            // Without its sender the task ends after the last event. A later
            // event starts a new one.
            (outlet.hooks.take(), std::mem::take(&mut outlet.pushes).task)
        };
        if let (Some(d), Some(mut hooks)) = (&mut self.delivery, hooks) {
            let _ = timeout(Duration::from_secs(2), async {
                let hooks = async {
                    hooks.drain().await;
                    while d.tasks.join_next().await.is_some() {}
                };
                tokio::join!(hooks, pushes.join_next());
            })
            .await;
            hooks.close().await;
            d.tasks.shutdown().await;
            pushes.shutdown().await;
            self.outlet().hooks = Some(hooks);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
    use tokio::time::Instant;

    #[tokio::test]
    async fn a_full_wait_takes_only_the_events_of_a_message_that_waits() {
        let cfg = ta_config::Config::from_map([("LISTEN_EDITS", "true")]).unwrap();
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.migrate().await.unwrap();
        let mut l = Listener::open(db, cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        let unnamed = || Before {
            unnamed: true,
            ..Before::default()
        };
        for id in 1..=LIMIT as i64 {
            assert!(l.webhook(Hook::MessageNew, (7, id), unnamed(), None).await);
        }
        assert!(!l.webhook(Hook::MessageNew, (7, 0), unnamed(), None).await);
        let mut edits = 0;
        while l
            .webhook(Hook::MessageEdited, (7, 1), Before::default(), Some("new"))
            .await
        {
            edits += 1;
        }
        // The last edit releases that message, and no other.
        assert_eq!(edits, MAX_WAITED - 1 - LIMIT);
        let outlet = l.outlet();
        assert_eq!(outlet.held.len(), LIMIT - 1);
        assert!(outlet.held.iter().all(|(key, _)| *key != (7, 1)));
    }

    #[tokio::test]
    async fn an_event_that_does_not_arrive_waits_in_the_archive_database() {
        let cfg = ta_config::Config::from_map([
            ("LISTEN_EDITS", "true"),
            ("EVENT_WEBHOOK_ENABLED", "true"),
            ("EVENT_WEBHOOK_URL", "http://127.0.0.1:1/fixture"),
        ])
        .unwrap();
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.migrate().await.unwrap();
        let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
            .with_delivery(RealtimeConfig::default())
            .unwrap();
        l.webhook(Hook::MessageEdited, (7, 1), Before::default(), Some("new"))
            .await;
        l.close_delivery().await;
        assert_eq!(l.webhook_stats().webhook_pending, 1);
        let Database::Sqlite(pool) = &db else {
            unreachable!()
        };
        let sql = "SELECT count(*) FROM app_settings WHERE key LIKE 'event_webhook.queue.%.7.1'";
        let rows: i64 = sqlx::query_scalar(sql).fetch_one(pool).await.unwrap();
        assert_eq!(rows, 1);
    }

    #[tokio::test]
    async fn a_stalled_viewer_holds_back_nothing_and_each_push_ends_at_its_deadline() {
        let cfg = ta_config::Config::from_map([("LISTEN_EDITS", "true")]).unwrap();
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.migrate().await.unwrap();
        let mut listener = Listener::open(db, cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        // A server that accepts the connection and never answers stalls
        // pg_notify until the pool's acquire timeout, an hour here.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let options = PgConnectOptions::new()
            .host("127.0.0.1")
            .port(silent.local_addr().unwrap().port())
            .username("archive")
            .database("archive")
            .ssl_mode(PgSslMode::Disable);
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(3600))
            .connect_lazy_with(options);
        listener.outlet().realtime = Some(Arc::new(RealtimeNotifier::postgres(pool)));
        listener.outlet().hooks = EventWebhookSender::new(WebhookConfig::default()).ok();
        listener.delivery = Some(Delivery {
            announced: Announced::new(ta_clock::now().naive_utc()),
            audio: None,
            tasks: JoinSet::new(),
            disabled: vec![],
        });
        tokio::time::pause();
        let start = Instant::now();
        for _ in 0..PUSHES + 9 {
            listener.emit(NotificationType::Edit, 7, json!({"chat_id":7}));
        }
        assert_eq!(start.elapsed(), Duration::ZERO);
        let waiting = |l: &Listener<'_>| {
            let outlet = l.outlet();
            assert!(outlet.pushes.full);
            PUSHES - outlet.pushes.queue.as_ref().unwrap().capacity()
        };
        assert_eq!(waiting(&listener), PUSHES);
        // Unbounded, the first push waits an hour.
        tokio::time::sleep(VIEWER_PUSH * 2 + Duration::from_secs(1)).await;
        assert_eq!(waiting(&listener), PUSHES - 3);
        // One free place is no end of the rush: the log says it once.
        listener.emit(NotificationType::Edit, 7, json!({"chat_id":7}));
        assert_eq!(waiting(&listener), PUSHES - 2);
        let stop = Instant::now();
        listener.close_delivery().await;
        assert!(stop.elapsed() < Duration::from_secs(3));
        assert!(listener.outlet().pushes.queue.is_none());
    }

    /// listener.py:2659. The job ends before a request to the server.
    #[tokio::test]
    async fn a_failed_immediate_transcription_is_one_line() {
        let cfg = ta_config::Config::from_map([
            ("TRANSCRIPTION_ENABLED", "true"),
            ("TRANSCRIPTION_URL", "http://127.0.0.1:9/"),
        ])
        .unwrap();
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.migrate().await.unwrap();
        let mut listener = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
            .with_delivery(RealtimeConfig::default())
            .unwrap();
        let Database::Sqlite(pool) = &db else {
            unreachable!()
        };
        sqlx::raw_sql("ALTER TABLE media RENAME TO media_away")
            .execute(pool)
            .await
            .unwrap();
        let log = ta_say::capture();
        let delivery = listener.delivery.as_mut().unwrap();
        delivery.download(
            "7_1_voice".into(),
            &json!({"type":"voice","mime_type":"audio/ogg"}),
        );
        delivery.tasks.join_next().await.unwrap().unwrap();
        assert_eq!(
            log.take(),
            [
                "WARNING - telegram_archive.listener - Immediate transcription failed: archive database operation failed"
            ]
        );
    }

    /// An account that transcribes, with a voice message for each of these ids.
    /// The guard against a second send is one per process and knows a file by
    /// account and id: tests that run side by side need ids of their own.
    async fn voices(
        dir: &std::path::Path,
        url: &str,
        ids: std::ops::RangeInclusive<usize>,
    ) -> (Database, ta_config::Config) {
        let cfg = ta_config::Config::from_map([
            ("BACKUP_PATH", dir.to_str().unwrap()),
            ("TRANSCRIPTION_PROVIDER", "openai"),
            ("TRANSCRIPTION_URL", url),
        ])
        .unwrap();
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.migrate().await.unwrap();
        let Database::Sqlite(pool) = &db else {
            unreachable!()
        };
        let chat = "INSERT INTO chats(account_id,id,ref,type,last_synced_message_id) VALUES(1,7,'7','private',0)";
        sqlx::query(chat).execute(pool).await.unwrap();
        for id in ids.map(|id| id as i64) {
            let file = dir.join(format!("{id}.ogg"));
            std::fs::write(&file, id.to_string()).unwrap();
            let message = "INSERT INTO messages(account_id,chat_id,id,date,is_outgoing,is_pinned) VALUES(1,7,$1,'2026-01-01 00:00:00',0,0)";
            sqlx::query(message).bind(id).execute(pool).await.unwrap();
            sqlx::query(
                "INSERT INTO media(account_id,id,chat_id,message_id,type,mime_type,file_path,duration,downloaded)
                 VALUES(1,$1,7,$2,'voice','audio/ogg',$3,1,1)",
            )
            .bind(format!("7_{id}_voice"))
            .bind(id)
            .bind(file.to_str().unwrap())
            .execute(pool)
            .await
            .unwrap();
        }
        (db, cfg)
    }

    fn arrives(delivery: &mut Delivery, id: usize) {
        let voice = json!({"type":"voice","mime_type":"audio/ogg"});
        delivery.download(format!("7_{id}_voice"), &voice);
    }

    /// Waits for this number of transcripts, at most a minute.
    async fn transcribed(db: &Database, wanted: i64) {
        let Database::Sqlite(pool) = db else {
            unreachable!()
        };
        let done = "SELECT count(*) FROM media_transcripts WHERE status='done'";
        let mut count = 0;
        for _ in 0..3000 {
            count = sqlx::query_scalar(done).fetch_one(pool).await.unwrap();
            if count == wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{count} of {wanted} transcripts");
    }

    fn transcript(delay: Duration) -> wiremock::ResponseTemplate {
        let body = json!({"text":"example","language":"eng"});
        wiremock::ResponseTemplate::new(200)
            .set_body_json(body)
            .set_delay(delay)
    }

    #[tokio::test]
    async fn a_slow_transcription_holds_back_no_other_and_none_is_sent_twice() {
        let dir = tempfile::tempdir().unwrap();
        let server = wiremock::MockServer::start().await;
        let sent = std::sync::atomic::AtomicUsize::new(0);
        // The first one never ends within the test.
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(move |_: &wiremock::Request| {
                let first = sent.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0;
                transcript(Duration::from_secs(if first { 600 } else { 0 }))
            })
            .mount(&server)
            .await;
        let (db, cfg) = voices(dir.path(), &server.uri(), 1..=6).await;
        let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
            .with_delivery(RealtimeConfig::default())
            .unwrap();
        let delivery = l.delivery.as_mut().unwrap();
        for id in 1..=6 {
            arrives(delivery, id);
        }
        transcribed(&db, 5).await;
        // One place is taken, and the other two take no file again.
        for id in 1..=6 {
            arrives(delivery, id);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(server.received_requests().await.unwrap().len(), 6);
    }

    #[tokio::test]
    async fn three_transcriptions_run_at_once_and_only_a_few_wait() {
        let dir = tempfile::tempdir().unwrap();
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(transcript(Duration::from_secs(600)))
            .mount(&server)
            .await;
        let ids = 101..=105 + TRANSCRIPTIONS;
        let (db, cfg) = voices(dir.path(), &server.uri(), ids.clone()).await;
        let mut l = Listener::open(db, cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
            .with_delivery(RealtimeConfig::default())
            .unwrap();
        let delivery = l.delivery.as_mut().unwrap();
        for id in ids {
            arrives(delivery, id);
        }
        assert_eq!(delivery.tasks.len(), TRANSCRIPTIONS);
        let running = async || server.received_requests().await.unwrap().len();
        for _ in 0..3000 {
            if running().await >= AT_ONCE {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(running().await, AT_ONCE);
    }

    use crate::driver::testing::{self, Feed, Offline, new};

    /// The kind and the message of each event for these envelopes, sorted: each
    /// delivery runs on its own. `stored` runs after the listener opened, as a
    /// backup beside it.
    async fn events(
        before: &'static str,
        stored: &'static str,
        envelopes: Vec<Vec<tl::Update>>,
    ) -> Vec<(String, i64)> {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(wiremock::ResponseTemplate::new(204))
            .mount(&server)
            .await;
        let cfg = ta_config::Config::from_map([
            ("EVENT_WEBHOOK_ENABLED", "true"),
            ("EVENT_WEBHOOK_URL", &server.uri()),
            ("EVENT_WEBHOOK_EVENTS", "message_new,message_edited"),
        ])
        .unwrap();
        let db = Database::connect("sqlite::memory:").await.unwrap();
        db.migrate().await.unwrap();
        let Database::Sqlite(pool) = &db else {
            unreachable!()
        };
        let chat = "INSERT INTO chats(account_id,id,ref,type,last_synced_message_id) VALUES(1,7,'7','private',0)";
        sqlx::query(chat).execute(pool).await.unwrap();
        // The clock of the archive has microseconds.
        let backup = async |rows: &'static str| {
            tokio::time::sleep(Duration::from_millis(2)).await;
            let now = ta_clock::now().naive_utc();
            sqlx::query(rows).bind(now).execute(pool).await.unwrap();
            tokio::time::sleep(Duration::from_millis(2)).await;
        };
        backup(before).await;
        let listener = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        // The initial sweep can write before delivery setup finishes.
        backup(stored).await;
        let mut l = listener.with_delivery(RealtimeConfig::default()).unwrap();
        let mut feed = Feed::new(envelopes);
        let idle = feed.idle.clone();
        l.drive(&mut feed, &mut Offline, idle.notified())
            .await
            .unwrap();
        let requests = server.received_requests().await.unwrap();
        let events = requests.iter().map(|request| {
            let body: Value = request.body_json().unwrap();
            let kind = body["event"].as_str().unwrap().to_owned();
            (kind, body["message_id"].as_i64().unwrap())
        });
        let mut events: Vec<_> = events.collect();
        events.sort();
        events
    }

    const NOTHING: &str = "UPDATE chats SET updated_at=$1";

    fn all_new(ids: std::ops::RangeInclusive<i64>) -> Vec<(String, i64)> {
        ids.map(|id| ("message_new".to_owned(), id)).collect()
    }

    /// Seven messages come, and a running backup stores them all first. Then
    /// Telegram sends them again.
    #[tokio::test]
    async fn a_message_that_a_backup_stored_first_has_its_event_once() {
        let stored =
            "INSERT INTO messages(account_id,chat_id,id,date,text,created_at,is_outgoing,is_pinned)
            WITH RECURSIVE n(id) AS (SELECT 1 UNION ALL SELECT id+1 FROM n WHERE id<7)
            SELECT 1,7,id,'2026-01-01 00:00:00','text',$1,0,0 FROM n";
        let feed = || (1..=7).map(|id| vec![new(id, "text")]);
        let twice = feed().chain(feed()).collect();
        assert_eq!(events(NOTHING, stored, twice).await, all_new(1..=7));
        // The same rows from before the start had their event, or need none.
        let old = events(stored, NOTHING, feed().collect()).await;
        assert_eq!(old, []);
        // Without a backup nothing changes.
        let twice = feed().chain(feed()).collect();
        assert_eq!(events(NOTHING, NOTHING, twice).await, all_new(1..=7));
    }

    /// The backup stores message 2 after the check for it, and before the
    /// listener stores it.
    #[tokio::test]
    async fn a_message_that_a_backup_stores_at_the_same_time_has_its_event() {
        let race = "CREATE TRIGGER race AFTER INSERT ON messages WHEN NEW.id=1 BEGIN
            INSERT INTO messages(account_id,chat_id,id,date,text,created_at,is_outgoing,is_pinned)
            VALUES(1,7,2,NEW.date,'text',NEW.created_at,0,0); END";
        let both = vec![vec![new(1, "text"), new(2, "text")]];
        assert_eq!(events(NOTHING, race, both).await, all_new(1..=2));
    }

    #[tokio::test]
    async fn a_stored_message_has_its_event_beside_that_of_its_edit() {
        let stored =
            "INSERT INTO messages(account_id,chat_id,id,date,text,created_at,is_outgoing,is_pinned)
            VALUES(1,7,2,'2026-01-01 00:00:00','text',$1,0,0)";
        let mut edited = testing::message(2, "changed");
        edited.edit_date = Some(60);
        let edit = tl::Update::EditMessage(ta_telegram::tl::types::UpdateEditMessage {
            message: edited.into(),
            pts: 4,
            pts_count: 1,
        });
        let events = events(NOTHING, stored, vec![vec![new(2, "text"), edit]]).await;
        let edited = ("message_edited".to_owned(), 2);
        assert_eq!(events, [vec![edited], all_new(2..=2)].concat());
    }

    #[test]
    fn a_forgotten_message_counts_as_one_from_before_the_start() {
        let mut announced = Announced::new(ta_clock::now().naive_utc());
        for id in 0..=NAMED as i64 {
            announced.note((7, id));
        }
        assert_eq!(announced.messages.len(), NAMED);
        let first = announced.since;
        assert!(!announced.missed((7, 0), first));
        let later = first + chrono::TimeDelta::hours(1);
        assert!(!announced.missed((7, NAMED as i64), later));
        assert!(announced.missed((7, -1), later));
    }
}
