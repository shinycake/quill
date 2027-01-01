//! The media viewer over one article: it opens on the clicked picture and
//! steps through the article's photos, videos and GIFs.

use super::*;
use quill::media_viewer::{MediaViewer, MediaViewerItem, collect_media_items, file_viewer_item};
use quill::rich::item_of_id;

/// The viewer item of one article item, `file` for a picture sent as a
/// file, which opens only by its own row.
fn viewer_item(
    host: &ArticleHost,
    item: &ArticleItem,
    media: &ArticleMedia,
    file: bool,
) -> Option<MediaViewerItem> {
    // A message's article is that message to everything the viewer offers
    // (forward, delete, show in chat), as a bought album's items are; a
    // page's item is no message, and keeps an id that names none.
    let id = match host.owner {
        ArticleOwner::Message(id) => id,
        ArticleOwner::Page(_) => host.owner.item_id(item.index),
    };
    let message = item_message(host, id, item.content.clone());
    let found = match file {
        true => file_viewer_item(&message),
        false => collect_media_items(std::slice::from_ref(&message)).pop(),
    }?;
    Some(MediaViewerItem {
        caption: media.caption.clone(),
        caption_entities: media.caption_entities.clone(),
        ..found
    })
}

impl QuillApp {
    /// Open the viewer on the item `id` stands for. `false` when it is no
    /// article item; an item that is not there any more opens nothing.
    pub(in crate::ui) fn open_article_viewer(
        &mut self,
        chat: ChatId,
        id: MessageId,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((owner, index)) = item_of_id(id) else {
            return false;
        };
        let Some(blocks) = self
            .session()
            .and_then(|session| session.article_blocks(chat, owner))
        else {
            return true;
        };
        let host = ArticleHost {
            chat,
            owner,
            outgoing: false,
            room: BubbleRoom::wide(true),
            width: 0,
            can_preview: false,
        };
        let media = blocks
            .iter()
            .filter_map(|block| match block {
                RichBlock::WithMedia(block) => Some(block.placed.iter()),
                _ => None,
            })
            .flatten()
            .map(|placed| &placed.media);
        let mut items = Vec::new();
        let (mut at, mut looped) = (None, false);
        for media in media {
            for item in media.items() {
                let clicked = item.index == index;
                let file = clicked && matches!(item.content, MessageContent::Document(_));
                if let Some(found) = viewer_item(&host, item, media, file) {
                    if clicked {
                        at = Some(items.len());
                        looped = item.looped;
                    }
                    items.push(found);
                }
            }
        }
        let Some(at) = at else {
            return true;
        };
        // `is_looped`: the player repeats the video from the start.
        self.viewer.pending_repeat = looped
            .then(|| items.get(at))
            .flatten()
            .map(|item| quill::ids::ChatMessage::new(item.chat_id, item.message_id));
        self.viewer.state = match owner {
            ArticleOwner::Message(_) => MediaViewer::open(items, at),
            ArticleOwner::Page(_) => MediaViewer::open_page(items, at),
        };
        self.viewer_note_activity(cx);
        self.reset_viewer_item_state(cx);
        cx.notify();
        true
    }
}
