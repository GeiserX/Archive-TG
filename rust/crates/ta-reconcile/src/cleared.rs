// SPDX-License-Identifier: GPL-3.0-or-later
//! Telegram returns the messages of a cleared history exactly as deleted ones.
//! Many people clear a chat because the archive has it, so DELETION_MODE=hard
//! must not remove what they wanted to keep.
use crate::{Result, Source, Store, wire};
use std::collections::BTreeMap;
use ta_telegram::{Error, PeerRef, Result as Read};

/// The last message that was cleared, or None when the missing messages of
/// `batch` were deleted one by one. "Clear history" removes everything up to a
/// message, so a missing message above one that is still there was deleted.
/// Without one below it, a sample of the whole chat decides: when more than
/// half of the archived messages are gone from the start, it was cleared.
pub(crate) async fn find(
    store: &Store<'_>,
    source: &impl Source,
    peer: PeerRef,
    batch: &wire::Batch<'_>,
) -> Result<Read<Option<i32>>> {
    let chat = peer.id.bot_api_dialog_id_unchecked();
    let key = format!("history_cleared:{}:{chat}", store.account);
    // A run checks only a part of a long chat. The next ones must decide alike.
    let known: Option<i32> = store.meta(&key).await?.and_then(|id| id.parse().ok());
    let newest = |ids: &[i32], first: Option<i32>| {
        let below = |id: &i32| first.is_none_or(|first| *id < first);
        ids.iter().copied().filter(below).max()
    };
    let present = batch.present.iter().map(|m| m.id()).min();
    let Some(last) = newest(&batch.deleted, present).filter(|&id| Some(id) > known) else {
        return Ok(Ok(known));
    };
    let (total, mut ids) = store.sample(chat).await?;
    ids.retain(|id| !batch.deleted.contains(id) && batch.present.iter().all(|m| m.id() != *id));
    let (mut first, mut last) = (present, last);
    if !ids.is_empty() {
        let reply = match source.lookup(peer, &ids, false).await {
            Ok(reply) => reply,
            Err(e) => return Ok(Err(e)),
        };
        let sample = wire::batch(peer, &ids, &reply);
        if sample.unknown > 0 {
            return Ok(Err(Error::Invalid("history sample")));
        }
        first = sample.present.iter().map(|m| m.id()).chain(first).min();
        match newest(&sample.deleted, first).max(newest(&batch.deleted, first)) {
            Some(id) => last = id,
            None => return Ok(Ok(known)),
        }
    }
    let (gone,) = store.live(chat, last).await?;
    if gone < 2 || gone * 2 <= total {
        return Ok(Ok(known));
    }
    // A failed batch or a rotation can leave the boundary between samples.
    // Find it before marking any rows. After that, the cleared rows no longer
    // count as live and the next pass could hard-delete the end of the prefix.
    while first.is_none_or(|id| id - last > 1) {
        let mut gap = store.ids(chat, None, None, first, 100, false).await?;
        gap.retain(|&id| id > last);
        if gap.is_empty() {
            break;
        }
        let reply = match source.lookup(peer, &gap, false).await {
            Ok(reply) => reply,
            Err(e) => return Ok(Err(e)),
        };
        let edge = wire::batch(peer, &gap, &reply);
        if edge.unknown > 0 {
            return Ok(Err(Error::Invalid("history boundary")));
        }
        first = edge.present.iter().map(|m| m.id()).min();
        if let Some(id) = newest(&edge.deleted, first) {
            last = id;
            break;
        }
    }
    store.save_meta(&key, last.to_string()).await?;
    Ok(Ok(Some(last)))
}

pub(crate) fn log(cleared: &BTreeMap<i64, usize>) {
    if cleared.is_empty() {
        return;
    }
    ta_say::say!(
        Warn,
        "telegram_backup",
        "Most messages of {} chat(s) are gone from Telegram at once, as after \"Clear history\". DELETION_MODE=hard did not remove them: {} message(s) stay in the archive, marked as deleted",
        cleared.len(),
        cleared.values().sum::<usize>()
    );
}
