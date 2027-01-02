// SPDX-License-Identifier: GPL-3.0-or-later
use ta_repo_tests::*;

fn access() -> String {
    read("docs/viewer/access.md")
}

fn using() -> String {
    read("docs/viewer/using-the-viewer.md")
}

#[test]
fn oidc_signature_check_documented() {
    let text = access();
    excludes(&text, &["does not check its signature"]);
    assert!(text.contains("32"));
    for doc in [text, read("docs/operations/upgrading.md")] {
        contains(&doc, &["jwks_uri", "id_token_signing_alg_values_supported"]);
    }
}

#[test]
fn docs_and_redoc_are_working_and_assets_listed() {
    let exposing = read("docs/viewer/exposing.md");
    assert!(exposing.contains("/docs/assets/*"));
    for doc in [exposing, read("docs/reference/api.md")] {
        excludes(&doc, &["render blank"]);
    }
}

#[test]
fn push_403_keeps_subscription() {
    let text = read("docs/viewer/live-updates.md");
    excludes(&text, &["404, 410 or 403"]);
    contains(&text, &["404 or 410", "403"]);
}

#[test]
fn inactive_viewer_sign_in_message_documented() {
    assert!(row(&access(), "| Active |").contains("Invalid username or password"));
}

#[test]
fn using_the_viewer_e2_addendum_documented() {
    let text = using();
    contains(
        &text,
        &[
            "Copy chat link",
            "`?chat=<ref>`",
            "`+N`",
            "Install app",
            "A round video tile opens in the lightbox like other videos",
        ],
    );
    excludes(&text, &["A round video tile jumps to its message."]);
}

#[test]
fn the_timeline_filters_are_documented_where_the_changelog_links() {
    assert!(
        read("docs/CHANGELOG.md").contains("viewer/using-the-viewer.md#filter-the-chat-timeline")
    );
    let text = using();
    let s = section(&text, "## Filter the chat timeline");
    let template = read("web/templates/index.html");
    for label in ["Hide messages with pending media", "Hide service messages"] {
        assert!(s.contains(&format!("**{label}**")));
        assert!(template.contains(&format!("t('{label}')")));
    }
    assert!(s.contains("PostgreSQL 16 or later"));
}

#[test]
fn access_documents_all_chats_checkbox_and_zero_chat_grant() {
    let text = access();
    excludes(&text, &["No chats ticked means all chats"]);
    let chats = row(&text, "| Allowed chats |");
    assert!(chats.contains("**All chats**") && chats.to_lowercase().contains("no chats"));
}

#[test]
fn access_documents_share_link_while_signed_in_and_expiry_time() {
    let text = access();
    let s = section(&text, "## Share links");
    assert!(s.to_lowercase().contains("already signed in"));
    either(&s.to_lowercase(), "session stays", "current session");
    assert!(re(r"expires [A-Z][a-z]+ \d{1,2}, \d{4} at \d{2}:\d{2}").is_match(s));
}

#[test]
fn access_quotes_unverified_email_refusal_message() {
    assert!(access().contains("Your email address is not verified at the sign-in provider. Verify it there, then try again."));
}

#[test]
fn transcription_banner_names_master_login_only() {
    contains(
        &section(
            &read("docs/configuration/transcription.md"),
            "## Overview and privacy",
        )
        .to_lowercase(),
        &["master login", "other logins do not"],
    );
}

#[test]
fn using_the_viewer_documents_checklists_pinned_show_in_chat_and_export_timezone() {
    let text = using();
    assert!(text.contains("\n### Checklists\n"));
    let pinned = section(&text, "### Pinned messages");
    assert!(pinned.contains("**Show in chat**"));
    excludes(pinned, &["already loaded in the pane"]);
    either(
        &section(&text, "## Export a chat").to_lowercase(),
        "time zone",
        "timezone",
    );
}
