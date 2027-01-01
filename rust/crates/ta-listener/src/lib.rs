// SPDX-License-Identifier: GPL-3.0-or-later
//! Account-scoped realtime capture. Open one listener per authorized account.
//! Only the Telegram envelope advances update state. Live writes never advance
//! the backup history cursor, including when an edit fills a missing message.
#![forbid(unsafe_code)]

mod delivery;
mod downloads;
mod drafts;
mod driver;
mod guard;
mod media;
mod names;
mod reactions;
mod store;
mod wire;

use chrono::{DateTime, NaiveDateTime, Utc};
use indexmap::IndexMap;
use reactions::{Pending, Snapshot};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use ta_backup::{Archive, Client, Update, User, set_aside};
use ta_config::{AccountScopedConfig, CaptureDecision, ChatKind, DeletionMode, Ids, LogLevel};
use ta_db::{Database, clean};
use ta_notify::{event_webhook::Event as Hook, realtime::NotificationType};
use ta_telegram::{Event, PeerId, UpdateAndPeers, classify, tl::enums as tl};
use tokio::time::{Duration, Instant};
use wire::{Message, Peers, marked};

pub use delivery::DisabledDelivery;
use downloads::{Done, Work};
pub use downloads::{FileDownloads, Files};
pub use driver::Source;
pub use media::Failure as DownloadFailure;
pub use names::{SenderLookup, Senders};
pub use ta_notify::realtime::RealtimeConfig;

/// Asks a running listener to reload the archived chats it follows, between
/// envelopes, without a reconnect. The mass-deletion windows are kept. A
/// request made while an envelope is applied waits for the next one.
#[derive(Clone)]
pub struct ScopeReload(Arc<tokio::sync::Notify>);

impl ScopeReload {
    pub fn request(&self) {
        self.0.notify_one();
    }
}

/// What the tests see of the writes of a listener. Production builds have none.
#[cfg(feature = "test-probe")]
#[doc(hidden)]
#[derive(Default)]
pub struct Probe {
    /// A message has read the names and now asks for the write lock.
    pub saving: tokio::sync::Notify,
    /// The messages judged again by the name of a row that came meanwhile.
    pub renamed: std::sync::atomic::AtomicUsize,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid listener delivery settings")]
    Delivery,
    #[error("archive operation failed")]
    Database,
    /// See [ta_backup::Error::Refused].
    #[error("the archive database refused a value ({0})")]
    Refused(String),
    #[error("invalid listener account or update")]
    Invalid,
    #[error(transparent)]
    Writer(#[from] ta_backup::Error),
    #[error(transparent)]
    Telegram(#[from] ta_telegram::Error),
}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        clean::refusal(&e).map_or(Self::Database, Self::Refused)
    }
}

impl Error {
    /// The code of a refused value. A repeat of the update fails too, so only
    /// this error sets the update aside. Any other one keeps it.
    fn refused(&self) -> Option<&str> {
        match self {
            Self::Refused(code) | Self::Writer(ta_backup::Error::Refused(code)) => Some(code),
            _ => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
type Counts = Vec<(String, i32)>;
type Target = (i64, i64, Option<i64>);

#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub new_messages_received: u64,
    pub new_messages_saved: u64,
    pub edits_received: u64,
    pub edits_applied: u64,
    pub edits_stored_as_new: u64,
    pub edits_skipped: u64,
    pub deletions_received: u64,
    pub deletions_skipped: u64,
    pub deletions_applied: u64,
    pub operations_discarded: u64,
    pub rate_limit_trips: u64,
    pub reactions_received: u64,
    pub reactions_applied: u64,
    pub pins: u64,
    pub chat_actions: u64,
    pub snapshots_kept: u64,
    pub errors: u64,
    pub last_update: Option<DateTime<Utc>>,
    pub last_rate_limit: Option<DateTime<Utc>>,
}

struct PollTargets {
    targets: Vec<Target>,
    fetched: Instant,
}

pub struct Listener<'a> {
    config: AccountScopedConfig<'a>,
    archive: Archive,
    db: Database,
    owner: i64,
    tracked: Ids,
    excluded: Ids,
    /// Chats whose current title matches an exclude pattern. It follows
    /// renames, unlike `excluded`, which holds what the id lists name.
    title_excluded: Ids,
    /// CHAT_IDS as written and as corrected. A correction can turn an entry
    /// into an archived user with the same number, so both forms count.
    listed: Ids,
    /// The last name of each chat that had no row to store it. The message
    /// that creates the row stores it. A row with a name replaces it.
    unstored: HashMap<i64, Value>,
    followed: Ids,
    polls: IndexMap<i64, PollTargets>,
    stats: Stats,
    delivery: Option<delivery::Delivery>,
    outlet: Arc<Mutex<delivery::Outlet>>,
    names: names::Queue,
    lookup: Option<SenderLookup>,
    files: downloads::Queue<'a>,
    drafts: drafts::Lists,
    unreconciled: drafts::Unreconciled,
    scope: Arc<tokio::sync::Notify>,
    // The envelope the source still holds after a failure, and its receipt time.
    receipt: Option<(u64, Receipt)>,
    /// Every receipt of this start has a later number.
    opened: Receipt,
    // The media rows the driven envelope replaced. Only these retry a
    // transfer on an edit; any other pending row stays with the backup, as in 9.x.
    // A standalone call passes its own set instead, so this one never leaves.
    replacing: HashSet<String>,
    applied: Applied,
    // A failed standalone envelope: its digest, receipt time and replacements.
    standalone: Option<(u64, Receipt, HashSet<String>)>,
    // The deletions of one event that the limiter refused.
    refused: Vec<i64>,
    // The chats that the limiter blocked, for the line at the end.
    blocked: IndexMap<i64, guard::Block>,
    #[cfg(feature = "test-probe")]
    probe: Arc<Probe>,
}

/// When an envelope came. A new try keeps it.
#[derive(Clone, Copy)]
struct Receipt {
    at: NaiveDateTime,
    /// The clock can repeat or go back, this number cannot in one process. It
    /// names the requests for cut texts, so no two updates share an answer.
    number: i64,
}

impl Receipt {
    fn new(at: NaiveDateTime) -> Self {
        static LAST: Mutex<i64> = Mutex::new(0);
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        *last = at.and_utc().timestamp_micros().max(*last + 1);
        Self { at, number: *last }
    }
}

/// The updates of the driven envelope that are stored and sent. A new try goes
/// on after them, so that it sends and counts none of them twice.
#[derive(Default)]
struct Applied {
    updates: usize,
    /// The messages of the next update that are deleted already.
    deleted: usize,
    pending: Pending,
    stats: Option<Stats>,
}

/// What the envelope of one message collects: its reactions and, for a
/// standalone call, its own replacements. None uses the driven envelope's.
struct Envelope<'a> {
    pending: &'a mut Pending,
    own: Option<&'a mut HashSet<String>>,
    /// The updates that came together, if any.
    batch: Option<&'a UpdateAndPeers>,
    /// The place of this update among them.
    place: usize,
}

