// SPDX-License-Identifier: GPL-3.0-or-later
//! Unsent texts that Telegram keeps in its cloud. This module decides which
//! states of a draft become versions and which message a draft turned into.
use crate::{
    Listener, NotificationType, Result, delivery::Outlet, driver, store::expire_drafts, wire,
};
use chrono::{NaiveDateTime, TimeDelta};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::Hash,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use ta_config::CaptureDecision;
use ta_db::{Database, clean};
use ta_telegram::{Backup, Drafts, tl::enums as e, tl::types as t};
use tokio::{
    sync::{self, mpsc},
    time::{Duration, sleep},
};
use wire::{Message, Peers, marked};

/// A shorter text is quickly typed again.
const WORTH_KEEPING: usize = 20;
/// This many removed characters are a loss, whatever the length of the text.
const LARGE_CUT: usize = 80;
const LARGE_GROWTH: usize = 250;
const CHECKPOINT: TimeDelta = TimeDelta::seconds(60);
/// A draft that Telegram empties was sent if its message is not older than this.
pub(crate) const JUST_SENT: TimeDelta = TimeDelta::seconds(15);
/// The versions that one draft keeps.
const VERSIONS: usize = 20;
/// Telegram splits a long text into several messages. The first one has at
/// least this many characters.
const SPLIT: usize = 500;
/// How often expired drafts are deleted and Telegram is asked for its drafts.
/// It sends no update for a change that it made while the connection was lost.
pub(crate) const REFRESH: Duration = Duration::from_secs(3600);
/// The sent messages that can wait for the state of a draft, in all chats
/// together. Telegram can refuse its list for days.
pub(crate) const WAITING: usize = 256;

/// The input field a draft belongs to. 0 stands for no thread and no peer. The
/// general topic of a forum is the main field, whether Telegram names it or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Slot {
    pub chat: i64,
    pub top: i64,
    pub peer: i64,
}

impl Slot {
    fn of(draft: &t::UpdateDraftMessage) -> Self {
        Self {
            chat: marked(&draft.peer),
            top: thread(draft.top_msg_id.map(i64::from)),
            peer: draft.saved_peer_id.as_ref().map_or(0, marked),
        }
    }
}

fn thread(top: Option<i64>) -> i64 {
    top.filter(|top| *top > 1).unwrap_or(0)
}

/// Where a sent message says it was written.
pub(crate) struct Sent {
    /// The topic of a forum.
    pub topic: Option<i64>,
    /// Outside a forum, the thread or message it answers.
    pub reply: Option<i64>,
    /// The chat inside Saved Messages.
    pub peer: Option<i64>,
}

impl Sent {
    fn of(m: &t::Message) -> Self {
        let reply = match &m.reply_to {
            Some(e::MessageReplyHeader::Header(h)) => h.reply_to_top_id.or(h.reply_to_msg_id),
            _ => None,
        };
        Self {
            topic: Message::Regular(m).topic(),
            reply: reply.map(i64::from),
            peer: m.saved_peer_id.as_ref().map(marked),
        }
    }

    /// The fields it can come from, the likeliest first. A topic and another
    /// peer name exactly one. Two cases stay open, and the main field is then
    /// the second one: a comment looks like an answer in the main field, and
    /// Telegram files the owner's own notes under the owner.
    pub fn fields(&self, chat: i64, owner: i64) -> Vec<Slot> {
        let tops = match (self.topic, thread(self.reply)) {
            (None, reply) if reply != 0 => vec![reply, 0],
            (topic, _) => vec![thread(topic)],
        };
        let peers = match self.peer {
            Some(peer) if peer == owner => vec![peer, 0],
            peer => vec![peer.unwrap_or(0)],
        };
        let field = |&top| peers.iter().map(move |&peer| Slot { chat, top, peer });
        tops.iter().flat_map(field).collect()
    }
}

/// A draft as it is stored.
pub(crate) struct Text {
    pub text: String,
    pub entities: Option<String>,
    pub reply_to: Option<String>,
    pub no_webpage: bool,
    pub invert_media: bool,
    /// When Telegram saved it.
    pub date: NaiveDateTime,
}

