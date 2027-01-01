//! Finding an article's items again: in the message they are in, or in an
//! open Instant View page (`crate::rich::ArticleOwner`).
use super::*;
use crate::ids::{ChatId, FileId, MessageId};
use crate::rich::{
    ARTICLE_ITEMS_MAX, ArticleItem, ArticleOwner, RichBlock, article_items, item_of_id,
    message_of_id,
};
use crate::telegram::envelope::{MessageContent, RichMessageContent, effective_content};

/// Whether `content` downloads `file` to show, play or open.
pub(crate) fn carries_file(content: &MessageContent, file: FileId) -> bool {
    match content {
        MessageContent::Photo(photo) => photo.sizes.iter().any(|size| size.file_id == file),
        content => crate::upload_view::upload_file_id(content) == Some(file),
    }
}

impl Session {
    /// The Instant View pages open in any window.
    pub fn open_pages(&self) -> impl Iterator<Item = &InstantViewPage> {
        // Each window's stored view holds another window's page while that
        // one is in place, so every page is met once.
        let stored = self.window_chats.stored();
        self.messages
            .instant_view
            .iter()
            .chain(stored.filter_map(|(_, view)| view.instant_view.as_ref()))
    }

    /// The article `owner`, a message of `chat` or an open page.
    fn article(&self, chat: ChatId, owner: ArticleOwner) -> Option<&RichMessageContent> {
        match owner {
            ArticleOwner::Message(id) => {
                let message = self.loaded_message(chat, id)?;
                match effective_content(&message.content, message.ephemeral.as_ref()) {
                    MessageContent::RichMessage(rich) => Some(rich),
                    _ => None,
                }
            }
            ArticleOwner::Page(_) => self
                .open_pages()
                .find(|page| ArticleOwner::page(&page.url) == owner)
                .map(|page| &page.rich),
        }
    }

    /// The blocks of `owner`, a message of `chat` or an open page.
    pub fn article_blocks(&self, chat: ChatId, owner: ArticleOwner) -> Option<&[RichBlock]> {
        self.article(chat, owner).map(|rich| &*rich.blocks)
    }

    /// The article item `id` stands for (`ArticleOwner::item_id`).
    pub fn article_item(&self, chat: ChatId, id: MessageId) -> Option<&ArticleItem> {
        let (owner, index) = item_of_id(id)?;
        article_items(self.article_blocks(chat, owner)?).find(|item| item.index == index)
    }

    /// What `id` shows: the content of a loaded message, or of an item of
    /// an article.
    pub fn content_of_id(&self, chat: ChatId, id: MessageId) -> Option<&MessageContent> {
        match item_of_id(id) {
            Some(_) => self.article_item(chat, id).map(|item| &item.content),
            None => self
                .loaded_message(chat, id)
                .map(|message| &message.content),
        }
    }

    /// Where `file` is now, which item `id` of an article had when it was
    /// pressed: at `id` still, at another after an edit moved it, or
    /// nowhere (`None`), which it also is once the message is no article any
    /// more. A message of its own stays where it is, and so does an item
    /// whose article is not loaded or open.
    ///
    /// A file missing from an article that is not loaded whole may be in the
    /// rest of it. Until that comes it is past the last item, where nothing
    /// shown is taken for it.
    pub fn follow_article_item(
        &self,
        chat: ChatId,
        id: MessageId,
        file: FileId,
    ) -> Option<MessageId> {
        let Some((owner, index)) = item_of_id(id) else {
            return Some(id);
        };
        let Some(rich) = self.article(chat, owner) else {
            let loaded = matches!(owner, ArticleOwner::Message(message)
                if self.loaded_message(chat, message).is_some());
            return (!loaded).then_some(id);
        };
        let blocks = &rich.blocks;
        let holds = |item: &&ArticleItem| carries_file(&item.content, file);
        let stays = article_items(blocks)
            .filter(holds)
            .any(|item| item.index == index);
        match stays {
            true => Some(id),
            false => article_items(blocks)
                .find(holds)
                .map(|item| owner.item_id(item.index))
                .or_else(|| (!rich.is_full).then(|| owner.item_id(ARTICLE_ITEMS_MAX - 1))),
        }
    }

    /// The loaded message `id` is in, its own or the article's. `None` for
    /// an item of an Instant View page.
    pub fn message_around(&self, chat: ChatId, id: MessageId) -> Option<&HistoryMessage> {
        self.loaded_message(chat, message_of_id(id)?)
    }

    /// The files the open Instant View pages show, in every window.
    pub fn open_page_files(&self) -> Vec<FileId> {
        let mut files = Vec::new();
        for item in self
            .open_pages()
            .flat_map(|page| article_items(&page.rich.blocks))
        {
            match &item.content {
                MessageContent::Photo(photo) => {
                    files.extend(photo.sizes.iter().map(|size| size.file_id));
                }
                MessageContent::Video(video) => {
                    files.extend(video.thumb_file_id());
                    files.push(video.file_id);
                }
                MessageContent::Animation(animation) => {
                    files.extend(animation.thumb_file_id());
                    files.push(animation.file_id);
                }
                MessageContent::Audio(audio) => {
                    files.extend(audio.cover_file_id());
                    files.push(audio.file_id);
                }
                MessageContent::Document(document) => {
                    files.extend(document.thumbnail.as_ref().map(|thumb| thumb.file_id));
                    files.push(document.file_id);
                }
                content => files.extend(crate::upload_view::upload_file_id(content)),
            }
        }
        files.retain(|id| id.0 != 0);
        files
    }
}