impl<'a> Listener<'a> {
    /// The caller migrates the database first. The authenticated user determines
    /// archive identity, while the config index selects filters and the label.
    pub async fn open(db: Database, config: AccountScopedConfig<'a>, owner: i64) -> Result<Self> {
        Self::open_since(db, config, owner, ta_clock::now().naive_utc()).await
    }

    /// The initial backup runs alongside listener setup. Its rows carry the
    /// start time of the backup, so use the time of attachment for webhooks.
    pub async fn open_since(
        db: Database,
        config: AccountScopedConfig<'a>,
        owner: i64,
        attached: NaiveDateTime,
    ) -> Result<Self> {
        if owner <= 0 {
            return Err(Error::Invalid);
        }
        let index = config
            .account
            .index
            .try_into()
            .map_err(|_| Error::Invalid)?;
        let archive = Archive::open(
            db.clone(),
            config.base.media_path.clone(),
            owner,
            index,
            &config.account.label,
        )
        .await?
        .deduplicate_media(config.base.deduplicate_media)
        .thumbnail_cache(config.base.thumbnail_cache.clone());
        let outlet = Arc::default();
        let (names, lookup) =
            names::queue(db.clone(), archive.account_id(), owner, Arc::clone(&outlet));
        let files = downloads::queue(downloads::Place {
            config: AccountScopedConfig {
                filters: config.filters.clone(),
                ..config
            },
            owner,
            db: db.clone(),
            account: archive.account_id(),
        });
        let mut this = Self {
            config,
            files,
            archive,
            db,
            owner,
            tracked: Ids::new(),
            excluded: Ids::new(),
            title_excluded: Ids::new(),
            listed: Ids::new(),
            unstored: HashMap::new(),
            followed: Ids::new(),
            polls: IndexMap::new(),
            stats: Stats::default(),
            delivery: None,
            outlet,
            names,
            lookup: Some(lookup),
            drafts: drafts::Lists::default(),
            unreconciled: drafts::Unreconciled::default(),
            scope: Arc::default(),
            receipt: None,
            opened: Receipt::new(attached),
            replacing: HashSet::new(),
            applied: Applied::default(),
            standalone: None,
            refused: Vec::new(),
            blocked: IndexMap::new(),
            #[cfg(feature = "test-probe")]
            probe: Arc::default(),
        };
        this.reload_scope().await?;
        if this.config.base.listener.listen_drafts {
            let stored = this.stored_drafts().await?.into_iter();
            this.unreconciled.slots = stored.map(|(slot, _)| slot).collect();
        }
        this.note_away(ta_clock::now()).await?;
        Ok(this)
    }
    pub fn account_id(&self) -> i32 {
        self.archive.account_id()
    }
    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    #[cfg(feature = "test-probe")]
    #[doc(hidden)]
    pub fn probe(&self) -> Arc<Probe> {
        self.probe.clone()
    }

    /// A handle that applies a scope change to this listener while it runs.
    pub fn scope_reload(&self) -> ScopeReload {
        ScopeReload(self.scope.clone())
    }

    /// The lookup of names that updates left out, once, for a caller of `drive`
    /// or `apply` that serves it with the account's own client. `run` takes it
    /// itself.
    pub fn sender_lookup(&mut self) -> Option<SenderLookup> {
        self.lookup.take()
    }

