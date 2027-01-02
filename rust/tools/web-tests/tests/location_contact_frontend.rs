// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const CARDS: &[&str] = &[
    "const PAYLOAD_CARD_KINDS = [",
    "const payloadCardKind = (msg) =>",
    "const METADATA_ONLY_TYPES = new Set([",
    "const isMetadataOnlyMedia = (msg) =>",
    "const cardPoint = (data) =>",
    "const openStreetMapUrl = (point) =>",
    "const intlDate = (dateStr, options, fallbackFormat = '') =>",
    "const formatCardStamp = (iso, nowMs = Date.now()) =>",
    "const LIVE_LOCATION_FOREVER = ",
    "const locationCard = (msg, nowMs = Date.now()) =>",
    "const contactCard = (msg) =>",
    "const getPeerIndex = (id) =>",
    "const MEDIA_TYPE_WORDS = {",
    "const pinnedKindWord = (msg) =>",
    "const replyMediaLabels = {",
    "const replyToSnippet = (msg) =>",
    "const EXTENDED_MEDIA_CHIP_META = {",
    "const currentPoll = (msg) =>",
    "const getExtendedMediaChip = (msg) =>",
];

const PRELUDE: &str = r"
const viewerTimezone = { value: 'UTC' }
const _senderInitialsCache = new Map()
const ref = value => ({ value });
const currentLocale = ref('en');
const bcp47For = code => code;
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
";

#[test]
fn a_location_card_from_its_payload() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": 40.416775, "long": -3.70379, "accuracy_radius": 25}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["title"], "Location");
    assert_eq!(
        json!(
            out["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("text").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["40.416775, -3.703790", "± 25 m"])
    );
    assert_eq!(
        out["url"],
        "https://www.openstreetmap.org/?mlat=40.416775&mlon=-3.703790#map=16/40.416775/-3.703790"
    );
    assert_eq!(out["coordinates"], "40.416775, -3.703790");
    assert_eq!(out["label"], "Location. 40.416775, -3.703790. ± 25 m");
}

#[test]
fn the_payload_wins_over_a_row_with_no_media() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": null, "raw_data": {"geo": {"lat": 1, "long": 2}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["kind"], "geo");
    assert!(!out["url"].as_str().unwrap().is_empty());
}

#[test]
fn a_row_with_only_the_type_says_details_not_archived() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo", "file_path": "1/2.bin"}, "raw_data": {}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["lines"], json!([{"text":"Details not archived"}]));
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out.get("point").unwrap(), &Value::Null);
}

#[test]
fn bad_coordinates_give_location_unavailable_and_no_link_empty() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out["lines"], json!([{"text":"Location unavailable"}]));
}

#[test]
fn bad_coordinates_give_location_unavailable_and_no_link_strings() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": "40.4", "long": "-3.7"}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out["lines"], json!([{"text":"Location unavailable"}]));
}

#[test]
fn bad_coordinates_give_location_unavailable_and_no_link_latitude() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": 91, "long": 0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out["lines"], json!([{"text":"Location unavailable"}]));
}

#[test]
fn bad_coordinates_give_location_unavailable_and_no_link_longitude() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": 0, "long": -181}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out["lines"], json!([{"text":"Location unavailable"}]));
}

#[test]
fn bad_coordinates_give_location_unavailable_and_no_link_null() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": null, "long": 2}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out["lines"], json!([{"text":"Location unavailable"}]));
}

#[test]
fn bad_coordinates_give_location_unavailable_and_no_link_script() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": "javascript:alert(1)", "long": 2}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out["lines"], json!([{"text":"Location unavailable"}]));
}

#[test]
fn the_url_is_built_from_numbers_only() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        "openStreetMapUrl(cardPoint({ lat: -33.8688, long: 151.2093 }))",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        out,
        "https://www.openstreetmap.org/?mlat=-33.868800&mlon=151.209300#map=16/-33.868800/151.209300"
    );
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        "openStreetMapUrl(cardPoint({ lat: NaN, long: 1 }))",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out, json!(null));
}

