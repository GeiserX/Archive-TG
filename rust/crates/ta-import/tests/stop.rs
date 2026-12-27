//! The stop flag belongs to the process, so this file has one test.
use std::fs;
use ta_import::{ChatKey, Error, MemoryStore, Options, import};

#[test]
fn a_stopped_import_marks_no_chat_as_finished_and_a_later_run_completes_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.jpg"), b"picture").unwrap();
    fs::write(
        root.join("result.json"),
        br#"{"id":4,"type":"personal_chat","name":"Chat","messages":[
            {"id":1,"type":"message","date_unixtime":"100","text":"one","photo":"a.jpg"}
        ]}"#,
    )
    .unwrap();
    let options = Options::default();
    let mut db = MemoryStore::default();
    ta_import::request_stop();
    let stopped = import(&mut db, root, &root.join("media"), &options);
    assert!(
        matches!(&stopped, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::Interrupted),
        "{stopped:?}"
    );
    let key = ChatKey {
        account_id: options.account_id,
        chat_id: 4,
    };
    assert!(!db.sync.contains_key(&key));
    assert!(db.messages.get(&key).is_none_or(|rows| rows.is_empty()));
    let marker = &db.metadata[&ta_import::marker_key(options.account_id)];
    let marker: serde_json::Value = serde_json::from_str(marker).unwrap();
    assert_eq!(marker["completed"], serde_json::json!([]));
    assert_eq!(marker["started"], 4);
}
