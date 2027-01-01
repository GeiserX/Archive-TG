// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts and their versions. They stay out of `messages`, so no search,
//! export, statistic or share link can show them.
use super::*;
use crate::drafts::{
    DraftOutcome, JUST_SENT, Newest, Outgoing, Reason, Sent, Slot, Taken, Text, Unreconciled,
    freeze, surplus, was_sent,
};
use chrono::TimeDelta;
use std::{ops::RangeInclusive, slice};
use ta_config::ChatKind;

/// A draft can lose its text before its message arrives.
const SENT_AFTER: TimeDelta = TimeDelta::seconds(60);
/// Telegram's clock and ours can differ.
const SKEW: TimeDelta = TimeDelta::seconds(60);
/// What a message took is remembered for this much longer than the message can
/// take a draft, so a clock that is set back a little opens no gap.
const REMEMBERED: TimeDelta = TimeDelta::seconds(60);

/// The metadata key of a date in UTC. The sweep forgot which messages before it
/// took a draft, so none of them takes one, however long the retention is now.
const FORGOTTEN: &str = "listener_drafts_forgotten_before";
const FORGOTTEN_AS: &str = "%F %T%.f";
/// Later than every message. SQLite compares dates as text, so four digits.
const NEVER: Time = chrono::NaiveDate::from_ymd_opt(9999, 12, 31)
    .unwrap()
    .and_time(chrono::NaiveTime::MIN);

/// The dates of a message that this draft can have become. Telegram dates both,
/// so a message with an earlier date is another one. `cleared_at` is the moment
/// at which Telegram says it emptied the draft. The message came then or just
/// before, and a later one is another message too. Without that moment, only the
/// time at which the message arrives limits this. A draft without any date has
/// only our own clock.
fn sent_between(
    draft_date: Option<Time>,
    cleared_at: Option<Time>,
    updated_at: Time,
) -> RangeInclusive<Time> {
    match (draft_date, cleared_at) {
        (saved, Some(emptied)) => {
            let just_before = emptied - JUST_SENT;
            saved.map_or(just_before, |saved| saved.max(just_before))..=emptied
        }
        (Some(saved), None) => saved..=NEVER,
        (None, None) => updated_at - SKEW..=NEVER,
    }
}

struct Held {
    status: String,
    latest_text: String,
    entities_json: Option<String>,
    reply_to_json: Option<String>,
    no_webpage: bool,
    invert_media: bool,
    /// When Telegram saved the draft. It stays when the draft is emptied.
    draft_date: Option<Time>,
    /// When Telegram says it emptied the draft. None if it gave no date: then
    /// `updated_at` is when the listener heard of it.
    cleared_at: Option<Time>,
    updated_at: Time,
}

impl Held {
    fn active(&self) -> bool {
        self.status == "active"
    }
    fn sent_between(&self) -> RangeInclusive<Time> {
        sent_between(self.draft_date, self.cleared_at, self.updated_at)
    }
    /// An update that Telegram sent before the stored one.
    fn newer_than(&self, date: Time) -> bool {
        let held = self.draft_date.max(self.cleared_at);
        held.is_some_and(|held| date < held)
    }
}

struct Version<'a> {
    text: &'a str,
    entities: Option<&'a str>,
    reply_to: Option<&'a str>,
    reason: Reason,
}

impl Tx {
    async fn draft(&mut self, a: i32, s: Slot) -> Result<Option<Held>> {
        type Row = (
            String,
            String,
            Option<String>,
            Option<String>,
            i32,
            i32,
            Option<Time>,
            Option<Time>,
            Time,
        );
        let row: Option<Row> = rows!(
            self,
            fetch_optional,
            "SELECT status,latest_text,entities_json,reply_to_json,no_webpage,invert_media,draft_date,
                cleared_at,updated_at FROM drafts
             WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            a,
            s.chat,
            s.top,
            s.peer
        );
        Ok(row.map(|row| Held {
            status: row.0,
            latest_text: row.1,
            entities_json: row.2,
            reply_to_json: row.3,
            no_webpage: row.4 != 0,
            invert_media: row.5 != 0,
            draft_date: row.6,
            cleared_at: row.7,
            updated_at: row.8,
        }))
    }

