//! Deterministic unit tests for driver scale & pacing optimizations:
//! - bounded chat-list avatar downloads prioritized by `main_order`
//! - bounded forum topic preloads prioritized by shown/main over archive
//! - preloaded off-screen forum topic refreshes, in the background too, stale sweep drain
//! - `DriverMode::{OnScreen, Background}` skipping UI work & catching up on promote
//! - viewport media download catch-up on scroll-up over already-loaded rows
//! - exhaustive `adds_no_custom_emoji`, comment-thread reaction resolution, caption coverage
//! - attach-bot icon gating and idle call media fast-path
use super::super::core::batch::{adds_no_custom_emoji, changes_attach_bots};
use super::super::{
    ConnectDriver, DriverMode, MAX_IN_FLIGHT_AVATARS, MAX_IN_FLIGHT_FORUM_PRELOADS, RecordingSender,
};
use super::*;
use crate::diagnostics::{DiagnosticSink, DiscardSink};
use crate::ids::{AccountKey, ChatId};
use crate::platform::MemorySecretStore;
use crate::state::Session;
use crate::telegram::client::copy_and_parse;
use crate::telegram::envelope::parse_envelope;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

pub(super) struct Harness {
    pub(super) driver: ConnectDriver<Arc<RecordingSender>>,
    recorder: Arc<RecordingSender>,
    seq: AtomicU64,
    sink: Arc<dyn DiagnosticSink>,
    dir: std::path::PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Harness {
    pub(super) fn new() -> Self {
        let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
        let sink: Arc<dyn DiagnosticSink> = Arc::new(DiscardSink);
        let recorder = Arc::new(RecordingSender::new());
        let session = Session::new(AccountKey::primary(), sink.clone());
        let driver = ConnectDriver::new(session, recorder.clone(), test_credentials(), prepared);
        Self {
            driver,
            recorder,
            seq: AtomicU64::new(0),
            sink,
            dir,
        }
    }

    pub(super) fn ingest(&mut self, value: &Value) {
        let parsed = copy_and_parse(&value.to_string(), &self.seq, &self.sink).unwrap();
        self.driver.ingest(parsed).unwrap();
    }

    pub(super) fn ready(&mut self) {
        self.ingest(&json!({
            "@type": "updateAuthorizationState",
            "authorization_state": {"@type": "authorizationStateReady"}
        }));
    }

    pub(super) fn sent(&self, kind: &str) -> Vec<Value> {
        self.recorder
            .snapshot()
            .iter()
            .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
            .filter(|ask| ask["@type"] == kind)
            .collect()
    }
}

fn remote_file(id: i32, active: bool, completed: bool, path: &str) -> Value {
    json!({
        "@type": "file",
        "id": id,
        "size": 100,
        "expected_size": 100,
        "local": {
            "@type": "localFile",
            "path": path,
            "can_be_downloaded": true,
            "can_be_deleted": false,
            "is_downloading_active": active,
            "is_downloading_completed": completed,
            "download_offset": 0,
            "downloaded_prefix_size": if completed { 100 } else { 0 },
            "downloaded_size": if completed { 100 } else { 0 }
        },
        "remote": {
            "@type": "remoteFile",
            "id": format!("r{id}"),
            "unique_id": format!("u{id}"),
            "is_uploading_active": false,
            "is_uploading_completed": true,
            "uploaded_size": 100
        }
    })
}

fn chat_with_avatar(chat_id: i64, file_id: i32) -> Value {
    json!({
        "@type": "updateNewChat",
        "chat": {
            "id": chat_id,
            "title": format!("Chat {chat_id}"),
            "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": chat_id},
            "photo": {
                "@type": "chatPhotoInfo",
                "small": remote_file(file_id, false, false, ""),
                "big": remote_file(file_id + 1000, false, false, "")
            }
        }
    })
}

pub(super) fn chat_position(chat_id: i64, list: &str, order: i64) -> Value {
    json!({
        "@type": "updateChatPosition",
        "chat_id": chat_id,
        "position": {
            "@type": "chatPosition",
            "list": {"@type": list},
            "order": order.to_string(),
            "is_pinned": false
        }
    })
}

pub(super) fn seed_forum(h: &mut Harness, sg_id: i64, list: &str, order: i64) -> i64 {
    let chat_id = ChatId::from_supergroup(sg_id).0;
    h.ingest(&json!({
        "@type": "updateSupergroup",
        "supergroup": {
            "@type": "supergroup",
            "id": sg_id,
            "is_forum": true,
            "status": {"@type": "chatMemberStatusMember"}
        }
    }));
    h.ingest(&json!({
        "@type": "updateNewChat",
        "chat": {
            "id": chat_id,
            "title": format!("Forum {sg_id}"),
            "view_as_topics": true,
            "unread_count": 0,
            "type": {"@type": "chatTypeSupergroup", "supergroup_id": sg_id, "is_channel": false}
        }
    }));
    h.ingest(&chat_position(chat_id, list, order));
    chat_id
}

