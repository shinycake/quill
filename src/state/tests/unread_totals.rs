//! State reducer tests: TDLib unread totals feeding the badge.
use super::common::*;
use super::*;
use crate::settings::BadgePrefs;
use crate::tray::badge_count;

// Recorded shapes of TDLib 1.8.67 `updateUnreadMessageCount` /
// `updateUnreadChatCount` (schema lines 10877 / 10886).
const MAIN_MESSAGES: &str = r#"{"@type":"updateUnreadMessageCount","chat_list":{"@type":"chatListMain"},"unread_count":44,"unread_unmuted_count":13}"#;
const MAIN_CHATS: &str = r#"{"@type":"updateUnreadChatCount","chat_list":{"@type":"chatListMain"},"total_count":312,"unread_count":20,"unread_unmuted_count":6,"marked_as_unread_count":2,"marked_as_unread_unmuted_count":1}"#;
const ARCHIVE_MESSAGES: &str = r#"{"@type":"updateUnreadMessageCount","chat_list":{"@type":"chatListArchive"},"unread_count":30,"unread_unmuted_count":0}"#;
const FOLDER_MESSAGES: &str = r#"{"@type":"updateUnreadMessageCount","chat_list":{"@type":"chatListFolder","chat_folder_id":5},"unread_count":999,"unread_unmuted_count":999}"#;

#[test]
fn unread_totals_are_stored_per_list() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    for json in [MAIN_MESSAGES, MAIN_CHATS, ARCHIVE_MESSAGES, FOLDER_MESSAGES] {
        apply_json(&mut session, &seq, &sink, json);
    }
    assert_eq!(
        session.chat_list.unread_totals.main.messages,
        Some(UnreadPair {
            all: 44,
            unmuted: 13
        })
    );
    assert_eq!(
        session.chat_list.unread_totals.main.chats,
        Some(UnreadPair {
            all: 20,
            unmuted: 6
        })
    );
    assert_eq!(
        session.chat_list.unread_totals.archive.messages,
        Some(UnreadPair {
            all: 30,
            unmuted: 0
        })
    );
    assert_eq!(session.chat_list.unread_totals.archive.chats, None);
}

#[test]
fn badge_follows_totals_and_prefs() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    // One loaded chat with 1 unread: the pre-update sum.
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateNewChat","chat":{"id":7,"title":"m","type":{"@type":"chatTypePrivate","user_id":7},"unread_count":1}}"#,
    );
    assert_eq!(badge_count(&session, &BadgePrefs::default()), 1);
    for json in [MAIN_MESSAGES, MAIN_CHATS, ARCHIVE_MESSAGES] {
        apply_json(&mut session, &seq, &sink, json);
    }
    assert_eq!(badge_count(&session, &BadgePrefs::default()), 74);
    let unmuted_only = BadgePrefs {
        include_muted: false,
        ..BadgePrefs::default()
    };
    assert_eq!(badge_count(&session, &unmuted_only), 13);
    let chats = BadgePrefs {
        count_messages: false,
        include_archived: false,
        ..BadgePrefs::default()
    };
    assert_eq!(badge_count(&session, &chats), 20);
    // A later read lowers the total.
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateUnreadMessageCount","chat_list":{"@type":"chatListMain"},"unread_count":40,"unread_unmuted_count":9}"#,
    );
    assert_eq!(badge_count(&session, &unmuted_only), 9);
}