    /// The date under `FORGOTTEN`. One that cannot be read lets no message take a
    /// draft, because a lost draft is better than a deleted one.
    async fn forgotten_before(&mut self, a: i32) -> Result<Option<Time>> {
        let row: Option<(Option<String>,)> = rows!(
            self,
            fetch_optional,
            "SELECT value FROM metadata WHERE key=$1",
            key(FORGOTTEN, a)
        );
        let read = |at: String| Time::parse_from_str(&at, FORGOTTEN_AS).ok();
        Ok(row.map(|(at,)| at.and_then(read).unwrap_or(NEVER)))
    }

    async fn newest_draft_version(&mut self, a: i32, s: Slot) -> Result<Option<Newest>> {
        let row: Option<(String, Time)> = rows!(
            self,
            fetch_optional,
            "SELECT text,captured_at FROM draft_versions
             WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4
             ORDER BY captured_at DESC,id DESC LIMIT 1",
            a,
            s.chat,
            s.top,
            s.peer
        );
        Ok(row.map(|(text, at)| Newest { text, at }))
    }

    /// Add a version and remove the ones over the limit.
    async fn add_draft_version(
        &mut self,
        a: i32,
        s: Slot,
        version: Version<'_>,
        (at, expires): (Time, Time),
    ) -> Result<()> {
        let chars = i32::try_from(version.text.chars().count()).unwrap_or(i32::MAX);
        write!(
            self,
            "INSERT INTO draft_versions(account_id,chat_id,top_msg_id,saved_peer_id,text,char_count,
                entities_json,reply_to_json,reason,captured_at,expires_at)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
            a,
            s.chat,
            s.top,
            s.peer,
            version.text,
            chars,
            version.entities,
            version.reply_to,
            version.reason.name(),
            Stamp(at),
            Stamp(expires)
        );
        let kept: Vec<(i64, i64)> = rows!(
            self,
            fetch_all,
            "SELECT CAST(id AS BIGINT),CAST(char_count AS BIGINT) FROM draft_versions
             WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4
             ORDER BY captured_at,id",
            a,
            s.chat,
            s.top,
            s.peer
        );
        for id in surplus(&kept) {
            write!(self, "DELETE FROM draft_versions WHERE id=$1", id);
        }
        Ok(())
    }

    /// Delete the draft that the message `id` became, with its versions, and
    /// remember that this message took one. It never takes another: its row stays
    /// in the archive, and Telegram can send it again. That memory is never dated
    /// before the message, so it outlives the time in which the message counts.
    /// False if there was no draft any more. Then the message took nothing.
    async fn consume_draft(
        &mut self,
        a: i32,
        s: Slot,
        (id, date): (i64, Time),
        at: Time,
    ) -> Result<bool> {
        write!(
            self,
            "DELETE FROM draft_versions WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            a, s.chat, s.top, s.peer
        );
        let deleted = changed!(
            self,
            "DELETE FROM drafts WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            a,
            s.chat,
            s.top,
            s.peer
        );
        if deleted == 0 {
            return Ok(false);
        }
        self.spend(a, s.chat, (id, date), at).await?;
        Ok(true)
    }

    /// Remember that this message takes no draft from now on.
    async fn spend(&mut self, a: i32, chat: i64, (id, date): (i64, Time), at: Time) -> Result<()> {
        write!(
            self,
            "INSERT INTO draft_consumptions(account_id,chat_id,message_id,consumed_at)
             VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
            a,
            chat,
            id,
            Stamp(at.max(date))
        );
        Ok(())
    }

    /// The message of the archive that this draft became, if Telegram dates one
    /// in `between` and it took no other draft. One that waits for the draft of
    /// another field did not become this one. The time at which a row came says
    /// nothing: an import or a backup can add a message of last year today.
    async fn sent_draft(
        &mut self,
        (a, owner): (i32, i64),
        s: Slot,
        text: &str,
        between: RangeInclusive<Time>,
        unreconciled: &Unreconciled,
    ) -> Result<Option<(i64, Time)>> {
        type Row = (i64, Time, String, Option<i64>, Option<i64>, Option<String>);
        let rows: Vec<Row> = rows!(
            self,
            fetch_all,
            "SELECT id,date,text,reply_to_top_id,reply_to_msg_id,raw_data FROM messages
             WHERE account_id=$1 AND chat_id=$2 AND is_outgoing=1 AND date BETWEEN $3 AND $4 AND text IS NOT NULL
               AND NOT EXISTS(SELECT 1 FROM draft_consumptions c WHERE c.account_id=messages.account_id
                AND c.chat_id=messages.chat_id AND c.message_id=messages.id)",
            a,
            s.chat,
            Stamp(*between.start()),
            Stamp(*between.end())
        );
        for (id, date, sent, topic, reply, raw) in rows {
            let bound = unreconciled.bound(s.chat, id);
            if bound.is_some_and(|slot| slot != s) || !was_sent(text, &sent) {
                continue;
            }
            // A row that names no peer was written in no chat inside Saved Messages.
            let raw = raw.and_then(|raw| clean::read_json(&raw).ok());
            let raw = raw.unwrap_or_default();
            let peer = raw["saved_peer_id"].as_i64();
            // The thread names the field. The message it answers can be any in it.
            let reply = raw["reply_to_top_id"].as_i64().or(reply);
            let from = Sent { topic, reply, peer };
            for field in from.fields(s.chat, owner) {
                if field == s {
                    return Ok(Some((id, date)));
                }
                // One message is one draft. A likelier field has this text too.
                let other = self.draft(a, field).await?;
                if other.is_some_and(|held| {
                    held.sent_between().contains(&date) && was_sent(&held.latest_text, &sent)
                }) {
                    break;
                }
            }
        }
        Ok(None)
    }
}

