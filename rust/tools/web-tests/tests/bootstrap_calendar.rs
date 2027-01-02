// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn flatpickr_month_is_static_text_not_a_native_select() {
    contains(&HTML, &["monthSelectorType: 'static',"]);
    excludes(
        &HTML,
        &[
            ".flatpickr-monthDropdown-months",
            ".flatpickr-monthDropdown-month",
        ],
    );
    contains(&HTML, &["color-scheme: dark;"]);
}

#[test]
fn date_picker_fetches_month_availability_and_marks_days() {
    contains(
        &HTML,
        &[
            "const calendarAvailabilityCache = new Map()",
            "let calendarAvailabilityRequestSeq = 0",
            "const loadCalendarAvailability = async (year, month) =>",
            "/messages/dates?month=${monthKey}&timezone=${encodeURIComponent(timezone)}",
            "onOpen:",
            "onMonthChange:",
            "onYearChange:",
            "loadCalendarAvailability(instance.currentYear, instance.currentMonth)",
            "onDayCreate:",
            "calendar-available-date",
        ],
    );
    excludes(&HTML, &["calendar-availability-dot"]);
    contains(&HTML, &["dayElem.classList.add('calendar-empty-date')"]);
    excludes(&HTML, &["dayElem.classList.add('flatpickr-disabled'"]);
    contains(
        &HTML,
        &["dayElem.setAttribute('aria-label'", "dayElem.title ="],
    );
    excludes(
        &HTML[HTML.find("flatpickr(datePickerInput.value").unwrap()
            ..HTML.find("const closeDatePicker").unwrap()],
        &["disable:"],
    );
}

#[test]
fn calendar_availability_is_topic_scoped_stale_safe_and_fail_open() {
    let availability_body = cut(
        &HTML,
        "const loadCalendarAvailability = async (year, month) =>",
        "const openDatePicker",
    );
    contains(
        availability_body,
        &[
            "calendarAvailabilityKey(chatRef, topicId, timezone, monthKey)",
            "url += `&topic_id=${topicId}`",
        ],
    );
    assert!(
        availability_body
            .matches("requestSeq !== calendarAvailabilityRequestSeq")
            .count()
            >= 2
    );
    contains(
        availability_body,
        &[
            "calendarAvailableDates.value = null",
            "catch (e)",
            "flatpickrInstance.redraw()",
        ],
    );
    contains(
        &HTML,
        &[
            "calendarAvailabilityCache.clear()",
            "calendarAvailabilityRequestSeq++",
        ],
    );
}

#[test]
fn date_picker_uses_viewer_timezone_and_topic_for_date_jump() {
    let picker_body = cut(
        &HTML,
        "const openDatePicker = (initialDate) =>",
        "const closeDatePicker",
    );
    contains(
        picker_body,
        &[
            "moment.tz(viewerTimezone.value).locale('en').format('YYYY-MM-DD')",
            "maxDate: viewerToday",
        ],
    );
    excludes(picker_body, &["maxDate: 'today'"]);
    let jump_body = cut(&HTML, "const jumpToDate = async () =>", "// Admin panel");
    contains(
        jump_body,
        &[
            "let dateUrl =",
            "dateUrl += `&topic_id=${topicIdAtStart}`",
            "const topicIdAtStart = activeTopicId()",
        ],
    );
}

#[test]
fn pane_topic_scope_survives_sidebar_navigation() {
    contains(&HTML, &["const selectedPaneTopic = ref(null)"]);
    let active_body = cut(&HTML, "const activeTopicId = () =>", "// Contract mirror");
    contains(active_body, &["selectedPaneTopic.value?.id"]);
    excludes(active_body, &["currentNav.value"]);
    let topic_body = cut(
        &HTML,
        "const selectTopic = async (chat, topic, options = {}) =>",
        "const activeTab = computed",
    );
    contains(topic_body, &["selectedPaneTopic.value = topic"]);
    before(
        topic_body,
        "selectedPaneTopic.value = topic",
        "await loadMessages()",
    );
    let chat_body = cut(
        &HTML,
        "const selectChat = async (chat, options = {}) =>",
        "const startMessageRefresh",
    );
    contains(chat_body, &["selectedPaneTopic.value = null"]);
    let back_body = cut(&HTML, "const navigateBack = () =>", "const loadFolders");
    excludes(back_body, &["selectedPaneTopic.value"]);
    contains(
        back_body,
        &["Main panel keeps showing current topic messages"],
    );
    contains(
        &HTML,
        &[
            r#":class="{'is-active': selectedPaneTopic?.id === topic.id}""#,
            r#"<template v-if="selectedPaneTopic?.title">"#,
        ],
    );
}

