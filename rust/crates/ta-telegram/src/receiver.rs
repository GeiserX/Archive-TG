// Parts of this file come from `updates_receiver.rs` of grammers-mtsender 0.12.0:
//
// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
//
// Changed here: the rules below, and the log.
//! The update loop over the library's message boxes, with the rules of 9.x:
//!
//! - A channel's difference starts at the position we stored. The position in
//!   updateChannelTooLong is the newest one, so a start there skips every
//!   message in between.
//! - An idle channel is asked again after 15 minutes without an update. The
//!   `timeout` of an answer is meant for a channel that a person has open.
//! - Other live updates pass between two channel differences.
//! - The edits and deletions in a channel's difference go out with its new
//!   messages. The library moves the position first and then drops them as old.
//! - The account's difference can bring a newer message of a channel that has no
//!   position yet, while an earlier one still waits behind it. The channel then
//!   starts at the newer one, and each earlier update still goes out once.
//! - An error answer ends only the difference that it belongs to. Its position
//!   stays, and the next gap or deadline asks again.
use crate::{
    Wire,
    messages::origin,
    tl::{
        self, Deserializable, RemoteCall,
        enums::{
            Chat, Update, Updates, User,
            updates::{ChannelDifference, Difference},
        },
        functions::updates::{GetChannelDifference, GetDifference, GetState},
        types,
    },
};
use grammers_client::{
    InvocationError,
    sender::{RpcError, UpdatesConfiguration},
};
use grammers_session::{
    storages::ErasedSession,
    types::{ChannelState, PeerId, PeerInfo, UpdateState, UpdatesState},
    updates::{MessageBoxes, PrematureEndReason, State, UpdateAndPeers, UpdatesLike},
};
use std::{
    collections::{BTreeMap, VecDeque},
    mem,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep_until, timeout, timeout_at},
};

type Failure = Box<dyn std::error::Error + Send + Sync>;

// See https://core.telegram.org/method/updates.getChannelDifference.
const BOT_CHANNEL_DIFF_LIMIT: i32 = 100000;
const USER_CHANNEL_DIFF_LIMIT: i32 = 100;

/// Live envelopes handed out in a row before the next channel difference, so
/// that a busy account cannot hold the differences back for good.
const LIVE_RUN: u32 = 100;
/// Envelopes put aside for channels that wait for their difference. At this
/// limit the queue is left alone, where the capture counts its bytes.
const HELD: usize = 1024;
/// How often a server error repeats the account's difference, as in 9.x.
const TRIES: u32 = 5;
/// The pause after a server error, as in 9.x.
const PACE: Duration = Duration::from_secs(2);
const CLOSED: InvocationError = InvocationError::Dropped("updates channel was closed");
/// The library's time without updates before it asks again.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// The time for one answer. Telegram can accept a request and never answer it,
/// and no update of any chat is handled while a request is on its way.
const ANSWER: Duration = Duration::from_secs(30);
/// The name of the server error that stands for a missing answer.
const NO_ANSWER: &str = "NO_ANSWER";
/// Channel requests that fail on the server share one warning in this time.
const WARN_EVERY: Duration = Duration::from_secs(60);

/// This long without an update means that none waits behind an answer any more.
const QUEUE_READ: Duration = Duration::from_secs(1);

/// A channel that got its first position from the account's difference. The
/// updates that came before that answer can still wait to be read.
struct Start {
    /// The position before the first update that the answer held.
    pts: i32,
    /// The newest earlier update that went out.
    earlier: i32,
    /// An earlier update can still come, so no position is saved yet.
    open: bool,
}

/// The end of the last flood wait of one kind of request. As in 9.x, no such
/// request goes out before it, except in the last 3 seconds.
#[derive(Default)]
struct Flood(Option<Instant>);

impl Flood {
    fn note(&mut self, error: &RpcError) {
        if let ("FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT", Some(seconds)) =
            (error.name.as_str(), error.value)
        {
            self.0 = Instant::now().checked_add(Duration::from_secs(seconds.into()));
        }
    }

    fn waits(&self) -> bool {
        self.0
            .is_some_and(|end| end > Instant::now() + Duration::from_secs(3))
    }
}

/// An error about the login ends the listener. Its class in 9.x comes from the
/// code 401 or 406.
fn login(error: &RpcError) -> bool {
    matches!(error.code, 401 | 406) || error.name.starts_with("AUTH_KEY_")
}

fn server(error: &RpcError) -> bool {
    matches!(error.code.abs(), 500..=599)
}

/// Whether the caller has anything to do. New chats alone count, because it
/// keeps the access hash that a later request for such a channel needs.
fn holds(batch: &UpdateAndPeers) -> bool {
    !(batch.0.is_empty() && batch.1.is_empty() && batch.2.is_empty())
}

fn log_failed(whose: &str, error: RpcError) {
    let reason = if error.name == NO_ANSWER {
        format!("no answer in {} seconds", ANSWER.as_secs())
    } else {
        crate::Error::from(InvocationError::Rpc(error)).describe()
    };
    ta_say::say!(
        Warn,
        "listener",
        "Could not get the missed updates of {whose}: {reason}; asking again after its next update, or in 15 minutes"
    );
}

