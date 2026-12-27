// SPDX-License-Identifier: GPL-3.0-or-later
//! Account-wide reaction pacing and Python-compatible flood recovery.
use crate::{Changes, Source, Store, Time, cutoff, now, wire};
use chrono::TimeDelta;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use ta_backup::Result;
use ta_config::ListenerConfig;
use ta_telegram::{Error, PeerRef};
use tokio::time::{Duration, Instant, sleep_until};

#[derive(Default)]
struct Progress {
    done: BTreeSet<i64>,
    partial: BTreeMap<i64, usize>,
    /// Chats that need no more than the regular window: an earlier cycle has
    /// read what they got while the listener was away.
    covered: BTreeSet<i64>,
}

impl Progress {
    /// Ok(None) is a cycle of other settings or of another absence, or an old
    /// one. `days` is the regular window. The window of an absence grows from
    /// day to day, and that is no other cycle.
    fn parse(
        s: &str,
        days: f64,
        away: Option<&str>,
    ) -> std::result::Result<Option<Self>, &'static str> {
        let data: Value = serde_json::from_str(s).map_err(|_| "it is not valid JSON")?;
        if data["days"].as_f64() != Some(days) || data["away"].as_str() != away {
            return Ok(None);
        }
        let saved = data["saved_at"]
            .as_str()
            .and_then(|s| Time::parse_from_str(s, "%FT%T%.f").ok())
            .ok_or("it has no valid time")?;
        if now() - saved > TimeDelta::hours(48) {
            return Ok(None);
        }
        let partial = data.get("partial").cloned().unwrap_or(json!({}));
        let covered = data.get("covered").cloned().unwrap_or(json!([]));
        let (Ok(done), Ok(partial), Ok(covered)) = (
            serde_json::from_value(data["done"].clone()),
            serde_json::from_value(partial),
            serde_json::from_value(covered),
        ) else {
            return Err("its list of chats is not valid");
        };
        Ok(Some(Self {
            done,
            partial,
            covered,
        }))
    }
}

/// The cycle starts again from its first chat.
fn unread(reason: impl std::fmt::Display) {
    ta_say::say!(
        Warn,
        "telegram_backup",
        "Could not load reaction resweep cycle state: {reason}"
    );
}

/// The most days that one check after an absence looks back.
const LONGEST: i64 = 7;

/// When the listener went away and when it was back, as its mark says.
fn absence(mark: &str) -> Option<(Time, Time)> {
    let time = |s| Some(chrono::DateTime::parse_from_rfc3339(s).ok()?.naive_utc());
    let (since, back) = mark.split_once(' ')?;
    Some((time(since)?, time(back)?))
}

/// The mark of an absence of the listener, if no run has checked that yet.
pub(crate) async fn away(store: &Store<'_>, cfg: &ListenerConfig) -> Result<Option<String>> {
    if !cfg.listen_reactions {
        return Ok(None);
    }
    store
        .meta(&ta_backup::listener_away_key(store.account))
        .await
}

/// From one day before the absence, in whole days.
fn days(cfg: &ListenerConfig, away: Option<&str>) -> f64 {
    let once = away.and_then(absence).map_or(0, |(since, _)| {
        ((now() - since).num_days() + 2).clamp(1, LONGEST)
    });
    cfg.reaction_resweep_days.max(once as f64)
}

pub(crate) struct Cycle<'a> {
    cfg: &'a ListenerConfig,
    /// The days to look back in this run.
    days: f64,
    /// The mark of an absence of the listener, while it still waits.
    away: Option<String>,
    failed: bool,
    key: String,
    progress: Progress,
    next: Option<Instant>,
    until: Option<Instant>,
    floods: usize,
}

impl<'a> Cycle<'a> {
    pub async fn load(store: &Store<'_>, cfg: &'a ListenerConfig) -> Self {
        let mut key = "reaction_resweep_cycle_done".to_owned();
        if store.account != 1 {
            key.push_str(&format!("_account_{}", store.account));
        }
        // `check` reads it before this and names a failure.
        let away = away(store, cfg).await.unwrap_or_default();
        let days = days(cfg, away.as_deref());
        if days > cfg.reaction_resweep_days {
            ta_say::say!(
                Info,
                "telegram_backup",
                "The listener was away: checking once the reactions on messages of the last {days} day(s)"
            );
        }
        let mut progress = Progress::default();
        if days > 0. {
            match store.meta(&key).await {
                Ok(Some(s)) => {
                    match Progress::parse(&s, cfg.reaction_resweep_days, away.as_deref()) {
                        Ok(saved) => progress = saved.unwrap_or_default(),
                        Err(reason) => unread(reason),
                    }
                }
                Ok(None) => {}
                Err(e) => unread(e),
            }
        }
        Self {
            cfg,
            days,
            away,
            failed: false,
            key,
            progress,
            next: None,
            until: None,
            floods: 0,
        }
    }

    pub fn active(&self) -> bool {
        self.days > 0.
    }

    /// The window holds only messages from after the listener was back, so more
    /// tries find nothing of the absence.
    fn expired(&self) -> bool {
        let absence = self.away.as_deref().and_then(absence);
        absence.is_none_or(|(_, back)| now() - back > TimeDelta::days(LONGEST))
    }

    async fn pace(&mut self) {
        if let Some(t) = self.next {
            sleep_until(t).await;
        }
        self.next = Duration::try_from_secs_f64(self.cfg.reaction_resweep_batch_delay_seconds)
            .ok()
            .and_then(|d| Instant::now().checked_add(d));
    }

