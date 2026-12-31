// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts and their versions. They stay out of `messages`, so no search,
//! export, statistic or share link can show them.
use super::*;
use crate::drafts::{Newest, Reason, Slot, Text, freeze, surplus, was_sent};
use chrono::TimeDelta;

/// A draft can lose its text before its message arrives.
const SENT_AFTER: TimeDelta = TimeDelta::seconds(60);
/// Telegram's clock and ours can differ.
const SKEW: TimeDelta = TimeDelta::seconds(60);

struct Held {
    status: String,
    latest_text: String,
    entities_json: Option<String>,
    reply_to_json: Option<String>,
    draft_date: Option<Time>,
    updated_at: Time,
}

impl Held {
    fn active(&self) -> bool {
        self.status == "active"
    }
    /// An update that Telegram sent before the stored one.
    fn newer_than(&self, date: Time) -> bool {
        self.draft_date.is_some_and(|held| date < held)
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
            Option<Time>,
            Time,
        );
        let row: Option<Row> = rows!(
            self,
            fetch_optional,
            "SELECT status,latest_text,entities_json,reply_to_json,draft_date,updated_at FROM drafts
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
            draft_date: row.4,
            updated_at: row.5,
        }))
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

    async fn drop_draft(&mut self, a: i32, s: Slot) -> Result<()> {
        write!(
            self,
            "DELETE FROM draft_versions WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            a, s.chat, s.top, s.peer
        );
        write!(
            self,
            "DELETE FROM drafts WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            a, s.chat, s.top, s.peer
        );
        Ok(())
    }

    /// Did the archive get a sent message with this text?
    async fn sent_draft(&mut self, a: i32, s: Slot, text: &str, since: Time) -> Result<bool> {
        let sent: Vec<(Option<String>,)> = if s.is_main() {
            rows!(
                self,
                fetch_all,
                "SELECT text FROM messages WHERE account_id=$1 AND chat_id=$2 AND is_outgoing=1
                    AND created_at>=$3 AND COALESCE(reply_to_top_id,0)<=1",
                a,
                s.chat,
                Stamp(since)
            )
        } else {
            rows!(
                self,
                fetch_all,
                "SELECT text FROM messages WHERE account_id=$1 AND chat_id=$2 AND is_outgoing=1
                    AND created_at>=$3 AND (reply_to_top_id=$4 OR reply_to_msg_id=$4)",
                a,
                s.chat,
                Stamp(since),
                s.top
            )
        };
        let mut texts = sent.iter().filter_map(|(sent,)| sent.as_deref());
        Ok(texts.any(|sent| was_sent(text, sent)))
    }
}

impl Listener<'_> {
    fn draft_expiry(&self, from: Time) -> Time {
        from + TimeDelta::days(self.config.base.listener.draft_retention_days)
    }

    /// Store the state of a draft that Telegram holds. False if nothing changed.
    pub(crate) async fn keep_draft(&self, s: Slot, new: &Text, at: Time) -> Result<bool> {
        let a = self.account_id();
        let mut tx = self.writer().await?;
        let held = tx.draft(a, s).await?;
        match &held {
            None if new.text.trim().is_empty() => return Ok(false),
            Some(held) if held.newer_than(new.date) => return Ok(false),
            Some(held)
                if held.active()
                    && held.latest_text == new.text
                    && held.entities_json == new.entities
                    && held.reply_to_json == new.reply_to
                    && held.draft_date == Some(new.date) =>
            {
                return Ok(false);
            }
            _ => {}
        }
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
        tx.commit().await?;
        Ok(true)
    }

    /// Telegram no longer holds this draft. If the archive got it as a message
    /// since `sent_since`, it goes away. Without a time, any message after the
    /// draft counts. Otherwise the text stays for the retention.
    pub(crate) async fn clear_draft(
        &self,
        s: Slot,
        date: Option<Time>,
        sent_since: Option<Time>,
        at: Time,
    ) -> Result<bool> {
        let a = self.account_id();
        let mut tx = self.writer().await?;
        let Some(held) = tx.draft(a, s).await?.filter(Held::active) else {
            return Ok(false);
        };
        if date.is_some_and(|date| held.newer_than(date)) {
            return Ok(false);
        }
        let text = &held.latest_text;
        let since = sent_since.unwrap_or_else(|| {
            let saved = held.draft_date.unwrap_or(held.updated_at);
            saved.min(held.updated_at) - SKEW
        });
        if tx.sent_draft(a, s, text, since).await? {
            tx.drop_draft(a, s).await?;
            tx.commit().await?;
            return Ok(true);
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
            "UPDATE drafts SET status='cleared',cleared_at=$5,updated_at=$5,expires_at=$6,
                draft_date=COALESCE($7,draft_date)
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
        Ok(true)
    }

    /// Delete the drafts of a chat that became the message sent at `date`.
    pub(crate) async fn drop_sent_drafts(
        &self,
        chat: i64,
        date: Time,
        at: Time,
        sent: impl Fn(Slot, &str) -> bool,
    ) -> Result<bool> {
        let a = self.account_id();
        let held: Vec<(i64, i64, String, Option<Time>)> = read!(
            self.db,
            fetch_all,
            "SELECT top_msg_id,saved_peer_id,latest_text,draft_date FROM drafts
             WHERE account_id=$1 AND chat_id=$2 AND (status='active' OR cleared_at>=$3)",
            a,
            chat,
            Stamp(at - SENT_AFTER)
        );
        // An old message that arrives again does not take a newer draft away.
        let found = held.into_iter().filter_map(|(top, peer, text, saved)| {
            let slot = Slot { chat, top, peer };
            let current = saved.is_none_or(|saved| date >= saved - SKEW);
            (current && sent(slot, &text)).then_some(slot)
        });
        let found: Vec<_> = found.collect();
        if found.is_empty() {
            return Ok(false);
        }
        let mut tx = self.writer().await?;
        for &slot in &found {
            tx.drop_draft(a, slot).await?;
        }
        tx.commit().await?;
        Ok(true)
    }

    pub(crate) async fn active_drafts(&self) -> Result<Vec<Slot>> {
        let rows: Vec<(i64, i64, i64)> = read!(
            self.db,
            fetch_all,
            "SELECT chat_id,top_msg_id,saved_peer_id FROM drafts WHERE account_id=$1 AND status='active'",
            self.account_id()
        );
        let slot = |(chat, top, peer)| Slot { chat, top, peer };
        Ok(rows.into_iter().map(slot).collect())
    }
}

/// Delete the expired versions, and the expired drafts that Telegram no
/// longer holds. Returns the chats of these drafts.
pub(crate) async fn expire(db: &Database, a: i32, now: Time) -> Result<Vec<i64>> {
    // Mostly there is nothing to delete, and then no lock is needed.
    let expired: Vec<(i32,)> = read!(
        *db,
        fetch_all,
        "SELECT 1 WHERE EXISTS(SELECT 1 FROM draft_versions WHERE account_id=$1 AND expires_at<=$2)
            OR EXISTS(SELECT 1 FROM drafts WHERE account_id=$1 AND status='cleared' AND expires_at<=$2)",
        a,
        Stamp(now)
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