impl Listener<'_> {
    fn draft_expiry(&self, from: Time) -> Time {
        from + self.draft_retention()
    }

    /// An older message takes no draft: the sweep can have forgotten that it
    /// already took one. Read this under the lock. An update can wait long for
    /// its turn, and `at` is then older than the last sweep. That sweep can also
    /// have had a shorter retention than this listener.
    async fn sent_cutoff(&self, tx: &mut Tx, at: Time) -> Result<Time> {
        let oldest = at.max(ta_clock::now().naive_utc()) - self.draft_retention();
        let forgotten = tx.forgotten_before(self.account_id()).await?;
        Ok(forgotten.map_or(oldest, |forgotten| forgotten.max(oldest)))
    }

    /// Store the state of a draft that Telegram holds.
    pub(crate) async fn keep_draft(&self, s: Slot, new: &Text, at: Time) -> Result<DraftOutcome> {
        let a = self.account_id();
        let mut tx = self.writer().await?;
        let held = tx.draft(a, s).await?;
        match &held {
            None if new.text.trim().is_empty() => return Ok(DraftOutcome::Current),
            Some(held) if held.newer_than(new.date) => return Ok(DraftOutcome::Stale),
            Some(held)
                if held.active()
                    && held.latest_text == new.text
                    && held.entities_json == new.entities
                    && held.reply_to_json == new.reply_to
                    && held.no_webpage == new.no_webpage
                    && held.invert_media == new.invert_media
                    && held.draft_date == Some(new.date) =>
            {
                return Ok(DraftOutcome::Current);
            }
            _ => {}
        }
        // A version refers to its draft, so the draft comes first.
        write!(
            &mut tx,
            "INSERT INTO drafts(account_id,chat_id,top_msg_id,saved_peer_id,status,latest_text,entities_json,
                reply_to_json,no_webpage,invert_media,draft_date,created_at,updated_at)
             VALUES($1,$2,$3,$4,'active',$5,$6,$7,$8,$9,$10,$11,$11)
             ON CONFLICT(account_id,chat_id,top_msg_id,saved_peer_id) DO UPDATE SET status='active',
                latest_text=excluded.latest_text,entities_json=excluded.entities_json,
                reply_to_json=excluded.reply_to_json,no_webpage=excluded.no_webpage,
                invert_media=excluded.invert_media,draft_date=excluded.draft_date,
                updated_at=excluded.updated_at,cleared_at=NULL,expires_at=NULL",
            a,
            s.chat,
            s.top,
            s.peer,
            &new.text,
            &new.entities,
            &new.reply_to,
            i32::from(new.no_webpage),
            i32::from(new.invert_media),
            Stamp(new.date),
            Stamp(at)
        );
        let newest = tx.newest_draft_version(a, s).await?;
        let previous = held.as_ref().map(|held| held.latest_text.as_str());
        if let Some(reason) = freeze(previous, newest.as_ref(), &new.text, at) {
            let version = match &held {
                Some(held) if reason == Reason::BeforeShrink => Version {
                    text: &held.latest_text,
                    entities: held.entities_json.as_deref(),
                    reply_to: held.reply_to_json.as_deref(),
                    reason,
                },
                _ => Version {
                    text: &new.text,
                    entities: new.entities.as_deref(),
                    reply_to: new.reply_to.as_deref(),
                    reason,
                },
            };
            let times = (at, self.draft_expiry(at));
            tx.add_draft_version(a, s, version, times).await?;
        }
        tx.commit().await?;
        Ok(DraftOutcome::Changed)
    }

    /// Telegram no longer holds this draft. If the archive has the message that it
    /// became, it goes away. Otherwise the text stays for the retention. `date` is
    /// when Telegram says it disappeared, and `sent_between` then tells which
    /// message counts. Without it, one counts that was sent after the draft was
    /// saved and at most `within` before now. The date can come after the draft is
    /// already cleared, and is still noted.
    pub(crate) async fn clear_draft(
        &self,
        s: Slot,
        date: Option<Time>,
        within: TimeDelta,
        at: Time,
    ) -> Result<DraftOutcome> {
        let a = self.account_id();
        let mut tx = self.writer().await?;
        let Some(held) = tx.draft(a, s).await? else {
            return Ok(DraftOutcome::Current);
        };
        if date.is_some_and(|date| held.draft_date.is_some_and(|saved| date < saved)) {
            return Ok(DraftOutcome::Stale);
        }
        if !held.active() {
            let earlier = |date: &Time| held.cleared_at.is_none_or(|known| *date < known);
            let Some(date) = date.filter(earlier) else {
                return Ok(DraftOutcome::Current);
            };
            write!(
                &mut tx,
                "UPDATE drafts SET cleared_at=$5
                 WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
                a,
                s.chat,
                s.top,
                s.peer,
                Stamp(date)
            );
            tx.commit().await?;
            return Ok(DraftOutcome::Changed);
        }
        let text = &held.latest_text;
        let (mut since, until) = sent_between(held.draft_date, date, held.updated_at).into_inner();
        if date.is_none() {
            since = since.max(at - within);
        }
        let place = (a, self.owner);
        let between = since.max(self.sent_cutoff(&mut tx, at).await?)..=until;
        let sent = tx.sent_draft(place, s, text, between, &self.unreconciled);
        if let Some(message) = sent.await? {
            tx.consume_draft(a, s, message, at).await?;
            tx.commit().await?;
            return Ok(DraftOutcome::Changed);
        }
        let expires = self.draft_expiry(at);
        let newest = tx.newest_draft_version(a, s).await?;
        if !text.trim().is_empty() && newest.is_none_or(|v| v.text != *text) {
            let version = Version {
                text,
                entities: held.entities_json.as_deref(),
                reply_to: held.reply_to_json.as_deref(),
                reason: Reason::Cleared,
            };
            tx.add_draft_version(a, s, version, (at, expires)).await?;
        }
        write!(
            &mut tx,
            "UPDATE drafts SET status='cleared',cleared_at=$7,updated_at=$5,expires_at=$6
             WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            a,
            s.chat,
            s.top,
            s.peer,
            Stamp(at),
            Stamp(expires),
            date.map(Stamp)
        );
        write!(
            &mut tx,
            "UPDATE draft_versions SET expires_at=$5
             WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            a,
            s.chat,
            s.top,
            s.peer,
            Stamp(expires)
        );
        tx.commit().await?;
        Ok(DraftOutcome::Changed)
    }

    /// Delete the draft of a chat that became this message: the one in the first
    /// of its fields that has its text. If the state of that field is not known
    /// yet, the message waits for that field. A message that already took a draft
    /// deletes nothing, and neither does one that is older than the retention or
    /// than what the sweep forgot.
    pub(crate) async fn drop_sent_draft(&self, sent: &Outgoing) -> Result<Taken> {
        let (a, at, date) = (self.account_id(), sent.at, sent.date);
        type Row = (i64, i64, String, Option<Time>, Option<Time>, Time);
        // The lock comes first: the owner can discard this draft in the viewer
        // at the same moment.
        let mut tx = self.writer().await?;
        if date < self.sent_cutoff(&mut tx, at).await? {
            return self.took_nothing(tx, sent).await;
        }
        let held: Vec<Row> = rows!(
            &mut tx,
            fetch_all,
            "SELECT top_msg_id,saved_peer_id,latest_text,draft_date,cleared_at,updated_at FROM drafts
             WHERE account_id=$1 AND chat_id=$2 AND (status='active' OR updated_at>=$3)
               AND NOT EXISTS(SELECT 1 FROM draft_consumptions c
                WHERE c.account_id=$1 AND c.chat_id=$2 AND c.message_id=$4)",
            a,
            sent.chat,
            Stamp(at - SENT_AFTER),
            sent.id
        );
        // An old message that arrives again does not take a newer draft away, and
        // one that was sent after Telegram emptied the draft does not take it.
        let has_text = |field: &&Slot| {
            held.iter()
                .any(|(top, peer, text, draft_date, cleared_at, updated_at)| {
                    (field.top, field.peer) == (*top, *peer)
                        && sent_between(*draft_date, *cleared_at, *updated_at).contains(&date)
                        && was_sent(text, &sent.text)
                })
        };
        let fields = sent.bound.as_ref().map_or(&*sent.fields, slice::from_ref);
        let Some(&slot) = fields.iter().find(has_text) else {
            return self.took_nothing(tx, sent).await;
        };
        if self.unreconciled.slots.contains(&slot) {
            return Ok(Taken::Waits(slot));
        }
        let deleted = tx.consume_draft(a, slot, (sent.id, date), at).await?;
        tx.commit().await?;
        Ok(if deleted {
            Taken::Draft(slot)
        } else {
            Taken::Nothing
        })
    }

    /// No draft fits this message. If it waited for one, it goes on waiting while
    /// that draft is there and has no known state. After that, nothing in memory
    /// tells which field it waited for, and Telegram can send it again. So the
    /// archive remembers it, or it would take the draft of another field. A
    /// message with only one field has no other.
    async fn took_nothing(&self, mut tx: Tx, sent: &Outgoing) -> Result<Taken> {
        let a = self.account_id();
        let Some(slot) = sent.bound else {
            return Ok(Taken::Nothing);
        };
        if self.unreconciled.slots.contains(&slot) && tx.draft(a, slot).await?.is_some() {
            return Ok(Taken::Waits(slot));
        }
        if sent.fields.len() > 1 {
            // It can have waited for days.
            let now = sent.at.max(ta_clock::now().naive_utc());
            tx.spend(a, sent.chat, (sent.id, sent.date), now).await?;
            tx.commit().await?;
        }
        Ok(Taken::Nothing)
    }

    /// The types that a chat can have. An update does not always tell the type,
    /// and a chat that only has a draft has no row. The row of a message that came
    /// without the type does not know it either. Only a supergroup or a channel
    /// needs the update to tell its type.
    pub(crate) async fn draft_kinds(
        &self,
        chat: i64,
        told: Option<ChatKind>,
    ) -> Result<Vec<ChatKind>> {
        if let Some(kind) = told {
            return Ok(vec![kind]);
        }
        let row: Option<(String,)> = read!(
            self.db,
            fetch_optional,
            "SELECT type FROM chats WHERE account_id=$1 AND id=$2",
            self.account_id(),
            chat
        );
        let stored = row.map(|(kind,)| ChatKind::archived(&kind, false));
        Ok(
            match stored.filter(|kind| kind.is_group || kind.is_channel) {
                Some(kind) => vec![kind],
                None => ["supergroup", "channel"]
                    .map(|kind| ChatKind::archived(kind, false))
                    .to_vec(),
            },
        )
    }

    /// The drafts of the archive, each with the date at which Telegram emptied it
    /// if that is known. The main field of a chat comes before its threads: a
    /// message can fit both, and the thread it took must still be there to tell.
    pub(crate) async fn stored_drafts(&self) -> Result<Vec<(Slot, Option<Time>)>> {
        let rows: Vec<(i64, i64, i64, Option<Time>)> = read!(
            self.db,
            fetch_all,
            "SELECT chat_id,top_msg_id,saved_peer_id,cleared_at FROM drafts
             WHERE account_id=$1 ORDER BY chat_id,top_msg_id,saved_peer_id",
            self.account_id()
        );
        let slot = |(chat, top, peer, cleared_at)| (Slot { chat, top, peer }, cleared_at);
        Ok(rows.into_iter().map(slot).collect())
    }
}

