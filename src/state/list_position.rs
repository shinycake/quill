//! Where a chat stands in each chat list: every list (main, archive, each
//! folder) has its own order and pins.

use super::ChatSummary;
use crate::telegram::envelope::ChatList;

/// A chat's place in one chat list (main, archive or a folder): TDLib's order
/// and whether it is pinned there. A chat that is not in a list holds none, so a removal
/// leaves no stale order or pin behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListPosition {
    pub order: i64,
    pub is_pinned: bool,
}

impl ChatSummary {
    /// The chat's place in `list`, `None` when it is not in it.
    pub fn position(&self, list: ChatList) -> Option<ListPosition> {
        match list {
            ChatList::Main => self.main,
            ChatList::Archive => self.archive,
            ChatList::Folder(folder_id) => self.folder_positions.get(&folder_id).copied(),
            ChatList::Unknown => None,
        }
    }

    pub fn position_mut(&mut self, list: ChatList) -> Option<&mut ListPosition> {
        match list {
            ChatList::Main => self.main.as_mut(),
            ChatList::Archive => self.archive.as_mut(),
            ChatList::Folder(folder_id) => self.folder_positions.get_mut(&folder_id),
            ChatList::Unknown => None,
        }
    }

    /// Whether the chat is pinned in `list`. Each list has its own pins.
    pub fn is_pinned_in(&self, list: ChatList) -> bool {
        self.position(list)
            .is_some_and(|position| position.is_pinned)
    }

    /// The chat's TDLib order in `list`, 0 when it is not in it.
    pub fn order_in(&self, list: ChatList) -> i64 {
        self.position(list).map_or(0, |position| position.order)
    }
}
