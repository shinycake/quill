//! A background account's forum unread counts (tray, dock badge, window
//! titles, Accounts dialog) stay what they would be on screen.
use super::super::{DriverMode, MAX_IN_FLIGHT_BACKGROUND_FORUM_PRELOADS};
use super::driver_scale_pacing::{
    Harness, chat_position, forum_topic_json, new_forum_message, seed_forum,
};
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

/// Past the time an unanswered ask is swept; `sweep` counts later sweeps.
fn after_sweep(sweep: u64) -> crate::clock::Instant {
    crate::clock::Instant::now()
        + crate::state::PENDING_REQUEST_TTL
        + std::time::Duration::from_secs(60 * sweep)
}

fn connection(h: &mut Harness, state: &str) {
    h.ingest(&json!({"@type": "updateConnectionState", "state": {"@type": state}}));
}

/// Answer every `getForumTopics` sent after the first `skip`, each forum
/// with one topic holding one unread message, until none is out.
fn answer_from(h: &mut Harness, mut skip: usize) {
    while let Some(ask) = h.sent("getForumTopics").get(skip).cloned() {
        let forum = ask["chat_id"].as_i64().expect("chat id");
        answer_list(h, &ask, vec![forum_topic_json(forum, 3, "General", 1, 10)]);
        skip += 1;
    }
}

fn asked_from(h: &Harness, skip: usize) -> Vec<i64> {
    h.sent("getForumTopics")
        .iter()
        .skip(skip)
        .filter_map(|ask| ask["chat_id"].as_i64())
        .collect()
}

#[test]
fn a_swept_preload_frees_its_background_slot() {
    let mut h = Harness::new();
    h.driver.set_driver_mode(DriverMode::Background);
    connection(&mut h, "connectionStateReady");
    let forums: Vec<i64> = (0..3)
        .map(|i| seed_forum(&mut h, 200 + i, "chatListMain", 500 - i))
        .collect();
    h.ready();
    assert_eq!(asked_from(&h, 0), forums[..2]);

    assert!(h.driver.request_tick(after_sweep(0)));
    // The forum still waiting goes first, then the swept ones, two at once.
    assert_eq!(asked_from(&h, 2), [forums[2], forums[0]]);
    answer_from(&mut h, 2);
    assert_eq!(asked_from(&h, 2), [forums[2], forums[0], forums[1]]);
    assert_eq!(unread(&h, &mut UnreadMemo::default()), 3);
}

#[test]
fn preloads_sent_before_the_connection_is_ready_are_asked_again() {
    let mut h = Harness::new();
    h.driver.set_driver_mode(DriverMode::Background);
    connection(&mut h, "connectionStateConnecting");
    let forum = seed_forum(&mut h, 210, "chatListMain", 500);
    h.ready();
    assert_eq!(asked_from(&h, 0), [forum]);

    // Nothing is swept while there is no connection.
    assert!(!h.driver.request_tick(after_sweep(0)));
    connection(&mut h, "connectionStateReady");
    assert!(h.driver.request_tick(after_sweep(1)));
    assert_eq!(asked_from(&h, 1), [forum]);
    answer_from(&mut h, 1);
    assert_eq!(unread(&h, &mut UnreadMemo::default()), 1);
}

fn archive_loads(h: &Harness) -> Vec<Value> {
    h.sent("loadChats")
        .into_iter()
        .filter(|ask| ask["chat_list"]["@type"] == "chatListArchive")
        .collect()
}

fn fail(h: &mut Harness, ask: &Value, code: i32) {
    h.ingest(&json!({"@type": "error", "@extra": ask["@extra"], "code": code, "message": "x"}));
}

/// Signed in, with the main list loaded to its end.
fn main_list_loaded(mode: DriverMode) -> Harness {
    let mut h = Harness::new();
    h.driver.set_driver_mode(mode);
    h.ready();
    let main = h.sent("loadChats").pop().expect("main list asked");
    fail(&mut h, &main, 404);
    h
}

/// One archive page, holding a plain chat with 3 unread and a forum with 4
/// unread in a topic, then the end of the archive.
fn load_archive(h: &mut Harness) {
    let page = archive_loads(h).pop().expect("archive asked");
    h.ingest(&json!({
        "@type": "updateNewChat",
        "chat": {
            "id": 9,
            "title": "Old friend",
            "unread_count": 3,
            "type": {"@type": "chatTypePrivate", "user_id": 9}
        }
    }));
    h.ingest(&chat_position(9, "chatListArchive", 10));
    let forum = seed_forum(h, 50, "chatListArchive", 20);
    let ask = h
        .sent("getForumTopics")
        .pop()
        .expect("archived forum asked");
    answer_list(h, &ask, vec![forum_topic_json(forum, 3, "General", 4, 10)]);
    h.ingest(&json!({"@type": "ok", "@extra": page["@extra"]}));
    let end = archive_loads(h).pop().expect("next archive page");
    assert_eq!(archive_loads(h).len(), 2, "one page at a time");
    fail(h, &end, 404);
}

#[test]
fn account_started_in_the_background_counts_its_archive() {
    let mut on_screen = main_list_loaded(DriverMode::OnScreen);
    load_archive(&mut on_screen);
    let mut h = main_list_loaded(DriverMode::Background);
    load_archive(&mut h);

    let count = unread(&h, &mut UnreadMemo::default());
    assert_eq!(count, 7);
    assert_eq!(count, unread(&on_screen, &mut UnreadMemo::default()));

    h.driver.set_driver_mode(DriverMode::OnScreen);
    assert_eq!(archive_loads(&h).len(), 2, "the archive is not paged again");
}

#[test]
fn promotion_leaves_the_background_archive_page_and_its_retry_alone() {
    let mut h = main_list_loaded(DriverMode::Background);
    let page = archive_loads(&h).pop().expect("archive asked");
    h.driver.set_driver_mode(DriverMode::OnScreen);
    assert_eq!(archive_loads(&h).len(), 1, "a page is already out");
    h.driver.set_driver_mode(DriverMode::Background);

    // A failed page waits out its delay in either mode, then goes again.
    fail(&mut h, &page, 500);
    h.driver.set_driver_mode(DriverMode::OnScreen);
    h.driver.set_driver_mode(DriverMode::Background);
    assert_eq!(
        archive_loads(&h).len(),
        1,
        "promotion does not cut the wait"
    );
    let later = crate::clock::Instant::now() + std::time::Duration::from_secs(2);
    assert!(h.driver.chat_list_tick(later));
    assert_eq!(archive_loads(&h).len(), 2);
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