#[test]
fn chat_list_avatars_cap_in_flight_prioritize_main_order_and_drain_on_completion() {
    let mut h = Harness::new();
    // 12 chats arrive before Ready; chat 12 has the highest order (top of main_order).
    for i in 1..=12i64 {
        let file_id = 100 + i as i32;
        h.ingest(&chat_with_avatar(i, file_id));
        h.ingest(&chat_position(i, "chatListMain", i * 10));
    }
    h.ready();

    let downloaded = |h: &Harness| -> Vec<i64> {
        h.sent("downloadFile")
            .iter()
            .filter_map(|req| req["file_id"].as_i64())
            .collect()
    };
    let first_wave = downloaded(&h);
    assert_eq!(first_wave.len(), MAX_IN_FLIGHT_AVATARS);
    // Top 8 chats in main_order (chats 12 down to 5 -> file ids 112 down to 105).
    assert_eq!(first_wave, vec![112, 111, 110, 109, 108, 107, 106, 105]);
    assert_eq!(
        h.driver.active_avatar_downloads.len(),
        MAX_IN_FLIGHT_AVATARS
    );

    // Completing file 112 frees one slot -> file 104 (chat 4) starts immediately.
    h.ingest(&json!({
        "@type": "updateFile",
        "file": remote_file(112, false, true, "/tmp/avatar-112.jpg")
    }));
    assert_eq!(downloaded(&h).len(), 9);
    assert_eq!(downloaded(&h).last().copied(), Some(104));

    // Going idle-incomplete on file 111 also frees its slot -> file 103 starts.
    h.ingest(&json!({
        "@type": "updateFile",
        "file": remote_file(111, false, false, "")
    }));
    assert_eq!(downloaded(&h).len(), 10);
    assert_eq!(downloaded(&h).last().copied(), Some(103));

    // Completing the remaining active files drains files 102 and 101 cleanly.
    for id in [110, 109, 108, 107, 106, 105, 104, 103, 102, 101] {
        h.ingest(&json!({
            "@type": "updateFile",
            "file": remote_file(id, false, true, &format!("/tmp/avatar-{id}.jpg"))
        }));
    }
    assert_eq!(downloaded(&h).len(), 12);
    assert!(h.driver.active_avatar_downloads.is_empty());
}

#[test]
fn forum_preloads_cap_in_flight_and_prioritize_main_over_archive() {
    let mut h = Harness::new();
    // Seed 3 archived forums and 3 main-list forums before Ready.
    let arch_1 = seed_forum(&mut h, 1, "chatListArchive", 100);
    let arch_2 = seed_forum(&mut h, 2, "chatListArchive", 90);
    let arch_3 = seed_forum(&mut h, 3, "chatListArchive", 80);
    let main_1 = seed_forum(&mut h, 10, "chatListMain", 300);
    let main_2 = seed_forum(&mut h, 11, "chatListMain", 200);
    let main_3 = seed_forum(&mut h, 12, "chatListMain", 100);
    h.ready();

    let asked_chats = |h: &Harness| -> Vec<i64> {
        h.sent("getForumTopics")
            .iter()
            .filter_map(|req| req["chat_id"].as_i64())
            .collect()
    };
    let first = asked_chats(&h);
    assert_eq!(first.len(), MAX_IN_FLIGHT_FORUM_PRELOADS);
    // All three main-list forums run ahead of archived forums (highest order first).
    assert_eq!(first.get(0..3), Some([main_1, main_2, main_3].as_slice()));
    assert_eq!(first.get(3), Some(&arch_1));

    // Answering main_1 launches arch_2; failing main_2 launches arch_3.
    let asks = h.sent("getForumTopics");
    let main_1_extra = asks
        .iter()
        .find(|req| req["chat_id"] == main_1)
        .expect("main_1 ask")["@extra"]
        .clone();
    let main_2_extra = asks
        .iter()
        .find(|req| req["chat_id"] == main_2)
        .expect("main_2 ask")["@extra"]
        .clone();
    h.ingest(&json!({
        "@type": "forumTopics",
        "@extra": main_1_extra,
        "total_count": 0,
        "topics": [],
        "next_offset_date": 0,
        "next_offset_message_id": 0,
        "next_offset_forum_topic_id": 0
    }));
    assert_eq!(asked_chats(&h).len(), 5);
    assert!(asked_chats(&h).contains(&arch_2));

    h.ingest(&json!({
        "@type": "error",
        "@extra": main_2_extra,
        "code": 400,
        "message": "CHANNEL_INVALID"
    }));
    assert_eq!(asked_chats(&h).len(), 6);
    assert!(asked_chats(&h).contains(&arch_3));
}

pub(super) fn forum_topic_json(
    forum: i64,
    topic_id: i32,
    name: &str,
    unread_count: i32,
    last_read_inbox: i64,
) -> Value {
    json!({
        "@type": "forumTopic",
        "info": {
            "@type": "forumTopicInfo",
            "chat_id": forum,
            "forum_topic_id": topic_id,
            "name": name,
            "icon": {"@type": "forumTopicIcon", "color": 1, "custom_emoji_id": "0"},
            "is_general": topic_id == 1,
            "is_closed": false,
            "is_hidden": false
        },
        "order": "1",
        "is_pinned": false,
        "unread_count": unread_count,
        "last_read_inbox_message_id": last_read_inbox,
        "notification_settings": {"@type": "chatNotificationSettings", "use_default_mute_for": true, "mute_for": 0}
    })
}

