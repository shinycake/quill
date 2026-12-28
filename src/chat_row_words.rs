//! The words a chat's row has for a last message without a text of its own,
//! where the style asks for others than the usual ones: how many pictures an
//! album has (`chat_row.album.label`) and the word after a sticker's emoji
//! (`chat_row.sticker.label`). The row and its screen-reader label both take
//! them from here.
#![deny(clippy::indexing_slicing)]

use crate::lang::{keys, tr, trn};
use crate::state::{AlbumPreview, ChatSummary};
use crate::style::{AlbumLabel, Shape, StickerLabel};
use crate::telegram::envelope::MessageContent;

/// What the messages of an album are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlbumOf {
    Photos,
    Videos,
    Files,
    /// Photos and videos.
    #[default]
    Mixed,
}

impl AlbumOf {
    /// What `contents` are together.
    pub fn these<'a>(contents: impl Iterator<Item = &'a MessageContent>) -> Self {
        contents
            .map(|content| match content {
                MessageContent::Photo(_) => Self::Photos,
                MessageContent::Video(_) => Self::Videos,
                MessageContent::Document(_) | MessageContent::Audio(_) => Self::Files,
                _ => Self::Mixed,
            })
            .reduce(|all, one| if all == one { all } else { Self::Mixed })
            .unwrap_or_default()
    }

    /// "2 photos"; Telegram Desktop calls a mixed one just an album.
    fn words(self, count: usize) -> String {
        match self {
            Self::Photos => trn(keys::Q_MEDIA_COUNT_PHOTOS, count),
            Self::Videos => trn(keys::Q_MEDIA_COUNT_VIDEOS, count),
            Self::Files => trn(keys::Q_MEDIA_COUNT_FILES, count),
            Self::Mixed => tr(keys::Q_CHAT_ALBUM).to_string(),
        }
    }
}

/// The style's words for `chat`'s last message, `None` where the row has its
/// usual ones. `album` is what the session knows of the album it is in.
pub fn label(chat: &ChatSummary, album: Option<&AlbumPreview>, shape: &Shape) -> Option<String> {
    if shape.chat_row_album_label == AlbumLabel::Count
        && let Some(album) = album.filter(|album| album.count > 1 && album.caption.is_none())
    {
        return Some(album.of.words(album.count));
    }
    let word = tr(keys::IN_DLG_STICKER);
    let emoji = chat.last_preview();
    (shape.chat_row_sticker_label == StickerLabel::Word
        && chat.last_preview_style().sticker_emoji
        && !emoji.is_empty())
    .then(|| format!("{emoji} {word}"))
}

#[cfg(test)]
#[path = "chat_row_words_tests.rs"]
mod tests;