impl Text {
    fn new(pg: bool, draft: &t::DraftMessage) -> Self {
        let mut text = driver::text_or_tree(&draft.message, draft.rich_message.as_ref());
        clean::fix(pg, &mut text, usize::MAX);
        let stored = |mut value: Value| {
            clean::json(pg, &mut value);
            value.to_string()
        };
        let entities = draft.entities.as_deref().filter(|list| !list.is_empty());
        Self {
            text,
            entities: entities.map(|list| stored(list.iter().map(wire::entity).collect())),
            reply_to: draft.reply_to.as_ref().and_then(reply).map(stored),
            no_webpage: draft.no_webpage,
            invert_media: draft.invert_media,
            date: wire::date(draft.date),
        }
    }
}

/// The message a draft answers. Its peer has an access hash, so it stays out.
fn reply(to: &e::InputReplyTo) -> Option<Value> {
    let e::InputReplyTo::Message(to) = to else {
        return None;
    };
    Some(
        json!({"reply_to_msg_id":to.reply_to_msg_id,"top_msg_id":to.top_msg_id,"quote_text":to.quote_text}),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    Initial,
    Checkpoint,
    Growth,
    BeforeShrink,
    Cleared,
}

impl Reason {
    pub fn name(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Checkpoint => "checkpoint",
            Self::Growth => "growth",
            Self::BeforeShrink => "before_shrink",
            Self::Cleared => "cleared",
        }
    }
}

/// The newest version of a draft.
pub(crate) struct Newest {
    pub text: String,
    pub at: NaiveDateTime,
}

fn length(text: &str) -> usize {
    text.chars().count()
}

/// Why the incoming state of a draft needs a version. `BeforeShrink` keeps the
/// previous text, any other reason the incoming one.
pub(crate) fn freeze(
    previous: Option<&str>,
    newest: Option<&Newest>,
    incoming: &str,
    now: NaiveDateTime,
) -> Option<Reason> {
    let Some(previous) = previous else {
        return Some(Reason::Initial);
    };
    let (before, after) = (length(previous), length(incoming));
    let lost = before.saturating_sub(after);
    if before >= WORTH_KEEPING
        && (lost * 4 >= before || lost >= LARGE_CUT)
        && newest.is_none_or(|v| v.text != previous)
    {
        return Some(Reason::BeforeShrink);
    }
    if incoming.trim().is_empty() {
        return None;
    }
    let Some(newest) = newest else {
        return Some(Reason::Checkpoint);
    };
    if after >= length(&newest.text) + LARGE_GROWTH {
        return Some(Reason::Growth);
    }
    (now - newest.at >= CHECKPOINT && newest.text.trim() != incoming.trim())
        .then_some(Reason::Checkpoint)
}

/// The versions over the limit, from `(id, length)` pairs with the oldest
/// first. The longest one always stays, and so do the newest.
pub(crate) fn surplus(versions: &[(i64, i64)]) -> Vec<i64> {
    let over = versions.len().saturating_sub(VERSIONS);
    let peak = versions.iter().max_by_key(|(_, length)| *length);
    let others = versions.iter().filter(|v| Some(*v) != peak);
    others.take(over).map(|(id, _)| *id).collect()
}

/// Is this message the draft that was sent? A person can still correct a word
/// before the text goes out, and Telegram splits a text that is too long.
pub(crate) fn was_sent(draft: &str, sent: &str) -> bool {
    let (draft, sent) = (draft.trim(), sent.trim());
    if draft.is_empty() || sent.is_empty() {
        return false;
    }
    draft == sent || (length(sent) >= SPLIT && draft.starts_with(sent)) || similar(draft, sent)
}