pub(super) fn new_forum_message(forum: i64, topic_id: i32, msg_id: i64) -> Value {
    json!({
        "@type": "updateNewMessage",
        "message": {
            "@type": "message",
            "id": msg_id,
            "chat_id": forum,
            "is_outgoing": false,
            "date": msg_id,
            "topic_id": {"@type": "messageTopicForum", "forum_topic_id": topic_id},
            "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "ping", "entities": []}}
        }
    })
}

#[test]
fn preloaded_offscreen_forum_refreshes_on_new_message_and_preserves_read_anti_loop() {
    let mut h = Harness::new();
    h.ready();
    let forum = seed_forum(&mut h, 20, "chatListMain", 50);
    let ask = h.sent("getForumTopics").pop().expect("preload asked");
    h.ingest(&json!({
        "@type": "forumTopics",
        "@extra": ask["@extra"],
        "total_count": 1,
        "topics": [forum_topic_json(forum, 3, "General", 0, 10)],
        "next_offset_date": 0,
        "next_offset_message_id": 0,
        "next_offset_forum_topic_id": 0
    }));
    assert!(h.sent("getForumTopic").is_empty());

    // Preloaded off-screen forum MUST still refresh on updateNewMessage so
    // unread counts stay accurate before the user opens the forum.
    h.ingest(&new_forum_message(forum, 3, 20));
    assert_eq!(h.sent("getForumTopic").len(), 1);
    let extra = h.sent("getForumTopic").pop().unwrap()["@extra"].clone();
    let mut answer = forum_topic_json(forum, 3, "General", 1, 10);
    answer["@extra"] = extra;
    h.ingest(&answer);

    // An updateForumTopic echoing the same last_read_inbox_message_id must not
    // trigger an endless refresh loop (#1811).
    h.ingest(&json!({
        "@type": "updateForumTopic",
        "chat_id": forum,
        "forum_topic_id": 3,
        "is_pinned": false,
        "last_read_inbox_message_id": 10,
        "last_read_outbox_message_id": 0,
        "unread_mention_count": 0,
        "unread_reaction_count": 0,
        "unread_poll_vote_count": 0,
        "notification_settings": {"@type": "chatNotificationSettings", "use_default_mute_for": true, "mute_for": 0}
    }));
    assert_eq!(
        h.sent("getForumTopic").len(),
        1,
        "unchanged read position must not re-ask getForumTopic"
    );

    // Advancing last_read_inbox_message_id DOES trigger a refresh.
    h.ingest(&json!({
        "@type": "updateForumTopic",
        "chat_id": forum,
        "forum_topic_id": 3,
        "is_pinned": false,
        "last_read_inbox_message_id": 20,
        "last_read_outbox_message_id": 0,
        "unread_mention_count": 0,
        "unread_reaction_count": 0,
        "unread_poll_vote_count": 0,
        "notification_settings": {"@type": "chatNotificationSettings", "use_default_mute_for": true, "mute_for": 0}
    }));
    assert_eq!(h.sent("getForumTopic").len(), 2);
}

