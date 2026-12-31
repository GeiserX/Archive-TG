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