/// At least three quarters of the longer text are in the other one too.
fn similar(a: &str, b: &str) -> bool {
    let plain = |text: &str| -> Vec<char> {
        let words: Vec<_> = text.split_whitespace().collect();
        words.join(" ").to_lowercase().chars().collect()
    };
    let (a, b) = (plain(a), plain(b));
    let (short, long) = (a.len().min(b.len()), a.len().max(b.len()));
    let enough = |common: usize, all: usize| common * 4 >= all * 3;
    if a.len() < 10 || !enough(short, long) {
        return false;
    }
    let prefix = common(a.iter(), b.iter());
    let suffix = common(a.iter().rev(), b.iter().rev()).min(short - prefix);
    if enough(prefix + suffix, long) {
        return true;
    }
    let mut parts = HashMap::<_, usize>::new();
    for part in a.windows(3) {
        *parts.entry(part).or_default() += 1;
    }
    let mut shared = 0;
    for part in b.windows(3) {
        if let Some(n) = parts.get_mut(part).filter(|n| **n > 0) {
            *n -= 1;
            shared += 1;
        }
    }
    enough(shared, long - 2)
}

fn common<'a>(a: impl Iterator<Item = &'a char>, b: impl Iterator<Item = &'a char>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

/// A message that the account sent, to compare with the stored drafts.
#[derive(Clone)]
pub(crate) struct Outgoing {
    pub chat: i64,
    /// The fields it can come from, the likeliest first.
    pub fields: Vec<Slot>,
    /// Once it waits for a draft, the field of that draft. It takes no other.
    pub bound: Option<Slot>,
    pub text: String,
    pub id: i64,
    /// When Telegram says it was sent.
    pub date: NaiveDateTime,
    /// When the listener got it.
    pub at: NaiveDateTime,
}

/// What a sent message does to the stored drafts.
pub(crate) enum Taken {
    Nothing,
    /// Its draft is there, but Telegram did not tell its state yet.
    Waits(Slot),
    Draft(Slot),
}

/// What a state that Telegram told does to a stored draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DraftOutcome {
    Changed,
    /// The archive has this state already.
    Current,
    /// The stored state is newer, so this one tells nothing about it.
    Stale,
}

/// The drafts of an earlier run whose state Telegram did not tell yet.
#[derive(Default)]
pub(crate) struct Unreconciled {
    /// Their fields, read once at the start. Telegram can have emptied such a
    /// draft while nobody listened, and a later message with its text is then
    /// another message. So no message takes it. A field leaves when its state is
    /// told, and none is ever added: the listener stored every later draft itself.
    pub slots: HashSet<Slot>,
    /// The messages that take their draft when its state is known, if they fit.
    pub waiting: VecDeque<Outgoing>,
}

impl Unreconciled {
    /// The one field whose draft this message waits for.
    pub fn bound(&self, chat: i64, id: i64) -> Option<Slot> {
        let sent = self.waiting.iter().find(|m| (m.chat, m.id) == (chat, id));
        sent.and_then(|m| m.bound)
    }

    /// Telegram can send a waiting message again with another reply header or none.
    /// The fields of every delivery count, or the message would seem to have one.
    fn join_fields(&mut self, chat: i64, id: i64, fields: &mut Vec<Slot>) {
        let mut waiting = self.waiting.iter_mut();
        if let Some(m) = waiting.find(|m| (m.chat, m.id) == (chat, id)) {
            fields.retain(|field| !m.fields.contains(field));
            m.fields.append(fields);
            fields.clone_from(&m.fields);
        }
    }

    /// Over the limit, the oldest message leaves and its draft stays for now. When
    /// Telegram tells that this draft is gone, the archive can still have the
    /// message.
    ///
    /// The message waits for the draft in `slot` only. The owner can discard that one
    /// meanwhile, and a draft with the same text in another field is not this message.
    fn wait(&mut self, sent: &Outgoing, slot: Slot) {
        // Telegram can send a message again.
        if self.bound(sent.chat, sent.id).is_some() {
            return;
        }
        if self.waiting.len() >= WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(Outgoing {
            bound: Some(slot),
            ..sent.clone()
        });
    }

