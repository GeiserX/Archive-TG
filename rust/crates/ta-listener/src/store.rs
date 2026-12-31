// SPDX-License-Identifier: GPL-3.0-or-later
//! Operations outside the private-dialog writer's model. Use the same
//! account lock as ta-backup when deciding whether to replace prior state.
use crate::{
    Ids, Listener, Result, Target,
    delivery::Before,
    downloads::Place,
    driver::{Cut, key},
    guard::{Verdict, Window},
    media::{Attachment, File},
    names::Unnamed,
    wire::{Message, Peers},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, NaiveDateTime as Time, Utc};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Sqlite, Transaction};
use std::collections::HashSet;
use ta_backup::{Client, Update, User, archive_json};
use ta_config::ChatKind;
use ta_db::{Database, SenderProfile, Stamp, clean, fill};

pub(super) enum Outcome {
    Missing,
    /// Another writer added the chat. The filters have not seen the name that
    /// the chat has now, or gets from this message. Nothing is stored.
    Renamed,
    Inserted,
    Applied {
        preserved: Option<String>,
        prior: Before,
    },
    /// The rest of a cut text came. That is no new version.
    Completed,
    /// The rest of a cut text came after an edit removed the text.
    Removed,
    Unchanged,
    /// The old text has no version yet, so the new one is not stored.
    Held,
}

/// A listener writes a sign of life every 30 seconds.
const AWAY: chrono::TimeDelta = chrono::TimeDelta::minutes(2);