pub(crate) struct UpdatesReceiver {
    wire: Box<dyn Wire + Send>,
    session: Arc<ErasedSession>,
    boxes: MessageBoxes,
    updates: mpsc::Receiver<UpdatesLike>,
    /// Live updates of channels that wait for their difference. They run
    /// through the normal check of positions after it.
    held: VecDeque<(i64, UpdatesLike)>,
    starts: BTreeMap<i64, Start>,
    /// The channel whose difference ended last.
    ended: Option<i64>,
    live: u32,
    account_flood: Flood,
    channel_flood: Flood,
    /// Server errors in a row for the account's difference, and when it may
    /// go out again. Both outlive a dropped `next`, also one that was dropped
    /// with a request on its way: each request after an error renews the pause.
    failures: u32,
    account_pause: Option<Instant>,
    /// The same for the next channel difference.
    channel_pause: Option<Instant>,
    warned: Option<Instant>,
    should_get_state: bool,
}

/// The channel whose position this update moves.
pub(crate) fn channel(update: &Update) -> Option<i64> {
    let message = match update {
        Update::NewChannelMessage(u) => &u.message,
        Update::EditChannelMessage(u) => &u.message,
        Update::ReadChannelInbox(u) => return Some(u.channel_id),
        Update::DeleteChannelMessages(u) => return Some(u.channel_id),
        Update::PinnedChannelMessages(u) => return Some(u.channel_id),
        Update::ChannelWebPage(u) => return Some(u.channel_id),
        _ => return None,
    };
    match origin(message) {
        Some(tl::enums::Peer::Channel(c)) => Some(c.channel_id),
        _ => None,
    }
}

/// The position after a channel's update, and the number of its events. None
/// for an update that a later position makes useless.
fn place(update: &Update) -> Option<(i32, i32)> {
    match update {
        Update::NewChannelMessage(u) => Some((u.pts, u.pts_count)),
        Update::EditChannelMessage(u) => Some((u.pts, u.pts_count)),
        Update::DeleteChannelMessages(u) => Some((u.pts, u.pts_count)),
        Update::PinnedChannelMessages(u) => Some((u.pts, u.pts_count)),
        Update::ChannelWebPage(u) => Some((u.pts, u.pts_count)),
        _ => None,
    }
}

/// The edits and deletions of this channel after `from`, in their order.
fn take_changes(updates: &mut Vec<Update>, id: i64, from: i32) -> Vec<Update> {
    let change = |update: &mut Update| {
        matches!(
            update,
            Update::EditChannelMessage(_) | Update::DeleteChannelMessages(_)
        ) && channel(update) == Some(id)
    };
    let mut changes: Vec<_> = updates.extract_if(.., change).collect();
    // The position covers an older one, which Telegram also pushed.
    changes.retain(|update| place(update).is_some_and(|(pts, _)| pts > from));
    changes.sort_by_key(place);
    changes
}

/// An update older than every position.
fn probe(channel_id: i64) -> Update {
    Update::ReadChannelInbox(types::UpdateReadChannelInbox {
        folder_id: None,
        channel_id,
        max_id: 0,
        still_unread_count: 0,
        pts: i32::MIN,
    })
}

/// An envelope without a sequence number or a date of its own.
fn envelope(updates: Vec<Update>, users: Vec<User>, chats: Vec<Chat>) -> UpdatesLike {
    UpdatesLike::Updates(Updates::Updates(types::Updates {
        updates,
        users,
        chats,
        date: 0,
        seq: 0,
    }))
}

impl UpdatesReceiver {
    pub(crate) async fn create(
        wire: impl Wire + Send + 'static,
        session: Arc<ErasedSession>,
        updates: mpsc::Receiver<UpdatesLike>,
        configuration: UpdatesConfiguration,
    ) -> Result<Self, Failure> {
        let boxes = if configuration.catch_up {
            MessageBoxes::load(session.updates_state().await?)
        } else {
            MessageBoxes::new()
        };
        // Don't ask for a state when we are not logged in.
        let should_get_state =
            boxes.is_empty() && session.peer(PeerId::self_user()).await?.is_some();
        Ok(Self {
            wire: Box::new(wire),
            session,
            boxes,
            updates,
            held: VecDeque::new(),
            starts: BTreeMap::new(),
            ended: None,
            live: 0,
            account_flood: Flood::default(),
            channel_flood: Flood::default(),
            failures: 0,
            account_pause: None,
            channel_pause: None,
            warned: None,
            should_get_state,
        })
    }

