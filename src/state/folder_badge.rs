//! The unread-chats pair behind a chat-list tab's badge.
//!
//! TDLib's `updateUnreadChatCount` counts a forum by its own
//! `chat.unread_count` and mute (`MessagesManager::recalc_unread_count`),
//! while a forum's row, like tdesktop's (`History::chatListUnreadState`),
//! counts only its topics, with each topic's mute. A forum whose topics are
//! all read, or whose unread topics are all muted, then left a badge with
//! nothing unread in the list behind it. For forums whose topic list is
//! complete the pair is corrected to what the row shows.
#![deny(clippy::indexing_slicing)]

use crate::ids::ChatId;
use crate::state::{MoreTopics, Session, UnreadPair};

impl Session {
    /// `pair` (TDLib's totals for the main list, or for `folder`) with every
    /// forum counted as its row counts it.
    pub fn tab_unread_pair(&self, folder: Option<i32>, pair: UnreadPair) -> UnreadPair {
        let mut pair = pair;
        for &chat_id in self.threads.forum_topics.keys() {
            let Some(chat) = self.chats.get(&chat_id) else {
                continue;
            };
            let listed = match folder {
                Some(id) => chat.folder_positions.contains_key(&id),
                None => chat.in_main_list(),
            };
            // Only a chat TDLib counted can be over-counted.
            if !listed || !chat.is_unread() || !self.topics_complete(chat_id) {
                continue;
            }
            let Some(row) = self.chat_row_forum(ChatId(chat_id)) else {
                continue;
            };
            let shown = row.unread_topics > 0;
            if !shown {
                pair.all = pair.all.saturating_sub(1).max(0);
            }
            let counted_unmuted = !self.effective_muted(chat);
            let shown_unmuted = shown && !row.badge_muted;
            if counted_unmuted && !shown_unmuted {
                pair.unmuted = pair.unmuted.saturating_sub(1).max(0);
            } else if !counted_unmuted && shown_unmuted {
                pair.unmuted = pair.unmuted.saturating_add(1).min(pair.all);
            }
            // TDLib's pair can predate a mute, leaving `unmuted` above a
            // shrunken `all`.
            pair.unmuted = pair.unmuted.min(pair.all);
        }
        pair
    }

    /// Every topic of `chat_id` is held and current: only then does "no
    /// unread topic" mean there is none.
    fn topics_complete(&self, chat_id: i64) -> bool {
        let topics = &self.threads.forum_topics;
        topics.contains_key(&chat_id)
            && !topics.wants_fetch(chat_id)
            && matches!(topics.more(chat_id), MoreTopics::End)
    }
}

#[cfg(test)]
#[path = "folder_badge_tests.rs"]
mod tests;