/// Delete the expired versions, and the expired drafts that Telegram no
/// longer holds. Returns the chats of these drafts. What a message took is
/// forgotten only when the message is too old to take another draft, and the
/// date before which it was forgotten is kept for a later, longer retention.
pub(crate) async fn expire(
    db: &Database,
    a: i32,
    now: Time,
    retention: TimeDelta,
) -> Result<Vec<i64>> {
    let forgotten = now - retention - REMEMBERED;
    // Mostly there is nothing to delete, and then no lock is needed.
    let expired: Vec<(i32,)> = read!(
        *db,
        fetch_all,
        "SELECT 1 WHERE EXISTS(SELECT 1 FROM draft_versions WHERE account_id=$1 AND expires_at<=$2)
            OR EXISTS(SELECT 1 FROM drafts WHERE account_id=$1 AND status='cleared' AND expires_at<=$2)
            OR EXISTS(SELECT 1 FROM draft_consumptions WHERE account_id=$1 AND consumed_at<$3)",
        a,
        Stamp(now),
        Stamp(forgotten)
    );
    if expired.is_empty() {
        return Ok(vec![]);
    }
    let mut tx = super::writer(db, a).await?;
    write!(
        &mut tx,
        "DELETE FROM draft_versions WHERE account_id=$1 AND expires_at<=$2",
        a,
        Stamp(now)
    );
    let pruned = changed!(
        &mut tx,
        "DELETE FROM draft_consumptions WHERE account_id=$1 AND consumed_at<$2",
        a,
        Stamp(forgotten)
    );
    // No message is dated after the row that remembers it, so this date is later
    // than every message forgotten here. It never goes back.
    if pruned > 0
        && tx
            .forgotten_before(a)
            .await?
            .is_none_or(|at| at < forgotten)
    {
        write!(
            &mut tx,
            "INSERT INTO metadata(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            key(FORGOTTEN, a),
            forgotten.format(FORGOTTEN_AS).to_string()
        );
    }
    let chats: Vec<(i64,)> = rows!(
        &mut tx,
        fetch_all,
        "DELETE FROM drafts WHERE account_id=$1 AND status='cleared' AND expires_at<=$2 RETURNING chat_id",
        a,
        Stamp(now)
    );
    tx.commit().await?;
    Ok(chats.into_iter().map(|(chat,)| chat).collect())
}