    /// The next batch. The boxes never move past the batch it returns, so a
    /// position saved after that batch covers no update still to come.
    pub(crate) async fn next(&mut self) -> Result<UpdateAndPeers, InvocationError> {
        if mem::take(&mut self.should_get_state)
            // On an error the boxes correct their state as updates arrive.
            && let Ok(tl::enums::updates::State::State(state)) = self.invoke(&GetState {}).await
        {
            self.session
                .set_update_state(UpdateState::All(UpdatesState {
                    pts: state.pts,
                    qts: state.qts,
                    date: state.date,
                    seq: state.seq,
                    channels: Vec::new(),
                }))
                .await
                .map_err(InvocationError::Session)?;
            self.boxes.set_state(state);
        }
        loop {
            if let Some(id) = self.ended {
                let Some(i) = self.held.iter().position(|(held, _)| *held == id) else {
                    self.ended = None;
                    continue;
                };
                let (_, updates) = self.held.remove(i).expect("a position in the queue");
                // The difference covered most of these. An empty batch would
                // only make the caller write its state once more.
                if let Ok(batch) = self.boxes.process_updates(updates)
                    && holds(&batch)
                {
                    return Ok(batch);
                }
                continue;
            }
            // First, as it might trigger differences.
            let now = std::time::Instant::now();
            let mut deadline = self.boxes.check_deadlines();
            if deadline >= now + IDLE {
                self.renew_gaps();
                deadline = self.boxes.check_deadlines();
            }
            if let Some(request) = self.boxes.get_difference() {
                if let Some(batch) = self.difference(request).await? {
                    return Ok(batch);
                }
                continue;
            }
            if let Some(request) = self.boxes.get_channel_difference() {
                // Take live updates only here, with no request on its way. The
                // answer to a later request then covers all that came before.
                // They also fill the pause after a server error.
                let pause = self.channel_pause.filter(|end| *end > Instant::now());
                let room = self.held.len() < HELD;
                let updates = match pause {
                    Some(end) if room => match timeout_at(end, self.updates.recv()).await {
                        Ok(None) => return Err(CLOSED),
                        Ok(updates) => updates,
                        Err(_) => None,
                    },
                    Some(end) => {
                        sleep_until(end).await;
                        None
                    }
                    None if room && self.live < LIVE_RUN => self.updates.try_recv().ok(),
                    None => None,
                };
                if let Some(updates) = updates {
                    self.live += 1;
                    if let Some(batch) = self.process(updates)
                        && holds(&batch)
                    {
                        return Ok(batch);
                    }
                    continue;
                }
                self.live = 0;
                if let Some(batch) = self.channel_difference(request).await? {
                    return Ok(batch);
                }
                continue;
            }
            // Nothing waits any more, so whatever is still held may go.
            if let Some((id, _)) = self.held.front() {
                self.ended = Some(*id);
                continue;
            }
            let open = self.starts.values().any(|start| start.open);
            let mut end = Instant::from(deadline);
            if open {
                end = end.min(Instant::now() + QUEUE_READ);
            }
            match timeout_at(end, self.updates.recv()).await {
                Ok(Some(updates)) => {
                    if let Some(batch) = self.process(updates) {
                        return Ok(batch);
                    }
                }
                Ok(None) => return Err(CLOSED),
                Err(_) if open => {
                    self.starts
                        .values_mut()
                        .for_each(|start| start.open = false);
                    // An empty batch makes the caller save these positions.
                    return Ok(UpdateAndPeers::default());
                }
                Err(_) => {}
            }
        }
    }

    /// Save the state in the session. This does not happen on drop.
    pub(crate) async fn sync_update_state(&self) -> Result<(), Failure> {
        if self.boxes.is_empty() {
            return Ok(());
        }
        let mut state = self.boxes.session_state();
        // A saved position would cover the updates that can still come.
        let open = |id: &i64| self.starts.get(id).is_some_and(|start| start.open);
        state.channels.retain(|channel| !open(&channel.id));
        self.session.set_update_state(UpdateState::All(state)).await
    }

    /// A request without an answer in time fails like one that the server
    /// could not handle. The connection stays.
    async fn invoke<R: RemoteCall>(&self, request: &R) -> Result<R::Return, InvocationError> {
        let dc = self
            .session
            .home_dc_id()
            .map_err(InvocationError::Session)?;
        let answer = timeout(ANSWER, self.wire.send(dc, request.to_bytes())).await;
        let body = answer.unwrap_or_else(|_| {
            let missing = types::RpcError {
                error_code: -503,
                error_message: NO_ANSWER.into(),
            };
            Err(InvocationError::Rpc(missing.into()))
        })?;
        Ok(R::Return::from_bytes(&body)?)
    }

    /// When a deadline passes and no gap is due, the library sets the next one
    /// 15 minutes later and forgets the half second of every open gap. An old
    /// update of the same chat changes nothing else and sets it again. The
    /// updates with a qts are for bots and secret chats, which are not archived.
    fn renew_gaps(&mut self) {
        let state = self.boxes.session_state();
        let mut probes: Vec<_> = state.channels.iter().map(|c| probe(c.id)).collect();
        if state.pts != 0 {
            let old = types::UpdateDeleteMessages {
                messages: Vec::new(),
                pts: i32::MIN,
                pts_count: 0,
            };
            probes.push(old.into());
        }
        let probes = envelope(probes, Vec::new(), Vec::new());
        let _ = self.boxes.process_updates(probes);
    }

