//! Folder badges against what the list draws: a forum is counted by its
//! topics, not by TDLib's chat-level counters.
use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::state::FolderBadge;
use crate::telegram::client::copy_and_parse;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

static SEQ: AtomicU64 = AtomicU64::new(0);

const FORUM: i64 = -100_200;
const PLAIN: i64 = 7;

fn apply(session: &mut Session, json: &str) {
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    session.apply(copy_and_parse(json, &SEQ, &sink).expect("envelope"));
}

fn position(session: &mut Session, chat: i64, list: &str, order: i64) {
    apply(
        session,
        &format!(
            r#"{{"@type":"updateChatPosition","chat_id":{chat},"position":{{"@type":"chatPosition","list":{list},"order":"{order}","is_pinned":false}}}}"#
        ),
    );
}

const MAIN: &str = r#"{"@type":"chatListMain"}"#;
const ARCHIVE: &str = r#"{"@type":"chatListArchive"}"#;
const FOLDER: &str = r#"{"@type":"chatListFolder","chat_folder_id":1}"#;

/// A forum and a private chat in folder 1; TDLib counts both as unread.
fn session() -> Session {
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let mut session = Session::new(crate::ids::AccountKey::primary(), sink);
    apply(
        &mut session,
        r#"{"@type":"updateSupergroup","supergroup":{"@type":"supergroup","id":200,"is_forum":true}}"#,
    );
    apply(
        &mut session,
        &format!(
            r#"{{"@type":"updateNewChat","chat":{{"id":{FORUM},"title":"Forum","type":{{"@type":"chatTypeSupergroup","supergroup_id":200,"is_channel":false}},"unread_count":3,"notification_settings":{{"@type":"chatNotificationSettings","use_default_mute_for":false,"mute_for":0}}}}}}"#
        ),
    );
    apply(
        &mut session,
        &format!(
            r#"{{"@type":"updateNewChat","chat":{{"id":{PLAIN},"title":"Ada","type":{{"@type":"chatTypePrivate","user_id":{PLAIN}}},"unread_count":1}}}}"#
        ),
    );
    for chat in [FORUM, PLAIN] {
        position(&mut session, chat, MAIN, 5);
        position(&mut session, chat, FOLDER, 5);
    }
    session
}

/// `getForumTopics` answered with one topic: `unread` messages, muted or
/// not, with `next` as the next page's topic id (0 = the list is complete).
fn topics(session: &mut Session, unread: i32, muted: bool, next: i32) {
    let extra = session.ask_forum_topics(ChatId(FORUM));
    let mute_for = if muted { 3600 } else { 0 };
    apply(
        session,
        &format!(
            r#"{{"@type":"forumTopics","@extra":"{}","total_count":1,"topics":[{{"info":{{"@type":"forumTopicInfo","chat_id":{FORUM},"forum_topic_id":2,"name":"T","icon":{{"@type":"forumTopicIcon","color":0,"custom_emoji_id":"0"}},"is_general":false,"is_closed":false,"is_hidden":false}},"order":"2","is_pinned":false,"unread_count":{unread},"last_read_inbox_message_id":100,"notification_settings":{{"@type":"chatNotificationSettings","use_default_mute_for":false,"mute_for":{mute_for}}}}}],"next_offset_date":{next},"next_offset_message_id":{next},"next_offset_forum_topic_id":{next}}}"#,
            extra.0
        ),
    );
}

const BOTH: UnreadPair = UnreadPair { all: 2, unmuted: 2 };

fn badge(session: &Session, pair: UnreadPair, include_muted: bool) -> Option<FolderBadge> {
    session
        .tab_unread_pair(Some(1), pair)
        .folder_badge(include_muted)
}

fn count(n: i32) -> Option<FolderBadge> {
    Some(FolderBadge {
        count: n,
        muted: false,
    })
}

#[test]
fn a_forum_whose_topics_are_read_leaves_no_ghost_in_the_folder_or_all() {
    let mut session = session();
    assert_eq!(badge(&session, BOTH, true), count(2), "topics unknown");
    topics(&mut session, 0, false, 0);
    assert_eq!(badge(&session, BOTH, true), count(1));
    assert_eq!(badge(&session, BOTH, false), count(1));
    assert_eq!(session.tab_unread_pair(None, BOTH).all, 1, "All tab too");
    // The forum alone: the badge goes.
    let forum_only = UnreadPair { all: 1, unmuted: 1 };
    assert_eq!(badge(&session, forum_only, true), None);
}

