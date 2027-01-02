// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn closing_the_chat_search_returns_focus_to_its_button() {
    let close = &HTML[HTML.find("const closeChatSearch = async () =>").unwrap()..];
    let close = close.split_once("\n                }\n").unwrap().0;
    before(close, "chatSearchOpen.value = false", "await nextTick()");
    assert!(
        close
            .trim_end()
            .ends_with("chatSearchButton.value?.focus()")
    );
    contains(&HTML, &[r#"ref="chatSearchButton""#]);
    let out = &HTML[HTML
        .find("const onChatSearchFocusOut = (event) =>")
        .unwrap()..];
    contains(
        out.split_once("\n                }\n").unwrap().0,
        &["event.currentTarget.contains(event.relatedTarget)"],
    );
    contains(&HTML, &[r#"@focusout="onChatSearchFocusOut""#]);
    let switch = &HTML[HTML
        .find("watch(() => [selectedChat.value?.ref, selectedPaneTopic.value?.id], () => {")
        .unwrap()..];
    contains(
        switch.split_once("\n                })").unwrap().0,
        &["chatSearchOpen.value = false"],
    );
}

#[test]
fn pictures_open_from_the_keyboard() {
    contains(
        &HTML,
        &[r#"<button type="button" class="album-item media-open"#],
    );
    assert_eq!(
        HTML.matches(
            r#"class="media-open media-frame cursor-pointer hover:opacity-90 transition""#
        )
        .count(),
        2
    );
    contains(
        &HTML,
        &[
            r#":aria-label="isBubbleDeleted(msg) ? t('Open photo, deleted in Telegram') : t('Open photo')" @click="openMedia(msg)""#,
            r#":aria-label="isBubbleDeleted(msg) ? t('Open GIF, deleted in Telegram') : t('Open GIF')" @click="openMedia(msg)""#,
            r#"class="media-open media-frame rounded-lg cursor-pointer hover:opacity-90 transition""#,
            r#":aria-label="t('Open image')" @click="openMedia(msg)""#,
            r#"class="media-open aspect-square relative cursor-pointer group overflow-hidden""#,
        ],
    );
    let ring = &HTML[HTML.find(".media-open:focus-visible::after {").unwrap()..];
    contains(
        ring.split_once("}").unwrap().0,
        &["inset 0 0 0 3px rgb(var(--tg-focus))"],
    );
}

#[test]
fn one_pinned_message_is_not_plural() {
    excludes(
        &HTML.replace("pinnedMessages.length === 1 ? 'Open pinned message' : `View all ${pinnedMessages.length} pinned messages`", ""),
        &[r#"View all ${pinnedMessages.length} pinned messages`""#],
    );
}

#[test]
fn poll_vote_count_shares_the_time_line() {
    let body = &HTML[HTML
        .find(r#"<div class="message-body" dir="auto">"#)
        .unwrap()..];
    let body = body
        .split_once(r#"<span class="message-meta" dir="ltr">"#)
        .unwrap()
        .0;
    contains(
        body,
        &[r#"<span v-if="currentPoll(msg)?.results" class="poll-votes text-tg-meta">"#],
    );
    let poll = &HTML[HTML
        .find(r#"<div v-if="currentPoll(msg)" class="poll"#)
        .unwrap()..];
    let poll = poll.split_once("<!-- Extended media chip").unwrap().0;
    excludes(poll, &["poll-votes"]);
}

#[test]
fn pinned_bar_shows_no_time() {
    excludes(&HTML, &["formatTime(pinnedMessage.date)"]);
}

#[test]
fn folder_tabs_carry_no_count_that_reads_as_unread() {
    excludes(
        &HTML,
        &[r#"<span class="folder-tab-count">{{ folder.chat_count }}</span>"#],
    );
    contains(
        &HTML,
        &[
            r#":title="plural(folder.chat_count, '{count} chat', '{count} chats')""#,
            "mediaTabs.filter(tab => mediaGalleryCounts.value[tab.id] !== 0 || tab.id === mediaGalleryTab.value)",
            r#"<button v-for="tab in galleryTabs""#,
            r#"<span v-if="mediaGalleryCounts[tab.id]" class="folder-tab-count">"#,
        ],
    );
}

#[test]
fn what_changed_has_its_own_glyph_and_an_unseen_dot() {
    let button = &HTML[HTML.find(r#"<button @click="openChangesFeed""#).unwrap()..];
    let button = button.split_once("</button>").unwrap().0;
    contains(
        button,
        &[r#"<circle cx="16.5" cy="16.5" r="5"/><path d="M16.5 14v2.5l1.6 1"/>"#],
    );
    excludes(button, &["M3 12a9 9 0 1 0 9-9"]);
    contains(
        button,
        &[r#"<span v-if="changesUnseen" class="changes-dot" aria-hidden="true"></span>"#],
    );
    let opener = &HTML[HTML
        .find("const openChangesFeed = (fromMenu = false, chat = null, returnFocus = null) => {")
        .unwrap()..];
    let opener = opener.split_once("\n                }").unwrap().0;
    assert_eq!(opener.matches("markChangesSeen()").count(), 1);
    contains(opener, &["if (!changesChat.value) markChangesSeen()"]);
}

#[test]
fn the_confirm_and_export_dialogs_keep_tab_inside() {
    contains(
        &HTML,
        &[
            r#"@keydown.tab="cycleTabWithin(confirmDialog, $event)""#,
            r#"@keydown.tab="cycleTabWithin(exportDialog, $event)""#,
            "                    cycleTabWithin,\n",
        ],
    );
}

#[test]
fn what_changed_has_a_glyph_of_its_own() {
    let glyph = r#"<circle cx="16.5" cy="16.5" r="5"/><path d="M16.5 14v2.5l1.6 1"/>"#;
    assert_eq!(HTML.matches(glyph).count(), 4);
    excludes(&HTML, &["M22 12h-4l-3 9L9 3l-3 9H2"]);
    let menu_row = &HTML[HTML
        .find(r#"@click="closeMainMenu(false); openChangesFeed(true)""#)
        .unwrap()..];
    let menu_row = menu_row.split_once("</button>").unwrap().0;
    contains(menu_row, &[glyph]);
}

#[test]
fn the_transcribed_label_carries_a_glyph() {
    let label = cut(
        &HTML,
        r#"<span v-else class="inline-flex items-center gap-1"><svg"#,
        "</span>",
    );
    assert!(label.ends_with("{{ t('Transcribed').toLocaleLowerCase() }}"));
    contains(label, &[r#"<path d="M14 16h4"/>"#]);
}

#[test]
fn hidden_media_names_a_share_link_as_a_link() {
    contains(
        &HTML,
        &[
            "const sessionWord = computed(() => (userRole.value === 'token' ? 'link' : 'login'))",
            "get hidden() { return t(sessionWord.value === 'link' ? 'hidden for this link' : 'hidden for this login') },",
        ],
    );
    excludes(&HTML, &["hidden: 'hidden for this login'"]);
}

#[test]
fn a_deleted_gallery_tile_uses_the_photo_pill() {
    excludes(&HTML, &["--tg-media-deleted-fg"]);
    contains(
        &HTML,
        &[
            r#"<span v-if="item.is_deleted" class="media-tile-badge media-tile-deleted">"#,
            r#":title="item.is_deleted ? deletedTitle(item) : null""#,
            "deleted_at: m.deleted_at || null,",
        ],
    );
}