/// Live trace (Hermesio bot with topics): TDLib's main totals said 4 while
/// Telegram Desktop showed 16 = 4 + 11 + 1 from two topics with a read
/// position; two never-read topics (read position 0, bogus 16 and 3) and a
/// zero topic add nothing.
#[test]
fn badge_adds_forum_topic_unreads_on_top_of_totals() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateUser","user":{"id":41,"first_name":"Bot","type":{"@type":"userTypeBot","has_topics":true,"allows_users_to_create_topics":false,"is_inline":false}}}"#,
    );
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateNewChat","chat":{"id":41,"title":"Bot","type":{"@type":"chatTypePrivate","user_id":41},"unread_count":0}}"#,
    );
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateUnreadMessageCount","chat_list":{"@type":"chatListMain"},"unread_count":4,"unread_unmuted_count":1}"#,
    );
    assert_eq!(badge_count(&session, &BadgePrefs::default()), 4);
    let topic = |id: i32, unread: i32, read: i64, last: i64| {
        format!(
            r#"{{"info":{{"@type":"forumTopicInfo","chat_id":41,"forum_topic_id":{id},"name":"T{id}","icon":{{"@type":"forumTopicIcon","color":0,"custom_emoji_id":"0"}},"is_general":false,"is_closed":false,"is_hidden":false}},"last_message":{{"id":{last},"chat_id":41,"is_outgoing":false,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"x","entities":[]}}}}}},"order":"{id}","is_pinned":false,"unread_count":{unread},"last_read_inbox_message_id":{read}}}"#,
        )
    };
    let extra = session.ask_forum_topics(ChatId(41));
    let topics = [
        topic(482317, 11, 505806848000, 505859276800),
        topic(477080, 1, 500306018304, 505744982016),
        topic(481359, 16, 0, 504759320576),
        topic(479296, 3, 0, 502580379648),
        topic(470000, 0, 505000000000, 505000000000),
    ]
    .join(",");
    apply_json(
        &mut session,
        &seq,
        &sink,
        &format!(
            r#"{{"@type":"forumTopics","@extra":"{}","total_count":5,"topics":[{topics}],"next_offset_date":0,"next_offset_message_id":0,"next_offset_forum_topic_id":0}}"#,
            extra.0
        ),
    );
    assert_eq!(badge_count(&session, &BadgePrefs::default()), 16);
    // Chats mode counts the forum chat once.
    let chats = BadgePrefs {
        count_messages: false,
        ..BadgePrefs::default()
    };
    session.chat_list.unread_totals.main.chats = Some(UnreadPair { all: 3, unmuted: 3 });
    assert_eq!(badge_count(&session, &chats), 4);
}

/// Statuses, typing and file progress cannot change the unread badge, so
/// the badge memos keep their count; a read does.
#[test]
fn only_updates_that_feed_the_badge_move_the_unread_revision() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateNewChat","chat":{"id":7,"title":"Alice","type":{"@type":"chatTypePrivate","user_id":7},"unread_count":3}}"#,
    );
    let before = session.chat_list.unread_revision;
    for json in [
        r#"{"@type":"updateUserStatus","user_id":7,"status":{"@type":"userStatusOnline","expires":1}}"#,
        r#"{"@type":"updateChatAction","chat_id":7,"topic_id":null,"sender_id":{"@type":"messageSenderUser","user_id":7},"action":{"@type":"chatActionTyping"}}"#,
        r#"{"@type":"updateFile","file":{"@type":"file","id":4,"size":10,"expected_size":10,"local":{"@type":"localFile","path":"","can_be_downloaded":true,"is_downloading_active":true,"is_downloading_completed":false,"downloaded_size":4},"remote":{"@type":"remoteFile","id":"r","is_uploading_active":false}}}"#,
    ] {
        apply_json(&mut session, &seq, &sink, json);
    }
    assert_eq!(session.chat_list.unread_revision, before);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateChatReadInbox","chat_id":7,"last_read_inbox_message_id":9,"unread_count":0}"#,
    );
    assert_ne!(session.chat_list.unread_revision, before);
}

