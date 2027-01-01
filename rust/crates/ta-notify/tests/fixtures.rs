use serde_json::{Value, json};
use ta_notify::{ConfigError, event_webhook::*, realtime::*};

#[test]
fn template_grammar_and_escaping() {
    let ctx = json!({"event":"E", "text":"a\"b\\c\n{event}🎉", "n":null, "_x2":-1});
    let literal = r#"{ "x": 1 } {123} {} { event } {a-b} {event|} {|raw} {é} {a.b}"#;
    assert_eq!(render_template(literal, &ctx, Filter::Raw), literal);
    let template = r#"{{event}}:{missing}{n}:{_x2}:{text|bogus}:{text|raw}"#;
    assert_eq!(
        render_template(template, &ctx, Filter::JsonEscape),
        "{E}::-1:a\\\"b\\\\c\\n{event}🎉:a\"b\\c\n{event}🎉"
    );
    let value = json!({"v":"a /+~_.-='é"});
    assert_eq!(
        render_template("{v|urlencode}", &value, Filter::Raw),
        "a%20%2F%2B~_.-%3D%27%C3%A9"
    );
    assert_eq!(
        render_template("{text|jsonescape}", &ctx, Filter::UrlEncode),
        r#"a\"b\\c\n{event}🎉"#
    );
    assert_eq!(
        auto_filter_for(" Application/Json ; charset=utf-8"),
        Filter::JsonEscape
    );
    assert_eq!(
        auto_filter_for("application/vendor+JSON"),
        Filter::JsonEscape
    );
    assert_eq!(
        auto_filter_for("application/x-www-form-urlencoded; foo"),
        Filter::UrlEncode
    );
    assert_eq!(auto_filter_for("text/plain"), Filter::Raw);
    assert_eq!(auto_filter_for(""), Filter::Raw);
}

#[test]
fn config_errors_do_not_echo_input() {
    let err = EventWebhookSender::new(WebhookConfig {
        enabled: true,
        url: "fixture:private".into(),
        ..Default::default()
    })
    .err()
    .unwrap();
    assert_eq!(err, ConfigError::HttpEndpoint);
    let err = RealtimeNotifier::new(RealtimeConfig {
        push_secret: Some("fixture\nprivate".into()),
        ..Default::default()
    })
    .err()
    .unwrap();
    assert_eq!(err, ConfigError::Header);
    assert!(!format!("{err:?} {err}").contains("private"));
}

#[test]
fn backend_selection_uses_url_first() {
    for scheme in [
        "postgresql",
        "postgresql+asyncpg",
        "postgres+asyncpg",
        "POSTGRES",
    ] {
        assert!(uses_postgres(&format!("{scheme}://127.0.0.1"), "sqlite"));
    }
    assert!(uses_postgres("", "PostgreSQL"));
    assert!(!uses_postgres("sqlite:///:memory:", "postgres"));
    assert!(!uses_postgres("", ""));
}

// SQLAlchemy names a Unix socket with an empty host and a host parameter.
// The notifier accepts the URLs the archive connection accepts, and still
// refuses an empty host that selects no socket.
#[tokio::test]
async fn postgres_socket_urls_build_a_notifier() {
    let config = |url: &str| RealtimeConfig {
        database_url: url.into(),
        ..Default::default()
    };
    for url in [
        "postgres+asyncpg://fixture@/fixture?host=/tmp/fixture-socket",
        "postgresql+asyncpg://fixture%20role@/fixture?host=%2Ftmp%2Ffixture-socket",
        "postgresql://fixture@127.0.0.1:5433/fixture",
    ] {
        assert!(RealtimeNotifier::new(config(url)).is_ok(), "{url}");
    }
    for url in [
        "postgresql://fixture@/fixture",
        "postgresql://fixture@/fixture?port=5433",
    ] {
        assert_eq!(
            RealtimeNotifier::new(config(url)).err(),
            Some(ConfigError::Database),
            "{url}"
        );
    }
}

#[test]
fn wire_names_and_nullable_account() {
    use NotificationType::*;
    for (kind, wire) in [
        (NewMessage, "new_message"),
        (Edit, "edit"),
        (Delete, "delete"),
        (ChatUpdate, "chat_update"),
        (Pin, "pin"),
        (Reaction, "reaction"),
        (Transcript, "transcript"),
        (DraftUpdate, "draft_update"),
    ] {
        let body = Notification::new(kind, -5, None, json!({"id":2})).to_json();
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            json!({"type":wire,"chat_id":-5,"account_id":null,"data":{"id":2}})
        );
    }
}

fn edit(data: Value) -> Value {
    Notification::new(NotificationType::Edit, 0, Some(1), data).data
}

