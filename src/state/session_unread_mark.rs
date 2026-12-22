//! A chat marked as unread while it is on screen is left, so that the mark
//! stays. TDLib clears it on the next `viewMessages` of the chat, and
//! Telegram Desktop closes such a chat (`HistoryWidget::unreadCountUpdated`
//! → `closeCurrent`), whether it was marked here or on another device.
//! Opening a marked chat is different: that reads it.
use super::*;

impl Session {
    /// `chat.is_marked_as_unread` changed, by an update or by our own toggle.
    /// Every view showing the chat's own history owes leaving it.
    pub(crate) fn set_chat_marked_as_unread(&mut self, chat_id: ChatId, marked: bool) {
        let Some(chat) = self.chats.get_mut(&chat_id.0) else {
            return;
        };
        let was_marked = std::mem::replace(&mut chat.is_marked_as_unread, marked);
        // A forum's row never shows the chat's own mark, only its topics'.
        let forum = chat.is_forum_chat();
        if !marked {
            self.chat_list
                .marked_while_shown
                .retain(|(_, chat)| *chat != chat_id);
            return;
        }
        if was_marked || forum {
            return;
        }
        // A topic, comment thread or Saved Messages view over the chat is not
        // the chat's history, and stays.
        let shown: Vec<Option<ChatId>> = self
            .views_shown()
            .filter(|view| {
                view.open_chat == Some(chat_id)
                    && view.open_topic.is_none()
                    && view.thread.is_none()
                    && view.saved_sublist.is_none()
                    && view.saved_tag_search.is_none()
            })
            .map(|view| view.window)
            .collect();
        self.chat_list
            .marked_while_shown
            .extend(shown.into_iter().map(|window| (window, chat_id)));
    }

    /// A view still has to leave `chat_id`: nothing of it is viewed meanwhile.
    pub(crate) fn leaving_marked_chat(&self, chat_id: ChatId) -> bool {
        self.chat_list
            .marked_while_shown
            .iter()
            .any(|(_, chat)| *chat == chat_id)
    }

    /// For the view in place: whether it has to leave the chat it shows
    /// because that was just marked as unread. Answered once.
    pub fn take_marked_while_shown(&mut self) -> bool {
        let window = self.view_in_place();
        let open = self.open_chat_id();
        let mut leave = false;
        self.chat_list.marked_while_shown.retain(|(view, chat)| {
            if *view != window {
                return true;
            }
            leave |= Some(*chat) == open;
            false
        });
        leave
    }
}
