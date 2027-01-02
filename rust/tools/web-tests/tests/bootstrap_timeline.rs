// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn realtime_display_uses_api_message_order() {
    let helper_body = cut(
        &HTML,
        "const messageSortTime = (msg) =>",
        "// v6.2.0: Find the topics nav entry",
    );
    let sorted_body = cut(
        &HTML,
        "const messageView = computed(() =>",
        "// Group consecutive messages",
    );
    contains(
        helper_body,
        &[
            "moment.utc(msg.date)",
            "sortTimeCache",
            "messageSortTime(b) - messageSortTime(a)",
            "(Number(b?.id) || 0) - (Number(a?.id) || 0)",
        ],
    );
    contains(
        sorted_body,
        &[
            "rows: sortedLoadedMessages.value",
            "const sortedMessages = computed(() => messageView.value.rows)",
        ],
    );
}

#[test]
fn history_cursor_is_not_advanced_by_realtime_refresh() {
    let helper_body = cut(
        &HTML,
        "let oldestMessageCursor = null",
        "// v6.2.0: Find the topics nav entry",
    );
    let refresh_start = HTML
        .find("const checkForNewMessages = async () =>")
        .unwrap();
    let load_start = HTML.find("const loadMessages = async () =>").unwrap();
    let refresh_body = &HTML[refresh_start..load_start];
    let load_body = cut(
        &HTML,
        "const loadMessages = async () =>",
        "const searchMessages = async () =>",
    );
    contains(
        helper_body,
        &["const updateOldestMessageCursor = (loadedMessages) =>"],
    );
    contains(
        load_body,
        &[
            "const cursor = oldestMessageCursor || messageCursor(oldestMessageFrom(messages.value))",
            "before_date=${encodeURIComponent(cursor.date)}",
            "before_id=${cursor.id}",
            "updateOldestMessageCursor(newMessages)",
        ],
    );
    excludes(refresh_body, &["updateOldestMessageCursor"]);
    excludes(load_body, &["reduce((oldest, msg)"]);
    contains(
        refresh_body,
        &["if (chatVersion !== myVersion || messageFilterOn()) return"],
    );
    assert!(load_body.matches("chatVersion !== myVersion").count() >= 2);
}

#[test]
fn jump_to_message_resets_history_pagination() {
    let jump_body = cut(
        &HTML,
        "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
        "watch(showMediaGallery",
    );
    contains(
        jump_body,
        &[
            "const myVersion = ++chatVersion",
            "loading.value = true",
            "messages.value = [...afterRows, ...windowRows]",
            "resetMessagePagination()",
            "setupMessagesScrollObserver()",
        ],
    );
    before(
        jump_body,
        "messages.value = [...afterRows, ...windowRows]",
        "resetMessagePagination()",
    );
    before(
        jump_body,
        "resetMessagePagination()",
        "setupMessagesScrollObserver()",
    );
}

