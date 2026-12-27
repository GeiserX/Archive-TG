// SPDX-License-Identifier: GPL-3.0-or-later
//! A person or a channel with several usernames. Telegram then leaves the
//! single field empty and lists the names.
use super::*;

fn channel(id: i64, group: bool) -> t::Channel {
    let mut bytes = vec![0; 8];
    bytes.extend(id.to_bytes());
    bytes.extend("Room".to_owned().to_bytes());
    bytes.extend(e::ChatPhoto::Empty.to_bytes());
    bytes.extend(1_i32.to_bytes());
    let mut channel = t::Channel::from_bytes(&bytes).unwrap();
    channel.megagroup = group;
    channel
}

async fn a_live_message_keeps_the_username(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    // Before, each had the one name `first`. Then it got a second one.
    for (id, several) in [(1, false), (2, true)] {
        let single = (!several).then(|| "first".to_owned());
        let names = several.then(|| {
            ["first", "second"]
                .map(|name| {
                    t::Username {
                        editable: name == "first",
                        active: true,
                        deletable: false,
                        expired: false,
                        username: name.into(),
                    }
                    .into()
                })
                .to_vec()
        });
        let mut person = values::user(20, "");
        (person.username, person.usernames) = (single.clone(), names.clone());
        let chats = [channel(7, true), channel(9, false)].map(|mut c| {
            (c.username, c.usernames) = (single.clone(), names.clone());
            e::Chat::Channel(c)
        });
        let peers = [PeerId::user(20), PeerId::channel(7), PeerId::channel(9)];
        let updates = peers.map(|peer| new(message(peer.unwrap().into(), id, None)));
        let envelope = batch(updates.to_vec(), vec![person.into()], chats.to_vec());
        l.apply(&mut Files, &envelope).await.unwrap();
        let chats = "SELECT username FROM chats ORDER BY id";
        assert_eq!(list(&db, chats).await, "first,first,first", "{several}");
        let person = "SELECT username FROM users WHERE id=20";
        assert_eq!(list(&db, person).await, "first", "{several}");
    }
    let stored = "SELECT CAST(count(*) AS TEXT) FROM messages";
    assert_eq!(list(&db, stored).await, "6");
}

#[tokio::test]
async fn several_usernames_keep_the_first_one() {
    a_live_message_keeps_the_username(sqlite().await).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn several_usernames_keep_the_first_one_on_postgres() {
    let cluster = Cluster::new();
    let db = cluster.database("usernames").await;
    a_live_message_keeps_the_username(db.clone()).await;
    db.close().await;
}