#[test]
fn background_preloaded_forum_refreshes_topics_and_promotion_asks_nothing_twice() {
    let mut h = Harness::new();
    h.ready();
    let forum = seed_forum(&mut h, 21, "chatListMain", 60);
    let ask = h.sent("getForumTopics").pop().expect("preload asked");
    h.ingest(&json!({
        "@type": "forumTopics",
        "@extra": ask["@extra"],
        "total_count": 2,
        "topics": [
            forum_topic_json(forum, 3, "General", 0, 10),
            forum_topic_json(forum, 4, "Announcements", 2, 15)
        ],
        "next_offset_date": 0,
        "next_offset_message_id": 0,
        "next_offset_forum_topic_id": 0
    }));
    assert!(h.sent("getForumTopic").is_empty());

    // Retire the already-preloaded account to the background.
    h.driver.set_driver_mode(DriverMode::Background);

    // Topic 3 gets a new message, topic 4 advances its read position, and
    // unlisted topic 9 announces its info while in the background.
    h.ingest(&new_forum_message(forum, 3, 25));
    h.ingest(&json!({
        "@type": "updateForumTopic",
        "chat_id": forum,
        "forum_topic_id": 4,
        "is_pinned": false,
        "last_read_inbox_message_id": 30,
        "last_read_outbox_message_id": 0,
        "unread_mention_count": 0,
        "unread_reaction_count": 0,
        "unread_poll_vote_count": 0,
        "notification_settings": {"@type": "chatNotificationSettings", "use_default_mute_for": true, "mute_for": 0}
    }));
    h.ingest(&json!({
        "@type": "updateForumTopicInfo",
        "info": {
            "@type": "forumTopicInfo",
            "chat_id": forum,
            "forum_topic_id": 9,
            "name": "New Topic",
            "icon": {"@type": "forumTopicIcon", "color": 2, "custom_emoji_id": "0"},
            "is_general": false,
            "is_closed": false,
            "is_hidden": false
        }
    }));
    let refreshed = |h: &Harness| -> Vec<i64> {
        let mut ids: Vec<i64> = h
            .sent("getForumTopic")
            .iter()
            .filter(|req| req["chat_id"] == forum)
            .filter_map(|req| req["forum_topic_id"].as_i64())
            .collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(refreshed(&h), vec![3, 4, 9]);

    // Promoting back to OnScreen finds those asks out and repeats none.
    h.driver.set_driver_mode(DriverMode::OnScreen);
    assert_eq!(refreshed(&h), vec![3, 4, 9]);
}

#[test]
fn stale_forum_preload_sweep_drains_queued_preloads() {
    let mut h = Harness::new();
    h.ingest(&json!({
        "@type": "updateConnectionState",
        "state": {"@type": "connectionStateReady"}
    }));
    let f1 = seed_forum(&mut h, 101, "chatListMain", 500);
    let f2 = seed_forum(&mut h, 102, "chatListMain", 400);
    let f3 = seed_forum(&mut h, 103, "chatListMain", 300);
    let f4 = seed_forum(&mut h, 104, "chatListMain", 200);
    let f5 = seed_forum(&mut h, 105, "chatListMain", 100);
    h.ready();

    let asked = |h: &Harness| -> Vec<i64> {
        h.sent("getForumTopics")
            .iter()
            .filter_map(|req| req["chat_id"].as_i64())
            .collect()
    };
    assert_eq!(asked(&h), vec![f1, f2, f3, f4]);
    assert!(h.driver.queued_forum_preloads.contains_key(&ChatId(f5)));

    // Expire the in-flight GetForumTopics requests via request_tick's stale sweep.
    let later = crate::clock::Instant::now()
        + crate::state::PENDING_REQUEST_TTL
        + std::time::Duration::from_secs(1);
    assert!(h.driver.request_tick(later));
    // The forum still waiting goes first, then the swept ones up to the cap.
    assert_eq!(asked(&h), vec![f1, f2, f3, f4, f5, f1, f2, f3]);

    let mut answered = 4;
    while let Some(ask) = h.sent("getForumTopics").get(answered).cloned() {
        let forum = ask["chat_id"].as_i64().expect("chat id");
        h.ingest(&json!({
            "@type": "forumTopics",
            "@extra": ask["@extra"],
            "total_count": 2,
            "topics": [forum_topic_json(forum, 3, "General", 1, 10)],
            "next_offset_date": 1,
            "next_offset_message_id": 1,
            "next_offset_forum_topic_id": 1
        }));
        answered += 1;
    }
    assert_eq!(asked(&h), vec![f1, f2, f3, f4, f5, f1, f2, f3, f4]);
    let session = &h.driver.session;
    assert_eq!(
        crate::tray::badge_count(session, &session.settings.badge_prefs),
        5
    );

    // A swept later page is left for the list's Retry, not loading for good.
    h.driver.load_more_forum_topics(ChatId(f1)).expect("sent");
    assert!(
        h.driver
            .request_tick(later + std::time::Duration::from_secs(60))
    );
    assert!(matches!(
        h.driver.session.threads.forum_topics.more(f1),
        crate::state::MoreTopics::Failed { .. }
    ));
    let retried = h.driver.load_more_forum_topics(ChatId(f1)).expect("sent");
    assert!(retried.is_some());
}

#[test]
fn shown_forum_bypasses_preload_cap_while_offscreen_candidates_wait() {
    let mut h = Harness::new();
    let _f1 = seed_forum(&mut h, 201, "chatListMain", 600);
    let _f2 = seed_forum(&mut h, 202, "chatListMain", 500);
    let _f3 = seed_forum(&mut h, 203, "chatListMain", 400);
    let _f4 = seed_forum(&mut h, 204, "chatListMain", 300);
    let f5 = seed_forum(&mut h, 205, "chatListMain", 200);
    let f6 = seed_forum(&mut h, 206, "chatListMain", 100);
    h.ready();
    assert_eq!(h.sent("getForumTopics").len(), MAX_IN_FLIGHT_FORUM_PRELOADS);

    // At capacity, draining with no shown queued forum launches nothing.
    h.driver.drain_forum_preloads();
    assert_eq!(h.sent("getForumTopics").len(), MAX_IN_FLIGHT_FORUM_PRELOADS);

    // Opening f5 lets it bypass the cap while f6 remains queued.
    h.driver.session.open = crate::state::OpenView::of(Some(ChatId(f5)));
    h.driver.drain_forum_preloads();
    let asked: Vec<i64> = h
        .sent("getForumTopics")
        .iter()
        .filter_map(|req| req["chat_id"].as_i64())
        .collect();
    assert_eq!(asked.len(), MAX_IN_FLIGHT_FORUM_PRELOADS + 1);
    assert!(asked.contains(&f5));
    assert!(!asked.contains(&f6));
    assert!(h.driver.queued_forum_preloads.contains_key(&ChatId(f6)));
}

#[test]
fn scroll_up_over_already_loaded_rows_downloads_uncovered_media() {
    let mut h = Harness::new();
    h.ready();
    let chat_id = 77i64;
    h.ingest(&json!({
        "@type": "updateNewChat",
        "chat": {
            "id": chat_id,
            "title": "Large Media Chat",
            "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": chat_id}
        }
    }));
    h.driver.session.open_chat(ChatId(chat_id));

    h.driver.begin_batch();
    for i in 1..=200i64 {
        let thumb = i as i32;
        let full = 10_000 + i as i32;
        h.ingest(&json!({
            "@type": "updateNewMessage",
            "message": {
                "@type": "message",
                "id": i,
                "chat_id": chat_id,
                "is_outgoing": false,
                "date": i,
                "content": {
                    "@type": "messagePhoto",
                    "photo": {
                        "@type": "photo",
                        "has_stickers": false,
                        "sizes": [
                            {"@type": "photoSize", "type": "m", "photo": remote_file(thumb, false, false, ""), "width": 320, "height": 240},
                            {"@type": "photoSize", "type": "x", "photo": remote_file(full, false, false, ""), "width": 1280, "height": 960}
                        ]
                    },
                    "caption": {"@type": "formattedText", "text": "", "entities": []},
                    "has_spoiler": false,
                    "is_secret": false
                }
            }
        }));
    }
    h.driver.end_batch().unwrap();

    let downloaded_ids = |h: &Harness| -> std::collections::HashSet<i64> {
        h.sent("downloadFile")
            .iter()
            .filter_map(|req| req["file_id"].as_i64())
            .collect()
    };
    let initial = downloaded_ids(&h);
    // At Tail, only the newest 80 messages (121..=200) were requested; message 60 was skipped.
    assert!(initial.contains(&200));
    assert!(initial.contains(&121));
    assert!(!initial.contains(&60));
    assert!(!initial.contains(&10_060));

    // Scrolling up over already-loaded rows (with no new TDLib updates) must
    // immediately download thumbs and auto-download photos around the new anchor.
    h.driver.note_history_reader(
        (chat_id, None, 0),
        crate::state::ReaderPosition::Away {
            top: crate::ids::MessageId(60),
        },
    );
    let after_scroll = downloaded_ids(&h);
    assert!(after_scroll.contains(&60));
    assert!(after_scroll.contains(&10_060));
    assert!(after_scroll.contains(&20));
    assert!(after_scroll.contains(&100));

    // Repeating the same reader position emits no additional requests.
    let count_before = h.sent("downloadFile").len();
    h.driver.note_history_reader(
        (chat_id, None, 0),
        crate::state::ReaderPosition::Away {
            top: crate::ids::MessageId(60),
        },
    );
    assert_eq!(h.sent("downloadFile").len(), count_before);
}