#[test]
fn unicode_limits_and_edit_metadata() {
    let text = "🎉".repeat(500);
    let short = json!({"new_text":"x".repeat(500), "entities":[1], "media":{"id":1}});
    assert_eq!(edit(short.clone()), short);
    let mut long = short.clone();
    long["new_text"] = json!(format!("{text}y"));
    long["message"] = json!({"text":format!("{text}x"),"other":5});
    let result = edit(long.clone());
    assert_eq!(result["new_text"], format!("{text}…"));
    assert_eq!(
        result["message"],
        json!({"text": format!("{text}…"),"other":5})
    );
    assert!(result.get("entities").is_none());
    assert_eq!(long["entities"], json!([1]));
    let data = json!({"new_text":"y".repeat(501),"entities":[1],"media":{"id":1}});
    assert_eq!(edit(data)["media"], json!({"id":1}));
}

#[test]
fn json_byte_budget_drops_entities_before_media() {
    // Python json.dumps({"entities": [""]}) is 18 ASCII bytes.
    let exact = json!({"entities":["x".repeat(5982)]});
    assert_eq!(edit(exact.clone()), exact);
    assert_eq!(edit(json!({"entities":["x".repeat(5983)]})), json!({}));
    let oversized = json!({"new_text":"x", "entities":["🎉".repeat(500)], "media":{"id":1}});
    assert_eq!(edit(oversized), json!({"new_text":"x","media":{"id":1}}));
    let both = json!({"new_text":"x", "entities":[1], "media":{"name":"é".repeat(1000)}});
    assert_eq!(edit(both), json!({"new_text":"x"}));
    // The name of a forward's source goes last. The text always stays.
    let text = "🎉".repeat(500);
    let forward = json!({"new_text":text, "media":{"id":1}, "forward_from_id":7,
        "forward_from_name":"🎉".repeat(255)});
    assert_eq!(edit(forward), json!({"new_text":text,"forward_from_id":7}));
    let wire =
        Notification::new(NotificationType::Edit, -1, Some(2), json!({"v":"🎉\u{7f}"})).to_json();
    assert!(wire.contains(r#""v": "\ud83c\udf89\u007f""#));
}

/// PostgreSQL refuses a payload of 8000 bytes or more.
#[test]
fn a_new_forward_fits_a_postgres_notification() {
    let text = "🎉".repeat(500);
    let forward = |name: &str| {
        json!({"message":{"id":5,"chat_id":-1_000_000_000_025_i64,"text":text,
            "forward_from_id":7,"raw_data":{"entities":[],"forward_from_name":name,
            "forward_origin":{"chat_id":7,"message_id":42}}}})
    };
    let body = |data| Notification::new(NotificationType::NewMessage, -1, Some(1), data).to_json();
    let wire = body(forward(&"🎉".repeat(255)));
    assert!(wire.len() < 8000, "{} bytes", wire.len());
    let mut expected = forward("");
    let raw = expected["message"]["raw_data"].as_object_mut().unwrap();
    raw.remove("forward_from_name");
    let sent: Value = serde_json::from_str(&wire).unwrap();
    assert_eq!(sent["data"], expected);

    // The longest name stays when the event has room for it.
    let mut short = forward(&"🎉".repeat(255));
    short["message"]["text"] = json!("passed on");
    let sent: Value = serde_json::from_str(&body(short.clone())).unwrap();
    assert_eq!(sent["data"], short);
}

/// Without the name of its source the event can still be too long. Then the
/// formatting goes too, and after it the other long parts of the raw data.
#[test]
fn a_new_forward_with_long_raw_data_fits_a_postgres_notification() {
    let link = |url: usize| {
        json!([{"type":"text_link","offset":0,"length":1000,
        "url":format!("https://example.org/{}", "x".repeat(url))}])
    };
    let forward = |raw: Value| {
        let mut raw_data = json!({"grouped_id":"12",
            "forward_origin":{"chat_id":-1_000_000_000_025_i64,"message_id":42}});
        let fields = raw_data.as_object_mut().unwrap();
        fields.extend(raw.as_object().unwrap().clone());
        json!({"message":{"id":5,"chat_id":-9,"text":"🎉".repeat(500),
            "forward_from_id":-1_000_000_000_025_i64,"raw_data":raw_data}})
    };
    let wire = |raw| {
        let data = forward(raw);
        Notification::new(NotificationType::NewMessage, -9, Some(1), data).to_json()
    };
    let sent = |wire: &str| serde_json::from_str::<Value>(wire).unwrap()["data"].take();
    let name = "Test Channel";

    let long = wire(json!({"entities":link(2500),"forward_from_name":name}));
    assert!(long.len() < 8000, "{} bytes", long.len());
    assert_eq!(sent(&long), forward(json!({})));

    // The formatting stays as long as the event fits.
    let room = 7999 - wire(json!({"entities":link(0)})).len();
    let full = wire(json!({"entities":link(room),"forward_from_name":name}));
    assert_eq!(full.len(), 7999);
    assert_eq!(sent(&full), forward(json!({"entities":link(room)})));
    let over = wire(json!({"entities":link(room + 1),"forward_from_name":name}));
    assert_eq!(sent(&over), forward(json!({})));

    for key in ["rich_message", "webpage", "poll", "contact"] {
        let long = wire(json!({"entities":link(9),key:{"text":"é".repeat(400)}}));
        assert!(long.len() < 8000, "{key}: {} bytes", long.len());
        assert_eq!(sent(&long), forward(json!({})), "{key}");
    }
}

fn new_message(message: Value) -> (usize, Value) {
    let data = json!({"message":message});
    let wire = Notification::new(NotificationType::NewMessage, -9, Some(1), data).to_json();
    let mut sent: Value = serde_json::from_str(&wire).unwrap();
    (wire.len(), sent["data"]["message"].take())
}

/// `message` without these fields of its raw data.
fn without_raw(message: &Value, keys: &[&str]) -> Value {
    let mut message = message.clone();
    let raw = message["raw_data"].as_object_mut().unwrap();
    raw.retain(|key, _| !keys.contains(&key.as_str()));
    message
}

/// The viewer opens the source of a forward with `forward_origin`, so it goes
/// after the other raw data, also when it is the longest part.
#[test]
fn a_new_forward_keeps_its_origin_over_other_raw_data() {
    let forward = |reply: usize| {
        json!({"id":5,"chat_id":-9,"text":"🎉".repeat(500),"forward_from_id":7,
            "reply_to_text":"x".repeat(reply),
            "raw_data":{"grouped_id":"12","post_author":"Ada",
                "forward_origin":{"chat_id":-1_000_000_000_025_i64,"message_id":42}}})
    };
    let room = 7999 - new_message(forward(0)).0;
    assert_eq!(new_message(forward(room)), (7999, forward(room)));

    let over = forward(room + 1);
    let (len, sent) = new_message(over.clone());
    assert!(len < 8000, "{len} bytes");
    assert_eq!(sent, without_raw(&over, &["post_author"]));

    let over = forward(room + 30);
    let (len, sent) = new_message(over.clone());
    assert!(len < 8000, "{len} bytes");
    assert_eq!(sent, without_raw(&over, &["post_author", "grouped_id"]));

    // It goes only when the event is too long without all the others.
    let over = forward(room + 60);
    let (len, sent) = new_message(over.clone());
    assert!(len < 8000, "{len} bytes");
    let all = ["post_author", "grouped_id", "forward_origin"];
    assert_eq!(sent, without_raw(&over, &all));
}

/// The current names of a sender go before any raw data, because the viewer
/// names the message by `sender_name`.
#[test]
fn a_new_forward_with_long_sender_names_fits_a_postgres_notification() {
    let part = "🎉".repeat(42);
    let long = json!({"id":5,"chat_id":-9,"text":"🎉".repeat(500),"forward_from_id":7,
        "sender_id":3,"sender_name":format!("{part} {part}"),
        "first_name":part,"last_name":part,"username":"test_user",
        "raw_data":{"entities":[],"grouped_id":"12",
            "forward_origin":{"chat_id":7,"message_id":42}}});
    let (len, sent) = new_message(long.clone());
    assert!(len < 8000, "{len} bytes");
    let mut expected = long.clone();
    for key in ["first_name", "last_name", "username"] {
        expected.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(sent, expected);

    // An event with room for them keeps them.
    let mut short = long.clone();
    short["text"] = json!("passed on");
    assert_eq!(new_message(short.clone()).1, short);

    // Without `sender_name` they are the name that the viewer shows.
    for none in [Value::Null, json!(" ")] {
        let mut unnamed = long.clone();
        unnamed["sender_name"] = none;
        unnamed["raw_data"]["webpage"] = json!({"title":"x".repeat(2000)});
        let (len, sent) = new_message(unnamed.clone());
        assert!(len < 8000, "{len} bytes");
        assert_eq!(sent, without_raw(&unnamed, &["entities", "webpage"]));
    }
}

/// When nothing is left to leave out, the longest text is cut.
#[test]
fn a_new_message_with_long_texts_fits_a_postgres_notification() {
    let text = "🎉".repeat(500);
    let long = |name: String, quote: String| {
        json!({"id":5,"chat_id":-9,"text":text,"forward_from_id":7,"sender_id":3,
            "sender_name":name,"first_name":"Ada","reply_to_text":quote,
            "media":{"type":"photo","file_name":"x".repeat(200)},
            "raw_data":{"forward_origin":{"chat_id":7,"message_id":42}}})
    };
    let cut = |sent: &Value, key: &str, whole: &str| {
        let sent = sent[key].as_str().unwrap();
        let kept = sent.strip_suffix('…').unwrap();
        assert!(!kept.is_empty() && whole.starts_with(kept), "{key}: {sent}");
    };

    // The text is cut by no more than one character too many.
    let (name, quote) = ("🎉".repeat(129), "🎉".repeat(100));
    let (len, sent) = new_message(long(name.clone(), quote.clone()));
    assert!((7988..8000).contains(&len), "{len} bytes");
    cut(&sent, "text", &text);
    assert_eq!(sent["sender_name"], name);
    assert_eq!(sent["reply_to_text"], quote);
    assert_eq!(sent["forward_from_id"], 7);
    assert!(sent.get("media").is_none() && sent.get("first_name").is_none());

    // One huge field does not cost the others anything.
    let name = "🎉\n\"é".repeat(50_000);
    let (len, sent) = new_message(long(name.clone(), String::new()));
    assert!((7988..8000).contains(&len), "{len} bytes");
    cut(&sent, "sender_name", &name);
    assert_eq!(sent["text"], text);
    assert_eq!(sent["forward_from_id"], 7);

    let (len, sent) = new_message(long(name.clone(), name.clone()));
    assert!(len < 8000, "{len} bytes");
    assert_eq!(sent["forward_from_id"], 7);

    // Fields that cannot be cut do not keep it busy forever.
    new_message(json!({"id":5,"text":text,"other":vec![7;9000]}));
}

/// A part of a date or of an identifier is wrong, so these stay whole even in
/// an event that cannot fit. Only the texts that people read are cut.
#[test]
fn a_new_message_that_cannot_fit_keeps_its_dates_and_identifiers() {
    let long = "🎉".repeat(500);
    let named = ["text", "sender_name", "reply_to_text"];
    let unnamed = [
        "text",
        "reply_to_text",
        "first_name",
        "last_name",
        "username",
    ];
    for texts in [&named[..], &unnamed[..]] {
        let mut message = json!({"id":5,"chat_id":-9,"date":"2024-01-03T12:00:00",
            "edit_date":"2024-01-03T12:30:00","version_source":"listener",
            "document_id":"5000000000000000001","sender_name":null,"other":vec![7;9000]});
        let mut expected = message.clone();
        for key in texts {
            message[key] = json!(long);
            expected[key] = json!("…");
        }
        let (len, sent) = new_message(message);
        assert!(len >= 8000, "{len} bytes");
        assert_eq!(sent, expected);
    }
}

/// The text is cut even when an identifier is longer.
#[test]
fn a_new_message_is_cut_in_its_text_and_not_in_a_longer_identifier() {
    let (text, id) = ("x".repeat(400), "7".repeat(7700));
    let message = json!({"id":5,"date":"2024-01-03T12:00:00","document_id":id,"text":text});
    let (len, sent) = new_message(message);
    assert!((7988..8000).contains(&len), "{len} bytes");
    assert_eq!(sent["document_id"], id);
    assert_eq!(sent["date"], "2024-01-03T12:00:00");
    let kept = sent["text"].as_str().unwrap().strip_suffix('…').unwrap();
    assert!(!kept.is_empty() && text.starts_with(kept), "{kept}");
}

#[cfg(unix)]
#[test]
fn sqlite_token_uses_the_decoded_database_directory() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("archive%23?#");
    std::fs::create_dir(&archive).unwrap();
    let url = ta_db::sqlite_url(&archive.join("mock.db")).unwrap();
    let url = format!("{url}?mode=rw");
    assert!(resolve_internal_push_secret(&url, None).is_some());
    assert!(archive.join(".push-secret").is_file());
}

#[cfg(unix)]
#[test]
fn sqlite_token_is_private_atomic_and_shared() {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let url = format!("sqlite+aiosqlite:///{}/mock.db", dir.path().display());
    let path = dir.path().join(".push-secret");
    let resolve = || resolve_internal_push_secret(&url, None);
    assert!(resolve_internal_push_secret(&url, Some("explicit")).as_deref() == Some("explicit"));
    assert!(!path.exists());
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(resolve)).collect();
        let token = resolve().unwrap();
        assert!(token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()));
        for thread in threads {
            assert!(thread.join().unwrap().as_ref() == Some(&token));
        }
    });
    let mode = || path.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(), 0o600);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(resolve().is_some());
    assert_eq!(mode(), 0o600);
    fs::write(&path, "").unwrap();
    assert!(resolve().is_none());
    fs::remove_file(&path).unwrap();
    let sibling = dir.path().join("sibling");
    fs::write(&sibling, "fixture").unwrap();
    symlink(sibling, &path).unwrap();
    assert!(resolve().is_none());
    for url in ["", "sqlite:///:memory:", "postgres://127.0.0.1"] {
        assert!(resolve_internal_push_secret(url, None).is_none());
    }
}
