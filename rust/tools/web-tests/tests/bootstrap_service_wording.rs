// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;
use std::sync::LazyLock;
use ta_web_tests::*;

#[test]
fn actor_is_a_button_wired_to_the_existing_popup() {
    assert_eq!(
        HTML.matches(r#"@click="openSenderInfo(msg, $event)""#)
            .count(),
        2
    );
    contains(
        &HTML,
        &[
            r#":aria-label="t('Show sender details for {name}', { name: view.actor })""#,
            r#"<button v-if="view.clickable" type="button""#,
        ],
    );
}

#[test]
fn trigger_is_gated_on_sender_id_and_on_the_sender_being_the_subject() {
    let body = setup_slice(&HTML, "const serviceMessageView = (msg) =>");
    contains(
        body,
        &[
            "serviceActorIsSender(msg) && msg?.sender_id != null",
            "msg?.sender_id != null ? getSenderName(msg) : 'Someone'",
        ],
    );
}

#[test]
fn the_sender_of_added_checklist_tasks_opens_the_popup() {
    let views = run_setup_helpers(
        &HTML,
        DECLARATIONS,
        r#"[{"id": 1, "text": "Ada Lovelace added to the checklist: \"Milk\"", "sender_id": 7, "sender_name": "Ada Lovelace", "raw_data": {"service_type": "service", "action_type": "todo_append_tasks"}}, {"id": 1, "text": "Ada Lovelace added to the checklist: \"Milk\"", "sender_id": null, "sender_name": "Ada Lovelace", "raw_data": {"service_type": "service", "action_type": "todo_append_tasks"}}, {"id": 1, "text": "Ada Lovelace added to the checklist: \"Milk\"", "sender_id": 7, "sender_name": "Grace Hopper", "raw_data": {"service_type": "service", "action_type": "todo_append_tasks"}}, {"id": 1, "text": "", "sender_id": 7, "sender_name": "Ada Lovelace", "raw_data": {"service_type": "service", "action_type": "todo_append_tasks"}}].map(serviceMessageView)"#,
        "",
    );
    assert_eq!(
        views,
        json!([
            {"actor": "Ada Lovelace", "tail": " added to the checklist: \"Milk\"", "clickable": true},
            {"actor": "", "tail": "Ada Lovelace added to the checklist: \"Milk\"", "clickable": false},
            {"actor": "", "tail": "Ada Lovelace added to the checklist: \"Milk\"", "clickable": false},
            {"actor": "", "tail": "", "clickable": false}
        ])
    );
}

#[test]
fn prose_is_never_parsed_for_the_name() {
    let body = setup_slice(&HTML, "const serviceMessageView = (msg) =>");
    contains(
        body,
        &["stored.startsWith(name)", "stored.slice(name.length)"],
    );
    excludes(body, &[".indexOf(", ".split(", ".replace("]);
}

const WORDING: &[(&str, &str, &str)] = &[
    (
        "chat_joined_by_link",
        "MessageActionChatJoinedByLink",
        "{who} joined the group via invite link",
    ),
    (
        "chat_joined_by_request",
        "MessageActionChatJoinedByRequest",
        "{who} joined the group",
    ),
    (
        "chat_add_user",
        "MessageActionChatAddUser",
        "{who} was added to the group",
    ),
    (
        "chat_delete_user",
        "MessageActionChatDeleteUser",
        "{who} was removed from the group",
    ),
    (
        "chat_edit_title",
        "MessageActionChatEditTitle",
        r#"{who} changed the group name to "{title}""#,
    ),
    (
        "chat_edit_photo",
        "MessageActionChatEditPhoto",
        "{who} changed the group photo",
    ),
    (
        "chat_delete_photo",
        "MessageActionChatDeletePhoto",
        "{who} removed the group photo",
    ),
    (
        "chat_create",
        "MessageActionChatCreate",
        r#"{who} created the group "{title}""#,
    ),
    (
        "channel_create",
        "MessageActionChannelCreate",
        r#"{who} created the channel "{title}""#,
    ),
];
const DECLARATIONS: &[&str] = &[
    "const SERVICE_PREDICATES = {",
    "const SERVICE_TITLE_PREDICATES = {",
    "const SERVICE_UNKNOWN_SUBJECT = {",
    "const getSenderName = (msg) =>",
    "const getCurrentSenderName = (msg) =>",
    "const serviceRawData = (msg) =>",
    "const serviceActionType = (msg) =>",
    "const serviceActorIsSender = (msg) =>",
    "const serviceMessagePredicate = (msg) =>",
    "const serviceMessageView = (msg) =>",
];
const ACTOR: &str = "Ada Lovelace";
const TITLE: &str = "Analytical Engine";

fn sentence(action: &str, who: &str, title: &str) -> String {
    WORDING
        .iter()
        .find(|row| row.0 == action)
        .unwrap()
        .2
        .replace("{who}", who)
        .replace("{title}", title)
}

fn row(index: usize, action: &str) -> Value {
    json!({
        "id": index + 1,
        "text": "",
        "sender_id": 7,
        "sender_name": ACTOR,
        "raw_data": {"service_type": "service", "action_type": action}
    })
}

fn render(actions: &[&str]) -> Value {
    let rows: Vec<_> = actions
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let mut item = row(i, action);
            item["raw_data"]["new_title"] = json!(TITLE);
            item
        })
        .collect();
    let drive = r"