/// What the database refused, and its code.
pub(super) type Lost = (&'static str, String);

enum Tx {
    Lite(Transaction<'static, Sqlite>),
    Pg(Transaction<'static, Postgres>),
}

macro_rules! read {
    ($db:expr,$how:ident,$sql:literal $(,$arg:expr)* $(,)?)=>{
        match &$db {
            Database::Sqlite(p)=>sqlx::query_as($sql)$(.bind($arg))*.$how(p).await?,
            Database::Postgres(p)=>sqlx::query_as($sql)$(.bind($arg))*.$how(p).await?,
        }
    }
}
macro_rules! rows {
    ($tx:expr,$how:ident,$sql:literal $(,$arg:expr)* $(,)?)=>{
        match &mut *$tx {
            Tx::Lite(t)=>sqlx::query_as($sql)$(.bind($arg))*.$how(&mut **t).await?,
            Tx::Pg(t)=>sqlx::query_as($sql)$(.bind($arg))*.$how(&mut **t).await?,
        }
    }
}
macro_rules! write {
    ($tx:expr,$sql:expr $(,$arg:expr)* $(,)?)=>{
        match &mut *$tx {
            Tx::Lite(t)=>{sqlx::query($sql)$(.bind($arg))*.execute(&mut **t).await?;}
            Tx::Pg(t)=>{sqlx::query($sql)$(.bind($arg))*.execute(&mut **t).await?;}
        }
    }
}

/// How many rows a statement changed.
macro_rules! changed {
    ($tx:expr,$sql:literal $(,$arg:expr)* $(,)?)=>{
        match &mut *$tx {
            Tx::Lite(t)=>sqlx::query($sql)$(.bind($arg))*.execute(&mut **t).await?.rows_affected(),
            Tx::Pg(t)=>sqlx::query($sql)$(.bind($arg))*.execute(&mut **t).await?.rows_affected(),
        }
    }
}

mod drafts;
pub(super) use drafts::expire as expire_drafts;

/// What the archive holds of a message that was just stored or repeated.
pub(super) struct Stored {
    /// Tells this row from any other with the same ids.
    pub created: Time,
    pub sender_name: Option<String>,
    /// The text is still the one this message brings, and not empty.
    pub own_text: bool,
}

/// What the archive holds of a forward's source after an update.
pub(super) struct Forward {
    /// `forward_from_id`, `forward_from_name` and `forward_origin`, each only
    /// if the archive has it.
    pub source: Map<String, Value>,
    /// The update brought a part that the archive lacked.
    pub added: bool,
    /// The event for the source alone. The other fields repeat what is stored.
    pub alone: Value,
}

impl Forward {
    /// Put the stored source in place of the one that the update brought.
    pub fn show(&self, row: &mut Value) {
        let stored = |key| self.source.get(key).cloned();
        row["forward_from_id"] = stored("forward_from_id").unwrap_or_default();
        for key in ["forward_from_name", "forward_origin"] {
            if let Some(value) = stored(key) {
                row["raw_data"][key] = value;
            } else if let Some(raw) = row["raw_data"].as_object_mut() {
                raw.shift_remove(key);
            }
        }
    }
}

impl Tx {
    async fn commit(self) -> sqlx::Result<()> {
        match self {
            Self::Lite(t) => t.commit().await,
            Self::Pg(t) => t.commit().await,
        }
    }
    async fn profile(&mut self, user: &Value, profile: &SenderProfile, now: Time) -> Result<()> {
        let id = user["id"].as_i64().unwrap_or_default();
        match self {
            Self::Lite(t) => profile.save(&mut **t, id, Stamp(now)).await?,
            Self::Pg(t) => profile.save(&mut **t, id, Stamp(now)).await?,
        }
        Ok(())
    }
    /// Before a detail of a message. With `alone`, [Self::settle] can undo it
    /// without the rest.
    async fn mark(&mut self, alone: bool) -> Result<()> {
        if alone {
            write!(self, "SAVEPOINT detail");
        }
        Ok(())
    }
    /// The code when the database refused the detail and only that is undone.
    async fn settle(&mut self, alone: bool, written: Result<()>) -> Result<Option<String>> {
        if !alone {
            return written.map(|()| None);
        }
        let refused = match &written {
            Err(e) => e.refused().map(str::to_owned),
            Ok(()) => None,
        };
        if refused.is_some() {
            write!(self, "ROLLBACK TO SAVEPOINT detail");
        } else {
            written?;
        }
        write!(self, "RELEASE SAVEPOINT detail");
        Ok(refused)
    }
    async fn chat(
        &mut self,
        (a, c): (i32, i64),
        kind: Option<&str>,
        title: Option<&str>,
        identity: &Value,
        now: Time,
    ) -> Result<()> {
        let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
        let deleted = (identity["deleted"] == true).then_some(now);
        // As 9.x does, the chat's identity replaces the stored one, and a
        // removed name is cleared. With no identity in the envelope, or for
        // a deleted or fully unnamed user, the archived names stay. A
        // partial user only fills empty ones.
        let keep = identity.is_null()
            || identity["min"] == true
            || (kind == Some("private")
                && ["username", "first_name", "last_name"]
                    .iter()
                    .all(|f| name(identity, f).is_none()));
        write!(self,concat!("INSERT INTO chats(account_id,id,ref,type,title,username,first_name,last_name,is_forum,
                last_synced_message_id,created_at,updated_at,account_deleted_at)
            VALUES($1,$2,$3,COALESCE($4,'unknown'),$5,$6,$7,$8,COALESCE($9,0),0,$10,$10,$11)
            ON CONFLICT(account_id,id) DO UPDATE SET type=COALESCE($4,chats.type),title=COALESCE($5,chats.title),
                username=CASE WHEN $12=1 THEN ",fill!("chats.username","$6")," ELSE $6 END,
                first_name=CASE WHEN $12=1 THEN ",fill!("chats.first_name","$7")," ELSE $7 END,
                last_name=CASE WHEN $12=1 THEN ",fill!("chats.last_name","$8")," ELSE $8 END,is_forum=COALESCE($9,chats.is_forum),
                updated_at=$10,account_deleted_at=COALESCE(chats.account_deleted_at,$11)"),
            a,c,token,kind,title,name(identity,"username"),name(identity,"first_name"),name(identity,"last_name"),
            identity["forum"].as_bool().map(i32::from),Stamp(now),deleted.map(Stamp),i32::from(keep));
        Ok(())
    }
    /// Name a chat that has a row without a name. The name that another writer
    /// stores meanwhile stays.
    async fn name_chat(
        &mut self,
        (a, c): (i32, i64),
        told: &Value,
        [title, first, last]: [Option<String>; 3],
    ) -> Result<()> {
        write!(
            self,
            "UPDATE chats SET title=COALESCE($3,title),first_name=COALESCE($4,first_name),
                last_name=COALESCE($5,last_name)
             WHERE account_id=$1 AND id=$2 AND title IS NOT DISTINCT FROM $6
                AND first_name IS NOT DISTINCT FROM $7 AND last_name IS NOT DISTINCT FROM $8",
            a,
            c,
            name(told, "title"),
            name(told, "first_name"),
            name(told, "last_name"),
            title,
            first,
            last
        );
        Ok(())
    }
    async fn prior(&mut self, account: i32, (chat, id): (i64, i64)) -> Result<Option<Prior>> {
        Ok(rows!(
            self,
            fetch_optional,
            "SELECT text,date,edit_date,edit_hide,raw_data,sender_id,sender_name,created_at,is_outgoing,forward_from_id FROM messages WHERE account_id=$1 AND chat_id=$2 AND id=$3",
            account,
            chat,
            id
        ))
    }

    async fn emoji(&mut self, id: i64) -> Result<()> {
        write!(
            self,
            "INSERT INTO custom_emoji(document_id) VALUES($1) ON CONFLICT DO NOTHING",
            id
        );
        Ok(())
    }
}

async fn writer(db: &Database, account: i32) -> sqlx::Result<Tx> {
    Ok(match db {
        Database::Sqlite(p) => Tx::Lite(ta_db::begin_write(p).await?),
        Database::Postgres(p) => {
            let mut tx = p.begin().await?;
            sqlx::query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
                .bind(account)
                .fetch_one(&mut *tx)
                .await?;
            Tx::Pg(tx)
        }
    })
}

/// Add the user of a reply, or fill the fields the row lacks. A reply can be
/// partial or older than the row, so it clears and replaces nothing.
pub(super) async fn fill_user(db: &Database, account: i32, user: &Value) -> Result<()> {
    let mut tx = writer(db, account).await?;
    let mut profile = profile(user);
    profile.partial = true;
    tx.profile(user, &profile, ta_clock::now().naive_utc())
        .await?;
    Ok(tx.commit().await?)
}

fn profile(user: &Value) -> SenderProfile {
    let field = |f| name(user, f).map(str::to_owned);
    SenderProfile {
        first: field("first_name"),
        last: field("last_name"),
        username: field("username"),
        phone: user["phone"].as_str().map(str::to_owned),
        bot: user["bot"] == true,
        deleted: user["deleted"] == true,
        partial: user["min"] == true,
    }
}

/// Put `name`, of the one in `people` or of a channel, into these rows, and
/// return which ones took it. One statement per row requires the very row that
/// waits, not deleted, and fills an empty sender name and an unedited line that
/// still lacks the name.
pub(super) async fn name_rows(
    db: &Database,
    account: i32,
    owner: i64,
    name: Option<&str>,
    people: &[ta_telegram::tl::enums::User],
    rows: &[Unnamed],
) -> Result<Vec<bool>> {
    let pg = db.is_postgres();
    let line = |m, users| {
        let mut row = Message::Service(m).snapshot(&Peers::new(users, &[]), owner);
        clean::json(pg, &mut row);
        row["text"].as_str().map(str::to_owned)
    };
    let mut tx = writer(db, account).await?;
    let mut filled = Vec::new();
    for r in rows {
        let name = name.filter(|_| r.user == r.sender);
        let stored = r.service.as_ref().and_then(|m| line(m, &[]));
        let named = r.service.as_ref().and_then(|m| line(m, people));
        let named = named.filter(|n| Some(n) != stored.as_ref());
        let rows = changed!(
            &mut tx,
            "UPDATE messages SET
             sender_name=CASE WHEN COALESCE(sender_name,'')='' THEN COALESCE($6,sender_name) ELSE sender_name END,
             text=CASE WHEN text=$7 AND edit_date IS NULL THEN COALESCE($8,text) ELSE text END
             WHERE account_id=$1 AND chat_id=$2 AND id=$3 AND sender_id=$4 AND created_at=$5 AND is_deleted=0
             AND (($6 IS NOT NULL AND COALESCE(sender_name,'')='')
               OR ($8 IS NOT NULL AND text=$7 AND edit_date IS NULL))",
            account,
            r.chat,
            r.message,
            r.sender,
            Stamp(r.created),
            name,
            stored.as_deref(),
            named.as_deref()
        );
        filled.push(rows == 1);
    }
    tx.commit().await?;
    Ok(filled)
}

/// The event that gives an open page the sender's name. It repeats the edit
/// fields as they are stored now, so it announces no edit. None for a message
/// deleted meanwhile.
pub(super) async fn name_event(db: &Database, account: i32, r: &Unnamed) -> Result<Option<Value>> {
    type Shown = (Option<String>, Option<String>, Option<Time>, Option<i32>);
    let row: Option<Shown> = read!(
        *db,
        fetch_optional,
        "SELECT sender_name,text,edit_date,edit_hide FROM messages
         WHERE account_id=$1 AND chat_id=$2 AND id=$3 AND sender_id=$4 AND created_at=$5 AND is_deleted=0",
        account,
        r.chat,
        r.message,
        r.sender,
        Stamp(r.created)
    );
    Ok(row.map(|(name, text, edited, hidden)| {
        json!({"chat_id":r.chat,"message_id":r.message,"new_text":text,
            "edit_date":edited.map(|d| d.format("%FT%T").to_string()),
            "edit_hide":hidden,"sender_name":name})
    }))
}

/// Type, title, first and last name of a stored chat.
type Known = (String, Option<String>, Option<String>, Option<String>);

fn match_name((kind, title, first, last): &Known) -> Option<String> {
    ta_config::stored_match_name(kind, title.as_deref(), first.as_deref(), last.as_deref())
}

impl Listener<'_> {
    async fn writer(&self) -> Result<Tx> {
        Ok(writer(&self.db, self.account_id()).await?)
    }

    /// Publish the complete scope only after both reads succeed.
    pub async fn reload_scope(&mut self) -> Result<()> {
        let a = self.account_id();
        type Chat = (i64, String, Option<String>, Option<String>, Option<String>);
        let chats: Vec<Chat> = read!(
            self.db,
            fetch_all,
            "SELECT id,type,title,first_name,last_name FROM chats WHERE account_id=$1",
            a
        );
        let mut followed = Ids::new();
        if self.config.base.follow_chat_migrations {
            let row: Option<(String,)> = read!(
                self.db,
                fetch_optional,
                "SELECT value FROM metadata WHERE key=$1 AND value IS NOT NULL",
                key("followed_migrations", a)
            );
            if let Some((raw,)) = row.filter(|(raw,)| !raw.is_empty()) {
                match serde_json::from_str(&raw) {
                    Ok(Value::Array(list)) => {
                        followed.extend(list.iter().filter_map(Value::as_i64));
                    }
                    Ok(_) => {}
                    Err(_) => ta_say::say!(
                        Warn,
                        "listener",
                        "Malformed followed_migrations metadata; ignoring"
                    ),
                }
            }
        }
        let mut tracked: Ids = chats.iter().map(|c| c.0).collect();
        // Correct only the stored scope. First contact must still match the
        // written include IDs, even if another form is already archived.
        let mut filters = self.config.account.filters.clone();
        let mut excluded = Ids::new();
        filters.normalize_filter_ids(&tracked);
        let mut listed = filters.chat_ids.clone();
        listed.extend(&self.config.filters.chat_ids);
        if !filters.whitelist_mode() {
            for (id, kind, ..) in &chats {
                // Both private users and bots use the private exclusion list.
                if filters.explicitly_excluded(*id, ChatKind::archived(kind, false)) {
                    excluded.insert(*id);
                }
            }
        }
        // As in the backup, any of these lists stops adoption, but an exact
        // CHAT_IDS entry wins. It counts as corrected and as written: a
        // correction can turn it into an archived user with the same number.
        // The id is known to be a supergroup's, so its exclusion holds without
        // a row and for an update that tells no type.
        let group = ChatKind::archived("supergroup", false);
        followed.retain(|&id| {
            let stopped = [&filters.global, &filters.groups, &filters.channels]
                .iter()
                .any(|scope| scope.exclude_ids.contains(&id));
            if !stopped || listed.contains(&id) {
                return true;
            }
            // Without a whitelist, its type can still select a supergroup that
            // only the channel list names.
            if filters.whitelist_mode() || filters.explicitly_excluded(id, group) {
                excluded.insert(id);
            }
            false
        });
        // A chat that has no row, or no name in it, keeps what its last
        // update told.
        let mut title_excluded = self.title_excluded.clone();
        for (id, kind, title, first, last) in &chats {
            let title = ta_config::stored_match_name(
                kind,
                title.as_deref(),
                first.as_deref(),
                last.as_deref(),
            );
            if title.is_none() {
                continue;
            }
            self.unstored.remove(id);
            if filters.exclude_title_patterns.matches(title.as_deref()) {
                title_excluded.insert(*id);
            } else {
                title_excluded.remove(id);
            }
            self.config.filters.observe_title(*id, title.as_deref());
        }
        // In whitelist mode the patterns decide only about followed chats.
        let stopped = |id: &i64| {
            excluded.contains(id)
                || (title_excluded.contains(id)
                    && (!filters.whitelist_mode()
                        || (followed.contains(id) && !listed.contains(id))))
        };
        match tracked.iter().filter(|id| stopped(id)).count() {
            0 => {}
            1 => ta_say::say!(
                Info,
                "listener",
                "1 stored chat is excluded and gets no live messages"
            ),
            n => ta_say::say!(
                Info,
                "listener",
                "{n} stored chats are excluded and get no live messages"
            ),
        }
        tracked.extend(&followed);
        self.tracked = tracked;
        self.excluded = excluded;
        self.title_excluded = title_excluded;
        self.listed = listed;
        self.followed = followed;
        Ok(())
    }

    /// The name in the row of a chat, if it has a row and that has a name.
    pub(super) async fn stored_name(&self, chat: i64) -> Result<Option<Option<String>>> {
        let row: Option<Known> = read!(
            self.db,
            fetch_optional,
            "SELECT type,title,first_name,last_name FROM chats WHERE account_id=$1 AND id=$2",
            self.account_id(),
            chat
        );
        Ok(row.as_ref().map(match_name))
    }

    /// What this account's own chat with a forward's origin calls it. As in a
    /// backup, a name that only another account stored is not used, so the
    /// shared `users` table is never read.
    pub(super) async fn origin_name(&self, id: i64) -> Result<Option<String>> {
        type Names = (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let row: Option<Names> = read!(
            self.db,
            fetch_optional,
            "SELECT title,first_name,last_name,username FROM chats WHERE account_id=$1 AND id=$2",
            self.account_id(),
            id
        );
        Ok(row.and_then(|(title, first, last, username)| {
            ta_messages::sender_display_name(&if id > 0 {
                json!({"first_name":first,"last_name":last,"username":username})
            } else {
                json!({"title":title})
            })
        }))
    }

    /// The row of a chat after a partial user has filled the empty parts of its
    /// name, as [Tx::chat] does. A row without a name first takes the waiting one.
    fn filled(&self, chat: i64, known: Known, user: &Value) -> Known {
        let told = self.unstored.get(&chat);
        let told = told.filter(|_| match_name(&known).is_none());
        let fill = |stored: Option<String>, field| {
            if stored.as_ref().is_some_and(|s| !s.trim().is_empty()) {
                return stored;
            }
            let new = told.and_then(|told| name(told, field));
            new.or_else(|| name(user, field))
                .map(str::to_owned)
                .or(stored)
        };
        let (kind, title, first, last) = known;
        let (first, last) = (fill(first, "first_name"), fill(last, "last_name"));
        (kind, title, first, last)
    }

    /// The name that a stored chat gets from a partial user. None without a row.
    /// The message can be left out, or not touch the chat. So the name is stored
    /// here if the row would decide otherwise after a restart, or has none yet.
    pub(super) async fn fill_name(&self, chat: i64, user: &Value) -> Result<Option<String>> {
        let a = self.account_id();
        let row: Option<Known> = read!(
            self.db,
            fetch_optional,
            "SELECT type,title,first_name,last_name FROM chats WHERE account_id=$1 AND id=$2",
            a,
            chat
        );
        let Some(row) = row else { return Ok(None) };
        let filters = &self.config.filters;
        let decides = |name: Option<&str>| {
            (
                filters.exclude_title_patterns.matches(name),
                filters.skip_media_title_patterns.matches(name),
            )
        };
        let stored = decides(match_name(&row).as_deref());
        let title = match_name(&self.filled(chat, row, user));
        if decides(title.as_deref()) == stored && !self.unstored.contains_key(&chat) {
            return Ok(title);
        }
        // Another writer can have changed the row, so read it under the lock.
        let mut tx = self.writer().await?;
        let row: Option<Known> = rows!(
            &mut tx,
            fetch_optional,
            "SELECT type,title,first_name,last_name FROM chats WHERE account_id=$1 AND id=$2",
            a,
            chat
        );
        let Some(row) = row else { return Ok(None) };
        let row = self.filled(chat, row, user);
        write!(
            &mut tx,
            "UPDATE chats SET first_name=$3,last_name=$4 WHERE account_id=$1 AND id=$2",
            a,
            chat,
            row.2.as_deref(),
            row.3.as_deref()
        );
        tx.commit().await?;
        Ok(match_name(&row))
    }

    /// Store the current name of an archived chat, and nothing else of it.
    /// False when the chat has no row. This never adds one.
    pub(super) async fn rename(&self, chat: i64, identity: &Value) -> Result<bool> {
        let (a, pg) = (self.account_id(), self.db.is_postgres());
        let mut tx = self.writer().await?;
        let rows = if chat > 0 {
            changed!(
                &mut tx,
                "UPDATE chats SET first_name=$3,last_name=$4 WHERE account_id=$1 AND id=$2",
                a,
                chat,
                name(identity, "first_name"),
                name(identity, "last_name")
            )
        } else {
            let title = identity["title"].as_str().unwrap_or_default();
            changed!(
                &mut tx,
                "UPDATE chats SET title=$3 WHERE account_id=$1 AND id=$2",
                a,
                chat,
                clean::text(pg, title, 255)
            )
        };
        tx.commit().await?;
        Ok(rows > 0)
    }

    // The writer also repairs missing history baselines on unchanged reads.
    // Only visible aggregate changes should reach viewer subscribers.
    // None means that the archive has no such message.
    pub(super) async fn reaction_changed(
        &self,
        chat: i64,
        id: i64,
        counts: &crate::Counts,
    ) -> Result<Option<bool>> {
        let prior:Vec<(Option<String>,Option<i32>)>=read!(self.db,fetch_all,
            "SELECT r.emoji,r.count FROM messages m LEFT JOIN reactions r
             ON r.account_id=m.account_id AND r.chat_id=m.chat_id AND r.message_id=m.id AND r.removed_at IS NULL
             WHERE m.account_id=$1 AND m.chat_id=$2 AND m.id=$3",self.account_id(),chat,id);
        if prior.is_empty() {
            return Ok(None);
        }
        let mut diff = std::collections::HashMap::<&str, i64>::new();
        for (emoji, n) in &prior {
            if let (Some(key), Some(n)) = (emoji, n) {
                *diff.entry(key).or_default() += i64::from(*n)
            }
        }
        for (emoji, n) in counts {
            *diff.entry(emoji).or_default() -= i64::from(*n)
        }
        Ok(Some(diff.values().any(|v| *v != 0)))
    }

    pub(super) async fn resolve(&self, id: i64) -> Result<Option<i64>> {
        let rows: Vec<(i64,)> = read!(
            self.db,
            fetch_all,
            "SELECT chat_id FROM messages WHERE account_id=$1 AND id=$2 AND chat_id > -1000000000000",
            self.account_id(),
            id
        );
        Ok(match rows.as_slice() {
            [(c,)] => Some(*c),
            [] => None,
            found => {
                ta_say::say!(
                    Warn,
                    "db.adapter",
                    "Message {id} found in {} chats, skipping ambiguous deletion",
                    found.len()
                );
                None
            }
        })
    }
    pub(super) async fn pin(&self, chat: i64, id: i64, pinned: bool) -> Result<()> {
        let mut tx = self.writer().await?;
        write!(
            &mut tx,
            "UPDATE messages SET is_pinned=$4 WHERE account_id=$1 AND chat_id=$2 AND id=$3",
            self.account_id(),
            chat,
            id,
            i32::from(pinned)
        );
        Ok(tx.commit().await?)
    }
    pub(super) async fn chat_title(&self, chat: i64) -> Result<String> {
        type Title = (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let row: Option<Title> = read!(
            self.db,
            fetch_optional,
            "SELECT title,first_name,last_name,username FROM chats WHERE account_id=$1 AND id=$2",
            self.account_id(),
            chat
        );
        let Some((title, first, last, username)) = row else {
            return Ok(String::new());
        };
        if let Some(title) = title.filter(|s| !s.is_empty()) {
            return Ok(title);
        }
        let name = [first, last]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        Ok(match username.filter(|s| !s.is_empty()) {
            Some(u) if name.is_empty() => u,
            Some(u) => format!("{name} (@{u})"),
            None => name,
        })
    }

    // Read the preimage while holding the same account lock as the mutation.
    // Repeated tombstones still update the viewer, but never fire a second hook.
    fn deletion_key(&self, c: i64) -> String {
        format!("listener:deletion:{}:{c}", self.account_id())
    }

    /// Decide one deletion and apply it in a single writer transaction, so a
    /// replay, a restart or a second writer meets this charge. `None`: the
    /// limiter denied it. Otherwise the prior row, if the webhook wants it.
    pub(super) async fn remove(
        &mut self,
        c: i64,
        id: i64,
        now: DateTime<Utc>,
    ) -> Result<Option<Option<Before>>> {
        let a = self.account_id();
        let cfg = &self.config.base.listener;
        let (seconds, threshold) = (
            cfg.mass_operation_window_seconds,
            cfg.mass_operation_threshold,
        );
        let key = self.deletion_key(c);
        let mut tx = self.writer().await?;
        // Match the reaction writer and chat purge before touching child rows.
        if let Tx::Pg(transaction) = &mut tx {
            sqlx::query("SELECT id FROM chats WHERE account_id=$1 AND id=$2 FOR UPDATE")
                .bind(a)
                .bind(c)
                .fetch_optional(&mut **transaction)
                .await?;
        }
        // FOR UPDATE locks no row that does not exist yet: seed it first.
        // SQLite's BEGIN IMMEDIATE already holds the write lock.
        write!(
            &mut tx,
            "INSERT INTO metadata(key,value) VALUES($1,'') ON CONFLICT(key) DO NOTHING",
            &key
        );
        let stored: Option<String> = match &mut tx {
            Tx::Lite(t) => {
                sqlx::query_scalar("SELECT value FROM metadata WHERE key=$1")
                    .bind(&key)
                    .fetch_one(&mut **t)
                    .await?
            }
            Tx::Pg(t) => {
                sqlx::query_scalar("SELECT value FROM metadata WHERE key=$1 FOR UPDATE")
                    .bind(&key)
                    .fetch_one(&mut **t)
                    .await?
            }
        };
        let mut window = match stored.as_deref() {
            None | Some("") => Window::default(),
            Some(raw) => Window::decode(raw).unwrap_or_else(|| {
                // The key names its account; the chat stays out of the log.
                ta_say::say!(
                    Warn,
                    "listener",
                    "Replacing an unreadable deletion limiter row (listener:deletion:{a}:*)."
                );
                Window::default()
            }),
        };
        // Counted only once the decision commits: a rolled-back trip is
        // decided again on redelivery.
        let mut decided = crate::Stats::default();
        let earlier = window.decided(id, now, seconds);
        let verdict = match earlier {
            Some(true) => Verdict::Allowed,
            Some(false) => Verdict::Blocked,
            None => window.allow(id, now, seconds, threshold, &mut decided),
        };
        let allowed = matches!(verdict, Verdict::Allowed);
        let charged = earlier.is_none() && !matches!(verdict, Verdict::Blocked);
        if charged {
            write!(
                &mut tx,
                "UPDATE metadata SET value=$2 WHERE key=$1",
                &key,
                window.encode()
            );
        }
        if !allowed {
            tx.commit().await?;
            self.stats.add_limiter(&decided);
            // A repeated envelope meets its stored decision, already logged.
            if earlier.is_none() {
                self.refuse(c, id, &window, matches!(verdict, Verdict::Tripped));
            }
            return Ok(None);
        }
        let now = now.naive_utc();
        let prior = if self.wants(crate::Hook::MessageDeleted, c) {
            type Text = Option<String>;
            type Deleted = (Option<i64>, Text, Text, Text, Option<i32>);
            let row: Option<Deleted> = rows!(&mut tx,fetch_optional,
                "SELECT m.sender_id,m.sender_name,m.text,
                   (SELECT f.type FROM media f WHERE f.account_id=m.account_id AND f.chat_id=m.chat_id
                    AND f.message_id=m.id ORDER BY f.id LIMIT 1),m.is_outgoing
                 FROM messages m WHERE m.account_id=$1 AND m.chat_id=$2 AND m.id=$3 AND m.is_deleted=0",
                a,c,id);
            row.map(|(sender_id, sender_name, text, media_type, out)| Before {
                sender_id,
                sender_name,
                text,
                media_type,
                outgoing: out == Some(1),
                ..Before::default()
            })
        } else {
            None
        };
        match self.config.base.listener.deletion_mode {
            ta_config::DeletionMode::Soft => {
                write!(
                    &mut tx,
                    "UPDATE messages SET is_deleted=1,deleted_at=COALESCE(deleted_at,$4)
                      WHERE account_id=$1 AND chat_id=$2 AND id=$3",
                    a,
                    c,
                    id,
                    Stamp(now)
                );
            }
            ta_config::DeletionMode::Hard => {
                write!(
                    &mut tx,
                    "DELETE FROM metadata WHERE key=$1",
                    format!("{}{id}", ta_backup::reaction_prefix(a, c))
                );
                // The listener's own journaled snapshot holds counts too.
                write!(
                    &mut tx,
                    "DELETE FROM metadata WHERE key=$1",
                    format!("{}{c}:{id}", self.reaction_prefix())
                );
                write!(
                    &mut tx,
                    "DELETE FROM metadata WHERE key LIKE $1",
                    format!("{}{c}:{id}:%", self.cut_prefix())
                );
                write!(&mut tx,"DELETE FROM media_transcripts WHERE account_id=$1 AND media_id IN
            (SELECT id FROM media WHERE account_id=$1 AND chat_id=$2 AND message_id=$3
             UNION SELECT media_id FROM media_versions WHERE account_id=$1 AND chat_id=$2 AND message_id=$3)",a,c,id);
                write!(
                    &mut tx,
                    "DELETE FROM reactions WHERE account_id=$1 AND chat_id=$2 AND message_id=$3",
                    a, c, id
                );
                // media, media_versions, message_versions, reaction_history and
                // message_snapshots have cascading foreign keys on this triple.
                write!(
                    &mut tx,
                    "DELETE FROM messages WHERE account_id=$1 AND chat_id=$2 AND id=$3",
                    a, c, id
                );
            }
        }
        tx.commit().await?;
        self.stats.add_limiter(&decided);
        Ok(Some(prior))
    }

    pub(super) async fn poll_targets(&self, poll: i64) -> Result<Vec<Target>> {
        let candidates: Vec<(i64, i64, Option<i64>, String)> = read!(
            self.db,
            fetch_all,
            "SELECT chat_id,id,reply_to_top_id,raw_data FROM messages WHERE account_id=$1
             AND raw_data LIKE '%poll%' AND raw_data LIKE $2 ORDER BY chat_id,id",
            self.account_id(),
            format!("%{poll}%")
        );
        Ok(candidates
            .into_iter()
            .filter_map(|(c, id, t, raw)| {
                let parsed: Value = serde_json::from_str(&raw).ok()?;
                (parsed["poll"]["id"] == poll).then_some((c, id, t))
            })
            .collect())
    }

    pub(super) async fn snapshots(&self, c: i64, id: i64, states: &Value) -> Result<u64> {
        let a = self.account_id();
        let pg = self.db.is_postgres();
        let mut states = states.clone();
        clean::json(pg, &mut states);
        let mut tx = self.writer().await?;
        let row: Option<(Option<String>,)> = rows!(
            &mut tx,
            fetch_optional,
            "SELECT raw_data FROM messages WHERE account_id=$1 AND chat_id=$2 AND id=$3",
            a,
            c,
            id
        );
        let Some((original,)) = row else { return Ok(0) };
        let mut raw = match original.as_deref() {
            None | Some("") => json!({}),
            Some(text) => clean::read_json(text).unwrap_or_else(|_| Value::String(text.to_owned())),
        };
        clean::json(pg, &mut raw);
        let mut latest = json!({});
        for (kind, _) in ta_messages::SNAPSHOT_RAW_KEYS {
            if states[kind].is_null() {
                continue;
            }
            let history: Vec<(String,)> = rows!(
                &mut tx,
                fetch_all,
                "SELECT payload FROM message_snapshots WHERE account_id=$1 AND chat_id=$2 AND message_id=$3 AND kind=$4 ORDER BY id DESC",
                a,
                c,
                id,
                kind
            );
            if let Some(mut v) = history
                .iter()
                .filter_map(|(s,)| clean::read_json(s).ok())
                .find(Value::is_object)
            {
                clean::json(pg, &mut v);
                latest[kind] = v;
            }
        }
        let plan = ta_messages::snapshot_plan(&raw, &latest, &states);
        if plan.fills != json!({})
            && let Some(fields) = raw.as_object_mut()
        {
            fields.extend(plan.fills.as_object().unwrap().clone());
            write!(
                &mut tx,
                "UPDATE messages SET raw_data=$4 WHERE account_id=$1 AND chat_id=$2 AND id=$3",
                a,
                c,
                id,
                archive_json(&raw)
            );
        }
        for (kind, state) in &plan.rows {
            write!(&mut tx,"INSERT INTO message_snapshots(account_id,chat_id,message_id,kind,payload,observed_at,source)
                     VALUES($1,$2,$3,$4,$5,$6,'listener')",a,c,id,*kind,state.to_string(),Stamp(ta_clock::now().naive_utc()));
        }
        tx.commit().await?;
        Ok(plan.rows.len() as u64)
    }
}

type Prior = (
    Option<String>,
    Time,
    Option<Time>,
    Option<i32>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<Time>,
    Option<i32>,
    Option<i64>,
);

impl Listener<'_> {
    pub(super) async fn save(
        &self,
        client: &mut impl Client,
        msg: &Message<'_>,
        peers: &Peers<'_>,
        row: &Value,
        (edit, cut, mut lost): (bool, Option<&Cut>, Option<&mut Vec<Lost>>),
        file: Option<(&Attachment, &HashSet<String>)>,
    ) -> Result<(Outcome, Option<String>, Option<Stored>, Option<Forward>)> {
        let a = self.account_id();
        let c = msg.chat();
        let id = msg.id();
        let now = ta_clock::now().naive_utc();
        #[cfg(feature = "test-probe")]
        self.probe.saving.notify_one();
        let mut tx = self.writer().await?;
        let prior = tx.prior(a, (c, id)).await?;
        if edit && prior.is_none() && !self.config.base.listener.listen_new_messages {
            return Ok((Outcome::Missing, None, None, None));
        }
        let incoming = &row["raw_data"];
        let text = row["text"].as_str().unwrap_or_default();
        let hidden = i32::from(row["edit_hide"] == 1);
        let sender = row["sender_id"].as_i64();
        let pg = self.db.is_postgres();
        let alone = lost.is_some();
        let mut lose = |what, code: Option<String>| {
            if let (Some(lost), Some(code)) = (lost.as_mut(), code) {
                lost.push((what, code));
            }
        };
        let identity = identity(pg, peers, c);
        let user = sender
            .map(|id| self::identity(pg, peers, id))
            .unwrap_or_default();
        let reply = row["reply_to_msg_id"].as_i64();
        let service = matches!(msg, Message::Service(_));
        let outgoing = i32::from(row["is_outgoing"] == 1);
        // The backup writer can represent plain private rows. Rich content,
        // forwards, partial peers and groups need a single wider insert instead.
        if !alone
            && file.is_none()
            && prior.is_none()
            && c > 0
            && matches!(msg, Message::Regular(m) if m.fwd_from.is_none())
            && hidden == 0
            && msg.topic().is_none()
            && incoming == &json!({"entities":[]})
            && identity["deleted"] != true
            && user["deleted"] != true
            && identity["min"] != true
            && user["min"] != true
            && outgoing == i32::from(sender == Some(self.owner))
            && let (Some(first), Some(sender_id), Some(name)) = (
                identity["first_name"].as_str(),
                sender,
                user["first_name"].as_str(),
            )
            && sender_id > 0
            && row["sender_name"] == name
            && !first.is_empty()
            && !name.is_empty()
            && identity["last_name"].is_null()
            && identity["username"].is_null()
            && user["username"].is_null()
            && user["phone"].is_null()
            && user["bot"] != true
        {
            // The backup writer sets only the first names. As 9.x does, a
            // removed name is cleared, so a stored name this envelope lacks
            // takes the wider insert, which clears it with the message.
            let chat: Option<(Option<String>, Option<String>)> = rows!(
                &mut tx,
                fetch_optional,
                "SELECT username,last_name FROM chats WHERE account_id=$1 AND id=$2",
                a,
                c
            );
            let stored: Option<(Option<String>, Option<String>, Option<String>)> = rows!(
                &mut tx,
                fetch_optional,
                "SELECT username,phone,last_name FROM users WHERE id=$1",
                sender_id
            );
            let last = user["last_name"].as_str().filter(|s| !s.trim().is_empty());
            let current = chat.is_none_or(|(u, l)| u.is_none() && l.is_none())
                && stored.map_or(last.is_none(), |(u, p, l)| {
                    u.is_none() && p.is_none() && l.as_deref() == last
                });
            if current {
                tx.commit().await?;
                let peer = User {
                    id: c,
                    first_name: first.into(),
                };
                let m = ta_backup::Message {
                    id,
                    date: msg.date(),
                    sender: User {
                        id: sender_id,
                        first_name: name.into(),
                    },
                    text: text.into(),
                    reply_to: reply,
                    edit_date: msg.edit_date(),
                    document: None,
                    reactions: None,
                };
                let inserted = self
                    .archive
                    .listener()
                    .dispatch(client, &peer, Update::New(m), now)
                    .await?;
                // A backup can store the message after the check above.
                let outcome = if inserted {
                    Outcome::Inserted
                } else {
                    Outcome::Unchanged
                };
                return Ok((outcome, None, None, None));
            }
        }
        // As in 9.x, a service message changes its chat only with a new title. A
        // new photo is refreshed after the message (ta-assets, avatar.rs).
        let silent = service && incoming["action_type"] != "chat_edit_title";
        let mut unstored = self.unstored.get(&c);
        let mut keeps_chat = false;
        let filters = &self.config.filters;
        let fills = filters.has_title_patterns() && identity["min"] == true && has_name(&identity);
        if silent || unstored.is_some() || fills {
            let known: Option<Known> = rows!(
                &mut tx,
                fetch_optional,
                "SELECT type,title,first_name,last_name FROM chats WHERE account_id=$1 AND id=$2",
                a,
                c
            );
            keeps_chat = silent && known.is_some();
            // A partial user fills a row that came after the filters decided.
            // They decide again if the name that results changes the decision.
            // The next try has seen that name, so it changes nothing then.
            if fills && let Some(known) = &known {
                let title = match_name(&self.filled(c, known.clone(), &identity));
                let title = title.as_deref();
                if title.is_some()
                    && (filters.exclude_title_patterns.matches(title)
                        != self.title_excluded.contains(&c)
                        || filters.title_changes_media_skip(c, title))
                {
                    return Ok((Outcome::Renamed, None, None, None));
                }
            }
            // Another writer added the row, with the name it saw. Only a row
            // without one gets the name that an earlier update told.
            if let Some(known) = known
                && let Some(told) = unstored.take()
            {
                if match_name(&known).is_some() {
                    return Ok((Outcome::Renamed, None, None, None));
                }
                let (_, title, first, last) = known;
                tx.mark(alone).await?;
                let written = tx.name_chat((a, c), told, [title, first, last]).await;
                lose("chat row", tx.settle(alone, written).await?);
            }
        }
        if !keeps_chat && (!edit || prior.is_none()) {
            let kind = peers.kind(c).map(|k| {
                if k.is_user {
                    "private"
                } else if k.is_group {
                    "group"
                } else {
                    "channel"
                }
            });
            let action_title = match incoming["action_type"].as_str() {
                Some("chat_edit_title" | "chat_create" | "channel_create") => {
                    incoming["new_title"].as_str()
                }
                _ => None,
            };
            // An earlier update can have told the name that this one lacks. It is
            // stored first, and this one then fills only what is still empty.
            let nameless = !has_name(&identity) && identity["title"].is_null();
            let earlier = unstored
                .filter(|_| action_title.is_none() && (nameless || identity["min"] == true));
            let mut identity = identity;
            if earlier.is_some() {
                identity["min"] = true.into();
            }
            // The envelope has the newest title. An old rename can be replayed.
            let title = identity["title"].as_str().or(action_title);
            let clean = |s| clean::text(pg, s, 255);
            let title = title.map(clean);
            tx.mark(alone).await?;
            let written = async {
                if let Some(told) = earlier {
                    let title = told["title"].as_str().map(clean);
                    tx.chat((a, c), kind, title.as_deref(), told, now).await?;
                }
                tx.chat((a, c), kind, title.as_deref(), &identity, now)
                    .await
            }
            .await;
            let code = tx.settle(alone, written).await?;
            if code.is_some() {
                // The message needs the chat, but not the names in it.
                tx.chat((a, c), kind, None, &Value::Null, now).await?;
            }
            lose("chat row", code);
            if !service && sender.is_some_and(|s| s > 0) && !user.is_null() {
                tx.mark(alone).await?;
                let written = tx.profile(&user, &profile(&user), now).await;
                lose("sender row", tx.settle(alone, written).await?);
            }
        }
        let (mut storage, mut replaced) = (None, false);
        if let Some((file, replacing)) = file {
            tx.mark(alone).await?;
            let found = self
                .prepare_media(&mut tx, *msg, edit && prior.is_some(), file, replacing)
                .await
                .map(|found| (storage, replaced) = found);
            lose("file row", tx.settle(alone, found).await?);
        }
        // Only a new row, or a new message that is delivered again, takes a name.
        let mut stored = match &prior {
            None => Some(Stored {
                created: now,
                sender_name: None,
                own_text: !text.is_empty(),
            }),
            Some(p) => p.7.filter(|_| !edit).map(|created| Stored {
                created,
                sender_name: p.6.clone().filter(|n| !n.is_empty()),
                own_text: !text.is_empty() && p.0.as_deref() == Some(text),
            }),
        };
        let mut forward = None;
        let outcome = if let Some(prior) = prior {
            let update = self.update_text(&mut tx, msg, row, prior, edit, Some(replaced));
            let Some((outcome, source)) = update.await? else {
                return Ok((Outcome::Unchanged, None, None, None));
            };
            forward = Some(source);
            outcome
        } else {
            // Store the sender name the receiving account saw. As in 9.x, a
            // sender that the update reports as deleted has none.
            let mut sender_name = row["sender_name"].as_str().map(str::to_owned);
            if sender_name.is_none()
                && user["deleted"] != true
                && let Some(uid) = sender.filter(|id| *id > 0)
            {
                let known: Option<(Option<String>, Option<String>, Option<String>)> = rows!(
                    &mut tx,
                    fetch_optional,
                    "SELECT first_name,last_name,username FROM chats
                     WHERE account_id=$1 AND id=$2 AND type='private'",
                    a,
                    uid
                );
                if let Some((first, last, username)) = known {
                    sender_name = ta_messages::sender_display_name(&json!({
                        "first_name": first, "last_name": last, "username": username
                    }));
                }
            }
            // A channel post, an anonymous admin's message or a message sent as
            // a channel comes from a chat. The update can leave its details out.
            if sender_name.is_none()
                && let Some(from) = sender.filter(|id| *id < 0)
            {
                let title: Option<(Option<String>,)> = rows!(
                    &mut tx,
                    fetch_optional,
                    "SELECT title FROM chats WHERE account_id=$1 AND id=$2",
                    a,
                    from
                );
                sender_name = title.and_then(|(title,)| {
                    ta_messages::sender_display_name(&json!({"title": title}))
                });
            }
            write!(&mut tx,"INSERT INTO messages(account_id,chat_id,id,sender_id,sender_name,date,text,reply_to_msg_id,
                    reply_to_top_id,edit_date,edit_hide,raw_data,created_at,is_outgoing,is_pinned,forward_from_id)
                    VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,0,$15)",a,c,id,sender,sender_name.as_deref(),
                    Stamp(msg.date()),text,reply,msg.topic(),msg.edit_date().map(Stamp),(!service).then_some(hidden),archive_json(incoming),Stamp(now),outgoing,row["forward_from_id"].as_i64());
            if let Some(stored) = &mut stored {
                stored.sender_name = sender_name;
            }
            Outcome::Inserted
        };
        // A file that downloads later: its row commits with the message, so
        // whatever stops the download, the retry pass finds it.
        if let (Some((file, _)), Some(row_id)) = (file, storage.clone())
            && self.files.worker.is_none()
            && file.wanted(&self.config, c)
        {
            let attr = |k: &str| file.attrs[k].as_i64().and_then(|v| i32::try_from(v).ok());
            tx.mark(alone).await?;
            let written: Result<()> = async {
                write!(&mut tx,"INSERT INTO media(account_id,id,chat_id,message_id,type,telegram_file_id,file_name,file_size,
                    mime_type,width,height,duration,downloaded,created_at)
                    VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,0,$13) ON CONFLICT(account_id,id) DO NOTHING",
                    a,row_id,c,id,file.kind,&file.id,&file.name,file.attrs["file_size"].as_i64(),
                    file.attrs["mime_type"].as_str(),attr("width"),attr("height"),attr("duration"),Stamp(now));
                Ok(())
            }
            .await;
            let code = tx.settle(alone, written).await?;
            if code.is_some() {
                // Without a row there is nothing to download into.
                storage = None;
            }
            lose("file row", code);
        }
        for doc in ta_messages::custom_emoji_ids_from_entities(&incoming["entities"]) {
            tx.emoji(doc).await?
        }
        if let Some(cut) = cut {
            let key = self.cut_prefix() + &cut.name((c, id));
            let held: Option<(String,)> = rows!(
                &mut tx,
                fetch_optional,
                "SELECT value FROM metadata WHERE key=$1",
                &key
            );
            if !held.is_some_and(|(value,)| self.delivered_again(&value, cut)) {
                write!(
                    &mut tx,
                    "INSERT INTO metadata(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    key,
                    cut.encode()
                );
            }
        } else if edit
            && !matches!(outcome, Outcome::Held)
            && row["text_may_be_truncated"] != true
            && let Message::Regular(m) = msg
        {
            // A cut one of the same second is out of date.
            write!(
                &mut tx,
                "DELETE FROM metadata WHERE key=$1",
                self.cut_prefix() + &Cut::new(m, edit).name((c, id))
            );
        }
        tx.commit().await?;
        Ok((outcome, storage, stored, forward))
    }

    /// An earlier start stored this same part, and stopped before it confirmed
    /// the update. Telegram then sends the update again. Both requests ask for
    /// one text, so the first answer counts.
    fn delivered_again(&self, held: &str, cut: &Cut) -> bool {
        let own = cut.encode();
        let (mut held, mut own) = (held.splitn(4, ':'), own.splitn(4, ':'));
        (0..3).all(|_| held.next() == own.next())
            && held
                .next()
                .and_then(|update| update.split('.').next()?.parse::<i64>().ok())
                .is_none_or(|receipt| receipt < self.opened.number)
    }

    fn cut_prefix(&self) -> String {
        key("listener_rich", self.account_id()) + ":"
    }

    /// The cut texts that an earlier run left, as many as the queue takes. The
    /// others wait for the next start.
    pub(super) async fn restore_cuts(&self) -> Result<Vec<((i64, i64), Cut)>> {
        let prefix = self.cut_prefix();
        let rows: Vec<(String, String)> = read!(
            self.db,
            fetch_all,
            "SELECT key,value FROM metadata WHERE key LIKE $1 ORDER BY key LIMIT $2",
            format!("{prefix}%"),
            crate::downloads::LIMIT as i64
        );
        let cut = |(key, value): &(String, String)| Cut::decode(key.strip_prefix(&prefix)?, value);
        Ok(rows.iter().filter_map(cut).collect())
    }

    /// Put the whole text in place of the cut one, or of the text before that
    /// edit, and forget the journal row. A message that is gone or that has a
    /// later edit stays as it is. So does all of it once another edit of the
    /// same second took the row over or removed it.
    pub(super) async fn fill_text(
        &self,
        (c, id): (i64, i64),
        cut: &Cut,
        full: Option<Message<'_>>,
        row: &Value,
    ) -> Result<(Outcome, Option<Forward>)> {
        let a = self.account_id();
        let key = self.cut_prefix() + &cut.name((c, id));
        let mut tx = self.writer().await?;
        let held: Option<(String,)> = rows!(
            &mut tx,
            fetch_optional,
            "SELECT value FROM metadata WHERE key=$1",
            &key
        );
        let prior = tx.prior(a, (c, id)).await?;
        // An empty text that still waits for its own rest is not removed.
        let removed = prior.as_ref().is_some_and(|(text, _, _, _, raw, ..)| {
            let raw = raw.as_deref().and_then(|s| clean::read_json(s).ok());
            text.as_deref().unwrap_or_default().is_empty()
                && raw.is_none_or(|raw| raw["rich_message"]["part"] != true)
        });
        let mut outcome = if removed {
            Outcome::Removed
        } else {
            Outcome::Missing
        };
        if held.is_none_or(|(value,)| value != cut.encode() && !self.delivered_again(&value, cut)) {
            return Ok((outcome, None));
        }
        let mut forward = None;
        if let (Some(msg), Some(prior)) = (full, prior) {
            let update = self.update_text(&mut tx, &msg, row, prior, cut.edit, None);
            let (done, source) = update.await?.unzip();
            forward = source;
            match done.unwrap_or(Outcome::Unchanged) {
                // The journal row stays, so the next start tries again.
                Outcome::Held => return Ok((Outcome::Unchanged, None)),
                Outcome::Unchanged if removed => {}
                done => outcome = done,
            }
            for doc in ta_messages::custom_emoji_ids_from_entities(&row["raw_data"]["entities"]) {
                tx.emoji(doc).await?
            }
        }
        write!(&mut tx, "DELETE FROM metadata WHERE key=$1", &key);
        tx.commit().await?;
        Ok((outcome, forward))
    }

    /// None when a service message meets a row that is not about the same
    /// action. Then nothing of it is stored. `replaced` says whether an update
    /// replaced the file. Without it, the text is the fetched rest of a cut one.
    async fn update_text(
        &self,
        tx: &mut Tx,
        msg: &Message<'_>,
        row: &Value,
        prior: Prior,
        edit: bool,
        replaced: Option<bool>,
    ) -> Result<Option<(Outcome, Forward)>> {
        let (old, date, edited, hidden, raw, sender_id, sender_name, _, out, from) = prior;
        let (a, c, id) = (self.account_id(), msg.chat(), msg.id());
        let text = row["text"].as_str().unwrap_or_default();
        let old_text = old.as_deref().unwrap_or_default();
        let incoming = &row["raw_data"];
        let mut archived: Option<Value> = match raw.as_deref() {
            None | Some("") => Some(json!({})),
            Some(s) => clean::read_json(s).ok().filter(Value::is_object),
        };
        let pg = self.db.is_postgres();
        if let Some(raw) = &mut archived {
            clean::json(pg, raw);
        }
        let previous = archived.clone().unwrap_or_default();
        let same = |key| previous[key] == incoming[key];
        // An import stores no action, and a migration must still reach its row.
        let imported_migration = previous["action_type"].is_null()
            && matches!(
                incoming["action_type"].as_str(),
                Some("chat_migrate_to" | "channel_migrate_from")
            );
        if msg.service().is_some()
            && !imported_migration
            && !(same("service_type") && same("action_type"))
        {
            return Ok(None);
        }
        let entities_changed =
            previous.get("entities").is_some() && previous["entities"] != incoming["entities"];
        let rich_changed = previous.get("rich_message").is_some()
            && previous["rich_message"] != incoming["rich_message"];
        let stamp = msg.edit_date();
        let partial = row["text_may_be_truncated"] == true && old_text.starts_with(text);
        let text = if partial { old_text } else { text };
        let completed = previous["rich_message"]["part"] == true
            // A whole tree has no such key.
            && incoming["rich_message"].is_object()
            && incoming["rich_message"]["part"] != true
            && stamp == edited
            && text.starts_with(old_text)
            // An update with more text or another format is an edit of its own.
            && (replaced.is_none() || (text == old_text && !entities_changed));
        let apply = completed
            || (replaced == Some(true) && stamp > edited && text == old_text)
            || !partial
                && if text != old_text {
                    // A fetched rest never fills a text that a later edit removed.
                    (!edit && old_text.is_empty() && (replaced.is_some() || stamp >= edited))
                        || (stamp >= edited && (edit || stamp.is_some()))
                } else {
                    row["edit_hide"] != 1
                        && stamp.is_some()
                        && ((stamp > edited && (entities_changed || rich_changed))
                            || (edit && stamp == edited && entities_changed))
                };
        let since = if hidden == Some(1) {
            date
        } else {
            edited.unwrap_or(date)
        };
        // Without a version of it, the old text stays with its format and its edit
        // date. The next backup asks for the message again.
        let mut held = false;
        if apply && !completed {
            write!(tx, "SAVEPOINT message_version");
            let kept: Result<()> = async {
                let mut payload = json!({"chat_id":c,"date":since.format("%FT%T%.6f").to_string(),"message_id":id,"text":old});
                payload.sort_all_objects();
                let entities = previous
                    .get("entities")
                    .filter(|v| v.as_array().is_some_and(|spans| !spans.is_empty()));
                let rich = previous.get("rich_message").filter(|v| v.is_object());
                // The frozen hash first. A state that differs only in its
                // formatting has the same one, so salt that collision with the
                // entities, and the next one with the block tree too.
                for level in 0..3 {
                    if level > 0 {
                        // Earlier releases salted with the archived value as it
                        // is, an empty list included. Another value here would
                        // store their versions a second time.
                        payload["entities"] = previous["entities"].clone();
                        if level == 2 {
                            payload["rich_message"] = json!(rich);
                        }
                        payload.sort_all_objects();
                    }
                    let hash = hex::encode(Sha256::digest(payload.to_string()));
                    let added = changed!(tx,"INSERT INTO message_versions(account_id,chat_id,message_id,text,date,change_hash,captured_at,entities,rich_message,source)
                        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'listener') ON CONFLICT(account_id,change_hash) DO NOTHING",
                        a,c,id,old.as_deref(),Stamp(since),&hash,Stamp(ta_clock::now().naive_utc()),
                        entities.map(archive_json),rich.map(archive_json));
                    if added > 0 || level == 2 {
                        break;
                    }
                    type Kept = (Option<String>, Option<String>, Option<String>);
                    let (prior, tree, source): Kept = rows!(
                        tx,
                        fetch_one,
                        "SELECT entities,rich_message,source FROM message_versions WHERE account_id=$1 AND change_hash=$2",
                        a,
                        &hash
                    );
                    let parse =
                        |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok());
                    if source.is_none()
                        || (parse(prior).as_ref() == entities && parse(tree).as_ref() == rich)
                    {
                        break;
                    }
                }
                Ok(())
            }
            .await;
            if let Err(e) = kept {
                held = true;
                write!(tx, "ROLLBACK TO SAVEPOINT message_version");
                ta_say::say!(
                    Warn,
                    "db.adapter",
                    "Could not record a message version ({e}); the message keeps its old text"
                );
            }
            write!(tx, "RELEASE SAVEPOINT message_version");
            if held {
                write!(
                    tx,
                    "INSERT INTO metadata(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    format!("{}{c}:{id}", ta_backup::held_edit_prefix(a)),
                    ta_clock::now().naive_utc().format("%FT%T%.6f").to_string()
                );
            }
        }
        let apply = apply && !held;
        if let Some(raw) = archived.as_mut() {
            if !partial && !held && (apply || text == old_text) {
                for key in ["entities", "rich_message"] {
                    if apply || (raw.get(key).is_none() && incoming[key] != json!([])) {
                        if incoming[key].is_null() {
                            raw.as_object_mut().unwrap().remove(key);
                        } else {
                            raw[key] = incoming[key].clone()
                        }
                    }
                }
            }
            // An update says again where a forward came from, but not always its
            // name. It fills what the row lacks. What was stored first stays, and
            // the name and the message of another source never go beside its id.
            let other = from
                .zip(row["forward_from_id"].as_i64())
                .is_some_and(|(stored, new)| stored != new);
            for key in ["forward_from_name", "forward_origin"] {
                let empty = raw
                    .get(key)
                    .is_none_or(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()));
                if let Some(value) = incoming.get(key).filter(|_| empty && !other) {
                    raw[key] = value.clone();
                }
            }
            if !edit {
                for (k, v) in incoming.as_object().unwrap() {
                    match k.as_str() {
                        "poll" | "webpage" | "entities" | "rich_message" | "forward_from_name"
                        | "forward_origin" => {}
                        "geo_live" => raw[k] = ta_messages::merge_geo_live(&raw[k], v),
                        _ => raw[k] = v.clone(),
                    }
                }
            }
            if raw != &previous {
                write!(
                    tx,
                    "UPDATE messages SET raw_data=$4 WHERE account_id=$1 AND chat_id=$2 AND id=$3",
                    a,
                    c,
                    id,
                    archive_json(raw)
                );
            }
        }
        let told = row["forward_from_id"].as_i64().filter(|_| from.is_none());
        if let Some(origin) = told {
            write!(
                tx,
                "UPDATE messages SET forward_from_id=$4
                 WHERE account_id=$1 AND chat_id=$2 AND id=$3",
                a, c, id, origin
            );
        }
        let archived = archived.unwrap_or_default();
        let mut source = Map::new();
        if let Some(from) = from.or(told) {
            source.insert("forward_from_id".into(), from.into());
        }
        for key in ["forward_from_name", "forward_origin"] {
            if !archived[key].is_null() {
                source.insert(key.into(), archived[key].clone());
            }
        }
        let (edited, hidden) = if apply && !completed {
            (stamp.or(edited), Some(i32::from(row["edit_hide"] == 1)))
        } else {
            (edited, hidden)
        };
        let mut alone = json!({"chat_id":c,"message_id":id,
            "new_text":if apply { text } else { old_text },
            "edit_date":edited.map(|d| d.format("%FT%T").to_string()),
            "edit_hide":hidden,"metadata_only":true});
        alone.as_object_mut().unwrap().extend(source.clone());
        let forward = Forward {
            added: told.is_some()
                || ["forward_from_name", "forward_origin"]
                    .iter()
                    .any(|key| archived[key] != previous[key]),
            source,
            alone,
        };
        if !apply {
            let outcome = if held {
                Outcome::Held
            } else {
                Outcome::Unchanged
            };
            return Ok(Some((outcome, forward)));
        }
        if completed {
            write!(
                tx,
                "UPDATE messages SET text=$4 WHERE account_id=$1 AND chat_id=$2 AND id=$3",
                a, c, id, text
            );
            return Ok(Some((Outcome::Completed, forward)));
        }
        write!(
            tx,
            "UPDATE messages SET text=$4,edit_date=$5,edit_hide=$6 WHERE account_id=$1 AND chat_id=$2 AND id=$3",
            a,
            c,
            id,
            text,
            edited.map(Stamp),
            hidden
        );
        let outcome = Outcome::Applied {
            preserved: partial.then(|| old_text.to_owned()),
            prior: Before {
                sender_id: sender_id
                    .filter(|id| *id != 0)
                    .or_else(|| row["sender_id"].as_i64()),
                sender_name,
                text: old,
                outgoing: out == Some(1),
                ..Before::default()
            },
        };
        Ok(Some((outcome, forward)))
    }
}

