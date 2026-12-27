// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    Error, ReadError, Result, Source, Store, Time, now,
    store::{Rest, tried},
    wire,
};
use std::time::Duration;
use ta_telegram::{PeerRef, tl::enums as e};
use tokio::time::Instant;

#[derive(Default)]
pub(super) struct Expansion {
    paused_until: Option<Instant>,
}

impl Expansion {
    // Share the optional read's cooldown across both scans. No writer lock
    // spans an RPC and only a verified tree can change the original reply.
    pub async fn complete(
        &mut self,
        store: &Store<'_>,
        source: &impl Source,
        peer: PeerRef,
        batch: &mut wire::Batch<'_>,
    ) -> Result<()> {
        for &row in &batch.present {
            if self
                .paused_until
                .is_some_and(|until| Instant::now() < until)
            {
                break;
            }
            let e::Message::Message(m) = row else {
                continue;
            };
            let Some(tree @ e::RichMessage::Message(part)) = &m.rich_message else {
                continue;
            };
            let Some(edit) = wire::edit_date(m) else {
                continue;
            };
            if !part.part
                || !m.message.is_empty()
                || !store
                    .needs_edit(peer.id.bot_api_dialog_id_unchecked(), m.id, edit)
                    .await?
            {
                continue;
            }
            let reply = match source.rich(peer, m.id).await {
                Ok(reply) => reply,
                Err(ReadError::Flood { seconds, .. }) => {
                    // The client has logged the pause.
                    self.paused_until = Some(Instant::now() + Duration::from_secs(seconds.into()));
                    break;
                }
                Err(ReadError::Stopped) => continue,
                Err(e) => {
                    ta_capture::rich_failed(&e);
                    continue;
                }
            };
            let fetched = wire::batch(peer, &[m.id], &reply);
            let [e::Message::Message(full)] = fetched.present.as_slice() else {
                continue;
            };
            let Some(whole @ e::RichMessage::Message(body)) = &full.rich_message else {
                continue;
            };
            if full.edit_date != m.edit_date || !full.message.is_empty() || body.part {
                continue;
            }
            let prefix = ta_messages::render_rich_message(&ta_capture::rich_message(tree)).0;
            let value = ta_capture::rich_message(whole);
            if ta_messages::render_rich_message(&value)
                .0
                .starts_with(&prefix)
            {
                batch.expanded.insert(m.id, value);
            }
        }
        Ok(())
    }
}

/// Requests for the rest of a text in one run. The others wait for the next.
const LIMIT: usize = 50;

/// Ask again for texts that arrived in part. A request that failed in this run
/// or that cannot succeed comes after all the others, so none blocks the rest.
/// Returns how many are whole now.
pub(super) async fn finish_parts(
    store: &Store<'_>,
    source: &impl Source,
    chats: &[i64],
    started: Time,
) -> Result<usize> {
    let mut parts = store.parts().await?;
    parts.sort_by(|a, b| a.2.cmp(&b.2));
    let started = tried(started);
    let (mut asked, mut whole) = (0, 0);
    for (chat, id, last) in parts {
        // An edit, a deletion or the listener may have settled it.
        if matches!(store.finish(chat, id, None).await?, Rest::Done) {
            continue;
        }
        let Ok(message) = i32::try_from(id) else {
            continue;
        };
        if asked == LIMIT || last >= started || !chats.contains(&chat) {
            continue;
        }
        let Ok(peer) = source.resolve(chat).await else {
            continue;
        };
        asked += 1;
        let rest = match source.rich(peer, message).await {
            Ok(reply) => {
                let fetched = wire::batch(peer, &[message], &reply);
                match fetched.present.as_slice() {
                    [e::Message::Message(full)] => {
                        match store.finish(chat, id, Some(full)).await {
                            // Only this text cannot be stored. The others go on.
                            Err(e @ (Error::Refused(_) | Error::Invalid)) => {
                                ta_say::say!(
                                    Warn,
                                    "telegram_backup",
                                    "Could not store the rest of a partial rich message: {e}"
                                );
                                Rest::Other
                            }
                            rest => rest?,
                        }
                    }
                    _ => Rest::Other,
                }
            }
            // The client has logged the pause.
            Err(ReadError::Flood { .. } | ReadError::Stopped) => break,
            Err(e) => {
                ta_capture::rich_failed(&e);
                Rest::Other
            }
        };
        match rest {
            Rest::Done => whole += 1,
            Rest::Other => {
                let key = format!("{}{chat}:{id}", ta_backup::rich_part_prefix(store.account));
                store.save_meta(&key, tried(now())).await?;
            }
        }
    }
    Ok(whole)
}
