// SPDX-License-Identifier: GPL-3.0-or-later
//! Account-scoped discovery, profile enrichment and gap recovery.
use crate::{dialogs::Dialog, migrations};
use sqlx::Acquire;
use ta_backup::{NameGuard, Result};
use ta_config::Ids;
use ta_db::{Database, SenderProfile, Stamp, StoredName, begin_write, clean, fill, update};

pub(crate) struct Store {
    pub db: Database,
    pub account: i32,
}

macro_rules! with_pool {
    ($db:expr, $pool:ident, $body:expr) => {
        match &$db {
            Database::Sqlite($pool) => $body,
            Database::Postgres($pool) => $body,
        }
    };
}

impl Store {
    fn followed_key(&self) -> String {
        if self.account == 1 {
            "followed_migrations".into()
        } else {
            format!("followed_migrations_account_{}", self.account)
        }
    }

    pub async fn followed(&self, enabled: bool) -> Result<Ids> {
        if !enabled {
            return Ok(Ids::new());
        }
        let raw: Option<String> = with_pool!(
            self.db,
            p,
            sqlx::query_scalar::<_, Option<String>>("SELECT value FROM metadata WHERE key=$1")
                .bind(self.followed_key())
                .fetch_optional(p)
                .await?
                .flatten()
        );
        Ok(raw
            .as_deref()
            .map(migrations::parse_followed)
            .unwrap_or_default())
    }

    pub async fn save_followed(&self, ids: &Ids) -> Result<()> {
        // Re-read under the row write lock. A failed initial read or an
        // intervening adoption must not silently replace other decisions.
        with_pool!(self.db, p, {
            let mut tx = begin_write(p).await?;
            let key = self.followed_key();
            let previous: Option<String> = sqlx::query_scalar(
                "INSERT INTO metadata(key,value) VALUES($1,'[]')
                 ON CONFLICT(key) DO UPDATE SET value=metadata.value RETURNING value",
            )
            .bind(&key)
            .fetch_one(&mut *tx)
            .await?;
            let mut merged = previous
                .as_deref()
                .map(migrations::parse_followed)
                .unwrap_or_default();
            merged.extend(ids);
            sqlx::query("UPDATE metadata SET value=$1 WHERE key=$2")
                .bind(serde_json::json!(merged).to_string())
                .bind(key)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
        });
        Ok(())
    }

    pub async fn migration_markers(&self) -> Result<Vec<(i64, i64)>> {
        let rows: Vec<(i64, String)> = with_pool!(
            self.db,
            p,
            sqlx::query_as(
                r#"SELECT chat_id,raw_data FROM messages
                WHERE account_id=$1 AND chat_id<0 AND chat_id>-1000000000000
                  AND raw_data LIKE '%"chat_migrate_to"%'
                ORDER BY chat_id,id"#
            )
            .bind(self.account)
            .fetch_all(p)
            .await?
        );
        Ok(rows
            .into_iter()
            .filter_map(|(old, raw)| migrations::marker(old, &raw))
            .collect())
    }

    pub async fn chat_kinds(&self) -> Result<Vec<(i64, String)>> {
        Ok(with_pool!(
            self.db,
            p,
            sqlx::query_as("SELECT id, type FROM chats WHERE account_id=$1")
                .bind(self.account)
                .fetch_all(p)
                .await?
        ))
    }

    #[cfg(test)]
    pub async fn chat_ids(&self) -> Result<Ids> {
        Ok(self
            .chat_kinds()
            .await?
            .into_iter()
            .map(|(id, _)| id)
            .collect())
    }

    pub async fn chats(&self) -> Result<Vec<(i64, String, i32, i32)>> {
        Ok(with_pool!(
            self.db,
            p,
            sqlx::query_as(
                "SELECT c.id,c.type,c.is_archived,COALESCE(u.is_bot,0) FROM chats c
             LEFT JOIN users u ON u.id=c.id WHERE c.account_id=$1 ORDER BY c.id"
            )
            .bind(self.account)
            .fetch_all(p)
            .await?
        ))
    }