    fn settle(&mut self, sent: &Outgoing) {
        self.waiting
            .retain(|m| (m.chat, m.id) != (sent.chat, sent.id));
    }
}

type Changed = Arc<Mutex<HashSet<Slot>>>;
/// The listed drafts, and the turn of their request. Hold both until the drafts
/// are stored.
type Answer = (Drafts, sync::OwnedMutexGuard<()>);

fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The drafts that Telegram listed, on their way to the listener.
pub(crate) struct Lists {
    /// The drafts that changed since the last request. Its answer can be older
    /// than these changes, so it does not touch them.
    changed: Changed,
    /// One request at a time, until its answer is stored. An envelope can take
    /// longer than `REFRESH`, and the next request forgets what has changed.
    turn: Arc<sync::Mutex<()>>,
    ask: mpsc::Sender<Answer>,
    pub answers: mpsc::Receiver<Answer>,
}

impl Default for Lists {
    fn default() -> Self {
        let (ask, answers) = mpsc::channel(1);
        Self {
            changed: Arc::default(),
            turn: Arc::default(),
            ask,
            answers,
        }
    }
}

impl Lists {
    /// The answer on its way can be older than what just happened here.
    fn touch(&self, slots: impl IntoIterator<Item = Slot>) {
        locked(&self.changed).extend(slots);
    }

    /// Ask at the start and then every hour, beside the updates. An error costs
    /// only this answer.
    pub fn requests<'b>(&self, reader: Backup<'b>) -> impl Future<Output = ()> + use<'b> {
        let (changed, ask) = (self.changed.clone(), self.ask.clone());
        let turns = self.turn.clone();
        async move {
            loop {
                let turn = turns.clone().lock_owned().await;
                locked(&changed).clear();
                match reader.get_all_drafts().await {
                    Ok(drafts) => {
                        let _ = ask.send((drafts, turn)).await;
                    }
                    Err(error) => ta_say::say!(
                        Warn,
                        "listener",
                        "Could not read the drafts from Telegram: {error}"
                    ),
                }
                sleep(REFRESH).await;
            }
        }
    }
}

/// Deletes what the retention no longer keeps, beside the updates.
pub(crate) struct Sweeper {
    db: Database,
    account: i32,
    retention: TimeDelta,
    outlet: Arc<Mutex<Outlet>>,
}

impl Sweeper {
    /// At the start and then every hour. A failure waits for the next one.
    pub async fn run(&self) {
        loop {
            self.sweep(ta_clock::now().naive_utc()).await;
            sleep(REFRESH).await;
        }
    }

    pub async fn sweep(&self, now: NaiveDateTime) {
        match expire_drafts(&self.db, self.account, now, self.retention).await {
            Ok(chats) => {
                for chat in chats {
                    let account = i64::from(self.account);
                    locked(&self.outlet).send(
                        account,
                        NotificationType::DraftUpdate,
                        chat,
                        json!({}),
                    );
                }
            }
            Err(_) => ta_say::say!(
                Warn,
                "listener",
                "Could not delete the expired drafts. The next try is in an hour."
            ),
        }
    }
}

