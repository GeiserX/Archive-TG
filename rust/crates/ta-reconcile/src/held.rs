// SPDX-License-Identifier: GPL-3.0-or-later
//! Edits that the archive could not take, because no version of the old text
//! could be stored. The forward cursor has passed them, so ask for them by number.
use crate::{
    Changes, DeletionMode, ReadError, Result, Source, Store, Time, failed_batch, now, rich,
    store::tried, unread, wire,
};
use std::collections::BTreeMap;

/// Messages in one run. The others wait for the next.
const LIMIT: usize = 500;

const SCAN: &str = "Error checking edits that could not be stored before";

/// Those that failed in this run wait for the next one, and those that failed
/// last come after the others. Returns how many edits are stored now.
pub(super) async fn retry(
    store: &Store<'_>,
    source: &impl Source,
    chats: &[i64],
    started: Time,
) -> Result<usize> {
    let started = tried(started);
    let mut held = store.held().await?;
    held.retain(|(chat, _, last)| *last < started && chats.contains(chat));
    held.sort_by(|a, b| a.2.cmp(&b.2));
    held.truncate(LIMIT);
    let mut by_chat = BTreeMap::<i64, Vec<(i32, String)>>::new();
    for (chat, id, last) in held {
        if let Ok(id) = i32::try_from(id) {
            by_chat.entry(chat).or_default().push((id, last));
        }
    }
    let mut changes = Changes::default();
    let mut expansion = rich::Expansion::default();
    for (chat, rows) in by_chat {
        let Ok(peer) = source.resolve(chat).await else {
            store.postpone(chat, &rows).await?;
            continue;
        };
        for start in (0..rows.len()).step_by(100) {
            let waiting = &rows[start..];
            let rows = &waiting[..waiting.len().min(100)];
            let ids: Vec<i32> = rows.iter().map(|(id, _)| *id).collect();
            let reply = match source.lookup(peer, &ids, false).await {
                Ok(reply) => reply,
                // The client has logged the pause.
                Err(ReadError::Flood { .. } | ReadError::Stopped) => return Ok(changes.edited),
                Err(e) => {
                    unread(SCAN, &e);
                    store.postpone(chat, waiting).await?;
                    break;
                }
            };
            let observed = now();
            let mut batch = wire::batch(peer, &ids, &reply);
            batch.held = true;
            // A deletion is not for this step. No edit comes for such a message.
            let mut settled = std::mem::take(&mut batch.deleted);
            settled.extend(batch.present.iter().map(|m| m.id()));
            let applied: Result<()> = async {
                expansion.complete(store, source, peer, &mut batch).await?;
                store
                    .apply(chat, batch, DeletionMode::Soft, observed, &mut changes)
                    .await?;
                // An edit that failed again has a new value and stays.
                for (id, last) in rows.iter().filter(|(id, _)| settled.contains(id)) {
                    let prefix = ta_backup::held_edit_prefix(store.account);
                    store.forget(&format!("{prefix}{chat}:{id}"), last).await?;
                }
                Ok(())
            }
            .await;
            if let Err(e) = applied {
                failed_batch(SCAN, e);
                // This write also tells a lost database, which ends this step,
                // from an error in one chat.
                store.postpone(chat, waiting).await?;
                break;
            }
        }
    }
    Ok(changes.edited)
}