#[test]
fn a_venue_shows_its_title_and_address() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "venue"}, "raw_data": {"venue": {"title": "Demo Cafe", "address": "1 Example Street", "lat": 1.0, "long": 2.0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["title"], "Demo Cafe");
    assert_eq!(
        out["lines"],
        json!([{"text":"1 Example Street","address":true}])
    );
    assert!(
        out["url"]
            .as_str()
            .unwrap()
            .starts_with("https://www.openstreetmap.org/?mlat=1.000000&mlon=2.000000")
    );
    assert_eq!(out["label"], "Demo Cafe. 1 Example Street");
}

#[test]
fn a_venue_with_no_address_shows_its_coordinates() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "venue"}, "raw_data": {"venue": {"title": "Demo Cafe", "lat": 1, "long": 2}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["title"], "Demo Cafe");
    assert_eq!(out["lines"], json!([{"text":"1.000000, 2.000000"}]));
    assert!(
        out["url"]
            .as_str()
            .unwrap()
            .starts_with("https://www.openstreetmap.org/?mlat=1.000000&mlon=2.000000")
    );
}

#[test]
fn a_venue_with_no_point_says_location_unavailable() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "venue"}, "raw_data": {"venue": {"title": "Demo Cafe", "address": "1 Example Street"}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        out["lines"],
        json!([{"text":"1 Example Street","address":true},{"text":"Location unavailable"}])
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out.get("point").unwrap(), &Value::Null);
}

#[test]
fn a_live_share_still_ahead_says_until_when() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        A_LIVE_SHARE_STILL_AHEAD_SAYS_UNTIL_WHEN,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        json!(
            out["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("text").unwrap())
                .collect::<Vec<_>>()
        ),
        json!([
            "Last position, updated today at 12:14",
            "Sharing until today at 12:15"
        ])
    );
}

#[test]
fn an_ended_share_says_only_when_it_was_last_seen() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        AN_ENDED_SHARE_SAYS_ONLY_WHEN_IT_WAS_LAST_SEEN,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        json!(
            out["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("text").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Last position, updated yesterday at 12:14"])
    );
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo_live": {"lat": 1.0, "long": 2.0, "period": 900, "at": "2026-03-01T12:14:00"}}}, Date.parse("2026-04-20T08:00:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        json!(
            out["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("text").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Last position, updated Mar 1, 2026 at 12:14"])
    );
}

#[test]
fn a_share_until_turned_off() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo_live": {"lat": 1.0, "long": 2.0, "period": 2147483647, "at": "2026-03-01T12:14:00"}}}, Date.parse("2026-04-20T08:00:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        json!(
            out["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("text").unwrap())
                .collect::<Vec<_>>()
        ),
        json!([
            "Last position, updated Mar 1, 2026 at 12:14",
            "Sharing until turned off"
        ])
    );
}

#[test]
fn a_live_card_never_says_live_now() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        A_LIVE_SHARE_STILL_AHEAD_SAYS_UNTIL_WHEN,
        &[&MOMENT, PRELUDE].concat(),
    );
    for line in out["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.get("text").unwrap())
        .collect::<Vec<_>>()
    {
        assert!(!line.as_str().unwrap().to_lowercase().contains("live"));
    }
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        AN_ENDED_SHARE_SAYS_ONLY_WHEN_IT_WAS_LAST_SEEN,
        &[&MOMENT, PRELUDE].concat(),
    );
    for line in out["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.get("text").unwrap())
        .collect::<Vec<_>>()
    {
        assert!(!line.as_str().unwrap().to_lowercase().contains("live"));
    }
}

#[test]
fn a_stopped_share_with_no_point_says_location_unavailable_active() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo_live": {"period": 900, "at": "2026-03-01T12:14:00"}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        json!(
            out["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("text").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Location unavailable", "Sharing until today at 12:15"])
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out.get("point").unwrap(), &Value::Null);
}

#[test]
fn a_stopped_share_with_no_point_says_location_unavailable_ended() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo_live": {"period": 900, "at": "2026-03-01T12:14:00"}}}, Date.parse("2026-03-02T08:00:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        json!(
            out["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("text").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Location unavailable"])
    );
    assert_eq!(out.get("url").unwrap(), &Value::Null);
    assert_eq!(out.get("point").unwrap(), &Value::Null);
}

#[test]
fn a_live_location_beats_the_plain_kinds() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo_live": {"lat": 1, "long": 2}, "geo": {"lat": 3, "long": 4}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["kind"], "geo_live");
    assert_eq!(out["title"], "Live location");
}