impl Listener<'_> {
    /// One draft update. A stale one is no change, so the list on its way can
    /// still tell the state of this draft.
    pub(crate) async fn draft(
        &mut self,
        update: &t::UpdateDraftMessage,
        peers: &Peers<'_>,
        at: NaiveDateTime,
    ) -> Result<()> {
        let slot = Slot::of(update);
        let told = self.apply_draft(slot, &update.draft, peers, at).await;
        if matches!(told, Ok(Some(DraftOutcome::Stale))) {
            return Ok(());
        }
        self.drafts.touch([slot]);
        match told? {
            Some(_) => self.take_waiting().await,
            None => Ok(()),
        }
    }

    /// None if the archive does not follow this field.
    async fn apply_draft(
        &mut self,
        slot: Slot,
        draft: &e::DraftMessage,
        peers: &Peers<'_>,
        at: NaiveDateTime,
    ) -> Result<Option<DraftOutcome>> {
        if !self.follows_draft(slot, true, peers).await? {
            return Ok(None);
        }
        let outcome = match draft {
            e::DraftMessage::Message(m) => {
                let text = Text::new(self.db.is_postgres(), m);
                self.keep_draft(slot, &text, at).await?
            }
            e::DraftMessage::Empty(m) => {
                self.clear_draft(slot, m.date.map(wire::date), JUST_SENT, at)
                    .await?
            }
        };
        self.draft_told(slot, outcome);
        Ok(Some(outcome))
    }

    fn draft_told(&mut self, slot: Slot, outcome: DraftOutcome) {
        if outcome != DraftOutcome::Stale {
            self.unreconciled.slots.remove(&slot);
        }
        self.tell_draft(slot.chat, outcome == DraftOutcome::Changed);
    }

    /// Whether the chat and topic rules let the archive follow this field. What
    /// it holds of any other field stays as it is. If nothing tells the type of
    /// the chat, an exclusion of any type that it can have counts. An update is
    /// then admitted only as its message is. The list (`live` is false) describes
    /// no chat without a draft, so there one possible type is enough.
    async fn follows_draft(&mut self, slot: Slot, live: bool, peers: &Peers<'_>) -> Result<bool> {
        let chat = slot.chat;
        let title = self.note_title(chat, None, peers).await?;
        self.reconcile_pending(chat).await?;
        let title = title.as_deref();
        let told = peers.kind(chat);
        let kinds = self.draft_kinds(chat, told).await?;
        let filters = &self.config.filters;
        let excluded =
            |kind| filters.capture_decision(chat, kind, title) == CaptureDecision::Excluded;
        let admitted = if live {
            self.admits(chat, told, title)
        } else {
            let mut kinds = kinds.iter();
            kinds.any(|kind| self.admits(chat, Some(*kind), title))
        };
        Ok(admitted
            && !kinds.into_iter().any(excluded)
            && !self.skip(chat, Some(slot.top).filter(|top| *top != 0)))
    }

    /// The account sent a message. A draft with its text is no longer unsent.
    /// A message that the rules keep out of the archive takes none, or its text
    /// would be in neither place.
    pub(crate) async fn draft_sent(
        &mut self,
        m: &t::Message,
        peers: &Peers<'_>,
        at: NaiveDateTime,
    ) -> Result<()> {
        let (chat, id) = (marked(&m.peer_id), i64::from(m.id));
        let mut fields = Sent::of(m).fields(chat, self.owner);
        for field in &fields {
            if !self.follows_draft(*field, true, peers).await? {
                return Ok(());
            }
        }
        self.unreconciled.join_fields(chat, id, &mut fields);
        let sent = Outgoing {
            chat,
            fields,
            // Telegram can send a message again while it waits for one draft.
            bound: self.unreconciled.bound(chat, id),
            text: driver::plain(m),
            id,
            date: wire::date(m.date),
            at,
        };
        self.take_draft(&sent).await
    }

    async fn take_draft(&mut self, sent: &Outgoing) -> Result<()> {
        match self.drop_sent_draft(sent).await? {
            Taken::Nothing => self.unreconciled.settle(sent),
            Taken::Waits(slot) => self.unreconciled.wait(sent, slot),
            Taken::Draft(slot) => {
                self.unreconciled.settle(sent);
                // Only this field changed. A draft on its way for another one is news.
                self.drafts.touch([slot]);
                self.tell_draft(slot.chat, true);
            }
        }
        Ok(())
    }

    /// Try the waiting messages again. One whose draft still has no known state
    /// goes on waiting, and so does everything after a failure.
    async fn take_waiting(&mut self) -> Result<()> {
        let mut waiting = std::mem::take(&mut self.unreconciled.waiting).into_iter();
        while let Some(sent) = waiting.next() {
            if let Err(error) = self.take_draft(&sent).await {
                self.unreconciled.waiting.push_back(sent);
                self.unreconciled.waiting.extend(waiting);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Compare the archive with all drafts that Telegram has now. A draft that
    /// is gone was sent or removed while nobody listened.
    pub(crate) async fn apply_drafts(&mut self, list: &Drafts, at: NaiveDateTime) -> Result<()> {
        let peers = Peers::new(&list.users, &list.chats);
        let mut listed = HashSet::new();
        let mut emptied = HashMap::new();
        for update in &list.drafts {
            let slot = Slot::of(update);
            if let e::DraftMessage::Empty(m) = &update.draft {
                emptied.insert(slot, m.date.map(wire::date));
                continue;
            }
            listed.insert(slot);
            if locked(&self.drafts.changed).contains(&slot) {
                continue;
            }
            let kept = self.apply_draft(slot, &update.draft, &peers, at).await;
            self.draft_refused(kept.map(|_| ()))?;
        }
        // The list has every draft of the account, also those of topics and of
        // the chats inside Saved Messages. One that it lacks is gone, and so is
        // one that it lists as empty, mostly with the date of that.
        let stored = self.stored_drafts().await?;
        // The owner discarded the others, or they expired.
        let held: HashSet<_> = stored.iter().map(|(slot, _)| *slot).collect();
        self.unreconciled.slots.retain(|slot| held.contains(slot));
        for (slot, known) in stored {
            if listed.contains(&slot) || locked(&self.drafts.changed).contains(&slot) {
                continue;
            }
            let date = emptied.get(&slot).copied().flatten();
            // Only an earlier date says more about a draft with a known end.
            let news = known.is_none_or(|known| date.is_some_and(|date| date < known));
            let cleared = self.draft_missing(slot, (date, news), &peers, at).await;
            self.draft_refused(cleared)?;
        }
        let taken = self.take_waiting().await;
        self.draft_refused(taken)
    }

    /// Telegram's list has no text for this draft, and maybe says since when.
    /// Without `news` the archive knows all of that.
    async fn draft_missing(
        &mut self,
        slot: Slot,
        (date, news): (Option<NaiveDateTime>, bool),
        peers: &Peers<'_>,
        at: NaiveDateTime,
    ) -> Result<()> {
        if !self.follows_draft(slot, false, peers).await? {
            return Ok(());
        }
        let outcome = if news {
            let kept = self.draft_retention();
            self.clear_draft(slot, date, kept, at).await?
        } else {
            DraftOutcome::Current
        };
        self.draft_told(slot, outcome);
        Ok(())
    }

    fn draft_refused(&mut self, result: Result<()>) -> Result<()> {
        self.unless_refused(result, "draft", 0)
    }

    /// The requests and the deletions beside the updates. With LISTEN_DRAFTS off
    /// there are none: Telegram is not asked, and what is stored stays.
    pub(crate) fn draft_work<'b>(
        &self,
        reader: Backup<'b>,
    ) -> Option<impl Future<Output = ()> + use<'b>> {
        if !self.config.base.listener.listen_drafts {
            return None;
        }
        let (requests, sweeper) = (self.drafts.requests(reader), self.draft_sweeper());
        Some(async move {
            tokio::join!(requests, sweeper.run());
        })
    }

    pub(crate) fn draft_sweeper(&self) -> Sweeper {
        Sweeper {
            db: self.db.clone(),
            account: self.account_id(),
            retention: self.draft_retention(),
            outlet: self.outlet.clone(),
        }
    }

    pub(crate) fn draft_retention(&self) -> TimeDelta {
        TimeDelta::days(self.config.base.listener.draft_retention_days)
    }

    fn tell_draft(&self, chat: i64, changed: bool) {
        if changed {
            self.emit(NotificationType::DraftUpdate, chat, json!({}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> NaiveDateTime {
        wire::date(1_700_000_000) + TimeDelta::seconds(second)
    }
    fn newest(text: &str, second: i64) -> Newest {
        Newest {
            text: text.into(),
            at: at(second),
        }
    }

    #[test]
    fn a_large_loss_keeps_the_previous_text() {
        let long = "x".repeat(400);
        let old = newest("old", 0);
        for (previous, incoming, frozen) in [
            // A quarter of 20 characters, and one character less.
            (&long[..20], &long[..15], true),
            (&long[..20], &long[..16], false),
            // Short texts are not worth it.
            (&long[..19], "", false),
            // 80 of 400 characters are a fifth.
            (&long[..], &long[..320], true),
            (&long[..], &long[..321], false),
            (&long[..], " ", true),
        ] {
            let reason = freeze(Some(previous), Some(&old), incoming, at(1));
            assert_eq!(
                reason == Some(Reason::BeforeShrink),
                frozen,
                "{} -> {}",
                previous.len(),
                incoming.len()
            );
        }
        // The newest version has that text already.
        let same = newest(&long, 0);
        assert_eq!(freeze(Some(&long), Some(&same), "x", at(1)), None);
    }

    #[test]
    fn growth_and_time_keep_the_incoming_text() {
        let old = newest("short", 0);
        let grown = |n: usize| "é".repeat(n);
        let keep = |incoming: &str, second| freeze(Some("short"), Some(&old), incoming, at(second));
        assert_eq!(keep(&grown(255), 1), Some(Reason::Growth));
        assert_eq!(keep(&grown(254), 1), None);
        assert_eq!(keep("short one", 59), None);
        assert_eq!(keep("short one", 60), Some(Reason::Checkpoint));
        assert_eq!(keep(" short ", 600), None);
        assert_eq!(keep("  ", 600), None);
        assert_eq!(freeze(None, None, "a", at(0)), Some(Reason::Initial));
        // The versions have expired, the draft has not.
        let none = freeze(Some("short"), None, "short", at(0));
        assert_eq!(none, Some(Reason::Checkpoint));
    }

    #[test]
    fn the_longest_and_the_newest_versions_stay() {
        let versions: Vec<_> = (1..=23)
            .map(|id| (id, if id == 2 { 900 } else { id }))
            .collect();
        assert_eq!(surplus(&versions), [1, 3, 4]);
        assert!(surplus(&versions[..20]).is_empty());
        // The newest one of two equal peaks.
        let mut twice = versions[..21].to_vec();
        twice[0].1 = 900;
        assert_eq!(surplus(&twice), [1]);
    }

    #[test]
    fn a_message_names_its_field() {
        const OWNER: i64 = 100;
        for (topic, reply, peer, expected) in [
            (None, None, None, vec![(0, 0)]),
            // The general topic is the main field.
            (Some(1), None, None, vec![(0, 0)]),
            (Some(5), Some(5), None, vec![(5, 0)]),
            (None, Some(5), None, vec![(5, 0), (0, 0)]),
            (None, None, Some(21), vec![(0, 21)]),
            (None, None, Some(OWNER), vec![(0, OWNER), (0, 0)]),
        ] {
            let sent = Sent { topic, reply, peer };
            let fields = sent.fields(7, OWNER);
            let found: Vec<_> = fields.iter().map(|slot| (slot.top, slot.peer)).collect();
            assert_eq!(found, expected, "{topic:?} {reply:?} {peer:?}");
            assert!(fields.iter().all(|slot| slot.chat == 7));
        }
    }

    #[test]
    fn a_sent_text_is_recognized() {
        let long = "One sentence that is part of a very long text. ".repeat(110);
        let draft = "See you at the station tomorow at nine";
        for (draft, sent, found) in [
            (" hello ", "hello", true),
            ("hello", "hallo", false),
            (draft, "See you at the station tomorrow at nine", true),
            (draft, "see you at  the station tomorow at nine!", true),
            // Two corrections far from each other.
            (draft, "Sea you at the station tomorow at ten", true),
            (&long, &long[..4096], true),
            (&long, &long[..300], false),
            (&long, "ok", false),
            (draft, "See you at the", false),
            (draft, "The parcel has arrived, thank you so much", false),
            ("", "", false),
            ("text", "", false),
        ] {
            assert_eq!(was_sent(draft, sent), found, "{} {sent}", draft.len());
        }
    }
}