#[test]
fn background_driver_mode_skips_ui_work_and_catches_up_on_promotion() {
    let mut h = Harness::new();
    h.driver.set_driver_mode(DriverMode::Background);
    assert!(h.driver.is_background());

    h.ingest(&chat_with_avatar(5, 501));
    h.ingest(&chat_position(5, "chatListMain", 100));
    let _forum = seed_forum(&mut h, 30, "chatListMain", 50);
    h.ingest(&json!({
        "@type": "updateAttachmentMenuBots",
        "bots": [{
            "@type": "attachmentMenuBot",
            "bot_user_id": 42,
            "name": "Shop",
            "supports_user_chats": true,
            "is_added": true,
            "show_in_attachment_menu": true,
            "default_icon": remote_file(77, false, false, "")
        }]
    }));
    h.ready();

    // Main chat list still loads in background; finish main paging with 404.
    let main_loads: Vec<Value> = h
        .sent("loadChats")
        .into_iter()
        .filter(|req| req["chat_list"]["@type"] == "chatListMain")
        .collect();
    assert_eq!(main_loads.len(), 1);
    let main_extra = main_loads.first().expect("main load")["@extra"].clone();
    h.ingest(&json!({
        "@type": "error",
        "@extra": main_extra,
        "code": 404,
        "message": "Not Found"
    }));

    let archive_loads = |h: &Harness| {
        h.sent("loadChats")
            .into_iter()
            .filter(|req| req["chat_list"]["@type"] == "chatListArchive")
            .count()
    };
    assert_eq!(
        archive_loads(&h),
        1,
        "the archive pages in background: the badge counts it"
    );
    assert!(
        h.sent("loadActiveStories").is_empty(),
        "no active story paging in background"
    );
    assert!(
        h.sent("loadQuickReplyShortcuts").is_empty(),
        "no quick reply shortcuts in background"
    );
    assert_eq!(
        h.sent("getForumTopics").len(),
        1,
        "forum preloads run in background: the badge counts them"
    );
    assert!(
        h.sent("downloadFile").is_empty(),
        "no avatar or attach-bot downloads in background"
    );

    // Promote to OnScreen -> catch-up populates every skipped UI resource.
    h.driver.set_driver_mode(DriverMode::OnScreen);
    assert_eq!(h.driver.driver_mode(), DriverMode::OnScreen);
    assert_eq!(archive_loads(&h), 1);
    assert_eq!(h.sent("loadActiveStories").len(), 2);
    assert_eq!(h.sent("loadQuickReplyShortcuts").len(), 1);
    assert_eq!(h.sent("getForumTopics").len(), 1);
    let mut files: Vec<i64> = h
        .sent("downloadFile")
        .iter()
        .filter_map(|req| req["file_id"].as_i64())
        .collect();
    files.sort_unstable();
    assert_eq!(files, vec![77, 501]);
}