#[test]
fn the_map_is_the_kinds_own_media_url_geo() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo", "url": "/media/r1/5_geo"}, "raw_data": {"geo": {"lat": 40.416775, "long": -3.70379}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["map"], "/media/r1/5_geo");
}

#[test]
fn the_map_is_the_kinds_own_media_url_venue() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "venue", "url": "/media/r1/5_venue"}, "raw_data": {"venue": {"lat": 40.416775, "long": -3.70379}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["map"], "/media/r1/5_venue");
}

#[test]
fn the_map_is_the_kinds_own_media_url_geo_live() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo_live", "url": "/media/r1/5_geo_live"}, "raw_data": {"geo_live": {"lat": 40.416775, "long": -3.70379}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["map"], "/media/r1/5_geo_live");
}

#[test]
fn no_map_without_a_url_of_the_same_kind_no_row() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": 1.0, "long": 2.0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("map").unwrap(), &Value::Null);
}

#[test]
fn no_map_without_a_url_of_the_same_kind_null_url() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo", "url": null}, "raw_data": {"geo": {"lat": 1.0, "long": 2.0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("map").unwrap(), &Value::Null);
}

#[test]
fn no_map_without_a_url_of_the_same_kind_no_url() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo"}, "raw_data": {"geo": {"lat": 1.0, "long": 2.0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("map").unwrap(), &Value::Null);
}

#[test]
fn no_map_without_a_url_of_the_same_kind_other_kind() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo", "url": "/media/r1/5_geo"}, "raw_data": {"geo_live": {"lat": 1.0, "long": 2.0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("map").unwrap(), &Value::Null);
}

#[test]
fn no_map_without_a_url_of_the_same_kind_external() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo", "url": "https://tile.example/1.png"}, "raw_data": {"geo": {"lat": 1.0, "long": 2.0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("map").unwrap(), &Value::Null);
}

#[test]
fn no_map_without_a_url_of_the_same_kind_failed() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "media": {"type": "geo", "url": "/media/r1/5_geo"}, "raw_data": {"geo": {"lat": 1.0, "long": 2.0}}, "mapLoadFailed": true}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out.get("map").unwrap(), &Value::Null);
}

#[test]
fn the_map_changes_nothing_else_on_the_card() {
    let mut plain = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": 1.0, "long": 2.0}}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    let mut mapped = run_setup_helpers(
        &HTML,
        CARDS,
        r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo": {"lat": 1.0, "long": 2.0}}, "media": {"type": "geo", "url": "/media/r1/5_geo"}}, Date.parse("2026-03-01T12:10:00Z"))"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    for card in [&mut plain, &mut mapped] {
        card.as_object_mut().unwrap().remove("map").unwrap();
    }
    assert_eq!(plain, mapped);
}

#[test]
fn a_contact_card_with_name_and_phone() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"contactCard({"raw_data": {"contact": {"first_name": "Alex", "last_name": "Demo", "phone_number": "15555550100", "user_id": 0}}})"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["title"], "Alex Demo");
    assert_eq!(out["line"], "+15555550100");
    assert_eq!(out["phone"], "+15555550100");
    assert_eq!(out["tel"], "tel:+15555550100");
    assert_eq!(out["initials"], "AD");
    assert!(re(r#"^var\(--tg-avatar-[0-6]\)$"#).is_match(out["fill"].as_str().unwrap()));
}

#[test]
fn the_tel_link_keeps_only_plus_and_digits() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"contactCard({"raw_data": {"contact": {"first_name": "Alex", "phone_number": "+1 (555) 555-0100 ext\"><script>"}}})"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["tel"], "tel:+15555550100");
    assert_eq!(out["phone"], r#"+1 (555) 555-0100 ext"><script>"#);
}

#[test]
fn a_contact_falls_back_to_the_phone_then_to_contact() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"contactCard({"raw_data": {"contact": {"first_name": "", "last_name": "", "phone_number": "+1 555 0100"}}})"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["title"], "+1 555 0100");
    assert_eq!(out["line"], "");
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r#"contactCard({"raw_data": {"contact": {"first_name": "", "last_name": "", "phone_number": ""}}})"#,
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["title"], "Contact");
    assert_eq!(out["line"], "Unknown number");
    assert_eq!(out.get("tel").unwrap(), &Value::Null);
    assert_eq!(out["phone"], "");
}

