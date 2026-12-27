// SPDX-License-Identifier: GPL-3.0-or-later
//! The listener stored the start of a long text and stopped before it could
//! confirm the update. After the start, Telegram sends the update again, and
//! two requests ask for the same rest. Either answer completes the text.
use super::*;
use driver::Cut;

fn rich(text: &str, part: bool) -> t::Message {
    let mut m = message(PeerId::user(20).unwrap().into(), 2, None);
    m.message.clear();
    let text = t::TextPlain { text: text.into() }.into();
    m.rich_message = Some(
        t::RichMessage {
            rtl: false,
            part,
            photos: vec![],
            documents: vec![],
            blocks: vec![t::PageBlockParagraph { text }.into()],
        }
        .into(),
    );
    m
}

async fn either_answer_completes_the_text(db: Database) {
    let cfg = config(&[]);
    let part = batch(
        vec![new(rich("The north", true))],
        vec![values::user(20, "").into()],
        vec![],
    );
    let text = "SELECT text FROM messages";
    let journal = "SELECT CAST(count(*) AS TEXT) FROM metadata WHERE key LIKE 'listener_rich:%'";
    for first in [true, false] {
        cluster::run(&db, "DELETE FROM messages").await;
        let open = async || {
            let account = cfg.for_account(1).unwrap();
            Listener::open(db.clone(), account, 100).await.unwrap()
        };
        let mut l = open().await;
        let _held = l.file_downloads();
        l.apply(&mut Files, &part).await.unwrap();
        assert_eq!(list(&db, journal).await, "1");
        drop(l);
        let mut l = open().await;
        let _held = l.file_downloads();
        let (at, stored) = l.restore_cuts().await.unwrap().remove(0);
        l.apply(&mut Files, &part).await.unwrap();
        let again = Cut::new(&rich("The north", true), false).of(i64::MAX, 0);
        let full = rich("The north lot", false);
        let row = Message::Regular(&full).snapshot(&Peers::new(&[], &[]), 100);
        // The other request fails, so only one answer comes.
        let cut = if first { &stored } else { &again };
        let full = Some(Message::Regular(&full));
        l.fill_text(at, cut, full, &row).await.unwrap();
        assert_eq!(list(&db, text).await, "The north lot", "{first}");
        assert_eq!(list(&db, journal).await, "0", "{first}");
        let versions = "SELECT CAST(count(*) AS TEXT) FROM message_versions";
        assert_eq!(list(&db, versions).await, "0");
    }
}

#[tokio::test]
async fn a_text_that_is_sent_again_takes_either_answer() {
    either_answer_completes_the_text(sqlite().await).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_text_that_is_sent_again_takes_either_answer_on_postgres() {
    let cluster = Cluster::new();
    let db = cluster.database("parts").await;
    either_answer_completes_the_text(db.clone()).await;
    db.close().await;
}