#[test]
fn all_pane_requests_use_retained_topic_scope() {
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
    let load_body = cut(
        &HTML,
        "const loadMessages = async () =>",
        "const loadNewerMessages",
    );
    let newer_body = cut(
        &HTML,
        "const loadNewerMessages = async () =>",
        "const retryNewerMessages",
    );
    contains(jump_body, &["const topicId = activeTopicId()"]);
    contains(refresh_body, &["const topicId = activeTopicId()"]);
    contains(load_body, &["const topicId = activeTopicId()"]);
    contains(newer_body, &["const topicId = activeTopicId()"]);
    excludes(jump_body, &["currentNav.value"]);
    excludes(refresh_body, &["currentNav.value"]);
    excludes(load_body, &["currentNav.value"]);
    let availability_body = cut(
        &HTML,
        "const loadCalendarAvailability = async (year, month) =>",
        "const handleDatePickerKeydown",
    );
    contains(
        availability_body,
        &[
            "const topicId = activeTopicId()",
            "url += `&topic_id=${topicId}`",
        ],
    );
    let by_date_body = cut(&HTML, "const jumpToDate = async () =>", "// Admin panel");
    contains(
        by_date_body,
        &[
            "const topicIdAtStart = activeTopicId()",
            "dateUrl += `&topic_id=${topicIdAtStart}`",
        ],
    );
}

#[test]
fn newer_failure_pauses_observer_and_exposes_retry() {
    contains(
        &HTML,
        &[
            "const newerLoadError = ref('')",
            "let newerLoadRequestSeq = 0",
            r#"v-else-if="newerLoadError""#,
            r#"@click="retryNewerMessages""#,
            "Could not load newer messages.",
        ],
    );
    let observer_body = cut(
        &HTML,
        "messagesNewerObserver = new IntersectionObserver",
        "// Observe each independent edge",
    );
    contains(observer_body, &["!newerLoadError.value"]);
    let loader_body = cut(
        &HTML,
        "const loadNewerMessages = async () =>",
        "const retryNewerMessages",
    );
    let catch_body = &loader_body
        [loader_body.find("} catch (e) {").unwrap()..loader_body.find("} finally {").unwrap()];
    contains(
        catch_body,
        &["newerLoadError.value = t('Could not load newer messages.')"],
    );
    excludes(catch_body, &["hasMoreNewer.value = false"]);
    contains(
        loader_body,
        &[
            "requestSeq === newerLoadRequestSeq",
            "newerLoadError.value = ''",
        ],
    );
    let retry_body = cut(
        &HTML,
        "const retryNewerMessages = () =>",
        "const searchMessages",
    );
    contains(
        retry_body,
        &["newerLoadError.value = ''", "loadNewerMessages()"],
    );
    let reset_body = cut(
        &HTML,
        "const resetMessagePagination = () =>",
        "// Mirrors backend coalesce",
    );
    contains(
        reset_body,
        &[
            "newerLoadError.value = ''",
            "newerLoadRequestSeq++",
            "loadingNewer.value = false",
        ],
    );
}