#[test]
fn an_unread_topic_keeps_the_count_and_a_muted_one_counts_as_muted() {
    let mut session = session();
    topics(&mut session, 4, false, 0);
    assert_eq!(badge(&session, BOTH, true), count(2));
    topics(&mut session, 4, true, 0);
    // The unmuted forum's only unread topic is muted: its row is grey.
    assert_eq!(badge(&session, BOTH, true), count(2));
    assert_eq!(badge(&session, BOTH, false), count(1));
    let forum_only = UnreadPair { all: 1, unmuted: 1 };
    assert_eq!(badge(&session, forum_only, false), None);
    assert_eq!(
        badge(&session, forum_only, true),
        Some(FolderBadge {
            count: 1,
            muted: true
        })
    );
}

#[test]
fn a_partial_topic_list_is_not_trusted_to_be_read() {
    let mut session = session();
    topics(&mut session, 0, false, 9);
    assert_eq!(badge(&session, BOTH, true), count(2));
}

#[test]
fn only_forums_in_the_list_and_counted_by_tdlib_are_corrected() {
    let mut session = session();
    topics(&mut session, 0, false, 0);
    // Removed from the folder: TDLib's pair no longer counts it.
    position(&mut session, FORUM, FOLDER, 0);
    assert_eq!(
        badge(&session, UnreadPair { all: 1, unmuted: 1 }, true),
        count(1)
    );
    position(&mut session, FORUM, FOLDER, 5);
    assert_eq!(badge(&session, BOTH, true), count(1));
    // Archived: out of the main list, still in the folder.
    position(&mut session, FORUM, MAIN, 0);
    position(&mut session, FORUM, ARCHIVE, 5);
    assert_eq!(session.tab_unread_pair(None, BOTH), BOTH);
    assert_eq!(badge(&session, BOTH, true), count(1));
    position(&mut session, FORUM, ARCHIVE, 0);
    position(&mut session, FORUM, MAIN, 5);
    assert_eq!(session.tab_unread_pair(None, BOTH).all, 1);
    // Read at chat level: TDLib stopped counting it, so nothing is taken off.
    apply(
        &mut session,
        &format!(
            r#"{{"@type":"updateChatReadInbox","chat_id":{FORUM},"last_read_inbox_message_id":101,"unread_count":0}}"#
        ),
    );
    let one = UnreadPair { all: 1, unmuted: 1 };
    assert_eq!(badge(&session, one, true), count(1));
    // Marked as unread: TDLib counts it again; the row never marks a forum.
    apply(
        &mut session,
        &format!(
            r#"{{"@type":"updateChatIsMarkedAsUnread","chat_id":{FORUM},"is_marked_as_unread":true}}"#
        ),
    );
    assert_eq!(badge(&session, BOTH, true), count(1));
}

#[test]
fn muting_the_forum_moves_what_tdlib_counted_as_unmuted() {
    let mut session = session();
    topics(&mut session, 4, false, 0);
    apply(
        &mut session,
        &format!(
            r#"{{"@type":"updateChatNotificationSettings","chat_id":{FORUM},"notification_settings":{{"@type":"chatNotificationSettings","use_default_mute_for":false,"mute_for":3600}}}}"#
        ),
    );
    // TDLib now counts the forum as muted, but its unread topic overrides
    // the mute, so the row (and the badge) stays unmuted.
    let pair = UnreadPair { all: 2, unmuted: 1 };
    assert_eq!(badge(&session, pair, false), count(2));
}

/// A community mute or a notification change can mute the forum before
/// TDLib's own pair follows: what is left must not read as unmuted unread.
#[test]
fn a_muted_read_forum_never_leaves_more_unmuted_than_counted() {
    let mut session = session();
    topics(&mut session, 0, false, 0);
    apply(
        &mut session,
        &format!(
            r#"{{"@type":"updateChatNotificationSettings","chat_id":{FORUM},"notification_settings":{{"@type":"chatNotificationSettings","use_default_mute_for":false,"mute_for":3600}}}}"#
        ),
    );
    let stale = UnreadPair { all: 1, unmuted: 1 };
    assert_eq!(
        session.tab_unread_pair(Some(1), stale),
        UnreadPair { all: 0, unmuted: 0 }
    );
    assert_eq!(badge(&session, stale, false), None);
}