    /// The downloads of live files, once, for a caller of `drive` or `apply`
    /// that runs them beside it. Until somebody takes them, each file downloads
    /// in turn with its message. `run` takes them itself.
    ///
    /// Only `drive` stores the rest of a long text and releases the webhook
    /// that waits for it. With `apply` alone, only files are recorded.
    pub fn file_downloads(&mut self) -> Option<FileDownloads<'a>> {
        self.files.worker.take()
    }

    fn outlet(&self) -> MutexGuard<'_, delivery::Outlet> {
        self.outlet.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Best-effort viewer events. Subscribers must enforce their own grants.
    pub fn subscribe(&mut self) -> tokio::sync::broadcast::Receiver<Value> {
        self.outlet()
            .local
            .get_or_insert_with(|| tokio::sync::broadcast::channel(256).0)
            .subscribe()
    }
    /// Whether an exclude list or an exclude title pattern stops this chat. An
    /// exact CHAT_IDS entry wins over both.
    fn is_excluded(&self, chat: i64) -> bool {
        self.excluded.contains(&chat)
            || (self.title_excluded.contains(&chat) && !self.listed.contains(&chat))
    }

    /// Another writer can have added the row of a chat since an update told its
    /// name. A name in that row then decides, as after a restart. Call this
    /// before the filters decide about a chat. It reads nothing unless a name
    /// waits. True for a row without a name, which still needs the waiting one.
    async fn reconcile_pending(&mut self, chat: i64) -> Result<bool> {
        if !self.unstored.contains_key(&chat) {
            return Ok(false);
        }
        let row = self.stored_name(chat).await?;
        if let Some(Some(_)) = row {
            self.reload_scope().await?;
        }
        Ok(row == Some(None))
    }

    fn observe_title(&mut self, chat: i64, title: Option<&str>) {
        if self.config.filters.exclude_title_patterns.matches(title) {
            self.title_excluded.insert(chat);
        } else {
            self.title_excluded.remove(&chat);
        }
        self.config.filters.observe_title(chat, title);
    }

    /// Follow the chat's current title before the filters decide about it, so a
    /// rename takes effect at once. Returns the title, if this update tells it.
    async fn note_title(
        &mut self,
        chat: i64,
        new: Option<&str>,
        peers: &Peers<'_>,
    ) -> Result<Option<String>> {
        if !self.config.filters.has_title_patterns() {
            return Ok(None);
        }
        let unnamed = self.reconcile_pending(chat).await?;
        let mut identity = store::identity(self.db.is_postgres(), peers, chat);
        // The envelope has the newest title. An old rename can be replayed.
        if identity.is_null()
            && let Some(title) = new
        {
            identity = json!({"title":title});
        }
        let partial = identity["min"] == true;
        // A partial user fills only the empty parts of a stored name. The name
        // that results decides, as after a restart.
        if partial
            && store::has_name(&identity)
            && let Some(title) = self.fill_name(chat, &identity).await?
        {
            self.unstored.remove(&chat);
            self.observe_title(chat, Some(&title));
            return Ok(Some(title));
        }
        let name = |identity: &Value| {
            let field = |name: &str| identity[name].as_str();
            ta_config::chat_match_name(field("title"), field("first_name"), field("last_name"))
        };
        // Without a row, it completes what an earlier user told. The name that
        // results is the one [Self::save] stores, so it decides.
        let mut completes = false;
        if partial
            && store::has_name(&identity)
            && let Some(told) = self.unstored.get(&chat)
        {
            if told["min"] == true {
                store::complete(&mut identity, told);
                completes = true;
            } else {
                // It only fills the empty parts of a user that is not partial.
                // The result is not partial either, so no later part weakens it.
                let mut filled = told.clone();
                store::complete(&mut filled, &identity);
                if name(&filled) != name(told) {
                    identity = filled;
                    completes = true;
                }
            }
        }
        // Without a part of the name, it tells nothing about a known chat.
        if partial && !completes && self.tracked.contains(&chat) {
            return Ok(None);
        }
        let title = name(&identity);
        // Without a row, an earlier update can have told the complete name. It
        // also decides when this update tells no name at all.
        if !completes
            && (partial || title.is_none())
            && let Some(told) = self.unstored.get(&chat)
            && told["min"] != true
        {
            return Ok(name(told));
        }
        if title.is_none() {
            return Ok(None);
        }
        let filters = &self.config.filters;
        let matches = filters.exclude_title_patterns.matches(title.as_deref());
        // Nor does a partial name lift what another name decided.
        if partial
            && !completes
            && ((self.title_excluded.contains(&chat) && !matches)
                || (filters.title_changes_media_skip(chat, title.as_deref())
                    && !filters.skip_media_title_patterns.matches(title.as_deref())))
        {
            return Ok(title);
        }
        let changes = matches != self.title_excluded.contains(&chat)
            || filters.title_changes_media_skip(chat, title.as_deref());
        // A later partial user can lack the part that an include pattern needs.
        // It can also complete a partial name that decides nothing yet.
        let waits = (partial || !filters.include_title_patterns.is_empty())
            && !self.tracked.contains(&chat);
        // The rest of this update can be left out. Without its name, a
        // restart and the offline commands would judge the chat by the old one.
        // A partial user must not replace a row that came just now. It lacks
        // parts of the name, and [Self::save] fills that row under the lock.
        if !partial && (changes || unnamed) && self.rename(chat, &identity).await? {
            self.unstored.remove(&chat);
        } else if changes || waits || self.unstored.contains_key(&chat) {
            self.unstored.insert(chat, identity);
        }
        self.observe_title(chat, title.as_deref());
        Ok(title)
    }

    fn allows(&self, chat: i64, kind: Option<ChatKind>) -> bool {
        self.admits(chat, kind, None)
    }

    fn admits(&self, chat: i64, kind: Option<ChatKind>, title: Option<&str>) -> bool {
        let filters = &self.config.filters;
        // Updates such as deletions have no type. Never let an excluded
        // stored peer fall through to the explicit-include fallback.
        if self.is_excluded(chat) {
            return false;
        }
        if filters.whitelist_mode() {
            return filters.chat_ids.contains(&chat) || self.followed.contains(&chat);
        }
        if self.tracked.contains(&chat) {
            return true;
        }
        if let Some(kind) = kind {
            return filters.should_backup_chat_titled(chat, kind, title);
        }
        // Without a type, only the per-type exclude lists cannot be checked.
        if filters.global.exclude_ids.contains(&chat)
            || filters.exclude_title_patterns.matches(title)
        {
            return false;
        }
        let folders = filters.folder_snapshot();
        if filters.has_global_include() {
            return filters.global.include_ids.contains(&chat)
                || folders.global_ids.contains(&chat)
                || filters.include_title_patterns.matches(title);
        }
        [
            &filters.private.include_ids,
            &filters.groups.include_ids,
            &filters.channels.include_ids,
            &folders.private_ids,
            &folders.group_ids,
            &folders.channel_ids,
        ]
        .iter()
        .any(|s| s.contains(&chat))
    }
    fn skip(&self, chat: i64, topic: Option<i64>) -> bool {
        self.config.base.should_skip_topic(chat, topic)
    }
    fn trim_polls(&mut self) {
        if self.polls.len() > 4096 {
            self.polls.shift_remove_index(0);
        }
    }
    fn remember_poll(&mut self, poll: i64, target: Target) {
        let entry = self.polls.entry(poll).or_insert_with(|| PollTargets {
            targets: vec![],
            fetched: Instant::now(),
        });
        if !entry.targets.contains(&target) {
            entry.targets.push(target)
        }
        self.trim_polls();
    }

    async fn poll(&mut self, update: &ta_telegram::tl::types::UpdateMessagePoll) -> Result<()> {
        let id = update.poll_id;
        let targets = if let (Some(peer), Some(msg)) = (&update.peer, update.msg_id) {
            vec![(marked(peer), msg.into(), update.top_msg_id.map(i64::from))]
        } else {
            if self.polls.get(&id).is_none_or(|p| {
                p.targets.is_empty() && p.fetched.elapsed() >= Duration::from_secs(21600)
            }) {
                let targets = self.poll_targets(id).await?;
                self.polls.insert(
                    id,
                    PollTargets {
                        targets,
                        fetched: Instant::now(),
                    },
                );
                self.trim_polls();
            }
            self.polls[&id].targets.clone()
        };
        let state = wire::poll(update.poll.as_ref(), &update.results);
        let observed = ta_messages::observed_snapshot_states(
            &json!({"poll":ta_messages::extract_media_poll(&state)}),
        );
        for (chat, id, topic) in targets {
            self.reconcile_pending(chat).await?;
            if self.allows(chat, None) && !self.skip(chat, topic) {
                self.stats.snapshots_kept += self.snapshots(chat, id, &observed).await?;
            }
        }
        Ok(())
    }

    /// The messages that a hard delete removed.
    async fn delete(&mut self, known: Option<i64>, ids: &[i32]) -> Result<Vec<(i64, i64)>> {
        let removed = self.delete_each(known, ids).await;
        self.log_refused();
        removed
    }

    async fn delete_each(&mut self, known: Option<i64>, ids: &[i32]) -> Result<Vec<(i64, i64)>> {
        let cfg = &self.config.base.listener;
        let mut removed = Vec::new();
        if !cfg.listen_deletions {
            self.stats.deletions_skipped += ids.len() as u64;
            return Ok(removed);
        }
        if let Some(chat) = known {
            self.reconcile_pending(chat).await?;
            if !self.allows(chat, None) {
                return Ok(removed);
            }
        }
        for &id in ids {
            self.stats.deletions_received += 1;
            let id = i64::from(id);
            let chat = match known {
                Some(c) => c,
                None => match self.resolve(id).await? {
                    Some(c) => c,
                    None => continue,
                },
            };
            self.reconcile_pending(chat).await?;
            if !self.allows(chat, None) {
                continue;
            }
            // The limiter decides in the deletion's own transaction. A
            // retry meets its stored decision and is not charged again.
            let now = guard::clock();
            let Some(prior) = self.remove(chat, id, now).await? else {
                continue;
            };
            let mut data = json!({"chat_id":chat,"message_id":id});
            let date = match cfg.deletion_mode {
                DeletionMode::Soft => {
                    let date = now.naive_utc().format("%FT%T%.6f").to_string();
                    data["deletion_mode"] = "soft".into();
                    data["deleted_at"] = json!(date);
                    date
                }
                DeletionMode::Hard => {
                    // A file that takes its place just now stays on disk, as
                    // one from before the deletion does. It gets no row.
                    self.files.cancel((chat, id));
                    self.outlet().completed((chat, id), None, None);
                    removed.push((chat, id));
                    data["deletion_mode"] = "hard".into();
                    ta_clock::now().naive_utc().format("%FT%T%.6f").to_string()
                }
            };
            self.stats.deletions_applied += 1;
            self.emit(NotificationType::Delete, chat, data);
            if let Some(mut prior) = prior {
                prior.date = Some(date);
                self.webhook(Hook::MessageDeleted, (chat, id), prior, None)
                    .await;
            }
        }
        Ok(removed)
    }

    fn log_save(&self, msg: Message<'_>, file: Option<&media::Attachment>, edit: bool) {
        if !matches!(
            self.config.base.log_level,
            LogLevel::NotSet | LogLevel::Debug | LogLevel::Info
        ) {
            return;
        }
        let line = if edit {
            "📩 Message stored from an edit"
        } else {
            "📩 New message saved"
        };
        let indicator = match file {
            Some(file) => file.allowed(&self.config.base.media).then_some(file.kind),
            None => msg.metadata_kind(),
        };
        match indicator {
            Some(kind) => ta_say::say!(Info, "listener", "{line} [{kind}]"),
            None => ta_say::say!(Info, "listener", "{line}"),
        }
    }

    async fn message(
        &mut self,
        client: &mut impl Client,
        msg: Message<'_>,
        edit: bool,
        peers: &Peers<'_>,
        envelope: Envelope<'_>,
        receipt: Receipt,
    ) -> Result<()> {
        let (pending, own, batch) = (envelope.pending, envelope.own, envelope.batch);
        let cfg = &self.config.base.listener;
        let chat = msg.chat();
        let service = matches!(msg, Message::Service(_));
        let kind = peers.kind(chat);
        let title = self.note_title(chat, msg.new_title(), peers).await?;
        let title = title.as_deref();
        if (service && !cfg.listen_chat_actions)
            || (edit && !cfg.listen_edits)
            || !self.admits(chat, if service { None } else { kind }, title)
            // A service action needs an explicit include for first contact,
            // but a known type can still rule the chat out.
            || kind.is_some_and(|kind| {
                self.config.filters.capture_decision(chat, kind, title)
                    == CaptureDecision::Excluded
            })
        {
            return Ok(());
        }
        if service {
            self.stats.chat_actions += 1
        } else if !edit {
            self.tracked.insert(chat);
        }
        let topic = msg.topic();
        if self.skip(chat, topic) {
            return Ok(());
        }
        if edit {
            self.stats.edits_received += 1
        } else if !service {
            self.stats.new_messages_received += 1;
            if !cfg.listen_new_messages {
                return Ok(());
            }
        }
        let id = msg.id();
        let pg = self.db.is_postgres();
        let mut row = msg.snapshot(peers, self.owner);
        self.name_origin(&mut row).await?;
        clean::json(pg, &mut row);
        self.fit(&mut row).await?;
        if !service
            && cfg.listen_reactions
            && let Some(counts) = msg.reactions()
        {
            self.stats.reactions_received += 1;
            let snapshot = Snapshot::new(counts, edit, receipt.at);
            if edit {
                pending.insert((chat, id), snapshot);
            } else {
                pending.entry((chat, id)).or_insert(snapshot);
            }
        }
        // The rest of a long rich message comes later, beside the updates.
        let cut = match msg {
            Message::Regular(m)
                if row["text_may_be_truncated"] == true && self.files.worker.is_none() =>
            {
                Some(driver::Cut::new(m, edit).of(receipt.number, envelope.place))
            }
            _ => None,
        };
        let mut file = media::Attachment::from_message(
            msg,
            self.config.base.media.max_filename_bytes.max(1) as usize,
        );
        let kind = file.as_ref().map(|f| f.kind);
        if let Some(file) = &mut file {
            clean::fix(pg, &mut file.name, 255);
            if let Value::String(mime) = &mut file.attrs["mime_type"] {
                clean::fix(pg, mime, 100);
            }
        }
        let mut lost: Option<Vec<store::Lost>> = None;
        let (outcome, storage, stored, forward) = loop {
            let replacing = own.as_deref().unwrap_or(&self.replacing);
            let media = file.as_ref().map(|f| (f, replacing));
            let first = lost.is_none();
            let how = (edit, cut.as_ref(), lost.as_mut());
            match self.save(client, &msg, peers, &row, how, media).await {
                // Again, with each detail on its own: only the refused one is lost.
                Err(error) if first && error.refused().is_some() => lost = Some(vec![]),
                // The row came just now. Its name decides about this message too.
                Ok((store::Outcome::Renamed, ..)) => {
                    #[cfg(feature = "test-probe")]
                    self.probe
                        .renamed
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    self.note_title(chat, msg.new_title(), peers).await?;
                    if self.is_excluded(chat) {
                        return Ok(());
                    }
                }
                result => break result?,
            }
        };
        // The chat has a row now. Its next update can come without a title. An
        // unchanged message can have undone the name with the rest, so the name
        // still waits. If the row has one, [Self::reconcile_pending] forgets it.
        if !matches!(outcome, store::Outcome::Missing) {
            if !matches!(outcome, store::Outcome::Unchanged) {
                self.unstored.remove(&chat);
            }
            if service {
                self.tracked.insert(chat);
            }
        }
        for (what, code) in lost.into_iter().flatten() {
            set_aside("telegram_archive.listener", what, id, &code);
            self.stats.errors += 1;
        }
        if let Some(name) = stored.as_ref().and_then(|s| s.sender_name.as_ref()) {
            row["sender_name"] = json!(name);
        }
        if let Some(forward) = &forward {
            forward.show(&mut row);
        }
        let mut added = forward.filter(|forward| forward.added);
        if !edit {
            // A page ignores a new message that it shows already, so the source
            // that a duplicate adds goes out alone too. It goes out now: if
            // something fails below, the next try finds nothing to add.
            self.sourced(chat, added.take());
        }
        let stored = stored.as_ref();
        let mut unnamed = stored.map_or_else(Vec::new, |s| self.unnamed(msg, peers, &row, s));
        // After a gap, an edit comes before its own new message in one envelope.
        let new = |(update, _): &(tl::Update, _)| {
            matches!(classify(update), Event::New(tl::Message::Message(m))
                if (marked(&m.peer_id), i64::from(m.id)) == (chat, id))
        };
        let arrives = !edit || batch.is_some_and(|batch| batch.0.iter().any(new));
        let (mut failure, mut unannounced) = (None, false);
        // The insert has committed. Media and snapshots can fail and
        // replay this same envelope without inserting a second row.
        if !service && matches!(outcome, store::Outcome::Inserted) {
            if edit {
                self.tracked.insert(chat);
                self.stats.edits_stored_as_new += 1;
            } else {
                self.stats.new_messages_saved += 1;
            }
            self.log_save(msg, file.as_ref(), edit);
            // Before the media, which can take minutes or fail.
            if self.wants(Hook::MessageNew, chat) && arrives {
                // The name is asked for now, not with the viewer's after the media.
                let waits = stored.map_or_else(Vec::new, |s| self.unnamed(msg, peers, &row, s));
                let field = |name| row[name].as_str().map(str::to_owned);
                let message = delivery::Before {
                    sender_id: row["sender_id"].as_i64(),
                    sender_name: field("sender_name"),
                    text: field("text"),
                    media_type: kind.or_else(|| msg.metadata_kind()).map(str::to_owned),
                    outgoing: row["is_outgoing"] == 1,
                    date: Some(msg.date().format("%FT%T+00:00").to_string()),
                    unnamed: !waits.is_empty(),
                    unannounced: false,
                    cut: cut.as_ref().map(|cut| cut.request((chat, id))),
                };
                let held = self
                    .webhook(Hook::MessageNew, (chat, id), message, None)
                    .await;
                for mut row in waits.into_iter().filter(|_| held) {
                    row.held = true;
                    self.names.push(row);
                }
            }
        } else if !service && arrives {
            match self.announce_stored(msg, &row, kind).await {
                // The edit is committed. A new try finds its text unchanged and
                // would deliver nothing. So its event waits here for that try.
                Err(e) if edit => {
                    unannounced = true;
                    failure = Some(e);
                }
                announced => {
                    announced?;
                    self.outlet().announced((chat, id));
                }
            }
        }
        let mut shown = storage
            .clone()
            .filter(|_| edit && matches!(outcome, store::Outcome::Applied { .. }));
        if let Some(storage) = &shown {
            own.unwrap_or(&mut self.replacing).insert(storage.clone());
        }
        let mut wanted = file
            .zip(storage)
            .filter(|(file, _)| file.wanted(&self.config, chat));
        if wanted.is_some() {
            match self.archive.offline().await {
                Ok(false) => {}
                // The row waits for the retry of a backup.
                Ok(true) => wanted = None,
                // The edit is committed. Deliver it now: the next try finds
                // nothing to change or to add, and would deliver nothing.
                Err(e) if edit => {
                    wanted = None;
                    failure = Some(e.into());
                }
                Err(e) => return Err(e.into()),
            }
        }
        if let Some((file, storage)) = wanted {
            if self.files.worker.is_none() {
                self.files
                    .push((chat, id), storage.clone(), Work::File(Box::new(file)));
                shown = Some(storage);
            } else {
                match self.capture(client, (chat, id), &file, &storage).await {
                    Ok(Some(media)) => {
                        if let Some(delivery) = &mut self.delivery {
                            delivery.download(storage, &media);
                        }
                        row["media"] = media;
                    }
                    Ok(None) => {}
                    // The edit is committed. Deliver it now: the retry for the
                    // media row finds the text unchanged and would deliver nothing.
                    Err(e) if edit && e.refused().is_none() => failure = Some(e),
                    Err(e) => self.unless_refused(Err(e), "file row", id)?,
                }
            }
        }
        if matches!(outcome, store::Outcome::Missing) {
            self.stats.edits_skipped += 1;
            return failure.map_or(Ok(()), Err);
        }
        // A file not fetched now: the frame shows the row the archive holds,
        // so subscribers drop the attachment that an edit replaced, as in 9.x.
        // As there, an edit whose row cannot be read goes out without it.
        if let Some(storage) = &shown
            && row.get("media").is_none()
            && let Ok(Some(media)) = self.media_row(storage).await
        {
            row["media"] = media;
        }
        if (!edit || matches!(outcome, store::Outcome::Inserted))
            && let Message::Regular(m) = msg
            && let Some(loc) = ta_assets::map::Location::from_message(chat, m)
            && !self.archive.offline().await?
        {
            // A picture on disk comes with the event, as in 9.x. For another
            // one Telegram is asked later. It needs no event of its own: the
            // viewer reads its newest messages again every few seconds.
            let (db, config) = (&self.db, &self.config);
            let disk = None::<&ta_telegram::Backup<'_>>;
            let picture = ta_assets::map::Previews::listener()
                .capture(db, self.account_id(), config, disk, loc.clone())
                .await?;
            if let Some(media) = picture {
                row["media"] = media;
            } else if self.config.should_download_media_for_chat(chat) {
                // The worker has the filters of the start, without this title.
                let key = format!("map:{chat}:{id}");
                self.files.push((chat, id), key, Work::Map(loc));
            }
        }
        if let Some(poll) = row["raw_data"]["poll"]["id"].as_i64() {
            self.remember_poll(poll, (chat, id, topic));
        }
        let states = ta_messages::observed_snapshot_states(&row["raw_data"]);
        if states != json!({}) {
            match self.snapshots(chat, id, &states).await {
                Ok(kept) => self.stats.snapshots_kept += kept,
                // The edit is committed here too.
                Err(e) if edit && e.refused().is_none() => failure = Some(e),
                Err(e) => self.unless_refused(Err(e), "snapshot", id)?,
            }
        }
        match outcome {
            _ if service => {
                if let Message::Service(event) = msg {
                    // For the chat, not the message: a deletion leaves it alone.
                    let work = Work::Chat(Box::new(event.clone()));
                    self.files
                        .push((chat, 0), format!("chat:{chat}:{id}"), work);
                }
            }
            store::Outcome::Inserted if edit => {}
            // The archive keeps the old text, so nobody is told the new one.
            store::Outcome::Held if !edit => {}
            _ if !edit => {
                row["version_source"] = "listener".into();
                if row.get("media").is_none() {
                    row["media"] = Value::Null;
                }
                let sender = row["sender_id"]
                    .as_i64()
                    .filter(|id| *id > 0)
                    .map(|id| store::identity(pg, peers, id))
                    .unwrap_or_default();
                for field in ["first_name", "last_name", "username"] {
                    row[field] = sender[field].clone();
                }
                let mut data = json!({"message":row});
                if !unnamed.is_empty() {
                    // A lookup follows. The viewer holds the push for its end.
                    data["name_pending"] = true.into();
                    unnamed.iter_mut().for_each(|r| r.shown = true);
                }
                self.emit(NotificationType::NewMessage, chat, data);
            }
            store::Outcome::Applied {
                preserved,
                mut prior,
            } => {
                prior.unannounced = unannounced;
                prior.cut = cut.as_ref().map(|cut| cut.request((chat, id)));
                let kind = kind.or_else(|| msg.metadata_kind());
                self.edited(msg, &mut row, kind, preserved, Some(prior), added)
                    .await;
            }
            _ => {
                self.stats.edits_skipped += 1;
                self.sourced(chat, added);
            }
        }
        // Only now, so that the message's own event waits for its text.
        if let Some(cut) = cut {
            let name = cut.request((chat, id));
            if !self.files.push((chat, id), name.clone(), Work::Rich(cut)) {
                self.outlet().completed((chat, id), Some(&name), None);
            }
        }
        // Only now, so that no name overtakes the message's own event.
        for row in unnamed {
            self.names.push(row);
        }
        failure.map_or(Ok(()), Err)
    }

    /// Name a forward's origin as this account's own chat with it does, if the
    /// update has no name for it.
    async fn name_origin(&self, row: &mut Value) -> Result<()> {
        if let Some(origin) = row["forward_from_id"].as_i64()
            && row["raw_data"]["forward_from_name"].is_null()
            && let Some(name) = self.origin_name(origin).await?
        {
            row["raw_data"]["forward_from_name"] = name.into();
        }
        Ok(())
    }

    /// Tell the viewer the source that a forward got without an edit.
    fn sourced(&self, chat: i64, added: Option<store::Forward>) {
        if let Some(forward) = added {
            self.emit(NotificationType::Edit, chat, forward.alone);
        }
    }

    /// Tell the viewer and the webhook about an applied edit.
    async fn edited(
        &mut self,
        msg: Message<'_>,
        row: &mut Value,
        kind: Option<&str>,
        preserved: Option<String>,
        prior: Option<delivery::Before>,
        added: Option<store::Forward>,
    ) {
        let (chat, id) = (msg.chat(), msg.id());
        let media = row.get_mut("media").map(Value::take).unwrap_or_default();
        let entities = &row["raw_data"]["entities"];
        let new_text = preserved.as_deref().or_else(|| row["text"].as_str());
        let mut data = json!({"chat_id":chat,"message_id":id,"new_text":new_text,
            "edit_date":row["edit_date"],"edit_hide":row["edit_hide"],
            "entities":entities.as_array().filter(|a|!a.is_empty())});
        if preserved.is_some() {
            data.as_object_mut().unwrap().remove("entities");
        }
        if !media.is_null() {
            data["media"] = media;
        }
        if let Some(forward) = added {
            data.as_object_mut().unwrap().extend(forward.source);
        }
        self.emit(NotificationType::Edit, chat, data);
        let Some(mut prior) = prior else { return };
        self.stats.edits_applied += 1;
        if self.wants(Hook::MessageEdited, chat) {
            prior.media_type = kind.map(str::to_owned);
            // 9.x sends Telegram's edit time with its UTC offset.
            prior.date = msg.edit_date().map(|d| d.format("%FT%T+00:00").to_string());
            self.webhook(Hook::MessageEdited, (chat, id), prior, new_text)
                .await;
        }
    }

    /// Take over what ended beside the updates.
    async fn finished(&mut self, done: &Done) -> Result<()> {
        let (message, cut, full) = match done {
            Done::File(storage, media) => {
                if let Some(delivery) = &mut self.delivery {
                    delivery.download(storage.clone(), media);
                }
                return Ok(());
            }
            Done::Rich(message, cut, full) => (*message, cut, full),
        };
        let name = cut.request(message);
        // The journal row stays while a later try can bring the text.
        let Some(full) = full else {
            self.outlet().completed(message, Some(&name), None);
            return Ok(());
        };
        self.reconcile_pending(message.0).await?;
        let kept = !self.is_excluded(message.0);
        let full = full.as_ref().filter(|_| kept);
        let msg = full.map(|m| Message::Regular(m));
        let mut row = msg.map_or(Value::Null, |m| {
            m.snapshot(&Peers::new(&[], &[]), self.owner)
        });
        self.name_origin(&mut row).await?;
        clean::json(self.db.is_postgres(), &mut row);
        self.fit(&mut row).await?;
        let mut filled = self.fill_text(message, cut, msg, &row).await;
        let refused = filled.as_ref().err().and_then(Error::refused);
        let refused = refused.map(str::to_owned);
        if refused.is_some() {
            // The cut text stays. Only its journal row goes.
            filled = self.fill_text(message, cut, None, &Value::Null).await;
        }
        // After any other error the held webhook waits for the next try.
        let (outcome, forward) = filled?;
        let added = forward.filter(|forward| forward.added);
        // It gets the whole text, also when a newer edit has replaced that text
        // in the archive since. A refused text stays out, and so does the rest
        // of one that an edit has removed.
        let kept = refused.is_none() && !matches!(outcome, store::Outcome::Removed);
        let text = row["text"].as_str().filter(|_| kept);
        self.outlet().completed(message, Some(&name), text);
        if let Some(code) = refused {
            set_aside("telegram_archive.listener", "text", message.1, &code);
            self.stats.errors += 1;
        }
        let Some(msg) = msg else { return Ok(()) };
        let (preserved, prior) = match outcome {
            store::Outcome::Applied { preserved, prior } => (preserved, Some(prior)),
            // The event of this edit had the cut text. That of a new message
            // needs none: the viewer reads its newest messages again.
            store::Outcome::Completed if cut.edit => (None, None),
            _ => {
                self.sourced(message.0, added);
                return Ok(());
            }
        };
        self.edited(msg, &mut row, msg.metadata_kind(), preserved, prior, added)
            .await;
        Ok(())
    }

    /// Download the file in turn, for a caller that runs no downloads.
    async fn capture(
        &self,
        client: &mut impl Client,
        message: (i64, i64),
        file: &media::Attachment,
        storage: &str,
    ) -> Result<Option<Value>> {
        let place = self.files.worker.as_ref().map(FileDownloads::place);
        let files = downloads::Inline(tokio::sync::Mutex::new(client));
        let Some(place) = place else { return Ok(None) };
        let Some(saved) = file.fetch(place, &files, message, None).await else {
            return Ok(None);
        };
        let row = place.record(message, file, storage, &saved).await?;
        file.still(place, &files, message, &saved).await;
        Ok(row)
    }

    /// The names this stored row lacks and the update does not carry: its
    /// sender's, and that of the person its service line is about.
    fn unnamed(
        &mut self,
        msg: Message<'_>,
        peers: &Peers<'_>,
        row: &Value,
        stored: &store::Stored,
    ) -> Vec<names::Unnamed> {
        let sender = row["sender_id"].as_i64().unwrap_or_default();
        // Ask for a channel only if the archive has no title for it either.
        let channel = |id| id < -1_000_000_000_000 && stored.sender_name.is_none();
        let unknown = |id: &i64| (*id > 0 || channel(*id)) && peers.identity(*id).is_null();
        let by_name = row["sender_name"].is_null().then_some(sender);
        let by_name = by_name.filter(unknown);
        let by_line = msg.subject().filter(|_| stored.own_text).filter(unknown);
        let people = [by_name, by_line.filter(|id| by_name != Some(*id))];
        let place = |user| {
            Some(names::Unnamed {
                user,
                chat: msg.chat(),
                message: msg.id(),
                sender,
                created: stored.created,
                service: msg.service().cloned(),
                shown: false,
                held: false,
                request: 0,
                _place: self.names.place()?,
            })
        };
        people.into_iter().flatten().filter_map(place).collect()
    }

    /// Apply one whole envelope in wire order. Coalesce reactions within it,
    /// then commit them before allowing the caller to checkpoint the envelope.
    /// A caller retries by passing the same envelope again. The retry keeps
    /// the first receipt time and replacements; any other envelope starts fresh.
    /// The envelope that a driven source holds keeps its own state.
    pub async fn apply(&mut self, client: &mut impl Client, batch: &UpdateAndPeers) -> Result<()> {
        let id = driver::digest(batch);
        let (receipt, mut replacing) = match self.standalone.take() {
            Some((held, receipt, replacing)) if held == id => (receipt, replacing),
            _ => (Receipt::new(Utc::now().naive_utc()), HashSet::new()),
        };
        let result = self
            .apply_envelope(client, batch, receipt, None, Some(&mut replacing))
            .await;
        if result.is_err() {
            self.standalone = Some((id, receipt, replacing));
        }
        result
    }

    async fn apply_envelope(
        &mut self,
        client: &mut impl Client,
        batch: &UpdateAndPeers,
        receipt: Receipt,
        window: Option<&mut Pending>,
        own: Option<&mut HashSet<String>>,
    ) -> Result<()> {
        let driven = own.is_none();
        let held = driven.then(|| std::mem::take(&mut self.applied));
        let mut done = held.unwrap_or_default();
        let mut before = self.stats.clone();
        let result = self.dispatch(client, batch, receipt, window, own, &mut done);
        if let Err(e) = result.await {
            if driven {
                before = done.stats.get_or_insert(before).clone();
                self.applied = done;
            }
            self.stats = Stats {
                // Inserts commit before media and snapshots. A retry
                // finds those rows and cannot count them again.
                new_messages_saved: self.stats.new_messages_saved,
                edits_stored_as_new: self.stats.edits_stored_as_new,
                // A capacity drain can commit older, checkpointed work
                // even when the current envelope then fails.
                reactions_applied: self.stats.reactions_applied,
                // The retry reuses the deletion decisions, so it counts none.
                operations_discarded: self.stats.operations_discarded,
                rate_limit_trips: self.stats.rate_limit_trips,
                last_rate_limit: self.stats.last_rate_limit,
                errors: self.stats.errors.max(before.errors + 1),
                last_update: self.stats.last_update,
                ..before
            };
            return Err(e);
        }
        Ok(())
    }

    async fn dispatch(
        &mut self,
        client: &mut impl Client,
        batch: &UpdateAndPeers,
        receipt: Receipt,
        mut window: Option<&mut Pending>,
        mut own: Option<&mut HashSet<String>>,
        done: &mut Applied,
    ) -> Result<()> {
        let peers = Peers::new(&batch.1, &batch.2);
        let pending = &mut done.pending;
        for (update, _) in batch.0.iter().skip(done.updates) {
            self.stats.last_update = Some(Utc::now());
            let cfg = &self.config.base.listener;
            let outcome: Result<()> = async {
                match classify(update) {
                    Event::New(tl::Message::Message(m)) => {
                        self.message(
                            client,
                            Message::Regular(m),
                            false,
                            &peers,
                            Envelope {
                                pending: &mut *pending,
                                own: own.as_deref_mut(),
                                batch: Some(batch),
                                place: done.updates,
                            },
                            receipt,
                        )
                        .await?;
                        if m.out && self.config.base.listener.listen_drafts {
                            self.draft_sent(m, &peers, receipt.at).await?;
                        }
                    }
                    Event::Edit(tl::Message::Message(m)) => {
                        self.message(
                            client,
                            Message::Regular(m),
                            true,
                            &peers,
                            Envelope {
                                pending: &mut *pending,
                                own: own.as_deref_mut(),
                                batch: Some(batch),
                                place: done.updates,
                            },
                            receipt,
                        )
                        .await?
                    }
                    Event::Service(m) => {
                        self.message(
                            client,
                            Message::Service(m),
                            false,
                            &peers,
                            Envelope {
                                pending: &mut *pending,
                                own: own.as_deref_mut(),
                                batch: Some(batch),
                                place: done.updates,
                            },
                            receipt,
                        )
                        .await?
                    }
                    Event::Delete { channel, ids } => {
                        let chat = channel
                            .map(|c| {
                                PeerId::channel(c)
                                    .and_then(PeerId::bot_api_dialog_id)
                                    .ok_or(Error::Invalid)
                            })
                            .transpose()?;
                        // One at a time: a new try goes on after the last deleted
                        // one, whose decision the limiter can have forgotten by then.
                        for &id in ids.iter().skip(done.deleted) {
                            let removed = self.delete_each(chat, &[id]).await;
                            if removed.is_err() {
                                self.log_refused();
                            }
                            // A hard delete also removed the message's journaled snapshot.
                            for key in removed? {
                                pending.shift_remove(&key);
                                if let Some(window) = window.as_deref_mut() {
                                    window.shift_remove(&key);
                                }
                            }
                            done.deleted += 1;
                            done.stats = Some(self.stats.clone());
                        }
                        self.log_refused();
                    }
                    Event::Pins { peer, pinned, ids } => {
                        let chat = peer.bot_api_dialog_id().ok_or(Error::Invalid)?;
                        self.reconcile_pending(chat).await?;
                        if self.allows(chat, None) {
                            self.stats.pins += ids.len() as u64;
                            for &id in ids {
                                self.pin(chat, id.into(), pinned).await?
                            }
                            self.emit(
                                NotificationType::Pin,
                                chat,
                                json!({"chat_id":chat,"message_ids":ids,"pinned":pinned}),
                            );
                        }
                    }
                    Event::Reactions(r) if cfg.listen_reactions => {
                        let chat = marked(&r.peer);
                        self.reconcile_pending(chat).await?;
                        if self.allows(chat, None)
                            && !self.skip(chat, r.top_msg_id.map(i64::from))
                            && let Some(counts) = wire::counts(&r.reactions)
                        {
                            self.stats.reactions_received += 1;
                            pending.insert(
                                (chat, r.msg_id.into()),
                                Snapshot::new(counts, true, receipt.at),
                            );
                        }
                    }
                    Event::Poll(p) if cfg.listen_edits => self.poll(p).await?,
                    Event::Draft(d) if cfg.listen_drafts => {
                        self.draft(d, &peers, receipt.at).await?
                    }
                    _ => {}
                }
                Ok(())
            }
            .await;
            let id = match classify(update) {
                Event::New(m) | Event::Edit(m) => m.id(),
                Event::Service(m) => m.id,
                _ => 0,
            };
            // A refused update is done too: a new try must not meet it again.
            self.unless_refused(outcome, "message", id.into())?;
            done.updates += 1;
            done.deleted = 0;
            done.stats = Some(self.stats.clone());
        }
        for snapshot in pending.values_mut() {
            snapshot.counts = clean::reactions(self.db.is_postgres(), &snapshot.counts);
        }
        if let Some(window) = window {
            self.stage_reactions(client, window, pending.clone()).await
        } else {
            self.settle(client, pending).await
        }
    }

    /// Write these reactions together, or one message at a time when the
    /// database refuses a value, so that only the refused one is set aside.
    async fn settle(&mut self, client: &mut impl Client, pending: &Pending) -> Result<()> {
        match self.flush(client, pending.iter()).await {
            Err(error) if error.refused().is_some() => {}
            result => return result,
        }
        for entry in pending {
            let result = self.flush(client, std::iter::once(entry)).await;
            self.unless_refused(result, "reaction", entry.0.1)?;
        }
        Ok(())
    }

    /// Cut a text that PostgreSQL would refuse as too big, before anything reads it.
    async fn fit(&self, row: &mut Value) -> Result<()> {
        if let (Database::Postgres(pool), Value::String(text)) = (&self.db, &mut row["text"]) {
            clean::fit_first(pool, text).await?;
        }
        Ok(())
    }

    /// Log and count a refused value. Every other error stays one.
    fn unless_refused(&mut self, result: Result<()>, what: &str, message: i64) -> Result<()> {
        let Some(code) = result.as_ref().err().and_then(Error::refused) else {
            return result;
        };
        set_aside("telegram_archive.listener", what, message, code);
        self.stats.errors += 1;
        Ok(())
    }

    async fn flush<'s>(
        &mut self,
        client: &mut impl Client,
        pending: impl Iterator<Item = (&'s (i64, i64), &'s Snapshot)>,
    ) -> Result<()> {
        let pending: Vec<_> = pending.collect();
        for (key, _) in &pending {
            self.reconcile_pending(key.0).await?;
        }
        let mut writer = self.archive.listener();
        let mut snapshots = IndexMap::new();
        let pg = self.db.is_postgres();
        for (&(chat, id), snapshot) in pending {
            // A journaled reaction may predate a restart or scope reload.
            if self.is_excluded(chat) {
                continue;
            }
            writer
                .dispatch(
                    client,
                    &peer(chat),
                    Update::Reactions(id, snapshot.counts.clone()),
                    snapshot.at,
                )
                .await?;
            snapshots.insert((chat, id), clean::reactions(pg, &snapshot.counts));
        }
        // The writer decides under its lock, as 9.x frames its in-lock outcome.
        for (chat, id) in writer.flush(ta_clock::now().naive_utc()).await? {
            let Some(counts) = snapshots.get(&(chat, id)) else {
                continue;
            };
            // A newer backup observation can supersede a snapshot, and the
            // writer skips it under the account lock. A message deleted
            // meanwhile has nothing to show. Publish neither. A failed read
            // cannot tell, so publish the committed write rather than lose it.
            if let Ok(None | Some(true)) = self.reaction_changed(chat, id, counts).await {
                continue;
            }
            let mut reactions = Vec::new();
            for (emoji, count) in counts {
                reactions.push(json!({"emoji":emoji,"count":count}));
            }
            self.stats.reactions_applied += 1;
            self.emit(
                NotificationType::Reaction,
                chat,
                json!({"chat_id":chat,"message_id":id,"reactions":reactions}),
            );
        }
        Ok(())
    }
}

fn peer(id: i64) -> User {
    User {
        id,
        first_name: String::new(),
    }
}

#[cfg(test)]
mod tests;