const rows = TEST_ROWS
const rendered = {}
const clickable = {}
for (const row of rows) {
    const view = serviceMessageView(row)
    rendered[row.raw_data.action_type] = view.actor + view.tail
    clickable[row.raw_data.action_type] = view.clickable
}
console.log(JSON.stringify({
    rendered,
    clickable,
    named: Object.keys(SERVICE_PREDICATES),
    titled: Object.keys(SERVICE_TITLE_PREDICATES),
    unknown: Object.keys(SERVICE_UNKNOWN_SUBJECT),
}))
"
    .replace("TEST_ROWS", &dumps(&json!(rows)));
    run_setup_program(&HTML, DECLARATIONS, "", &drive)
}

static ALL: LazyLock<Value> =
    LazyLock::new(|| render(&WORDING.iter().map(|row| row.0).collect::<Vec<_>>()));

#[test]
fn client_covers_exactly_the_backend_wording_set() {
    let result = render(&[]);
    let mut seen = BTreeSet::new();
    for key in ["named", "titled", "unknown"] {
        let actions = result[key].as_array().unwrap();
        assert!(!actions.is_empty());
        for action in actions {
            assert!(seen.insert(action.as_str().unwrap()), "{action}");
        }
    }
    assert_eq!(seen, WORDING.iter().map(|row| row.0).collect());
}

fn every_rendered_sentence_matches_the_backend_verbatim(action: &str) {
    let unknown = ALL["unknown"].as_array().unwrap().contains(&json!(action));
    let who = if unknown { "Someone" } else { ACTOR };
    assert_eq!(ALL["rendered"][action], sentence(action, who, TITLE));
    assert_eq!(ALL["clickable"][action], !unknown);
}

cases!(
    every_rendered_sentence_matches_the_backend_verbatim,
    chat_joined_by_link("chat_joined_by_link"),
    chat_joined_by_request("chat_joined_by_request"),
    chat_add_user("chat_add_user"),
    chat_delete_user("chat_delete_user"),
    chat_edit_title("chat_edit_title"),
    chat_edit_photo("chat_edit_photo"),
    chat_delete_photo("chat_delete_photo"),
    chat_create("chat_create"),
    channel_create("channel_create"),
);