    /// Updates that do not pass through the boxes, in the form of a batch.
    fn outside(&self, updates: Vec<Update>) -> impl Iterator<Item = (Update, State)> + use<> {
        let UpdatesState { date, seq, .. } = self.boxes.session_state();
        updates.into_iter().map(move |update| {
            let message_box = None;
            (
                update,
                State {
                    date,
                    seq,
                    message_box,
                },
            )
        })
    }

    fn known(&self) -> Vec<ChannelState> {
        self.boxes.session_state().channels
    }

    /// Which of these channels wait for their difference. The boxes tell it
    /// only by what they do with an update: they hand out any update of such a
    /// channel, and they ignore one below the position of another channel. An
    /// update of an unknown channel would set its position, so leave it out.
    fn waiting(&mut self, ids: &[i64]) -> Vec<i64> {
        let probes = self
            .known()
            .into_iter()
            .filter(|c| ids.contains(&c.id))
            .map(|c| probe(c.id))
            .collect();
        let probes = envelope(probes, Vec::new(), Vec::new());
        self.boxes.process_updates(probes).map_or_else(
            |_| Vec::new(),
            |(answers, ..)| answers.iter().filter_map(|(u, _)| channel(u)).collect(),
        )
    }

    /// Drop the position from each updateChannelTooLong of a channel with a
    /// stored one, and name these channels.
    fn keep_positions(&self, updates: &mut [Update]) -> Vec<i64> {
        let mut named: Vec<_> = updates
            .iter_mut()
            .filter_map(|update| match update {
                Update::ChannelTooLong(u) => Some(u),
                _ => None,
            })
            .collect();
        if named.is_empty() {
            return Vec::new();
        }
        let known = self.known();
        named.retain(|u| known.iter().any(|c| c.id == u.channel_id));
        named
            .into_iter()
            .map(|u| {
                u.pts = None;
                u.channel_id
            })
            .collect()
    }

    /// Process an envelope of the connection.
    fn process(&mut self, updates: UpdatesLike) -> Option<UpdateAndPeers> {
        let mut earlier = UpdateAndPeers::default();
        let updates = match updates {
            UpdatesLike::Updates(Updates::Updates(mut u)) => {
                earlier = self.take_earlier(&mut u.updates, &u.users, &u.chats);
                self.set_aside(&mut u.updates, &u.users, &u.chats);
                UpdatesLike::Updates(u.into())
            }
            UpdatesLike::Updates(Updates::Combined(mut u)) => {
                earlier = self.take_earlier(&mut u.updates, &u.users, &u.chats);
                self.set_aside(&mut u.updates, &u.users, &u.chats);
                UpdatesLike::Updates(u.into())
            }
            // The library reads a short update as this envelope too.
            UpdatesLike::Updates(Updates::UpdateShort(u)) => {
                let mut updates = vec![u.update];
                earlier = self.take_earlier(&mut updates, &[], &[]);
                self.set_aside(&mut updates, &[], &[]);
                UpdatesLike::Updates(Updates::Updates(types::Updates {
                    updates,
                    users: Vec::new(),
                    chats: Vec::new(),
                    date: u.date,
                    seq: 0,
                }))
            }
            other => other,
        };
        let batch = self.boxes.process_updates(updates).ok();
        if earlier.0.is_empty() {
            return batch;
        }
        if let Some((updates, users, chats)) = batch {
            earlier.0.extend(updates);
            earlier.1 = users;
            earlier.2 = chats;
        }
        Some(earlier)
    }

    /// Take the updates that came before the first position of their channel.
    /// The boxes would drop them as old, but none of them went out yet. They
    /// come in order, so one that is not newer than the last is a repeat.
    fn take_earlier(
        &mut self,
        updates: &mut Vec<Update>,
        users: &[User],
        chats: &[Chat],
    ) -> UpdateAndPeers {
        if self.starts.is_empty() {
            return UpdateAndPeers::default();
        }
        updates.sort_by_key(|update| place(update).map(|(pts, count)| pts - count));
        let mut earlier = Vec::new();
        for update in mem::take(updates) {
            let start = channel(&update).and_then(|id| self.starts.get_mut(&id));
            match (start, place(&update)) {
                (Some(start), Some((pts, _))) if pts <= start.pts => {
                    if pts > start.earlier {
                        start.earlier = pts;
                        earlier.push(update);
                    }
                }
                (Some(start), Some(_)) => {
                    // The queue is past the answer.
                    start.open = false;
                    updates.push(update);
                }
                _ => updates.push(update),
            }
        }
        if earlier.is_empty() {
            return UpdateAndPeers::default();
        }
        let earlier = self.outside(earlier).collect();
        (earlier, users.to_vec(), chats.to_vec())
    }

    /// Hold back the updates of channels that wait for their difference. The
    /// library would hand them out now and again with the difference.
    fn set_aside(&mut self, updates: &mut Vec<Update>, users: &[User], chats: &[Chat]) {
        let mut channels = self.keep_positions(updates);
        if self.boxes.get_channel_difference().is_some() {
            let ids: Vec<_> = updates.iter().filter_map(channel).collect();
            if !ids.is_empty() {
                channels.extend(self.waiting(&ids));
            }
        }
        for id in channels {
            let (held, rest): (Vec<_>, _) = mem::take(updates)
                .into_iter()
                .partition(|update| channel(update) == Some(id));
            *updates = rest;
            if !held.is_empty() {
                let held = envelope(held, users.to_vec(), chats.to_vec());
                self.held.push_back((id, held));
            }
        }
    }