#[test]
fn expanded_adds_no_custom_emoji_skips_neutral_envelopes_and_catches_custom_emoji() {
    let neutral_cases = [
        json!({"@type": "ok"}),
        json!({"@type": "error", "code": 400, "message": "X"}),
        chat_position(4, "chatListMain", 10),
        json!({"@type": "updateDeleteMessages", "chat_id": 4, "message_ids": [1], "is_permanent": true, "from_cache": false}),
        json!({"@type": "updateMessageEdited", "chat_id": 4, "message_id": 1, "edit_date": 2}),
        json!({"@type": "updateChatIsMarkedAsUnread", "chat_id": 4, "is_marked_as_unread": true}),
        json!({"@type": "updateChatIsMarkedAsSpam", "chat_id": 4, "is_marked_as_spam": false}),
        json!({"@type": "updateChatNotificationSettings", "chat_id": 4, "notification_settings": {"@type": "chatNotificationSettings", "use_default_mute_for": true, "mute_for": 0}}),
        json!({"@type": "updateChatPermissions", "chat_id": 4, "permissions": {"@type": "chatPermissions", "can_send_basic_messages": true}}),
        json!({"@type": "updateChatTitle", "chat_id": 4, "title": "Renamed"}),
        json!({"@type": "updateChatPhoto", "chat_id": 4}),
        json!({"@type": "updateBasicGroup", "basic_group": {"@type": "basicGroup", "id": 9, "member_count": 3, "status": {"@type": "chatMemberStatusMember"}, "is_active": true}}),
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup", "id": 12, "is_forum": false, "status": {"@type": "chatMemberStatusMember"}}}),
        json!({"@type": "updateUser", "user": {"@type": "user", "id": 7, "first_name": "Ada", "last_name": "", "phone_number": "", "type": {"@type": "userTypeRegular"}}}),
        json!({"@type": "updateMessageInteractionInfo", "chat_id": 4, "message_id": 1, "interaction_info": {"@type": "messageInteractionInfo", "view_count": 99, "forward_count": 2}}),
        json!({"@type": "updateNewMessage", "message": {"@type": "message", "id": 15, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "plain text", "entities": []}}}}),
        json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 15, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "plain preview", "entities": []}}}}),
    ];
    for raw in &neutral_cases {
        let env = parse_envelope(&raw.to_string()).expect("parse neutral");
        assert!(
            adds_no_custom_emoji(&env.payload),
            "expected custom-emoji-neutral for {raw}"
        );
    }

    let non_neutral_cases = [
        json!({"@type": "updateUser", "user": {"@type": "user", "id": 7, "first_name": "Ada", "last_name": "", "phone_number": "", "is_premium": true, "emoji_status": {"@type": "emojiStatus", "type": {"@type": "emojiStatusTypeCustomEmoji", "custom_emoji_id": "555"}}, "type": {"@type": "userTypeRegular"}}}),
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup", "id": 12, "is_forum": false, "status": {"@type": "chatMemberStatusMember"}, "verification_status": {"@type": "verificationStatus", "is_verified": false, "is_scam": false, "is_fake": false, "bot_verification_icon_custom_emoji_id": "999"}}}),
        json!({"@type": "updateMessageInteractionInfo", "chat_id": 4, "message_id": 1, "interaction_info": {"@type": "messageInteractionInfo", "view_count": 1, "forward_count": 0, "reactions": {"@type": "messageReactions", "reactions": [{"@type": "messageReaction", "type": {"@type": "reactionTypeCustomEmoji", "custom_emoji_id": "777"}, "total_count": 1, "is_chosen": false, "recent_sender_ids": []}], "are_tags": false, "paid_reactors": [], "can_get_added_reactions": false}}}),
        json!({"@type": "updateNewMessage", "message": {"@type": "message", "id": 16, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "hi 😀", "entities": [{"@type": "textEntity", "offset": 3, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "12345"}}]}}}}),
        json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 16, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "hi 😀", "entities": [{"@type": "textEntity", "offset": 3, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "12345"}}]}}}}),
        json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 17, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageDocument", "document": {"@type": "document", "file_name": "notes.pdf", "mime_type": "application/pdf", "document": remote_file(301, false, false, "")}, "caption": {"@type": "formattedText", "text": "doc 😀", "entities": [{"@type": "textEntity", "offset": 4, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "22221"}}]}}}}),
        json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 18, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageVoiceNote", "voice_note": {"@type": "voiceNote", "duration": 5, "waveform": "", "mime_type": "audio/ogg", "voice": remote_file(302, false, false, "")}, "caption": {"@type": "formattedText", "text": "voice 😀", "entities": [{"@type": "textEntity", "offset": 6, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "22222"}}]}, "is_listened": false}}}),
        json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 19, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageAudio", "audio": {"@type": "audio", "duration": 10, "title": "Track", "performer": "Artist", "file_name": "track.mp3", "mime_type": "audio/mpeg", "audio": remote_file(303, false, false, "")}, "caption": {"@type": "formattedText", "text": "song 😀", "entities": [{"@type": "textEntity", "offset": 5, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "22223"}}]}}}}),
    ];
    for raw in &non_neutral_cases {
        let env = parse_envelope(&raw.to_string()).expect("parse non-neutral");
        assert!(
            !adds_no_custom_emoji(&env.payload),
            "expected non-neutral for {raw}"
        );
    }

    // End-to-end check: a batch of neutral payloads never runs getCustomEmojiStickers.
    let mut h = Harness::new();
    h.ready();
    h.ingest(&json!({
        "@type": "updateNewMessage",
        "message": {
            "@type": "message",
            "id": 9,
            "chat_id": 4,
            "is_outgoing": false,
            "content": {
                "@type": "messageText",
                "text": {
                    "@type": "formattedText",
                    "text": "hi 😀",
                    "entities": [{"@type": "textEntity", "offset": 3, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "8888"}}]
                }
            }
        }
    }));
    h.driver.session.open = crate::state::OpenView::of(Some(ChatId(4)));
    h.driver.begin_batch();
    for raw in &neutral_cases {
        h.ingest(raw);
    }
    h.driver.end_batch().unwrap();
    assert!(h.sent("getCustomEmojiStickers").is_empty());
}

