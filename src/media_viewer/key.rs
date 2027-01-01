//! Which item of the viewer something belongs to.

use super::MediaViewerItem;
use crate::ids::{ChatId, ChatMessage, FileId, MessageId};

/// One item of a viewer. The message alone does not name it: the pictures
/// and clips of an article, and of a bought paid album, share their
/// message's id. What is kept for an item (its turns, a start waiting for
/// its clip, the clip that plays) goes by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewerItemKey {
    pub place: ChatMessage,
    /// The item's `download_file_id`: a photo's largest size, a file, and
    /// for a video or GIF its thumbnail's file when it has one, else the
    /// clip's own. A change of the quality played leaves it as it is.
    file: FileId,
}

impl ViewerItemKey {
    pub fn new(chat: ChatId, message: MessageId, file: FileId) -> Self {
        Self {
            place: ChatMessage::new(chat, message),
            file,
        }
    }
}

impl MediaViewerItem {
    pub fn key(&self) -> ViewerItemKey {
        ViewerItemKey::new(self.chat_id, self.message_id, self.download_file_id)
    }
}