#[test]
fn date_picker_dialog_accessibility_and_mobile_calendar() {
    contains(
        &HTML,
        &[
            ".date-separator button {",
            r#"<button type="button" @click="openDatePicker(msg.date)""#,
            r#"role="dialog" aria-modal="true" aria-labelledby="date-picker-title""#,
            r#"id="date-picker-title""#,
            r#"<button type="button" @click="closeDatePicker()" class="tg-text-btn">{{ t('Cancel') }}</button>"#,
            r#":aria-label="t('Date to jump to')""#,
            "disableMobile: true",
            "inline: true,",
            "appendTo: datePickerCalendarHost.value",
            r#"<div v-show="!calendarMonthView" ref="datePickerCalendarHost" class="date-picker-calendar"></div>"#,
            r#"@click="toggleCalendarMonthView()""#,
            r#"@click="pickCalendarMonth(cell.index)""#,
        ],
    );
    let handler_body = cut(
        &HTML,
        "const handleDatePickerKeydown = (event) =>",
        "const openDatePicker",
    );
    contains(
        handler_body,
        &[
            "event.key === 'Escape'",
            "if (event.shiftKey) stepCalendarYear(delta)",
            "cycleTabWithin(datePickerDialog.value, event)",
            "event.preventDefault()",
        ],
    );
    let open_body = cut(
        &HTML,
        "const openDatePicker = (initialDate) =>",
        "const closeDatePicker",
    );
    contains(
        open_body,
        &[
            "document.activeElement instanceof HTMLElement",
            "document.addEventListener('keydown', handleDatePickerKeydown)",
            "focusCalendarDay()",
        ],
    );
    let close_body = cut(
        &HTML,
        "const closeDatePicker = (invalidateJump = true) =>",
        "const jumpToDate",
    );
    contains(
        close_body,
        &[
            "if (invalidateJump) dateJumpRequestSeq++",
            "document.removeEventListener('keydown', handleDatePickerKeydown)",
            "trigger?.isConnected",
            "trigger.focus()",
        ],
    );
    contains(
        &HTML,
        &[
            r#"role="status" aria-live="polite" aria-atomic="true""#,
            "@media (max-height: 700px)",
            "max-height: calc(100dvh - 2rem)",
            "overflow-y-auto",
        ],
    );
}

#[test]
fn calendar_status_deduplicates_requests_and_fails_open_visibly() {
    contains(
        &HTML,
        &[
            "const calendarAvailabilityLoading = ref(false)",
            "const calendarAvailabilityError = ref('')",
            "const calendarAvailabilityInFlight = new Set()",
            "let calendarAvailabilityActiveKey = null",
            r#"v-if="calendarAvailabilityLoading" role="status" aria-live="polite""#,
            r#"v-else-if="calendarAvailabilityError" role="status" aria-live="polite""#,
            "Could not check which days have messages",
        ],
    );
    let availability_body = cut(
        &HTML,
        "const loadCalendarAvailability = async (year, month) =>",
        "const handleDatePickerKeydown",
    );
    contains(
        availability_body,
        &[
            "calendarAvailabilityInFlight.has(cacheKey)",
            "calendarAvailabilityInFlight.add(cacheKey)",
            "calendarAvailabilityInFlight.delete(cacheKey)",
            "calendarAvailabilityActiveKey = cacheKey",
            "calendarAvailabilityActiveKey !== cacheKey",
            "calendarAvailabilityLoading.value = true",
            "calendarAvailabilityLoading.value = false",
            "calendarAvailabilityError.value = t('Could not check which days have messages')",
        ],
    );
    excludes(
        &HTML[HTML.find("flatpickr(datePickerInput.value").unwrap()
            ..HTML.find("const closeDatePicker").unwrap()],
        &["disable:"],
    );
}

#[test]
fn empty_date_nearest_result_warns_before_navigation() {
    let jump_body = cut(&HTML, "const jumpToDate = async () =>", "// Admin panel");
    contains(
        jump_body,
        &[
            "const selectedDateHadAvailability =",
            "calendarAvailableDates.value?.has(selectedDateAtStart) === true",
            "const messageLocalDate = moment.utc(message.date).tz(viewerTimezone.value).locale('en').format('YYYY-MM-DD')",
            "if (!selectedDateHadAvailability && messageLocalDate !== selectedDateAtStart)",
        ],
    );
    let toast = "showToast(t('No messages on {date}; showing nearest message on {nearest}.', {";
    contains(jump_body, &[toast]);
    let response_body = &jump_body[jump_body.find("const message = await res.json()").unwrap()..];
    before(response_body, toast, "closeDatePicker(false)");
}