#[test]
fn comment_thread_custom_emoji_reaction_triggers_resolution() {
    let mut h = Harness::new();
    h.ready();
    // Open channel chat 13, then open a comment thread whose replies live in
    // discussion group chat 14 (not `chat_is_shown`, but IS `chat_drawn`).
    h.ingest(&json!({
        "@type": "updateNewChat",
        "chat": {
            "id": 13,
            "title": "Channel",
            "unread_count": 0,
            "type": {"@type": "chatTypeSupergroup", "supergroup_id": 13, "is_channel": true}
        }
    }));
    h.driver.select_chat(ChatId(13)).unwrap();
    let thread_extra = h
        .driver
        .open_thread(ChatId(13), crate::ids::MessageId(101))
        .unwrap()
        .expect("open_thread request");
    h.ingest(&json!({
        "@type": "messageThreadInfo",
        "@extra": thread_extra.0.to_string(),
        "chat_id": 14,
        "message_thread_id": 501,
        "reply_info": {
            "@type": "messageReplyInfo",
            "reply_count": 1,
            "recent_replier_ids": [],
            "last_read_inbox_message_id": 501,
            "last_read_outbox_message_id": 0,
            "last_message_id": 501
        },
        "unread_message_count": 0,
        "messages": [{
            "@type": "message",
            "id": 501,
            "chat_id": 14,
            "is_outgoing": false,
            "date": 100,
            "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "post", "entities": []}}
        }]
    }));
    assert!(!h.driver.session.chat_is_shown(ChatId(14)));
    assert!(h.driver.session.chat_drawn(ChatId(14)));
    assert!(h.sent("getCustomEmojiStickers").is_empty());

    // A custom-emoji reaction landing in the open comment thread's discussion
    // group must resolve via getCustomEmojiStickers.
    h.ingest(&json!({
        "@type": "updateMessageInteractionInfo",
        "chat_id": 14,
        "message_id": 501,
        "interaction_info": {
            "@type": "messageInteractionInfo",
            "view_count": 1,
            "forward_count": 0,
            "reactions": {
                "@type": "messageReactions",
                "reactions": [{
                    "@type": "messageReaction",
                    "type": {"@type": "reactionTypeCustomEmoji", "custom_emoji_id": "77777"},
                    "total_count": 1,
                    "is_chosen": false,
                    "recent_sender_ids": []
                }],
                "are_tags": false,
                "paid_reactors": [],
                "can_get_added_reactions": false
            }
        }
    }));
    let asked_ids: Vec<String> = h
        .sent("getCustomEmojiStickers")
        .iter()
        .flat_map(|req| {
            req["custom_emoji_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
        })
        .collect();
    assert!(
        asked_ids.iter().any(|id| id == "77777"),
        "expected getCustomEmojiStickers to resolve 77777 in open comment thread, got {asked_ids:?}"
    );
}

#[test]
fn media_caption_last_messages_resolve_custom_emoji() {
    let cases = [
        (
            "document",
            "22221",
            json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 17, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageDocument", "document": {"@type": "document", "file_name": "notes.pdf", "mime_type": "application/pdf", "document": remote_file(301, false, false, "")}, "caption": {"@type": "formattedText", "text": "doc 😀", "entities": [{"@type": "textEntity", "offset": 4, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "22221"}}]}}}}),
        ),
        (
            "voice_note",
            "22222",
            json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 18, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageVoiceNote", "voice_note": {"@type": "voiceNote", "duration": 5, "waveform": "", "mime_type": "audio/ogg", "voice": remote_file(302, false, false, "")}, "caption": {"@type": "formattedText", "text": "voice 😀", "entities": [{"@type": "textEntity", "offset": 6, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "22222"}}]}, "is_listened": false}}}),
        ),
        (
            "audio",
            "22223",
            json!({"@type": "updateChatLastMessage", "chat_id": 4, "positions": [], "last_message": {"@type": "message", "id": 19, "chat_id": 4, "is_outgoing": false, "content": {"@type": "messageAudio", "audio": {"@type": "audio", "duration": 10, "title": "Track", "performer": "Artist", "file_name": "track.mp3", "mime_type": "audio/mpeg", "audio": remote_file(303, false, false, "")}, "caption": {"@type": "formattedText", "text": "song 😀", "entities": [{"@type": "textEntity", "offset": 5, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "22223"}}]}}}}),
        ),
    ];
    for (kind, expected, update) in &cases {
        let mut h = Harness::new();
        h.ready();
        h.ingest(&json!({
            "@type": "updateNewChat",
            "chat": {
                "id": 4,
                "title": "Media Chat",
                "unread_count": 0,
                "type": {"@type": "chatTypePrivate", "user_id": 4}
            }
        }));
        h.ingest(update);
        let asked_ids: Vec<String> = h
            .sent("getCustomEmojiStickers")
            .iter()
            .flat_map(|req| {
                req["custom_emoji_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_string))
            })
            .collect();
        assert!(
            asked_ids.iter().any(|id| id == expected),
            "{kind}: expected getCustomEmojiStickers to resolve {expected}, got {asked_ids:?}"
        );
    }
}

#[test]
fn attach_bot_gating_and_idle_call_media_short_circuit() {
    let bots_env =
        parse_envelope(&json!({"@type": "updateAttachmentMenuBots", "bots": []}).to_string())
            .expect("parse bots");
    let ok_env = parse_envelope(r#"{"@type":"ok"}"#).expect("parse ok");
    assert!(changes_attach_bots(&bots_env.payload));
    assert!(!changes_attach_bots(&ok_env.payload));

    let mut h = Harness::new();
    h.ready();
    assert!(h.driver.call_media_idle());
    assert!(!h.driver.pump_call_media(crate::clock::Instant::now()));
}

#[test]
fn scoped_media_scan_leaves_a_users_download_outside_the_window_alone() {
    let mut h = Harness::new();
    h.ready();
    let chat_id = 78i64;
    h.ingest(&json!({
        "@type": "updateNewChat",
        "chat": {
            "id": chat_id,
            "title": "Large Media Chat",
            "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": chat_id}
        }
    }));
    h.driver.session.open_chat(ChatId(chat_id));
    for i in 1..=200i64 {
        h.ingest(&json!({
            "@type": "updateNewMessage",
            "message": {
                "@type": "message",
                "id": i,
                "chat_id": chat_id,
                "is_outgoing": false,
                "date": i,
                "content": {
                    "@type": "messageDocument",
                    "document": {
                        "@type": "document",
                        "file_name": "notes.pdf",
                        "mime_type": "application/pdf",
                        "document": remote_file(i as i32, false, false, "")
                    },
                    "caption": {"@type": "formattedText", "text": "", "entities": []}
                }
            }
        }));
    }
    let key = (chat_id, None, 0);
    let away = |top| crate::state::ReaderPosition::Away {
        top: crate::ids::MessageId(top),
    };

    // Message 10 is far outside the newest 80 the automatic scan covers.
    let file = crate::ids::FileId(10);
    h.driver.session.begin_user_download(file);
    h.driver.download_file(file, 32).expect("sent");
    h.ingest(&json!({"@type": "updateFile", "file": remote_file(10, true, false, "")}));
    h.driver.note_history_reader(key, away(190));
    h.driver.note_history_reader(key, away(100));

    assert!(h.sent("cancelDownloadFile").is_empty());
    let downloads = &h.driver.session.media.downloads;
    assert!(downloads.is_requested(10) && downloads.is_user(10));
}

#[test]
fn a_background_notification_asks_for_its_chats_picture_only() {
    let mut h = Harness::new();
    h.driver.set_driver_mode(DriverMode::Background);
    h.ready();
    for (chat, file) in [(61i64, 610), (62, 620)] {
        h.ingest(&chat_with_avatar(chat, file));
        h.ingest(&chat_position(chat, "chatListMain", chat));
    }
    assert!(h.sent("downloadFile").is_empty());

    for id in [1i64, 2] {
        h.ingest(&json!({
            "@type": "updateNewMessage",
            "message": {
                "@type": "message",
                "id": id,
                "chat_id": 61,
                "is_outgoing": false,
                "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "hi", "entities": []}}
            }
        }));
    }
    assert!(!h.driver.session.settings.pending_notifications.is_empty());
    let asked: Vec<i64> = h
        .sent("downloadFile")
        .iter()
        .filter_map(|ask| ask["file_id"].as_i64())
        .collect();
    assert_eq!(asked, [610]);

    h.ingest(&json!({
        "@type": "updateFile",
        "file": remote_file(610, false, true, "/tmp/avatar-610.jpg")
    }));
    assert_eq!(
        h.driver.session.chat_photo_path(ChatId(61)),
        Some("/tmp/avatar-610.jpg")
    );
}

#[test]
fn the_emoji_pass_runs_when_a_rate_limit_hold_ends() {
    let mut h = Harness::new();
    h.ready();
    h.ingest(&chat_with_avatar(63, 630));
    h.driver.session.open_chat(ChatId(63));
    h.ingest(&json!({
        "@type": "updateNewMessage",
        "message": {
            "@type": "message",
            "id": 1,
            "chat_id": 63,
            "is_outgoing": false,
            "content": {"@type": "messageText", "text": {"@type": "formattedText", "text": "\u{1F600}", "entities": [
                {"@type": "textEntity", "offset": 0, "length": 2, "type": {"@type": "textEntityTypeCustomEmoji", "custom_emoji_id": "41"}}
            ]}}
        }
    }));
    let ask = h.sent("getCustomEmojiStickers").pop().expect("looked up");
    h.ingest(&json!({
        "@type": "error",
        "@extra": ask["@extra"],
        "code": 429,
        "message": "Too Many Requests: retry after 3600"
    }));
    assert_eq!(h.sent("getCustomEmojiStickers").len(), 1);

    // The chat stays quiet: the hold ending is the only event.
    let later = crate::clock::Instant::now() + std::time::Duration::from_secs(3700);
    assert!(h.driver.request_tick(later));
    let asks = h.sent("getCustomEmojiStickers");
    assert_eq!(asks.len(), 2);
    assert_eq!(asks[1]["custom_emoji_ids"], json!(["41"]));
}