/// What the update says of this person or chat, as the archive stores it.
pub(super) fn identity(pg: bool, peers: &Peers<'_>, id: i64) -> Value {
    let mut fields = peers.identity(id);
    for value in fields
        .as_object_mut()
        .into_iter()
        .flat_map(|f| f.values_mut())
    {
        if let Value::String(s) = value {
            clean::fix(pg, s, 255);
        }
    }
    fields
}

fn name<'a>(user: &'a Value, field: &str) -> Option<&'a str> {
    user[field]
        .as_str()
        .filter(|s| user["deleted"] != true && !s.trim().is_empty())
}

/// Give a user the parts of the name that only the other one told.
pub(super) fn complete(user: &mut Value, told: &Value) {
    for field in ["username", "first_name", "last_name"] {
        if name(user, field).is_none()
            && let Some(part) = name(told, field)
        {
            user[field] = part.into();
        }
    }
}

/// Whether this user tells a part of the name.
pub(super) fn has_name(user: &Value) -> bool {
    ["first_name", "last_name"]
        .iter()
        .any(|field| name(user, field).is_some())
}

impl Listener<'_> {
    async fn prepare_media(
        &self,
        tx: &mut Tx,
        msg: Message<'_>,
        edit: bool,
        file: &Attachment,
        replacing: &HashSet<String>,
    ) -> Result<(Option<String>, bool)> {
        let (a, c, id) = (self.account_id(), msg.chat(), msg.id());
        let mut replaced = false;
        type MediaRow = (String, Option<String>, i32, Option<String>, Option<String>);
        let prior:Option<MediaRow>=rows!(tx,fetch_optional,
            "SELECT id,telegram_file_id,downloaded,type,file_name FROM media WHERE account_id=$1 AND chat_id=$2 AND message_id=$3
            ORDER BY downloaded DESC,id LIMIT 1",a,c,id);
        let mut storage = format!("{c}_{id}_{}", file.kind);
        if let Some((old, identity, downloaded, kind, name)) = prior {
            let current = ta_messages::stored_media_file_id(identity.as_deref(), name.as_deref());
            if current.is_some_and(|s| s != file.id) {
                if !edit
                    || msg.edit_date().is_none()
                    || (file.kind == "webpage" && kind.as_deref() == Some("webpage"))
                {
                    return Ok((None, false));
                }
                let (date, stamp, hidden): (Time, Option<Time>, Option<i32>) = rows!(
                    tx,
                    fetch_one,
                    "SELECT date,edit_date,edit_hide FROM messages WHERE account_id=$1 AND chat_id=$2 AND id=$3",
                    a,
                    c,
                    id
                );
                if msg.edit_date() < stamp
                    || (msg.edit_date() == stamp
                        && matches!(msg,Message::Regular(m) if m.edit_hide))
                {
                    return Ok((None, false));
                }
                replaced = true;
                let since = if hidden == Some(1) {
                    date
                } else {
                    stamp.unwrap_or(date)
                };
                let now = ta_clock::now().naive_utc();
                write!(tx,"INSERT INTO media_versions(account_id,chat_id,message_id,media_id,type,telegram_file_id,
                    file_path,file_name,file_size,mime_type,width,height,duration,content_hash,downloaded,download_date,
                    skip_reason,first_seen,date,captured_at,source)
                    SELECT account_id,chat_id,message_id,id,type,telegram_file_id,file_path,file_name,file_size,mime_type,
                    width,height,duration,content_hash,downloaded,download_date,skip_reason,created_at,$3,$4,'listener'
                    FROM media WHERE account_id=$1 AND id=$2",a,&old,Stamp(since),Stamp(now));
                let versions: Vec<(String,)> = rows!(
                    tx,
                    fetch_all,
                    "SELECT media_id FROM media_versions WHERE account_id=$1 AND chat_id=$2 AND message_id=$3",
                    a,
                    c,
                    id
                );
                let next = versions
                    .iter()
                    .filter_map(|(s,)| s.rsplit_once("_v")?.1.parse::<u64>().ok())
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1);
                storage.push_str(&format!("_v{next}"));
                write!(tx,"UPDATE media SET id=$3,type=$4,telegram_file_id=$5,file_path=NULL,file_name=NULL,file_size=NULL,
                    mime_type=NULL,width=NULL,height=NULL,duration=NULL,content_hash=NULL,downloaded=0,download_attempts=0,
                    skip_reason=NULL,download_date=NULL,created_at=$6 WHERE account_id=$1 AND id=$2",a,old,&storage,file.kind,&file.id,Stamp(now));
            } else {
                if kind.as_deref() != Some(file.kind) {
                    write!(
                        tx,
                        "UPDATE media SET type=$3 WHERE account_id=$1 AND id=$2",
                        a, &old, file.kind
                    );
                }
                if downloaded != 0 {
                    return Ok((None, false));
                }
                // An edit that keeps the file leaves a pending row to the
                // backup, unless this envelope's own replacement retries.
                if edit && !replacing.contains(&old) {
                    return Ok((None, false));
                }
                storage = old;
            }
        } else if edit {
            return Ok((None, false));
        }
        Ok((Some(storage), replaced))
    }
    /// The current media row in the shape of a live frame.
    pub(super) async fn media_row(&self, storage: &str) -> Result<Option<Value>> {
        type Row = (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<String>,
            Option<i32>,
            Option<i32>,
            Option<i32>,
            i32,
        );
        let row: Option<Row> = read!(
            self.db,
            fetch_optional,
            "SELECT id,type,file_path,file_name,file_size,mime_type,width,height,duration,downloaded
             FROM media WHERE account_id=$1 AND id=$2",
            self.account_id(),
            storage
        );
        Ok(row.map(|(id, kind, path, name, size, mime, width, height, duration, downloaded)| {
            json!({"id":id,"type":kind,"file_path":path,"file_name":name,"file_size":size,
                "mime_type":mime,"width":width,"height":height,"duration":duration,"downloaded":downloaded})
        }))
    }
}

