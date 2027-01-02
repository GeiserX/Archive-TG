// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn bubble_account_label_shows_when_several_archived_accounts_speak() {
    contains(
        &HTML,
        &["const ids = new Set(selectedChat.value?.accounts || [])"],
    );
    excludes(&HTML, &["chatAccountLabels(selectedChat.value).length > 1"]);
    contains(
        &HTML,
        &[
            "if (row.sender_account_id != null) ids.add(row.sender_account_id)",
            "selectedChat.value?.type !== 'private' && bubbleAccountIds.value.size > 1",
            r#"<span v-if="isOwnMessage(msg) && bubbleAccountLabel(msg)" class="meta-signature order-2" :style="accountTagStyle(msg.sender_account_id)">"#,
        ],
    );
    excludes(
        &HTML,
        &[
            r#"class="sender-account""#,
            ".sender-account",
            r#"<span v-if="senderAccountLabel(msg)" class="account-chip">"#,
        ],
    );
}

fn account_setup(accounts: &[u32]) -> String {
    let labels = accounts
        .iter()
        .map(|id| json!({"id":id,"label":format!("Account {id}")}))
        .collect::<Vec<_>>();
    format!(
        "const ref = (value) => ({{ value }});\nconst computed = (fn) => ({{ get value() {{ return fn() }} }});\nconst accountList = ref({});\n",
        dumps(&json!(labels))
    )
}

fn bubble_chip_labels(accounts: &[u32], holders: &[u32], senders: &[u32], kind: &str) -> Value {
    let rows = senders
        .iter()
        .map(|id| json!({"sender_account_id":id}))
        .collect::<Vec<_>>();
    let setup = format!(
        "{}const selectedChat = ref({{ type: {}, accounts: {} }});\nconst sortedMessages = ref({});",
        account_setup(accounts),
        dumps(&json!(kind)),
        dumps(&json!(holders)),
        dumps(&json!(rows))
    );
    run_setup_program(
        &HTML,
        &[
            "const accountLabels = computed(() =>",
            "const multiAccount = computed(() =>",
            "const accountLabel = (id) =>",
            "const senderAccountLabel = (msg) =>",
            "const bubbleAccountIds = computed(() => {",
            "const bubbleAccountLabel = (msg) =>",
        ],
        &setup,
        "console.log(JSON.stringify(sortedMessages.value.map(bubbleAccountLabel)))",
    )
}

fn private_speakers(accounts: &[u32], chat: Value, messages: Value) -> Value {
    let setup = format!(
        "{}const selectedChat = ref({});",
        account_setup(accounts),
        dumps(&chat)
    );
    run_setup_program(
        &HTML,
        &[
            "const accountLabels = computed(() =>",
            "const multiAccount = computed(() =>",
            "const accountLabel = (id) =>",
            "const privateSpeakerLabel = (msg) =>",
            "const isOwnMessage = (msg) =>",
            "const getChatName = (chat) =>",
        ],
        &setup,
        &format!(
            "console.log(JSON.stringify({}.map(privateSpeakerLabel)))",
            dumps(&messages)
        ),
    )
}

#[test]
fn bubble_account_chip_runs_for_holders_and_speakers() {
    assert_eq!(
        bubble_chip_labels(&[1], &[1], &[1, 1], "supergroup"),
        json!(["", ""])
    );
    assert_eq!(
        bubble_chip_labels(&[1, 2], &[1], &[1, 1], "supergroup"),
        json!(["", ""])
    );
    assert_eq!(
        bubble_chip_labels(&[1, 2], &[1, 2], &[1, 1], "supergroup"),
        json!(["Account 1", "Account 1"])
    );
    assert_eq!(
        bubble_chip_labels(&[1, 2], &[1], &[1, 2], "supergroup"),
        json!(["Account 1", "Account 2"])
    );
}

#[test]
fn a_private_chat_between_two_archived_accounts_has_no_label() {
    assert_eq!(
        bubble_chip_labels(&[1, 2], &[1], &[1, 2], "private"),
        json!(["", ""])
    );
    assert_eq!(
        bubble_chip_labels(&[1, 2], &[2], &[1, 2], "private"),
        json!(["", ""])
    );
}

#[test]
fn a_private_chat_tells_a_screen_reader_who_spoke() {
    assert_eq!(
        private_speakers(
            &[1, 2],
            json!({"type": "private", "id": 2002, "account_id": 1, "accounts": [1], "first_name": "Robin"}),
            json!([{"sender_account_id": 1, "is_outgoing": 1}, {"sender_account_id": 2, "is_outgoing": 0}])
        ),
        json!(["Account 1", "Robin"])
    );
    assert_eq!(
        private_speakers(
            &[1, 2],
            json!({"type": "private", "id": 1001, "account_id": 2, "accounts": [2], "first_name": "Sam"}),
            json!([{"sender_account_id": 1, "is_outgoing": 0}, {"sender_account_id": 2, "is_outgoing": 1}])
        ),
        json!(["Sam", "Account 2"])
    );
    assert_eq!(
        private_speakers(
            &[1],
            json!({"type": "private", "id": 3003, "account_id": 1, "accounts": [1], "first_name": "Juniper"}),
            json!([{"is_outgoing": 1}, {"is_outgoing": 0}])
        ),
        json!(["You", "Juniper"])
    );
    assert_eq!(
        private_speakers(
            &[1, 2],
            json!({"type": "supergroup", "id": -1001, "account_id": 1, "accounts": [1, 2], "title": "Garden"}),
            json!([{"sender_account_id": 1, "is_outgoing": 1}, {"sender_account_id": 2, "is_outgoing": 0}])
        ),
        json!(["", ""])
    );
}

#[test]
fn the_private_speaker_is_read_at_each_run() {
    contains(
        &HTML,
        &[
            r#"<span v-if="isRunEnd(index) && privateSpeakerLabel(msg)" class="sr-only">{{ privateSpeakerLabel(msg) }}:</span>"#,
            r#"<span v-else-if="isRunEnd(index) && privateSpeakerLabel(msg)" class="sr-only">{{ privateSpeakerLabel(msg) }},</span>"#,
            "\n                    privateSpeakerLabel,\n",
        ],
    );
}