#[test]
fn date_jump_latest_intent_wins_and_cancellation_propagates_to_window_load() {
    contains(&HTML, &["let dateJumpRequestSeq = 0"]);
    let open_body = cut(
        &HTML,
        "const openDatePicker = (initialDate) =>",
        "const closeDatePicker",
    );
    contains(open_body, &["dateJumpRequestSeq++"]);
    let jump_body = cut(&HTML, "const jumpToDate = async () =>", "// Admin panel");
    contains(
        jump_body,
        &[
            "const jumpRequestSeq = ++dateJumpRequestSeq",
            "const jump = startViewJump()",
        ],
    );
    let stale = &jump_body
        [jump_body.find("const stale = () =>").unwrap()..jump_body.find("try {").unwrap()];
    contains(
        stale,
        &["!jump.current()", "jumpRequestSeq !== dateJumpRequestSeq"],
    );
    assert!(jump_body.matches("if (stale()) return").count() >= 3);
    contains(
        jump_body,
        &[
            "if (!jump.current() || jumpRequestSeq !== dateJumpRequestSeq) return",
            "closeDatePicker(false)",
            "() => jump.current() && jumpRequestSeq === dateJumpRequestSeq",
        ],
    );
    let window_body = cut(
        &HTML,
        "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
        "watch(showMediaGallery",
    );
    contains(
        window_body,
        &[
            "const isCurrentIntent = () =>",
            "!externalGuard || externalGuard()",
        ],
    );
    before(
        window_body,
        "await Promise.all(",
        "if (!isCurrentIntent()) return",
    );
    before(
        window_body,
        "if (!isCurrentIntent()) return",
        "messages.value = [...afterRows",
    );
}

#[test]
fn date_separators_are_not_individually_sticky() {
    let separator_css = cut(&HTML, ".date-separator {", "}");
    excludes(separator_css, &["position: sticky"]);
    assert_eq!(HTML.matches("position: sticky").count(), 4);
    for selector in [
        "html .popover-sheet::before {",
        ".change-day-pill {",
        ".list-back-row {",
        ".admin-checklist-head {",
    ] {
        let rule = &HTML[HTML.find(selector).unwrap()..];
        let rule = rule.split_once("}").unwrap().0;
        contains(rule, &["position: sticky"]);
    }
}

#[test]
fn floating_date_pill_is_a_single_element_outside_the_scroller() {
    assert_eq!(HTML.matches(r#"class="floating-date-pill""#).count(), 1);
    assert!(
        HTML.find(r#"class="floating-date-pill""#).unwrap()
            > HTML.find(r#"<div ref="scrollAnchor">"#).unwrap()
    );
    contains(&HTML, &[r#"role="heading" aria-level="5""#]);
    let pill = after(&HTML, r#"class="floating-date-pill""#)
        .chars()
        .take(400)
        .collect::<String>();
    assert!(!pill.contains("aria-live"));
}

#[test]
fn floating_date_pill_is_guarded_and_clickable() {
    let pill_block = cut(&HTML, r#"v-if="floatingDateLabel"#, "</div>");
    contains(
        pill_block,
        &[
            "!showPinnedOnly",
            "sortedMessages.length > 0",
            "openDatePicker(floatingDateIso)",
        ],
    );
}

#[test]
fn floating_date_recomputes_on_scroll_and_on_list_changes() {
    let scroll_body = setup_slice(&HTML, "const handleScroll = (e) =>");
    contains(scroll_body, &["queueFloatingDateUpdate()"]);
    let watch_body = cut(&HTML, "watch(sortedMessages,", "})");
    contains(watch_body, &["updateFloatingDate"]);
    let queue_body = cut(
        &HTML,
        "const queueFloatingDateUpdate = () =>",
        "// Stats data",
    );
    contains(
        queue_body,
        &["requestAnimationFrame", "floatingDateFramePending"],
    );
    let update_body = cut(
        &HTML,
        "const updateFloatingDate = () =>",
        "const queueFloatingDateUpdate",
    );
    contains(update_body, &["querySelectorAll('.date-separator')"]);
    excludes(update_body, &["[data-msg-id]"]);
}

#[test]
fn floating_date_handles_the_top_of_history() {
    let update_body = cut(
        &HTML,
        "const updateFloatingDate = () =>",
        "const queueFloatingDateUpdate",
    );
    contains(update_body, &["firstBelow", "best = best || firstBelow"]);
    excludes(update_body, &["sortedMessages.value[0]"]);
}