impl Place<'_> {
    /// Whether this file's row, or the version an edit made of it, is still
    /// there and still waits for the file.
    pub(super) async fn waits(&self, storage: &str, file: &str) -> Result<bool> {
        let row: Option<(i32,)> = read!(
            self.db,
            fetch_optional,
            "SELECT 1 FROM media WHERE account_id=$1 AND id=$2 AND telegram_file_id=$3 AND downloaded=0
             UNION ALL SELECT 1 FROM media_versions
             WHERE account_id=$1 AND media_id=$2 AND telegram_file_id=$3 AND downloaded=0 LIMIT 1",
            self.account,
            storage,
            file
        );
        Ok(row.is_some())
    }

    /// Write the row of a downloaded file. None if the row is another file's
    /// by now, or its message is gone.
    pub(super) async fn record(
        &self,
        (c, id): (i64, i64),
        file: &Attachment,
        storage: &str,
        saved: &File,
    ) -> sqlx::Result<Option<Value>> {
        let a = self.account;
        let mut tx = writer(&self.db, a).await?;
        let current: Option<(String, Option<String>)> = rows!(
            &mut tx,
            fetch_optional,
            "SELECT id,telegram_file_id FROM media WHERE account_id=$1 AND chat_id=$2 AND message_id=$3 ORDER BY downloaded DESC,id LIMIT 1",
            a,
            c,
            id
        );
        if current.is_some_and(|(key, fid)| key != storage || fid.is_some_and(|s| s != file.id)) {
            // An edit replaced the file meanwhile. As in 9.x, the version
            // before the edit keeps the file it had.
            write!(&mut tx,"UPDATE media_versions SET file_path=$4,file_name=$5,file_size=$6,content_hash=$7,mime_type=$8,
                downloaded=1,download_date=$9,skip_reason=NULL
                WHERE account_id=$1 AND media_id=$2 AND telegram_file_id=$3 AND downloaded=0",
                a,storage,&file.id,&saved.path,&file.name,saved.bytes,&saved.hash,file.attrs["mime_type"].as_str(),
                Stamp(ta_clock::now().naive_utc()));
            tx.commit().await?;
            return Ok(None);
        }
        let attr = |k: &str| file.attrs[k].as_i64().and_then(|v| i32::try_from(v).ok());
        // The message can be deleted while its file downloads. Selecting from
        // messages then writes nothing, instead of an orphan or a foreign-key error.
        let saved_id: Option<(String,)> = rows!(&mut tx,fetch_optional,"INSERT INTO media(account_id,id,chat_id,message_id,type,telegram_file_id,file_path,file_name,
            file_size,mime_type,width,height,duration,content_hash,downloaded,download_date,created_at)
            SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,1,$15,$15
            FROM messages WHERE account_id=$1 AND chat_id=$3 AND id=$4
            ON CONFLICT(account_id,id) DO UPDATE SET type=$5,telegram_file_id=$6,file_path=$7,file_name=$8,file_size=$9,
            mime_type=$10,width=$11,height=$12,duration=$13,content_hash=$14,downloaded=1,download_date=$15,skip_reason=NULL
            WHERE media.chat_id=$3 AND media.message_id=$4 AND (media.telegram_file_id IS NULL OR media.telegram_file_id=$6) AND media.downloaded=0 RETURNING id",
            a,storage,c,id,file.kind,&file.id,&saved.path,&file.name,saved.bytes,file.attrs["mime_type"].as_str(),attr("width"),attr("height"),attr("duration"),&saved.hash,Stamp(ta_clock::now().naive_utc()));
        tx.commit().await?;
        if saved_id.is_none() {
            return Ok(None);
        }
        Ok(Some(
            json!({"id":storage,"type":file.kind,"file_path":saved.path,"file_name":file.name,"file_size":saved.bytes,
            "mime_type":file.attrs["mime_type"],"width":attr("width"),"height":attr("height"),"duration":attr("duration"),"downloaded":1}),
        ))
    }
}

