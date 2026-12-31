//! A background account's forum unread counts (tray, dock badge, window
//! titles, Accounts dialog) stay what they would be on screen.
use super::super::{DriverMode, MAX_IN_FLIGHT_BACKGROUND_FORUM_PRELOADS};
use super::driver_scale_pacing::{Harness, forum_topic_json, new_forum_message, seed_forum};
use crate::notify_accounts::{AccountUnread, UnreadMemo};
use crate::tray::badge_count;
use serde_json::{Value, json};

/// What the background poll reads: the memoized count, which must agree
/// with a fresh one and with the tray's.
fn unread(h: &Harness, memo: &mut UnreadMemo) -> u32 {
    let session = &h.driver.session;
    let fresh = AccountUnread::of(session);
    assert_eq!(memo.get(session), fresh, "the badge memo went stale");
    assert_eq!(
        badge_count(session, &session.settings.badge_prefs),
        fresh.count
    );
    fresh.count
}

fn answer_list(h: &mut Harness, ask: &Value, topics: Vec<Value>) {
    h.ingest(&json!({
        "@type": "forumTopics",
        "@extra": ask["@extra"],
        "total_count": topics.len(),
        "topics": topics,
        "next_offset_date": 0,
        "next_offset_message_id": 0,
        "next_offset_forum_topic_id": 0
    }));
}

fn answer_topic(h: &mut Harness, ask: &Value, mut topic: Value) {
    topic["@extra"] = ask["@extra"].clone();
    h.ingest(&topic);
}

fn read_up_to(forum: i64, topic_id: i32, message_id: i64) -> Value {
    json!({
        "@type": "updateForumTopic",
        "chat_id": forum,
        "forum_topic_id": topic_id,
        "is_pinned": false,
        "last_read_inbox_message_id": message_id,
        "last_read_outbox_message_id": 0,
        "unread_mention_count": 0,
        "unread_reaction_count": 0,
        "unread_poll_vote_count": 0,
        "notification_settings": {"@type": "chatNotificationSettings", "use_default_mute_for": true, "mute_for": 0}
    })
}

/// An account that loaded its forum on screen and then moved to the
/// background, with `topic` as the forum's only topic.
fn retired_with(topic: impl FnOnce(i64) -> Value) -> (Harness, i64, UnreadMemo) {
    let mut h = Harness::new();
    h.ready();
    let forum = seed_forum(&mut h, 40, "chatListMain", 50);
    let ask = h.sent("getForumTopics").pop().expect("preload asked");
    answer_list(&mut h, &ask, vec![topic(forum)]);
    h.driver.set_driver_mode(DriverMode::Background);
    (h, forum, UnreadMemo::default())
}

#[test]
fn background_account_counts_an_incoming_forum_message() {
    let (mut h, forum, mut memo) =
        retired_with(|forum| forum_topic_json(forum, 3, "General", 0, 10));
    assert_eq!(unread(&h, &mut memo), 0);

    h.ingest(&new_forum_message(forum, 3, 20));
    let ask = h.sent("getForumTopic").pop().expect("topic refreshed");
    answer_topic(&mut h, &ask, forum_topic_json(forum, 3, "General", 1, 10));
    assert_eq!(unread(&h, &mut memo), 1);
}

#[test]
fn background_account_counts_a_partial_read_on_another_device() {
    let (mut h, forum, mut memo) =
        retired_with(|forum| forum_topic_json(forum, 3, "General", 5, 10));
    assert_eq!(unread(&h, &mut memo), 5);

    h.ingest(&read_up_to(forum, 3, 20));
    let ask = h.sent("getForumTopic").pop().expect("topic refreshed");
    answer_topic(&mut h, &ask, forum_topic_json(forum, 3, "General", 2, 20));
    assert_eq!(unread(&h, &mut memo), 2);
}

#[test]
fn background_account_counts_a_deleted_unread_forum_message() {
    let with_last = |forum: i64, unread_count: i32| {
        let mut topic = forum_topic_json(forum, 3, "General", unread_count, 10);
        topic["last_message"] = new_forum_message(forum, 3, 25)["message"].clone();
        topic
    };
    let (mut h, forum, mut memo) = retired_with(|forum| with_last(forum, 1));
    assert_eq!(unread(&h, &mut memo), 1);

    h.ingest(&json!({
        "@type": "updateDeleteMessages",
        "chat_id": forum,
        "message_ids": [25],
        "is_permanent": true,
        "from_cache": false
    }));
    let ask = h.sent("getForumTopic").pop().expect("topic refreshed");
    answer_topic(&mut h, &ask, forum_topic_json(forum, 3, "General", 0, 10));
    assert_eq!(unread(&h, &mut memo), 0);
}