#[test]
fn feeds_unread_allowlist_ignores_noise_and_tracks_all_unread_inputs() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateNewChat","chat":{"id":7,"title":"Alice","type":{"@type":"chatTypePrivate","user_id":7},"unread_count":1}}"#,
    );
    let before = session.chat_list.unread_revision;
    for noise in [
        r#"{"@type":"updateNewMessage","message":{"id":10,"chat_id":7,"is_outgoing":false,"content":{"@type":"messageText","text":{"@type":"formattedText","text":"hi","entities":[]}}}}"#,
        r#"{"@type":"updateMessageEdited","chat_id":7,"message_id":10,"edit_date":1,"reply_markup":null}"#,
        r#"{"@type":"updateDeleteMessages","chat_id":7,"message_ids":[10],"is_permanent":true,"from_cache":false}"#,
        r#"{"@type":"updateMessageContent","chat_id":7,"message_id":10,"new_content":{"@type":"messageText","text":{"@type":"formattedText","text":"x","entities":[]}}}"#,
        r#"{"@type":"updateMessageInteractionInfo","chat_id":7,"message_id":10,"interaction_info":{"@type":"messageInteractionInfo","view_count":5,"forward_count":0,"reply_info":null,"reactions":null}}"#,
        r#"{"@type":"updateMessageIsPinned","chat_id":7,"message_id":10,"is_pinned":true}"#,
        r#"{"@type":"updateChatReadOutbox","chat_id":7,"last_read_outbox_message_id":10}"#,
        r#"{"@type":"updateChatOnlineMemberCount","chat_id":7,"online_member_count":2}"#,
        r#"{"@type":"updateChatTitle","chat_id":7,"title":"Alice B"}"#,
        r#"{"@type":"updateOption","name":"message_text_length_max","value":{"@type":"optionValueInteger","value":"4096"}}"#,
        r#"{"@type":"updateChatActiveStories","active_stories":{"@type":"chatActiveStories","chat_id":7,"list":{"@type":"storyListMain"},"order":1,"max_read_story_id":0,"stories":[]}}"#,
    ] {
        apply_json(&mut session, &seq, &sink, noise);
        assert_eq!(
            session.chat_list.unread_revision, before,
            "noise should not bump unread_revision: {noise}"
        );
    }

    for signal in [
        MAIN_MESSAGES,
        MAIN_CHATS,
        r#"{"@type":"updateChatIsMarkedAsUnread","chat_id":7,"is_marked_as_unread":true}"#,
        r#"{"@type":"updateChatPosition","chat_id":7,"position":{"@type":"chatPosition","list":{"@type":"chatListMain"},"order":"10","is_pinned":false}}"#,
        r#"{"@type":"updateChatLastMessage","chat_id":7,"last_message":null,"positions":[]}"#,
        r#"{"@type":"updateChatNotificationSettings","chat_id":7,"notification_settings":{"@type":"chatNotificationSettings","use_default_mute_for":false,"mute_for":3600}}"#,
        r#"{"@type":"updateScopeNotificationSettings","scope":{"@type":"notificationSettingsScopePrivateChats"},"notification_settings":{"@type":"scopeNotificationSettings","mute_for":0}}"#,
        r#"{"@type":"updateForumTopic","chat_id":7,"forum_topic_id":2,"is_pinned":false,"last_read_inbox_message_id":0,"last_read_outbox_message_id":0,"unread_mention_count":0,"unread_reaction_count":0,"unread_poll_vote_count":0,"notification_settings":{"@type":"chatNotificationSettings"},"draft_message":null}"#,
        r#"{"@type":"updateSupergroup","supergroup":{"@type":"supergroup","id":100,"member_count":5,"is_channel":false}}"#,
        r#"{"@type":"updateCommunityFullInfo","community_id":42,"community_full_info":{"@type":"communityFullInfo","chats":[],"administrator_count":0,"banned_count":0,"add_chat_request_count":0}}"#,
        r#"{"@type":"updateOption","name":"my_id","value":{"@type":"optionValueInteger","value":"99"}}"#,
        r#"{"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateReady"}}"#,
    ] {
        let rev = session.chat_list.unread_revision;
        apply_json(&mut session, &seq, &sink, signal);
        assert_ne!(
            session.chat_list.unread_revision, rev,
            "unread input must bump unread_revision: {signal}"
        );
    }
}