    /// Only the name of a stored chat. This never adds a chat. It replaces only
    /// the name that `seen` holds: another one was stored since and is newer.
    pub async fn rename(&self, chat: i64, d: &Dialog, seen: &mut StoredName) -> Result<()> {
        let pg = self.db.is_postgres();
        let name = |s: &str| clean::text(pg, s, 255).to_string();
        let mut new = seen.clone();
        let (sql, [first, last], [old_first, old_last]) = if d.category() == "private" {
            new.first_name = Some(name(&d.name));
            new.last_name = d.last.as_deref().map(name);
            (
                "UPDATE chats SET first_name=$3,last_name=$4 WHERE account_id=$1 AND id=$2
                 AND first_name IS NOT DISTINCT FROM $5 AND last_name IS NOT DISTINCT FROM $6",
                [&new.first_name, &new.last_name],
                [&seen.first_name, &seen.last_name],
            )
        } else {
            new.title = Some(name(&d.name));
            (
                "UPDATE chats SET title=COALESCE($3,$4) WHERE account_id=$1 AND id=$2
                 AND title IS NOT DISTINCT FROM COALESCE($5,$6)",
                [&new.title, &None],
                [&seen.title, &None],
            )
        };
        let changed = with_pool!(self.db, p, {
            let mut tx = begin_write(p).await?;
            let done = sqlx::query(sql)
                .bind(self.account)
                .bind(chat)
                .bind(first)
                .bind(last)
                .bind(old_first)
                .bind(old_last)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            done.rows_affected()
        });
        if changed > 0 {
            *seen = new;
        }
        Ok(())
    }

    /// The details of a stored chat. As in `rename`, the first and last name
    /// change only together, and only while they are still the ones in `seen`, or
    /// while there is no name when `seen` has no row.
    pub async fn describe(
        &self,
        chat: i64,
        d: &Dialog,
        seen: NameGuard<'_>,
        details: Option<(Option<String>, Option<i32>)>,
    ) -> Result<()> {
        let private = d.category() == "private";
        let (guard, stored) = seen.parts();
        let known = details.is_some();
        let (mut description, count) = details.unwrap_or_default();
        let pg = self.db.is_postgres();
        if let Some(text) = &mut description {
            clean::fix(pg, text, usize::MAX);
        }
        let deleted = d.deleted.then(|| ta_clock::now().naive_utc());
        // Any other chat has no person, and its row keeps these fields.
        let person = if private {
            SenderProfile {
                first: Some(d.name.clone()),
                last: d.last.clone(),
                username: d.username.clone(),
                phone: d.phone.clone(),
                bot: d.kind.is_bot,
                deleted: d.deleted,
                partial: d.partial,
            }
        } else {
            SenderProfile::default()
        };
        let ([first, last, username, phone], mode) = person.stored(pg);
        with_pool!(self.db, p, {
            let mut tx = begin_write(p).await?;
            sqlx::query(concat!(
                "UPDATE chats SET
                first_name=CASE WHEN $13=0 OR ($13=1 AND COALESCE(first_name,'')=''
                    AND COALESCE(last_name,'')='') OR ($13=2 AND first_name IS NOT DISTINCT FROM $14
                    AND last_name IS NOT DISTINCT FROM $15) THEN ",
                update!("first_name", "$12", "$3", "first_name"),
                " ELSE first_name END,
                last_name=CASE WHEN $13=0 OR ($13=1 AND COALESCE(first_name,'')=''
                    AND COALESCE(last_name,'')='') OR ($13=2 AND first_name IS NOT DISTINCT FROM $14
                    AND last_name IS NOT DISTINCT FROM $15) THEN ",
                update!("last_name", "$5", "$3", "last_name"),
                " ELSE last_name END,
                username=",
                update!("username", "$4", "$3", "username"),
                ",
                phone=",
                update!("phone", "$6", "$3", "COALESCE(NULLIF($6,''),phone)"),
                ",
                account_deleted_at=COALESCE(account_deleted_at,$7),
                participants_count=COALESCE($8,participants_count),is_archived=$9,
                description=CASE WHEN $10=1 THEN $11 ELSE description END
                WHERE account_id=$1 AND id=$2"
            ))
            .bind(self.account)
            .bind(chat)
            .bind(mode)
            .bind(username)
            .bind(last)
            .bind(&phone)
            .bind(deleted.map(Stamp))
            .bind(count)
            .bind(i32::from(d.archived))
            .bind(i32::from(known))
            .bind(&description)
            .bind(first)
            .bind(guard)
            .bind(stored.and_then(|s| s.first_name.as_deref()))
            .bind(stored.and_then(|s| s.last_name.as_deref()))
            .execute(&mut *tx)
            .await?;
            // A deleted account sends no more messages, so no sender write
            // will record the deletion. As in 9.x, the dialog records it on
            // the users row, keeps the archived names, and keeps the phone
            // unless the dialog carries one. Other profiles come from senders.
            if private && let Some(now) = deleted {
                // It is best effort there and never costs the chat its messages.
                let mut row = tx.begin().await?;
                match person.save(&mut *row, chat, Stamp(now)).await {
                    Ok(_) => row.commit().await?,
                    Err(e) => {
                        row.rollback().await?;
                        let e = ta_backup::Error::from(e);
                        ta_say::say!(
                            Warn,
                            "telegram_backup",
                            "Could not record the deleted account on its user row: {e}"
                        );
                    }
                }
            }
            tx.commit().await?;
        });
        Ok(())
    }
}
