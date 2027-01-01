// SPDX-License-Identifier: GPL-3.0-or-later
//! Live updates against a real SQLite and PostgreSQL database.
use super::*;
use cluster::{Cluster, list, sqlite};
use grammers_session::updates::State;
use ta_backup::{Document, Folder};
use ta_config::Config;
use ta_telegram::tl::{Deserializable, Serializable, enums as e, types as t};
use values::message;

#[path = "../../ta-backup/tests/refused/cluster.rs"]
mod cluster;
#[path = "../../ta-capture/src/tests/values.rs"]
mod values;

/// Every file downloads.
struct Files;
impl Client for Files {
    async fn dialogs(&mut self, _: bool) -> ta_backup::Result<Vec<User>> {
        unreachable!()
    }
    async fn history(&mut self, _: i64, _: i64) -> ta_backup::Result<()> {
        unreachable!()
    }
    fn history_observed_at(&self) -> NaiveDateTime {
        unreachable!()
    }
    async fn next_message(&mut self) -> ta_backup::Result<Option<ta_backup::Message>> {
        unreachable!()
    }
    async fn pinned(&mut self, _: i64, _: usize) -> ta_backup::Result<Vec<i64>> {
        unreachable!()
    }
    async fn folders(&mut self) -> ta_backup::Result<Vec<Folder>> {
        unreachable!()
    }
    async fn download(&mut self, _: i64, _: i64, _: &Document) -> ta_backup::Result<Vec<u8>> {
        Ok(vec![1, 2, 3])
    }
}

fn config(pairs: &[(&str, &str)]) -> Config {
    Config::from_map(pairs.iter().copied()).unwrap()
}

fn batch(updates: Vec<e::Update>, users: Vec<e::User>, chats: Vec<e::Chat>) -> UpdateAndPeers {
    let state = State {
        date: 10,
        seq: 1,
        message_box: None,
    };
    let updates = updates.into_iter().map(|u| (u, state.clone())).collect();
    (updates, users, chats)
}

fn new(message: t::Message) -> e::Update {
    t::UpdateNewMessage {
        message: message.into(),
        pts: 3,
        pts_count: 1,
    }
    .into()
}

mod away;
mod drafts;
mod parts;
mod reactions;
mod unmounted;
mod usernames;