#[test]
fn a_contact_row_with_only_the_type() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        "contactCard({ media: { type: 'contact', file_path: '1/2.bin' }, raw_data: {} })",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out["title"], "Contact");
    assert_eq!(out["line"], "Details not archived");
    assert_eq!(out.get("tel").unwrap(), &Value::Null);
}

#[test]
fn other_messages_get_no_card() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r"[locationCard({ media: { type: 'photo' }, raw_data: {} }), contactCard({ raw_data: { poll: {} } }), locationCard({ raw_data: { contact: {} } }), contactCard({ raw_data: { geo: {} } })]",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out, json!([null, null, null, null]));
}

#[test]
fn the_pinned_bar_names_the_card() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r"[{ raw_data: { contact: {} } }, { media: { type: 'venue' }, raw_data: {} }, { raw_data: { geo_live: {} } }, { media: { type: 'photo' } }, { media: { type: 'dice' } }, {}].map(pinnedKindWord)",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        out,
        json!([
            "Contact",
            "Location",
            "Live location",
            "Photo",
            "Media",
            "Message"
        ])
    );
}

#[test]
fn a_reply_names_the_card() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r"[{ reply_to_media_type: 'geo' }, { reply_to_media_type: 'venue', reply_to_media_title: 'Demo Cafe' }, { reply_to_media_type: 'venue' }, { reply_to_media_type: 'geo_live' }, { reply_to_media_type: 'contact' }].map(replyToSnippet)",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        out,
        json!([
            "Location",
            "Location, Demo Cafe",
            "Location",
            "Live location",
            "Contact"
        ])
    );
}

#[test]
fn a_poll_with_no_details_says_so() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        r"[getExtendedMediaChip({ media: { type: 'poll', file_path: '1/2.bin' }, raw_data: {} }), getExtendedMediaChip({ media: { type: 'poll' }, raw_data: { poll: { question: 'Where next?' } } }), pinnedKindWord({ media: { type: 'poll' }, raw_data: {} }), replyToSnippet({ reply_to_media_type: 'poll' })]",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(out[0]["label"], "Poll");
    assert_eq!(out[0]["detail"], "Details not archived");
    assert_eq!(out.get(1).unwrap(), &Value::Null);
    assert_eq!(json!(out.as_array().unwrap()[2..]), json!(["Poll", "Poll"]));
}

#[test]
fn the_metadata_only_list_mirrors_the_backend() {
    let out = run_setup_helpers(
        &HTML,
        CARDS,
        "[...METADATA_ONLY_TYPES].sort()",
        &[&MOMENT, PRELUDE].concat(),
    );
    assert_eq!(
        out,
        json!([
            "contact",
            "dice",
            "game",
            "geo",
            "geo_live",
            "giveaway",
            "giveaway_results",
            "invoice",
            "poll",
            "story",
            "unsupported",
            "venue"
        ])
    );
    assert_eq!(
        rust_strings("ta-messages/src/media.rs", "METADATA_ONLY_MEDIA_TYPES"),
        [
            "contact",
            "dice",
            "game",
            "geo",
            "geo_live",
            "giveaway",
            "giveaway_results",
            "invoice",
            "poll",
            "story",
            "unsupported",
            "venue"
        ]
    );
}

use std::sync::LazyLock;
static PLACEHOLDERS: LazyLock<Value> = LazyLock::new(|| {
    run_setup_program(
        &HTML,
        &[
            "const METADATA_ONLY_TYPES = new Set([",
            "const MEDIA_TYPE_WORDS = {",
            "const mediaPlaceholder = (msg) =>",
        ],
        r"
const getExtendedMediaChip = () => null
const isLockedAudio = () => false
const mediaMissingReason = (msg) => (msg.mediaLoadFailed ? 'missing' : 'pending')
const MISSING_REASONS = { missing: 'missing from the archive disk', pending: 'not downloaded yet' }
const formatBytes = () => ''
const getMediaDisplayName = (media) => media.file_name
const t = (key) => key
",
        r#"const types = ["contact", "dice", "game", "geo", "geo_live", "giveaway", "giveaway_results", "invoice", "poll", "story", "unsupported", "venue"]
console.log(JSON.stringify({ leftovers: types.flatMap(type => [true, false].map(failed => [   type, failed, mediaPlaceholder({ media: { type, file_path: '1/2.bin' }, mediaLoadFailed: failed })])), bare: types.map(type => [type, mediaPlaceholder({ media: { type } })]), document: mediaPlaceholder({ media: { type: 'document', file_name: 'a.pdf' } }),}))"#,
    )
});

