//! The folder tab's badge follows the rows under it: a forum TDLib still
//! counts, whose topics are all read, leaves no ghost.
#![cfg(test)]
#![cfg(feature = "demo-capture")]

use super::FolderSlotKind;
use crate::ui::test_act::ActAsMain as _;
use crate::ui::topic_jump_tests::{FORUM, Forum};
use gpui_kit::TestAppContext;
use quill::state::FolderBadge;
use serde_json::json;

const FOLDER: i32 = 4;

fn badge(forum: &mut Forum) -> Option<FolderBadge> {
    forum.app.peek(&forum.vcx, |app, _| {
        app.folder_slots()
            .into_iter()
            .find(|slot| slot.kind == FolderSlotKind::Folder(FOLDER))
            .and_then(|slot| slot.badge)
    })
}

/// A folder holding the forum, which TDLib counts as one unread chat.
fn counted(mut forum: Forum) -> Forum {
    forum.take(json!({"@type": "updateChatFolders", "chat_folders": [{
        "@type": "chatFolderInfo", "id": FOLDER,
        "name": {"@type": "chatFolderName", "animate_custom_emoji": false,
            "text": {"@type": "formattedText", "text": "Work", "entities": []}},
        "icon": {"@type": "chatFolderIcon", "name": "Work"}, "color_id": -1,
        "is_shareable": false, "has_my_invite_links": false}],
        "main_chat_list_position": 0, "are_tags_enabled": false}));
    forum.take(
        json!({"@type": "updateChatPosition", "chat_id": FORUM.0, "position": {
        "@type": "chatPosition", "list": {"@type": "chatListFolder", "chat_folder_id": FOLDER},
        "order": "9", "is_pinned": false}}),
    );
    forum.take(json!({"@type": "updateChatReadInbox", "chat_id": FORUM.0,
        "last_read_inbox_message_id": 1, "unread_count": 3}));
    forum.take(json!({"@type": "updateUnreadChatCount",
        "chat_list": {"@type": "chatListFolder", "chat_folder_id": FOLDER},
        "total_count": 1, "unread_count": 1, "unread_unmuted_count": 1,
        "marked_as_unread_count": 0, "marked_as_unread_unmuted_count": 0}));
    forum.serve();
    forum
}

#[gpui_kit::test]
fn the_folder_badge_drops_when_the_forums_topics_show_nothing_unread(cx: &mut TestAppContext) {
    let mut forum = counted(Forum::new(cx));
    assert_eq!(badge(&mut forum), None);
}

#[gpui_kit::test]
fn tdlibs_count_stands_while_the_topics_are_unknown(cx: &mut TestAppContext) {
    let mut forum = counted(Forum::served_by(cx, true, Some("getForumTopics")));
    assert_eq!(
        badge(&mut forum),
        Some(FolderBadge {
            count: 1,
            muted: false
        })
    );
}