// Keys include an explicit account delimiter so that, for example, the
// default account never reads a second account's snapshots on restart.
impl Listener<'_> {
    fn reaction_prefix(&self) -> String {
        ta_backup::listener_reaction_prefix(self.account_id())
    }

    /// Telegram does not repeat the reactions that came while this listener was
    /// away. Leave the time of its last sign of life and that of its return for
    /// the next backup, which reads the reactions of the recent messages once. An
    /// earlier absence that no backup has seen yet keeps its start. The new return
    /// tells a backup that what it read before misses this absence. The first
    /// start of all misses nothing.
    pub(super) async fn note_away(&self, now: DateTime<Utc>) -> Result<()> {
        if !self.config.base.listener.listen_reactions {
            return Ok(());
        }
        let account = self.account_id();
        let beat: Option<(Option<String>,)> = read!(
            self.db,
            fetch_optional,
            "SELECT value FROM metadata WHERE key=$1",
            key("listener_heartbeat", account)
        );
        let Some(beat) = beat.and_then(|(value,)| value) else {
            return Ok(());
        };
        let since = match DateTime::parse_from_rfc3339(&beat) {
            // One beat is late, or this process opens its listener again.
            Ok(at) if now.signed_duration_since(at) < AWAY => return Ok(()),
            Ok(at) => at.with_timezone(&Utc),
            // 9.x wrote its local time without a zone. This is another process.
            Err(_) => match Time::parse_from_str(&beat, "%FT%T%.f") {
                Ok(at) => at.and_utc().min(now),
                Err(_) => return Ok(()),
            },
        };
        let mut tx = self.writer().await?;
        let key = ta_backup::listener_away_key(account);
        let mark: Option<(Option<String>,)> = rows!(
            &mut tx,
            fetch_optional,
            "SELECT value FROM metadata WHERE key=$1",
            &key
        );
        let first = mark.and_then(|(mark,)| Some(mark?.split_once(' ')?.0.to_owned()));
        let since = first.unwrap_or_else(|| since.to_rfc3339());
        write!(
            &mut tx,
            "INSERT INTO metadata(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            key,
            format!("{since} {}", now.to_rfc3339())
        );
        Ok(tx.commit().await?)
    }

    pub(super) async fn journal_reactions(&self, incoming: &crate::Pending) -> Result<()> {
        let prefix = self.reaction_prefix();
        let mut tx = self.writer().await?;
        for ((chat, id), snapshot) in incoming {
            // Require a written row even if a database trigger skips an upsert.
            let _: (String,) = rows!(
                &mut tx,
                fetch_one,
                "INSERT INTO metadata(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value RETURNING key",
                format!("{prefix}{chat}:{id}"),
                snapshot.encode()?
            );
        }
        Ok(tx.commit().await?)
    }

    pub(super) async fn restore_reactions(&self) -> Result<crate::Pending> {
        let prefix = self.reaction_prefix();
        let rows: Vec<(String, Option<String>)> = read!(
            self.db,
            fetch_all,
            "SELECT key,value FROM metadata WHERE key LIKE $1 ORDER BY key",
            format!("{prefix}%")
        );
        let read = |key: &str, value: Option<String>| {
            let (chat, id) = key.strip_prefix(&prefix)?.split_once(':')?;
            let snapshot = crate::Snapshot::decode(&value?).ok()?;
            Some(((chat.parse().ok()?, id.parse().ok()?), snapshot))
        };
        let mut pending = crate::Pending::new();
        let mut damaged = Vec::new();
        for (key, value) in rows {
            match read(&key, value) {
                Some((message, snapshot)) => drop(pending.insert(message, snapshot)),
                None => damaged.push(key),
            }
        }
        // No later start could read them either.
        if !damaged.is_empty() {
            let mut tx = self.writer().await?;
            for key in &damaged {
                write!(&mut tx, "DELETE FROM metadata WHERE key=$1", key);
            }
            tx.commit().await?;
            ta_say::say!(
                Warn,
                "listener",
                "Removed {} stored reaction update(s) that cannot be read.",
                damaged.len()
            );
        }
        Ok(pending)
    }

    pub(super) async fn forget_reaction(
        &self,
        (chat, id): (i64, i64),
        snapshot: &crate::Snapshot,
    ) -> Result<()> {
        let mut tx = self.writer().await?;
        write!(
            &mut tx,
            "DELETE FROM metadata WHERE key=$1 AND value=$2",
            format!("{}{chat}:{id}", self.reaction_prefix()),
            snapshot.encode()?
        );
        Ok(tx.commit().await?)
    }
}