#[test]
fn the_placeholder_steps_aside() {
    assert_eq!(PLACEHOLDERS["leftovers"].as_array().unwrap().len(), 24);
    assert_eq!(PLACEHOLDERS["bare"].as_array().unwrap().len(), 12);
    assert_eq!(PLACEHOLDERS["document"]["shape"], "file");
}

fn placeholder(index: usize, kind: &str) {
    assert_eq!(
        PLACEHOLDERS["bare"].get(index).unwrap(),
        &json!([kind, null])
    );
}
fn leftover(index: usize, kind: &str, failed: bool) {
    assert_eq!(
        PLACEHOLDERS["leftovers"].get(index).unwrap(),
        &json!([kind, failed, null])
    );
}

cases!(
    placeholder,
    bare_contact(0, "contact"),
    bare_dice(1, "dice"),
    bare_game(2, "game"),
    bare_geo(3, "geo"),
    bare_geo_live(4, "geo_live"),
    bare_giveaway(5, "giveaway"),
    bare_giveaway_results(6, "giveaway_results"),
    bare_invoice(7, "invoice"),
    bare_poll(8, "poll"),
    bare_story(9, "story"),
    bare_unsupported(10, "unsupported"),
    bare_venue(11, "venue")
);

cases!(
    leftover,
    failed_contact(0, "contact", true),
    pending_contact(1, "contact", false),
    failed_dice(2, "dice", true),
    pending_dice(3, "dice", false),
    failed_game(4, "game", true),
    pending_game(5, "game", false),
    failed_geo(6, "geo", true),
    pending_geo(7, "geo", false),
    failed_geo_live(8, "geo_live", true),
    pending_geo_live(9, "geo_live", false),
    failed_giveaway(10, "giveaway", true),
    pending_giveaway(11, "giveaway", false),
    failed_giveaway_results(12, "giveaway_results", true),
    pending_giveaway_results(13, "giveaway_results", false),
    failed_invoice(14, "invoice", true),
    pending_invoice(15, "invoice", false),
    failed_poll(16, "poll", true),
    pending_poll(17, "poll", false),
    failed_story(18, "story", true),
    pending_story(19, "story", false),
    failed_unsupported(20, "unsupported", true),
    pending_unsupported(21, "unsupported", false),
    failed_venue(22, "venue", true),
    pending_venue(23, "venue", false)
);

fn rule(selector: &str) -> &'static str {
    let marker = format!("\n        {selector} {{");
    let (at, _) = HTML
        .match_indices(&marker)
        .find(|(i, _)| {
            !HTML[..*i]
                .lines()
                .next_back()
                .unwrap()
                .trim_end()
                .ends_with(',')
        })
        .unwrap();
    cut(&HTML[at..], &marker, "}")
}
fn cards() -> &'static str {
    cut(
        &HTML,
        r#"<template v-for="card in [locationCard(msg)]""#,
        "<!-- Extended media chip",
    )
}

#[test]
fn the_media_block_never_opens_for_one() {
    assert!(HTML.contains(
        "!mediaUnavailable(msg) && !isMetadataOnlyMedia(msg)) || isFirstInAlbum(msg, index)"
    ));
}