static MISSING_TITLES: LazyLock<Value> = LazyLock::new(|| {
    let client = render(&[]);
    let actions = client["titled"].as_array().unwrap();
    assert_eq!(
        actions,
        &json!(["chat_edit_title", "chat_create", "channel_create"])
            .as_array()
            .unwrap()
            .clone()
    );
    let mut rows = Vec::new();
    for action in actions {
        let action = action.as_str().unwrap();
        rows.push(row(rows.len(), action));
        let mut item = row(rows.len(), action);
        item["raw_data"]["new_title"] = Value::Null;
        rows.push(item);
    }
    let drive = r"
const rows = TEST_ROWS
const rendered = rows.map(row => {
    const view = serviceMessageView(row)
    return view.actor + view.tail
})
console.log(JSON.stringify({ rendered }))
"
    .replace("TEST_ROWS", &dumps(&json!(rows)));
    let result = run_setup_program(&HTML, DECLARATIONS, "", &drive);
    assert_eq!(result["rendered"].as_array().unwrap().len(), rows.len());
    result
});

fn title_bearing_actions_render_empty_quotes_when_new_title_is_missing(index: usize, action: &str) {
    let text = MISSING_TITLES["rendered"][index].as_str().unwrap();
    assert_eq!(text, sentence(action, ACTOR, ""));
    assert_ne!(text, sentence(action, ACTOR, "None"));
    excludes(text, &[r#""None""#, r#""null""#, r#""undefined""#]);
}

cases!(
    title_bearing_actions_render_empty_quotes_when_new_title_is_missing,
    chat_edit_title_absent(0, "chat_edit_title"),
    chat_edit_title_null(1, "chat_edit_title"),
    chat_create_absent(2, "chat_create"),
    chat_create_null(3, "chat_create"),
    channel_create_absent(4, "channel_create"),
    channel_create_null(5, "channel_create"),
);

#[test]
fn unknown_subject_actions_never_render_the_stored_variant_wording() {
    let result = render(&["chat_add_user", "chat_delete_user"]);
    for (action, variant) in [
        ("chat_add_user", "Someone joined the group"),
        ("chat_delete_user", "Someone left the group"),
    ] {
        let text = result["rendered"][action].as_str().unwrap();
        assert_eq!(text, sentence(action, "Someone", ""));
        assert_ne!(text, variant);
        assert!(!text.contains(ACTOR));
    }
}

#[test]
fn the_wording_table_is_the_servers() {
    let source = read(format!("{CRATES}/ta-messages/src/message.rs"));
    let body = cut(&source, "pub fn service_message_text(", "\n}\n");
    let classes = matches(r#""(MessageAction[A-Za-z]+)""#, body);
    assert_eq!(
        classes.iter().map(String::as_str).collect::<BTreeSet<_>>(),
        WORDING.iter().map(|row| row.1).collect()
    );
    let mut expected = Vec::new();
    for &(action, class, text) in WORDING {
        match class {
            "MessageActionChatAddUser" => {
                expected.push((class, "affected_joined_self", "{who} joined the group"))
            }
            "MessageActionChatDeleteUser" => {
                expected.push((class, "affected_left", "{who} left the group"))
            }
            _ => {}
        }
        expected.push((class, "", text));
        let mut snake = String::new();
        for c in class.strip_prefix("MessageAction").unwrap().chars() {
            if !snake.is_empty() && c.is_ascii_uppercase() {
                snake.push('_');
            }
            snake.push(c.to_ascii_lowercase());
        }
        assert_eq!(action, snake);
    }
    let mut lines = between(body, "match kind(action) {\n", "\n    })").lines();
    assert_eq!(lines.next_back().unwrap().trim(), "_ => return None,");
    let arm =
        re(r#"^\s*"(MessageAction[A-Za-z]+)"(?: if (.+))? => format!\("((?:[^"\\]|\\.)*)"\),$"#);
    let lines: Vec<_> = lines.collect();
    assert_eq!(lines.len(), expected.len());
    for (line, (class, condition, text)) in lines.into_iter().zip(expected) {
        let found = arm.captures(line).unwrap_or_else(|| panic!("{line}"));
        assert_eq!(&found[1], class);
        assert_eq!(found.get(2).map_or("", |m| m.as_str()), condition);
        assert_eq!(found[3].replace("\\\"", "\""), text);
    }
}