#[test]
fn jump_window_suppresses_realtime_poll() {
    let jump_body = cut(
        &HTML,
        "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
        "watch(showMediaGallery",
    );
    let refresh_body = cut(
        &HTML,
        "const checkForNewMessages = async () =>",
        "const loadMessages = async () =>",
    );
    let reset_body = cut(
        &HTML,
        "const resetMessagePagination = () =>",
        "// Mirrors backend coalesce",
    );
    contains(&HTML, &["const viewingPinnedWindow = ref(false)"]);
    contains(refresh_body, &["|| viewingPinnedWindow.value) return"]);
    contains(
        jump_body,
        &["viewingPinnedWindow.value = !(afterFetchComplete && afterRows.length < windowLimit)"],
    );
    before(
        jump_body,
        "resetMessagePagination()",
        "viewingPinnedWindow.value = !(",
    );
    contains(reset_body, &["viewingPinnedWindow.value = false"]);
    let latest_body = cut(
        &HTML,
        "const scrollToLatest = async () =>",
        "const isOwnMessage = (msg) =>",
    );
    contains(
        latest_body,
        &[
            "if (viewingPinnedWindow.value)",
            "resetMessagePagination()",
            "await loadMessages()",
        ],
    );
    contains(
        &HTML,
        &[r#"v-if="showScrollToBottom || unseenMessageCount > 0 || viewingPinnedWindow""#],
    );
}

#[test]
fn jump_window_fetches_context_and_scrolls_to_target() {
    let jump_body = cut(
        &HTML,
        "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
        "watch(showMediaGallery",
    );
    contains(
        jump_body,
        &[
            "before_id=${messageId + 1}",
            "after_id=${messageId}",
            "${windowLimit}${topicParam}",
            "await Promise.all([",
            "scrollToMessage(messageId, instant, hold)",
        ],
    );
}

#[test]
fn message_rows_bind_the_msg_id_anchor() {
    assert_eq!(HTML.matches(r#":data-msg-id="msg.id""#).count(), 2);
    let queried = matches(r#"querySelector(?:All)?\([`'"]\[(data-[a-z-]+)"#, &HTML);
    assert!(queried.iter().any(|attr| attr == "data-msg-id"));
    for attr in queried {
        assert!(
            HTML.contains(&format!(":{attr}=")) || HTML.contains(&format!(" {attr}=")),
            "{attr}"
        );
    }
}

#[test]
fn scroll_to_message_uses_id_anchor_not_positional_index() {
    excludes(&HTML, &["querySelectorAll('.message-bubble')"]);
    let helper_body = cut(
        &HTML,
        "const findMessageElement = (msgId) =>",
        "const scrollToMessage = (msgId, instant = false, hold = false) =>",
    );
    contains(
        helper_body,
        &[r#"[data-msg-id="${msgId}"]"#, "getGroupedId"],
    );
    let scroll_body = cut(
        &HTML,
        "const scrollToMessage = (msgId, instant = false, hold = false) =>",
        "const openDatePicker",
    );
    contains(
        scroll_body,
        &[
            "findMessageElement(msgId)",
            "scrollIntoView({ behavior: instant || reduceMotion ? 'auto' : 'smooth', block: 'center' })",
        ],
    );
}

#[test]
fn websocket_new_message_respects_pinned_window_and_search() {
    let ws_body = cut(&HTML, "case 'new_message':", "case 'edit':");
    contains(
        ws_body,
        &["if (viewingPinnedWindow.value || messageFilterOn() || messageSearchActive())"],
    );
    before(
        ws_body,
        "viewingPinnedWindow.value",
        "upsertMessages([data.message]",
    );
    contains(ws_body, &["showNotification(data)"]);
}

#[test]
fn jump_to_date_routes_through_window_loader() {
    let date_body = cut(&HTML, "const jumpToDate = async () =>", "// Admin panel");
    contains(date_body, &["await loadMessagesAroundId(", "message.id,"]);
    excludes(&HTML, &["fillGap"]);
    excludes(date_body, &["maxIterations"]);
}

#[test]
fn realtime_polling_skips_search_results() {
    let refresh_body = cut(
        &HTML,
        "const checkForNewMessages = async () =>",
        "const loadMessages = async () =>",
    );
    let search_body = cut(
        &HTML,
        "const searchFilteredMessages = async () =>",
        "const loadChatSearchHitsPage",
    );
    contains(
        refresh_body,
        &["isRefreshing || messageFilterOn() || messageSearchActive()"],
    );
    contains(
        &HTML,
        &[
            "const messageFilterOn = () => deletedOnly.value || editedOnly.value",
            "const messageSearchActive = () => !!messageSearchQuery.value",
        ],
    );
    contains(search_body, &["chatVersion++", "loading.value = false"]);
    before(search_body, "chatVersion++", "loading.value = false");
    before(search_body, "loading.value = false", "await loadMessages()");
}

#[test]
fn realtime_rows_are_filtered_deduped_and_stick_to_bottom() {
    let ws_body = cut(&HTML, "case 'new_message':", "case 'edit':");
    let refresh_body = cut(
        &HTML,
        "const checkForNewMessages = async () =>",
        "const loadMessages = async () =>",
    );
    contains(
        ws_body,
        &[
            "messageBelongsToCurrentTopic(data.message)",
            "isNearMessageBottom(messagesContainer.value)",
            "upsertMessages([data.message], { updateExisting: false })",
        ],
    );
    before(
        ws_body,
        "const shouldStickToBottom",
        "upsertMessages([data.message]",
    );
    contains(
        refresh_body,
        &[
            "upsertMessages(latestMessages)",
            "const shouldStickToBottom = isNearMessageBottom(messagesContainer.value)",
        ],
    );
    contains(
        &HTML,
        &["return !!container && container.scrollTop > -STICK_TO_BOTTOM_PX"],
    );
    excludes(ws_body, &["messages.value.push(data.message)"]);
    excludes(refresh_body, &["messages.value.push(...newMessages)"]);
}

#[test]
fn pagination_reset_called_at_all_entry_points() {
    let topic_body = cut(
        &HTML,
        "const selectTopic = async (chat, topic, options = {}) =>",
        "const activeTab = computed",
    );
    let chat_body = cut(
        &HTML,
        "const selectChat = async (chat, options = {}) =>",
        "const startMessageRefresh = () =>",
    );
    let search_body = cut(
        &HTML,
        "const searchFilteredMessages = async () =>",
        "const loadChatSearchHitsPage",
    );
    contains(topic_body, &["resetMessagePagination()"]);
    contains(chat_body, &["resetMessagePagination()"]);
    contains(search_body, &["resetMessagePagination()"]);
}

#[test]
fn chat_wallpaper_is_a_theme_token_not_a_per_render_style_read() {
    let body = setup_slice(&HTML, "const getMessageBackground = (msg) =>");
    excludes(body, &["getComputedStyle"]);
    contains(body, &["'rgb(var(--tg-own))'", "'rgb(var(--tg-other))'"]);
    excludes(&HTML, &["bubble-alpha"]);
    contains(
        &HTML,
        &[
            "--tg-bubble-image: var(--tg-own-image);",
            "background-image: var(--tg-bubble-image, none);",
        ],
    );
    let root = &HTML[HTML
        .find("        :root {\n            --tg-font:")
        .unwrap()..];
    let root = root.split_once("\n        }").unwrap().0;
    contains(
        root,
        &[
            "--viewer-chat-background: none;",
            "--viewer-chat-tint: none;",
        ],
    );
    excludes(&HTML, &["--tg-chip-bg", "--tg-pane-note-opacity"]);
    contains(
        &HTML,
        &[
            "background-color: var(--tg-service-bg);",
            "color: var(--tg-service-fg);",
            r#"style="background: var(--tg-service-bg); color: var(--tg-service-fg);""#,
            "{{ t('Nothing older in the archive') }}",
        ],
    );
    excludes(
        &HTML,
        &[
            "background: rgba(0,0,0,0.3)",
            "background-color: rgb(var(--tg-sidebar) / 0.85)",
        ],
    );
    assert_eq!(HTML.matches("__VIEWER_CHAT_BACKGROUND__").count(), 1);
    let injection = HTML.find("        :root,\n        :root[data-theme] {\n            __VIEWER_CHAT_BACKGROUND__\n        }").unwrap();
    assert!(HTML.rfind(r#":root[data-theme=""#).unwrap() < injection);
    let pane = cut(
        &HTML,
        "        .messages-scroll,\n        .chat-wallpaper {",
        "\n        }",
    );
    contains(
        pane,
        &[
            "background-image: var(--viewer-chat-tint), var(--viewer-chat-background), var(--tg-wall-pattern), var(--tg-wall-gradient);",
        ],
    );
    for prop in [
        "background-size",
        "background-repeat",
        "background-position",
    ] {
        let values = one(&format!("{prop}: ([^;]+);"), pane);
        assert!(values.split(", ").count() >= 7, "{prop}");
    }
    excludes(pane, &["background-attachment"]);
}

#[test]
fn topic_filter_mirrors_backend_default() {
    let belongs_body = cut(
        &HTML,
        "const messageBelongsToCurrentTopic = (msg) =>",
        "const upsertMessages",
    );
    contains(belongs_body, &["reply_to_top_id ?? GENERAL_TOPIC_ID"]);
    contains(&HTML, &["const GENERAL_TOPIC_ID = 1"]);
    contains(belongs_body, &["const topicId = activeTopicId()"]);
    excludes(belongs_body, &["currentNav.value"]);
}

#[test]
fn load_messages_handles_auth_expiry() {
    let load_body = cut(
        &HTML,
        "const loadMessages = async () =>",
        "const searchMessages = async () =>",
    );
    let refresh_body = cut(
        &HTML,
        "const checkForNewMessages = async () =>",
        "const loadMessages = async () =>",
    );
    contains(
        load_body,
        &["res.status === 401", "isAuthenticated.value = false"],
    );
    contains(
        refresh_body,
        &["res.status === 401", "isAuthenticated.value = false"],
    );
}

#[test]
fn poll_deletion_pass_is_range_bounded() {
    let refresh_body = cut(
        &HTML,
        "const checkForNewMessages = async () =>",
        "const loadMessages = async () =>",
    );
    contains(
        refresh_body,
        &[
            "const serverOldest = oldestMessageFrom(latestMessages)",
            "compareMessagesDesc(m, serverOldest) <= 0",
        ],
    );
}

#[test]
fn gallery_close_restores_reading_position_and_focus() {
    let watcher_body = cut(
        &HTML,
        "watch(showMediaGallery",
        "const filteredChats = computed",
    );
    let jump_body = cut(
        &HTML,
        "const jumpToMessage = async (item, ticket = null) =>",
        "const formatMediaDate = (dateStr) =>",
    );
    contains(&HTML, &["let galleryReturnState = null"]);
    contains(
        watcher_body,
        &[
            "scrollTop: messagesContainer.value ? messagesContainer.value.scrollTop : 0",
            "document.activeElement instanceof HTMLElement",
            "returnState.focusElement.isConnected",
        ],
    );
    contains(jump_body, &["galleryReturnState = null"]);
    before(
        watcher_body,
        "setupMessagesScrollObserver()",
        "returnState.chatRef === (selectedChat.value?.ref ?? null)",
    );
}

#[test]
fn toast_exists_and_is_wired_into_jump_failure_path() {
    contains(
        &HTML,
        &[
            "const toastMessage = ref(null)",
            "const showToast = (message, ms = 4000) =>",
            r#"v-if="toastMessage""#,
            "toastMessage,",
            "showToast,",
        ],
    );
    let jump_body = cut(
        &HTML,
        "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
        "watch(showMediaGallery",
    );
    contains(
        jump_body,
        &[
            "showToast(t('Could not load messages around that message'))",
            "if (!response.ok) throw",
        ],
    );
    let chats_body = cut(
        &HTML,
        "const loadChats = async (append = false) =>",
        "const loadMessages = async () =>",
    );
    contains(chats_body, &["showToast(t('Failed to load chats'))"]);
    let load_body = cut(
        &HTML,
        "const loadMessages = async () =>",
        "const searchMessages = async () =>",
    );
    contains(load_body, &["showToast(t('Failed to load messages'))"]);
    let refresh_body = cut(
        &HTML,
        "const checkForNewMessages = async () =>",
        "const loadMessages = async () =>",
    );
    excludes(refresh_body, &["showToast("]);
    let date_body = cut(&HTML, "const jumpToDate = async () =>", "// Admin panel");
    contains(
        date_body,
        &[
            "showToast(t('No messages found for this date'))",
            "showToast(t('Failed to jump to date. Please try again.'))",
        ],
    );
    excludes(date_body, &["alert("]);
}

#[test]
fn shipped_debug_logs_are_absent() {
    excludes(
        &HTML,
        &[
            "'>>> Loading more messages",
            "console.log('Stats loaded:'",
            "console.log('[DEBUG] onMounted started')",
            "console.log('[DEBUG] Fetching /api/auth/check...')",
            "console.log('[DEBUG] Fetch response:'",
            "console.log('[DEBUG] Auth response data:'",
            "console.log('[DEBUG] authRequired:'",
        ],
    );
}

#[test]
fn unseen_message_badge_tracks_background_arrivals() {
    let ws_body = cut(&HTML, "case 'new_message':", "case 'edit':");
    let refresh_body = cut(
        &HTML,
        "const checkForNewMessages = async () =>",
        "const loadMessages = async () =>",
    );
    let scroll_body = cut(
        &HTML,
        "const handleScroll = (e) =>",
        "const loadMoreMessages = () =>",
    );
    contains(ws_body, &["unseenMessageCount.value += 1"]);
    contains(
        refresh_body,
        &["unseenMessageCount.value += newMessages.length"],
    );
    contains(scroll_body, &["unseenMessageCount.value = 0"]);
    let reset_body = cut(
        &HTML,
        "const resetMessagePagination = () =>",
        "// Mirrors backend coalesce",
    );
    contains(reset_body, &["unseenMessageCount.value = 0"]);
    let latest_body = cut(
        &HTML,
        "const scrollToLatest = async () =>",
        "const isOwnMessage = (msg) =>",
    );
    contains(latest_body, &["unseenMessageCount.value = 0"]);
    contains(
        &HTML,
        &[
            r#"v-if="showScrollToBottom || unseenMessageCount > 0 || viewingPinnedWindow""#,
            "plural(unseenMessageCount, '{count} new message', '{count} new messages')",
            "t('Scroll to the latest messages')",
        ],
    );
}

#[test]
fn reaction_ws_case_patches_message_reactions() {
    let ws_start = HTML
        .find("const handleWebSocketMessage = (data) =>")
        .unwrap();
    let ws_body = &HTML[ws_start..];
    contains(ws_body, &["case 'reaction':"]);
    let reaction_body = cut(ws_body, "case 'reaction':", "case 'delete':");
    contains(
        reaction_body,
        &[
            "selectedChat.value?.ref !== data.chat_ref",
            "applyLiveReactions(reactionMsg, data.reactions)",
        ],
    );
    contains(
        cut(
            &HTML,
            "const applyLiveReactions = (msg, reactions) =>",
            "const formatReactionEmoji",
        ),
        &["msg.reactions = live"],
    );
    contains(&HTML, &[r#"v-for="reaction in (msg.reactions || [])""#]);
}

#[test]
fn detached_window_loads_newer_pages_with_independent_state() {
    contains(
        &HTML,
        &[
            r#"ref="loadNewerSentinel""#,
            "const loadNewerSentinel = ref(null)",
            "const hasMoreNewer = ref(false)",
            "const loadingNewer = ref(false)",
            "let newestMessageId = null",
            "let messagesNewerObserver = null",
        ],
    );
    let loader_body = cut(
        &HTML,
        "const loadNewerMessages = async () =>",
        "const searchMessages = async () =>",
    );
    contains(
        loader_body,
        &[
            "loadingNewer.value || newerLoadError.value || !hasMoreNewer.value",
            "after_id=${newestMessageId}",
            "${topicParam}",
        ],
    );
    assert!(loader_body.matches("chatVersion !== myVersion").count() >= 2);
    contains(
        loader_body,
        &["upsertMessages(newMessages)", "newestMessageId = newest.id"],
    );
    let jump_body = cut(
        &HTML,
        "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
        "watch(showMediaGallery",
    );
    contains(
        jump_body,
        &[
            "newestMessageId = newestLoadedMessageId()",
            "hasMoreNewer.value = !afterFetchComplete || afterRows.length === windowLimit",
        ],
    );
    contains(&HTML, &[r#"@click="jumpToReply(msg.reply_to_msg_id)""#]);
    let reply_body = cut(
        &HTML,
        "const jumpToReply = async (msgId, ticket = null) =>",
        "const calendarAvailabilityKey",
    );
    contains(
        reply_body,
        &[
            "findMessageElement(msgId)",
            "await loadMessagesAroundId(msgId)",
        ],
    );
}

#[test]
fn newer_sentinel_and_live_tail_transition_are_independent() {
    let observer_body = cut(
        &HTML,
        "const setupMessagesScrollObserver = () =>",
        "// Stats data",
    );
    contains(
        observer_body,
        &[
            "messagesScrollObserver = new IntersectionObserver",
            "messagesNewerObserver = new IntersectionObserver",
            "loadMessages()",
            "loadNewerMessages()",
            "loadMoreSentinel.value",
            "loadNewerSentinel.value",
        ],
    );
    let loader_body = cut(
        &HTML,
        "const loadNewerMessages = async () =>",
        "const searchMessages = async () =>",
    );
    contains(
        loader_body,
        &[
            "if (newMessages.length < limit)",
            "hasMoreNewer.value = false",
            "viewingPinnedWindow.value = false",
            "startMessageRefresh()",
        ],
    );
    let reset_body = cut(
        &HTML,
        "const resetMessagePagination = () =>",
        "// Mirrors backend coalesce",
    );
    contains(
        reset_body,
        &[
            "hasMoreNewer.value = false",
            "loadingNewer.value = false",
            "newestMessageId = null",
        ],
    );
}