    pub async fn refresh(
        &mut self,
        store: &Store<'_>,
        source: &impl Source,
        peer: PeerRef,
        report: &mut Changes,
    ) -> Result<()> {
        let chat = peer.id.bot_api_dialog_id_unchecked();
        let regular = self.cfg.reaction_resweep_days;
        let covered = self.progress.covered.contains(&chat);
        if self.progress.done.contains(&chat) || (covered && regular <= 0.) {
            return Ok(());
        }
        if self.floods >= 3 || self.until.is_some_and(|t| t > Instant::now()) {
            report.deferred += 1;
            return Ok(());
        }
        let ids = store
            .ids(
                chat,
                cutoff(if covered { regular } else { self.days }),
                None,
                None,
                self.cfg.reaction_resweep_max_per_chat,
                true,
            )
            .await
            .inspect_err(|_| self.failed |= !covered)?;
        let skip = self
            .progress
            .partial
            .get(&chat)
            .copied()
            .unwrap_or_default();
        if ids.is_empty() && skip == 0 {
            return Ok(());
        }
        // The offset of the first batch that did not land. A later flood saves
        // the resume point no further than this, so the batch is read again.
        let mut failed: Option<usize> = None;
        let mut logged = false;
        for (index, chunk) in ids[skip.min(ids.len())..].chunks(100).enumerate() {
            let offset = skip + index * 100;
            self.pace().await;
            let mut request = "getMessagesReactions";
            let response = match source.reactions(peer, chunk).await {
                Ok(u) => Ok(wire::updates(peer, chunk, u)),
                Err(e @ Error::Flood { .. }) => Err(e),
                Err(_) => {
                    request = "get_messages";
                    self.pace().await;
                    source.lookup(peer, chunk, true).await.map(|reply| {
                        wire::batch(peer, chunk, &reply)
                            .present
                            .into_iter()
                            .filter_map(|m| Some((m.id(), wire::reactions(m)?)))
                            .collect()
                    })
                }
            };
            let observed = now();
            match response {
                // A rejected write rolls back its own batch only. As in 9.x the
                // other chats go on, and the next cycle retries this batch.
                Ok(updates) => {
                    if let Err(e) = store.refresh(chat, updates, observed).await {
                        // 9.x ends the chat here, so it has one line.
                        if !std::mem::replace(&mut logged, true) {
                            ta_say::say!(
                                Error,
                                "telegram_backup",
                                "Error checking the reactions of a chat: {e}."
                            );
                        }
                        report.failed_batches += 1;
                        failed.get_or_insert(offset);
                    }
                }
                Err(Error::Flood { seconds, .. }) => {
                    let resume = failed.unwrap_or(offset);
                    self.progress.partial.insert(chat, resume);
                    self.floods += 1;
                    self.until = Some(Instant::now() + Duration::from_secs(u64::from(seconds) + 2));
                    report.deferred += 1;
                    self.log_flood(request, seconds);
                    return Ok(());
                }
                // 9.x logs these only with LOG_LEVEL=DEBUG.
                Err(_) => {
                    report.failed_batches += 1;
                    failed.get_or_insert(offset);
                }
            }
        }
        self.failed |= failed.is_some() && !covered;
        // As in 9.x (telegram_backup.py:4225-4236), only a chat whose batches all
        // landed counts as covered, so a deferred cycle comes back to the others.
        if failed.is_none() {
            self.progress.partial.remove(&chat);
            self.progress.done.insert(chat);
        }
        Ok(())
    }

    fn log_flood(&self, request: &str, seconds: u32) {
        if self.floods >= 3 {
            ta_say::say!(
                Warn,
                "telegram_backup",
                "Reaction resweep hit a {request} FloodWait ({seconds}s) \u{2014} flood #{} this run; deferring the rest of this run's resweep",
                self.floods
            );
        } else {
            ta_say::say!(
                Warn,
                "telegram_backup",
                "Reaction resweep hit a {request} FloodWait ({seconds}s); pausing, will resume once it expires (within this run if it ends sooner)"
            );
        }
    }

    pub async fn finish(mut self, store: &Store<'_>, deferred: usize) {
        if self.days <= 0. {
            return;
        }
        // The regular window is shorter, so without the mark no later run would
        // read all of a failed chat.
        let again = self.failed && self.days > self.cfg.reaction_resweep_days && !self.expired();
        let left = deferred > 0 || again;
        // Every chat had its turn, so the next run is a new cycle. A chat that
        // keeps failing must not hold back the regular re-sweep of the others.
        if again && deferred == 0 {
            self.progress.covered.append(&mut self.progress.done);
        }
        if let Some(away) = self.away.as_ref().filter(|_| !left)
            && let Err(e) = store
                .forget(&ta_backup::listener_away_key(store.account), away)
                .await
        {
            unread(e);
        }
        let data = if !left {
            json!({})
        } else {
            json!({"days":self.cfg.reaction_resweep_days,"away":self.away,
                   "saved_at":now().format("%FT%T%.6f").to_string(),"done":self.progress.done,
                   "partial":self.progress.partial,"covered":self.progress.covered})
        };
        if let Err(e) = store.save_meta(&self.key, data.to_string()).await {
            ta_say::say!(
                Warn,
                "telegram_backup",
                "Could not persist reaction resweep cycle state: {e}"
            );
        } else if deferred > 0 {
            ta_say::say!(
                Warn,
                "telegram_backup",
                "Reaction resweep deferred {deferred} dialogs to the next run after FloodWaits; {} dialogs are done this cycle",
                self.progress.done.len()
            );
        }
    }
}
