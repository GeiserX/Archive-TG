// SPDX-License-Identifier: GPL-3.0-or-later
//! A person or a channel with several usernames. Telegram then leaves the
//! single field empty and lists the names.
use super::people;
use super::*;
use ta_telegram::tl::{Deserializable, Serializable};

fn listed(names: &[(&str, bool)]) -> Option<Vec<e::Username>> {
    let names = names.iter().enumerate().map(|(i, (name, active))| {
        t::Username {
            editable: i == 0,
            active: *active,
            deletable: false,
            expired: false,
            username: (*name).into(),
        }
        .into()
    });
    Some(names.collect())
}

pub(super) fn user(id: i64) -> t::User {
    let mut bytes = vec![0; 8];
    bytes.extend(id.to_bytes());
    t::User::from_bytes(&bytes).unwrap()
}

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

#[test]
fn the_single_name_wins_and_then_the_first_active_one() {
    let some = |name: &str| Some(name.to_owned());
    let two = listed(&[("first", true), ("second", true)]);
    let off = listed(&[("first", false), ("second", true)]);
    let none = listed(&[("first", false)]);
    for (single, list, expected) in [
        (some("single"), &two, some("single")),
        (None, &two, some("first")),
        (some(""), &two, some("first")),
        (None, &off, some("second")),
        // No name is in use, so the person or the channel has none.
        (None, &none, None),
        (None, &None, None),
        (some(""), &None, some("")),
    ] {
        assert_eq!(handle(&single, list), expected, "{single:?} {list:?}");
    }
    // The name also stands for a person without a first and a last name.
    let mut person = user(8);
    person.usernames = two;
    let person = [e::User::User(person)];
    assert_eq!(names(&person, &[])[&8], "first");
    assert_eq!(profiles(&person)[&8].username.as_deref(), Some("first"));
}

async fn a_backup_keeps_the_username(db: Database) {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::from_map([("BATCH_SIZE", "50")]).unwrap();
    let archive = Archive::open(db.clone(), dir.path().into(), OWNER, 1, "A")
        .await
        .unwrap();
    let private = PeerId::user(8).unwrap();
    let [group, broadcast] = [7, 9].map(|id| PeerId::channel(id).unwrap());
    // Before, each had the one name `first`. Then it got a second one.
    for names in [None, listed(&[("first", true), ("second", true)])] {
        let single = names.is_none().then(|| "first".to_owned());
        let mut person = user(8);
        person.first_name = Some("Person".into());
        (person.username, person.usernames) = (single.clone(), names.clone());
        let users = vec![e::User::User(person)];
        let chats = [channel(7, true), channel(9, false)].map(|mut c| {
            (c.username, c.usernames) = (single.clone(), names.clone());
            e::Chat::Channel(c)
        });
        for id in [private, group, broadcast] {
            let chat = id.bot_api_dialog_id().unwrap();
            let mut catalog = Catalog::default();
            let dialog = Dialog::entity(&id.into(), &users, &chats).unwrap();
            catalog.insert(chat, dialog);
            // The page is read again, as for a person who writes again.
            people::run(&db, "UPDATE sync_status SET last_message_id=0".into()).await;
            TelegramClient::new(
                Fake {
                    sweep_target: Some(id),
                    users: users.clone(),
                    ..Default::default()
                },
                Store {
                    db: db.clone(),
                    account: 1,
                },
                config.for_account(1).unwrap(),
                OWNER,
                catalog,
                NonZeroUsize::new(2).unwrap(),
            )
            .run(&archive)
            .await
            .unwrap();
            let kept = format!("SELECT count(*) FROM chats WHERE id={chat} AND username='first'");
            assert_eq!(people::count(&db, &kept).await, 1, "{chat} {names:?}");
        }
        let kept = "SELECT count(*) FROM users WHERE id=8 AND username='first'";
        assert_eq!(people::count(&db, kept).await, 1, "{names:?}");
    }
}

#[tokio::test]
async fn several_usernames_keep_the_first_one() {
    a_backup_keeps_the_username(people::sqlite().await).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn several_usernames_keep_the_first_one_on_postgres() {
    let (_cluster, db) = people::postgres().await;
    a_backup_keeps_the_username(db).await;
}