#[test]
fn the_cards_sit_on_the_quote_tint() {
    let markup = cards();
    assert!(markup.contains(r#"class="geo-card bg-tg-quote-bg mb-1.5""#));
    assert!(markup.contains(r#"class="contact-card bg-tg-quote-bg mb-1.5""#));
}

#[test]
fn the_map_link_opens_a_new_tab_without_a_referrer() {
    let markup = cards();
    assert!(markup.contains(r#":target="card.url ? '_blank' : null""#));
    assert!(markup.contains(r#":rel="card.url ? 'noopener noreferrer' : null""#));
}

#[test]
fn screen_readers_get_a_label_for_every_control() {
    let markup = cards();
    assert!(markup.contains(
        r#":aria-label="card.url ? `${card.label}. ${t('Open on OpenStreetMap')}` : null""#
    ));
    assert!(markup.contains(r#":aria-label="t('Copy coordinates')""#));
    assert!(markup.contains(r#":aria-label="t('Call {phone}', { phone: card.phone })""#));
    assert!(markup.contains(r#":aria-label="t('Copy phone number')""#));
    assert!(markup.contains(r#"<span class="geo-card-pin" aria-hidden="true">"#));
    assert!(markup.contains(r#"class="contact-card-disc avatar-initials" :style="{ background: card.fill }" aria-hidden="true""#));
}

#[test]
fn copy_toasts_say_what_was_copied() {
    let markup = cards();
    assert!(markup.contains("copyText(card.coordinates, t('Coordinates copied'))"));
    assert!(markup.contains("copyText(card.phone, t('Phone copied'))"));
}

#[test]
fn text_uses_only_the_pairs_measured_at_4_5_to_1() {
    for selector in [
        ".geo-card-title,\n        .contact-card-name",
        ".geo-card-address",
    ] {
        let rule = cut(&HTML, &format!("        {selector} {{"), "}");
        assert!(!rule.contains("color:"));
    }
    assert!(rule(".geo-card-meta").contains("color: rgb(var(--tg-meta));"));
    assert!(rule(".geo-card-action").contains("color: rgb(var(--tg-quote));"));
    assert!(rule(".geo-card-main").contains("color: inherit;"));
    assert!(rule(".contact-card-disc").contains("color: rgb(var(--tg-avatar-fg));"));
}

#[test]
fn no_request_leaves_the_page_before_a_click() {
    let markup = cards();
    let code = cut(&HTML, "const PAYLOAD_CARD_KINDS", "const pinnedKindWord");
    for host in matches(r#"https?://([^/'"\x60]+)"#, code) {
        assert_eq!(host, "www.openstreetmap.org");
    }
    assert!(!markup.contains(r#"<img src="http"#));
    assert!(!markup.contains("innerHTML"));
}

#[test]
fn the_map_picture_tops_the_card_inside_its_link() {
    let markup = cards();
    let link = cut(
        markup,
        r#"<component :is="card.url ? 'a' : 'div'" class="geo-card-main""#,
        "</component>",
    );
    let tag = cut(link, r#"<img :src="card.map""#, ">");
    contains(
        tag,
        &[
            "alt=\"\"",
            r#"loading="lazy""#,
            r#"@error="msg.mapLoadFailed = true""#,
        ],
    );
    assert!(markup.contains(r#":class="['is-' + card.kind, { 'has-map': card.map }]""#));
    assert!(markup.contains(r#"<span v-if="card.map" class="geo-card-map">"#));
    assert!(markup.contains(r#"class="geo-card-map-pin" :class="{ 'is-live': card.kind === 'geo_live' }" aria-hidden="true""#));
}

#[test]
fn the_map_layout() {
    let pin = rule(".geo-card-map-pin");
    assert!(rule(".geo-card-map").contains("aspect-ratio: 4 / 3;"));
    assert!(rule(".geo-card-map img").contains("object-fit: cover;"));
    assert!(rule(".geo-card.has-map .geo-card-pin").contains("display: none;"));
    assert!(rule(".geo-card.has-map .geo-card-main").contains("flex-direction: column;"));
    assert!(pin.contains("top: 50%;"));
    assert!(pin.contains("left: 50%;"));
    assert!(pin.contains("transform: translate(-50%, -100%);"));
}

const A_LIVE_SHARE_STILL_AHEAD_SAYS_UNTIL_WHEN: &str = r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo_live": {"lat": 1.0, "long": 2.0, "period": 900, "at": "2026-03-01T12:14:00"}}}, Date.parse("2026-03-01T12:10:00Z"))"#;

const AN_ENDED_SHARE_SAYS_ONLY_WHEN_IT_WAS_LAST_SEEN: &str = r#"locationCard({"date": "2026-03-01T12:00:00", "raw_data": {"geo_live": {"lat": 1.0, "long": 2.0, "period": 900, "at": "2026-03-01T12:14:00"}}}, Date.parse("2026-03-02T08:00:00Z"))"#;