    async fn difference(
        &mut self,
        request: GetDifference,
    ) -> Result<Option<UpdateAndPeers>, InvocationError> {
        if let Some(end) = self.account_pause {
            sleep_until(end).await;
            self.account_pause = Some(Instant::now() + PACE);
        }
        if !self.account_flood.waits() {
            let answer = self.invoke(&request).await;
            self.account_pause = None;
            match answer {
                Ok(answer) => {
                    self.failures = 0;
                    return Ok(Some(self.apply_difference(answer)));
                }
                Err(InvocationError::Rpc(e)) if !login(&e) => {
                    // Not the caller's retries: a lost connection uses them
                    // too, and the listener stops after the last one.
                    // A missing answer has held back every chat long enough.
                    if server(&e) && e.name != NO_ANSWER && self.failures < TRIES {
                        self.failures += 1;
                        self.account_pause = Some(Instant::now() + PACE);
                        return Ok(None);
                    }
                    self.account_flood.note(&e);
                    log_failed("the account", e);
                }
                Err(e) => return Err(e),
            }
        }
        // The library has no early end for the account. An empty answer with
        // the state that we have changes no position.
        self.failures = 0;
        let UpdatesState { date, seq, .. } = self.boxes.session_state();
        let empty = types::updates::DifferenceEmpty { date, seq };
        self.boxes.apply_difference(empty.into());
        Ok(None)
    }

    fn apply_difference(&mut self, mut answer: Difference) -> UpdateAndPeers {
        let updates = match &mut answer {
            Difference::Difference(d) => Some(&mut d.other_updates),
            Difference::Slice(d) => Some(&mut d.other_updates),
            Difference::Empty(_) | Difference::TooLong(_) => None,
        };
        if let Some(updates) = updates {
            // The channel's own difference holds these updates. The library
            // already drops them for a channel that waited before.
            let channels = self.keep_positions(updates);
            updates.retain(|u| channel(u).is_none_or(|id| !channels.contains(&id)));
            // A new channel starts at its first update. That one can still wait
            // behind this answer, and the newest position would skip it.
            for update in &mut *updates {
                if let Update::ChannelTooLong(u) = update {
                    u.pts = None;
                }
            }
            self.note_starts(updates);
        }
        self.boxes.apply_difference(answer)
    }

    /// The first update of a channel in this answer gives its first position.
    fn note_starts(&mut self, updates: &[Update]) {
        let known = self.known();
        let mut first = BTreeMap::new();
        for update in updates {
            if let Some((id, (pts, count))) = channel(update).zip(place(update))
                && known.iter().all(|c| c.id != id)
            {
                let start = first.entry(id).or_insert(pts - count);
                *start = (*start).min(pts - count);
            }
        }
        for (id, pts) in first {
            let start = Start {
                pts,
                earlier: 0,
                open: true,
            };
            self.starts.insert(id, start);
        }
    }

    async fn channel_difference(
        &mut self,
        mut request: GetChannelDifference,
    ) -> Result<Option<UpdateAndPeers>, InvocationError> {
        let tl::enums::InputChannel::Channel(input) = &mut request.channel else {
            unreachable!("the library names a channel")
        };
        let id = input.channel_id;
        let peer = self.session.peer(PeerId::channel_unchecked(id)).await;
        let Some(PeerInfo::Channel {
            auth: Some(auth), ..
        }) = peer.map_err(InvocationError::Session)?
        else {
            // Without its hash the channel cannot be asked.
            return Ok(self.end(id, PrematureEndReason::Banned));
        };
        if self.channel_flood.waits() {
            return Ok(self.end(id, PrematureEndReason::TemporaryServerIssues));
        }
        input.access_hash = auth.hash();
        let me = self.session.peer(PeerId::self_user()).await;
        let bot = matches!(
            me.map_err(InvocationError::Session)?,
            Some(PeerInfo::User {
                bot: Some(true),
                ..
            })
        );
        request.limit = if bot {
            BOT_CHANNEL_DIFF_LIMIT
        } else {
            USER_CHANNEL_DIFF_LIMIT
        };
        if let Some(end) = &mut self.channel_pause {
            *end = Instant::now() + PACE;
        }
        let answer = self.invoke(&request).await;
        self.channel_pause = None;
        let mut answer = match answer {
            Ok(answer) => answer,
            // First by name, because Telegram sends it with 400 and with 406.
            // Its held updates still go out: no later answer can bring these
            // messages, and the old position has no use any more.
            Err(e) if e.is("CHANNEL_PRIVATE") || e.is("CHANNEL_INVALID") => {
                return Ok(self.end(id, PrematureEndReason::Banned));
            }
            Err(InvocationError::Rpc(e)) if !login(&e) => {
                let now = Instant::now();
                if !server(&e) {
                    self.channel_flood.note(&e);
                    log_failed("a channel", e);
                } else {
                    self.channel_pause = Some(now + PACE);
                    if self.warned.is_none_or(|last| now - last >= WARN_EVERY) {
                        self.warned = Some(now);
                        log_failed("at least one channel", e);
                    }
                }
                return Ok(self.end(id, PrematureEndReason::TemporaryServerIssues));
            }
            Err(e) => return Err(e),
        };
        let mut changes = Vec::new();
        match &mut answer {
            ChannelDifference::Empty(d) => d.timeout = None,
            ChannelDifference::Difference(d) => {
                d.timeout = None;
                self.keep_positions(&mut d.other_updates);
                changes = take_changes(&mut d.other_updates, id, request.pts);
            }
            // 9.x keeps the value here, but asks the same channel again at once,
            // and that answer brings the 15 minutes back.
            ChannelDifference::TooLong(d) => d.timeout = None,
        }
        let mut batch = self.boxes.apply_channel_difference(answer);
        // After the new messages: a change can be to one of them.
        batch.0.extend(self.outside(changes));
        if self.waiting(&[id]).is_empty() {
            self.ended = Some(id);
        }
        Ok(Some(batch))
    }