#[test]
fn account_started_in_the_background_counts_its_forums() {
    let mut h = Harness::new();
    h.driver.set_driver_mode(DriverMode::Background);
    let early = seed_forum(&mut h, 41, "chatListMain", 60);
    h.ready();
    let mut memo = UnreadMemo::default();
    let ask = h.sent("getForumTopics").pop().expect("known forum asked");
    assert_eq!(ask["chat_id"], early);
    answer_list(
        &mut h,
        &ask,
        vec![forum_topic_json(early, 3, "General", 4, 10)],
    );
    assert_eq!(unread(&h, &mut memo), 4);

    // A forum that turns up after Ready is preloaded too.
    let late = seed_forum(&mut h, 42, "chatListMain", 50);
    let ask = h.sent("getForumTopics").pop().expect("new forum asked");
    assert_eq!(ask["chat_id"], late);
    answer_list(
        &mut h,
        &ask,
        vec![forum_topic_json(late, 3, "General", 2, 10)],
    );
    assert_eq!(unread(&h, &mut memo), 6);
}

#[test]
fn background_preloads_stay_capped_with_many_forums() {
    let mut h = Harness::new();
    h.driver.set_driver_mode(DriverMode::Background);
    let forums: Vec<i64> = (0..12)
        .map(|i| seed_forum(&mut h, 100 + i, "chatListMain", 500 - i))
        .collect();
    h.ready();

    let mut answered = 0;
    while answered < forums.len() {
        let asks = h.sent("getForumTopics");
        let in_flight = asks.len() - answered;
        let left = forums.len() - answered;
        assert_eq!(in_flight, left.min(MAX_IN_FLIGHT_BACKGROUND_FORUM_PRELOADS));
        let ask = asks.get(answered).expect("an ask is out").clone();
        let forum = ask["chat_id"].as_i64().expect("chat id");
        answer_list(
            &mut h,
            &ask,
            vec![forum_topic_json(forum, 3, "General", 1, 10)],
        );
        answered += 1;
    }
    let mut asked: Vec<i64> = h
        .sent("getForumTopics")
        .iter()
        .filter_map(|ask| ask["chat_id"].as_i64())
        .collect();
    asked.sort_unstable();
    let mut expected = forums.clone();
    expected.sort_unstable();
    assert_eq!(asked, expected, "each forum asked exactly once");
    assert_eq!(unread(&h, &mut UnreadMemo::default()), 12);
}

#[test]
fn a_swept_preload_frees_its_background_slot() {
    let mut h = Harness::new();
    h.driver.set_driver_mode(DriverMode::Background);
    h.ingest(&json!({
        "@type": "updateConnectionState",
        "state": {"@type": "connectionStateReady"}
    }));
    let forums: Vec<i64> = (0..3)
        .map(|i| seed_forum(&mut h, 200 + i, "chatListMain", 500 - i))
        .collect();
    h.ready();
    assert_eq!(
        h.sent("getForumTopics").len(),
        MAX_IN_FLIGHT_BACKGROUND_FORUM_PRELOADS
    );

    let later = crate::clock::Instant::now()
        + crate::state::PENDING_REQUEST_TTL
        + std::time::Duration::from_secs(1);
    assert!(h.driver.request_tick(later));
    let asks = h.sent("getForumTopics");
    assert!(
        asks.iter()
            .any(|ask| ask["chat_id"].as_i64() == forums.last().copied()),
        "the queued forum goes out once the unanswered asks are swept"
    );
}

#[test]
fn promotion_does_not_ask_again_for_what_the_background_already_asked() {
    let (mut h, forum, _) = retired_with(|forum| forum_topic_json(forum, 3, "General", 0, 10));
    // Two messages while the first refresh is out: one ask now, one owed.
    h.ingest(&new_forum_message(forum, 3, 20));
    h.ingest(&new_forum_message(forum, 3, 21));
    assert_eq!(h.sent("getForumTopic").len(), 1);

    h.driver.set_driver_mode(DriverMode::OnScreen);
    assert_eq!(h.sent("getForumTopic").len(), 1);
    assert_eq!(h.sent("getForumTopics").len(), 1);

    // The owed refresh goes once, when the first answer is in.
    let ask = h.sent("getForumTopic").pop().expect("first ask");
    answer_topic(&mut h, &ask, forum_topic_json(forum, 3, "General", 1, 10));
    assert_eq!(h.sent("getForumTopic").len(), 2);
}
