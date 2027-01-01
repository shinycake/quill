//! A chat opened from anywhere (a key, search, a link, a notification) is
//! scrolled into view in the chat list, by the least scroll that shows its
//! row (tdesktop `MainWidget::showHistory` → `InnerWidget::scrollToEntry`).
//!
//! The rows may be off screen when the chat opens (search, contacts, calls,
//! one column), so the open leaves its chat in `ChatListUi::reveal` and the
//! next build of the rows takes it.
#![deny(clippy::indexing_slicing)]

use super::*;
use crate::ui::chat_list_keys::ListRow;
use crate::ui::chat_list_state::ChatListUi;

impl QuillApp {
    /// The main window just opened `chat`: the next build of the rows
    /// scrolls to it. An open that failed leaves the list alone.
    pub(in crate::ui) fn reveal_opened_chat(&mut self, chat: ChatId) {
        if self.main_session().and_then(|s| s.open_chat_id()) == Some(chat) {
            self.chat_list.reveal = Some(chat);
        }
    }
}

impl ChatListUi {
    /// With the rows just built and the kept top row back in place, before
    /// the list lays them out: scroll to the chat opened since the last
    /// build. A chat these rows do not have (archived, in another folder)
    /// is dropped, so a later view never jumps to it.
    pub(super) fn scroll_to_opened(&mut self) {
        let Some(chat) = self.reveal.take() else {
            return;
        };
        let row = Some(ListRow::Chat(chat));
        if let Some(item) = self.items.iter().position(|item| item.list_row() == row) {
            self.scroll.scroll_to_item(item, ScrollStrategy::Nearest);
        }
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "reveal_tests.rs"]
mod tests;