    fn end(&mut self, id: i64, reason: PrematureEndReason) -> Option<UpdateAndPeers> {
        self.boxes.end_channel_difference(reason);
        self.ended = Some(id);
        None
    }
}

#[cfg(test)]
mod tests;

/// Answers that a test writes out in full.
#[cfg(test)]
mod answer_tests {
    use super::*;
    use crate::tl::{
        Identifiable, Serializable,
        enums::{Message, Peer},
    };
    use grammers_session::{
        BoxFuture,
        storages::{MemorySession, erase},
        types::{ChannelKind, PeerAuth},
    };
    use std::sync::Mutex;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Asked {
        Account(i32),
        Channel(i64, i32),
    }

    /// None never answers.
    type Script = dyn FnMut(Asked) -> Option<Vec<u8>> + Send;

    #[derive(Clone)]
    struct Server {
        script: Arc<Mutex<Box<Script>>>,
        asked: Arc<Mutex<Vec<(Asked, Instant)>>>,
    }

    impl Wire for Server {
        fn send(&self, _: i32, body: Vec<u8>) -> BoxFuture<'_, Result<Vec<u8>, InvocationError>> {
            let id = u32::from_le_bytes(body[..4].try_into().unwrap());
            let asked = if id == GetDifference::CONSTRUCTOR_ID {
                Asked::Account(GetDifference::from_bytes(&body[4..]).unwrap().pts)
            } else {
                assert_eq!(id, GetChannelDifference::CONSTRUCTOR_ID);
                let request = GetChannelDifference::from_bytes(&body[4..]).unwrap();
                let tl::enums::InputChannel::Channel(channel) = request.channel else {
                    panic!("a channel request names a channel");
                };
                Asked::Channel(channel.channel_id, request.pts)
            };
            self.asked.lock().unwrap().push((asked, Instant::now()));
            let answer = (self.script.lock().unwrap())(asked);
            Box::pin(async move {
                match answer {
                    Some(answer) => Ok(answer),
                    None => std::future::pending().await,
                }
            })
        }
    }

    struct Setup {
        receiver: UpdatesReceiver,
        push: mpsc::Sender<UpdatesLike>,
        asked: Arc<Mutex<Vec<(Asked, Instant)>>>,
    }

    impl Setup {
        /// The account is at 5, and each of these channels at its position.
        async fn new(
            channels: &[(i64, i32)],
            script: impl FnMut(Asked) -> Option<Vec<u8>> + Send + 'static,
        ) -> Self {
            let session = erase(Arc::new(MemorySession::default()));
            for &(id, _) in channels {
                let peer = PeerInfo::Channel {
                    id,
                    auth: Some(PeerAuth::from_hash(id * 100)),
                    kind: Some(ChannelKind::Megagroup),
                };
                session.cache_peer(peer).await.unwrap();
            }
            let channels = channels.iter().map(|&(id, pts)| ChannelState { id, pts });
            let state = UpdatesState {
                pts: 5,
                date: 1,
                channels: channels.collect(),
                ..Default::default()
            };
            session
                .set_update_state(UpdateState::All(state))
                .await
                .unwrap();
            let server = Server {
                script: Arc::new(Mutex::new(Box::new(script))),
                asked: Arc::default(),
            };
            let asked = server.asked.clone();
            let (push, updates) = mpsc::channel(10_000);
            let configuration = UpdatesConfiguration { catch_up: true };
            let receiver = UpdatesReceiver::create(server, session, updates, configuration);
            let receiver = receiver.await.unwrap();
            Self {
                receiver,
                push,
                asked,
            }
        }

        fn push(&self, updates: Vec<Update>) {
            let updates = envelope(updates, vec![], vec![]);
            self.push.try_send(updates).unwrap();
        }

        /// What comes until nothing does for this long.
        async fn drain(&mut self, quiet: Duration) -> Vec<(&'static str, i64, i32)> {
            let mut all = Vec::new();
            while let Ok(batch) = timeout(quiet, self.receiver.next()).await {
                all.extend(batch.unwrap().0.iter().map(|(update, _)| name(update)));
                self.receiver.sync_update_state().await.unwrap();
            }
            all
        }

        async fn saved(&self, id: i64) -> Option<i32> {
            let state = self.receiver.session.updates_state().await.unwrap();
            state.channels.iter().find(|c| c.id == id).map(|c| c.pts)
        }

        fn asked(&self) -> Vec<Asked> {
            self.asked.lock().unwrap().iter().map(|a| a.0).collect()
        }
    }

    /// The kind of the update, its chat (0 for private ones) and its message.
    fn name(update: &Update) -> (&'static str, i64, i32) {
        let id = channel(update).unwrap_or_default();
        match update {
            Update::NewMessage(u) => ("new", 0, u.message.id()),
            Update::NewChannelMessage(u) => ("new", id, u.message.id()),
            Update::EditChannelMessage(u) => ("edit", id, u.message.id()),
            Update::DeleteChannelMessages(u) => ("delete", id, u.messages[0]),
            other => panic!("unexpected update: {other:?}"),
        }
    }

    fn message(chat: i64, id: i32) -> Message {
        let peer_id: Peer = if chat == 0 {
            types::PeerUser { user_id: 9 }.into()
        } else {
            types::PeerChannel { channel_id: chat }.into()
        };
        types::MessageEmpty {
            id,
            peer_id: Some(peer_id),
        }
        .into()
    }

    fn private(pts: i32) -> Update {
        types::UpdateNewMessage {
            message: message(0, pts),
            pts,
            pts_count: 1,
        }
        .into()
    }

    /// The message whose ID is its position.
    fn post(chat: i64, pts: i32) -> Update {
        types::UpdateNewChannelMessage {
            message: message(chat, pts),
            pts,
            pts_count: 1,
        }
        .into()
    }

    fn edit(chat: i64, id: i32, pts: i32) -> Update {
        types::UpdateEditChannelMessage {
            message: message(chat, id),
            pts,
            pts_count: 1,
        }
        .into()
    }

    fn deletion(channel_id: i64, id: i32, pts: i32) -> Update {
        types::UpdateDeleteChannelMessages {
            channel_id,
            messages: vec![id],
            pts,
            pts_count: 1,
        }
        .into()
    }

    fn account(pts: i32, other_updates: Vec<Update>) -> Option<Vec<u8>> {
        let state = types::updates::State {
            pts,
            qts: 0,
            date: 1,
            seq: 0,
            unread_count: 0,
        };
        let answer = types::updates::Difference {
            new_messages: vec![],
            new_encrypted_messages: vec![],
            other_updates,
            chats: vec![],
            users: vec![],
            state: state.into(),
        };
        Some(Difference::from(answer).to_bytes())
    }

    fn nothing_new(pts: i32) -> Option<Vec<u8>> {
        let empty = types::updates::ChannelDifferenceEmpty {
            r#final: true,
            pts,
            timeout: None,
        };
        Some(ChannelDifference::from(empty).to_bytes())
    }

    const QUIET: Duration = Duration::from_secs(3);

    /// The answer names a new channel with its newest message. The one before
    /// it still waits: read before the answer, behind it, or behind a crowd.
    #[tokio::test(start_paused = true)]
    async fn an_earlier_message_of_a_new_channel_outlives_a_newer_one_in_the_answer() {
        for run in 0..20 {
            for crowd in [0, 4000] {
                for (pushed, newest) in [(vec![71, 72], 72), (vec![70, 71, 72, 73], 72)] {
                    let mut setup = Setup::new(&[], move |asked| {
                        assert_eq!(asked, Asked::Account(5));
                        let notice = types::UpdateChannelTooLong {
                            channel_id: 3,
                            pts: Some(newest),
                        };
                        account(5, vec![notice.into(), post(3, newest)])
                    })
                    .await;
                    for pts in 6..6 + crowd {
                        setup.push(vec![private(pts)]);
                    }
                    for &pts in &pushed {
                        setup.push(vec![post(3, pts)]);
                    }
                    let mut got = setup.drain(QUIET).await;
                    got.retain(|update| update.1 == 3);
                    got.sort();
                    let all: Vec<_> = pushed.iter().map(|&pts| ("new", 3, pts)).collect();
                    assert_eq!(got, all, "run {run}, {crowd} updates in front");
                    assert_eq!(setup.asked(), [Asked::Account(5)]);
                    assert_eq!(setup.saved(3).await, pushed.last().copied());
                }
            }
        }
    }

    /// While an earlier message can still come, no saved position covers it. A
    /// repeat of it, or of the newer one, does not go out again.
    #[tokio::test(start_paused = true)]
    async fn no_position_is_saved_before_the_earlier_message_came() {
        let mut setup = Setup::new(&[], |_| account(5, vec![post(3, 72)])).await;
        let first = setup.receiver.next().await.unwrap();
        assert_eq!(name(&first.0[0].0), ("new", 3, 72));
        setup.receiver.sync_update_state().await.unwrap();
        assert_eq!(setup.saved(3).await, None);
        // Another envelope passes in front of it.
        setup.push(vec![private(6)]);
        let second = setup.receiver.next().await.unwrap();
        assert_eq!(name(&second.0[0].0), ("new", 0, 6));
        setup.receiver.sync_update_state().await.unwrap();
        assert_eq!(setup.saved(3).await, None);
        for pts in [71, 71, 72] {
            setup.push(vec![post(3, pts)]);
        }
        assert_eq!(setup.drain(QUIET).await, [("new", 3, 71)]);
        assert_eq!(setup.saved(3).await, Some(72));
        // A channel without any earlier message is saved once it is quiet.
        let mut setup = Setup::new(&[], |_| account(5, vec![post(3, 72)])).await;
        assert_eq!(setup.drain(QUIET).await, [("new", 3, 72)]);
        assert_eq!(setup.saved(3).await, Some(72));
    }

    /// The connection was away while message 1 changed, message 2 went and
    /// message 13 came. Telegram pushes some of it again.
    #[tokio::test(start_paused = true)]
    async fn a_channel_difference_brings_its_edits_and_deletions_once() {
        for last in [true, false] {
            let mut setup = Setup::new(&[(1, 10)], move |asked| match asked {
                Asked::Account(_) => account(5, vec![]),
                Asked::Channel(1, 10) => {
                    let answer = types::updates::ChannelDifference {
                        r#final: last,
                        pts: 13,
                        timeout: None,
                        new_messages: vec![message(1, 13)],
                        other_updates: vec![deletion(1, 2, 12), edit(1, 1, 11), edit(1, 9, 10)],
                        chats: vec![],
                        users: vec![],
                    };
                    Some(ChannelDifference::from(answer).to_bytes())
                }
                Asked::Channel(..) => nothing_new(13),
            })
            .await;
            // One waits before the request, and the rest comes after it.
            setup.push(vec![edit(1, 1, 11)]);
            let expected = [("new", 1, 13), ("edit", 1, 1), ("delete", 1, 2)];
            assert_eq!(setup.drain(QUIET).await, expected, "{last}");
            setup.push(vec![edit(1, 1, 11), deletion(1, 2, 12)]);
            setup.push(vec![post(1, 13), edit(1, 1, 14)]);
            assert_eq!(setup.drain(QUIET).await, [("edit", 1, 1)], "{last}");
            assert_eq!(setup.saved(1).await, Some(14));
        }
    }

    /// Telegram takes the request of channel 1 and never answers it.
    #[tokio::test(start_paused = true)]
    async fn a_channel_without_an_answer_holds_back_no_other_chat_for_long() {
        let mut answers = 0;
        let mut setup = Setup::new(&[(1, 10), (2, 20)], move |asked| match asked {
            Asked::Account(pts) => account(pts, vec![]),
            Asked::Channel(1, _) => {
                answers += 1;
                (answers > 1).then(|| nothing_new(11))?
            }
            Asked::Channel(_, pts) => nothing_new(pts),
        })
        .await;
        let log = ta_say::capture();
        // The news comes while the request is on its way.
        let push = setup.push.clone();
        tokio::spawn(async move {
            tokio::time::sleep(QUIET).await;
            let news = envelope(vec![private(6), post(2, 21)], vec![], vec![]);
            push.try_send(news).unwrap();
        });
        let got = setup.drain(ANSWER + QUIET).await;
        assert_eq!(got, [("new", 0, 6), ("new", 2, 21)]);
        assert_eq!(
            log.take(),
            [
                "WARNING - telegram_archive.listener - Could not get the missed updates of at least one channel: no answer in 30 seconds; asking again after its next update, or in 15 minutes"
            ]
        );
        // The position stays, so the next gap of the channel asks from there.
        assert_eq!(setup.saved(1).await, Some(10));
        setup.push(vec![post(1, 12)]);
        setup.drain(QUIET).await;
        let of_channel = |asked: &Asked| matches!(asked, Asked::Channel(1, _));
        let asked: Vec<_> = setup.asked().into_iter().filter(of_channel).collect();
        assert_eq!(asked, [Asked::Channel(1, 10); 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_without_an_answer_holds_back_no_channel_for_long() {
        let mut setup = Setup::new(&[(2, 20)], |asked| match asked {
            Asked::Account(_) => None,
            Asked::Channel(_, pts) => nothing_new(pts),
        })
        .await;
        setup.push(vec![post(2, 21)]);
        let started = Instant::now();
        let got = loop {
            let batch = setup.receiver.next().await.unwrap();
            if let Some((update, _)) = batch.0.first() {
                break name(update);
            }
        };
        assert_eq!(got, ("new", 2, 21));
        assert!(
            started.elapsed() < ANSWER + QUIET,
            "{:?}",
            started.elapsed()
        );
        assert_eq!(setup.asked(), [Asked::Account(5), Asked::Channel(2, 20)]);
    }
}
