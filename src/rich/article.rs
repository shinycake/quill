//! The media of an article: what `pageBlockPhoto`, `pageBlockVideo`,
//! `pageBlockAnimation`, `pageBlockAudio`, `pageBlockVoiceNote`,
//! `pageBlockDocument`, `pageBlockMap`, `pageBlockCollage` and
//! `pageBlockSlideshow` carry, beside the text every other reader of a rich
//! message sees.
//!
//! A block that holds media is a [`RichBlock::WithMedia`]: `text` is the
//! block as it was before its media was read (what copying, quoting,
//! drafts, translation and previews use), and `placed` the media with the
//! place each has in that text. An item holds ordinary [`MessageContent`],
//! so every photo, video or file row, player and viewer Quill has takes it
//! as it is.
use super::*;
use crate::ids::MessageId;
use crate::telegram::envelope::{MessageContent, ParsedFile, parse_content};

/// `RichPage::kCollageMaxItems`: a longer collage is drawn as several.
pub const COLLAGE_MAX_ITEMS: usize = 10;

/// One photo, video, GIF, file, track, voice note or place of an article.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticleItem {
    /// Its place among the article's items, in reading order.
    pub index: usize,
    pub content: MessageContent,
    /// `need_autoplay` of a video or GIF.
    pub autoplay: bool,
    /// `is_looped` of a video; a GIF always loops.
    pub looped: bool,
    /// `pageBlockPhoto.url`: what a click opens ("instant view only").
    pub url: String,
}

/// What a media block shows over its caption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArticleShow {
    One(Box<ArticleItem>),
    /// Photos, videos and GIFs in the album layout.
    Collage(Vec<ArticleItem>),
    /// The same, one at a time.
    Slideshow(Vec<ArticleItem>),
    /// TDLib sent the block without its media: only the caption shows.
    Missing,
}

/// One media block with its caption and, on a line of its own, its credit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticleMedia {
    pub show: ArticleShow,
    pub caption: String,
    pub caption_entities: Vec<TextEntity>,
}

impl ArticleMedia {
    pub fn items(&self) -> &[ArticleItem] {
        match &self.show {
            ArticleShow::One(item) => std::slice::from_ref(item),
            ArticleShow::Collage(items) | ArticleShow::Slideshow(items) => items,
            ArticleShow::Missing => &[],
        }
    }

    fn items_mut(&mut self) -> &mut [ArticleItem] {
        match &mut self.show {
            ArticleShow::One(item) => std::slice::from_mut(item),
            ArticleShow::Collage(items) | ArticleShow::Slideshow(items) => items,
            ArticleShow::Missing => &mut [],
        }
    }
}

/// Media and where it stands in its block's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedMedia {
    /// Which of the block's texts: a list's item, a collapsible block's
    /// header (0) or body (1); 0 elsewhere.
    pub part: usize,
    /// The byte of that text the media follows: a line's end, or 0.
    pub at: usize,
    pub media: ArticleMedia,
}

/// See [`RichBlock::WithMedia`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaBlock {
    pub text: RichBlock,
    pub placed: Vec<PlacedMedia>,
}

/// A stretch of one text of a block: words, or media between them.
#[derive(Debug, PartialEq)]
pub enum Segment<'a> {
    Text {
        text: String,
        entities: Vec<TextEntity>,
    },
    Media(&'a ArticleMedia),
}

impl MediaBlock {
    /// Text `part` of the block, which is `text` with `entities`, cut at
    /// its media. Blank stretches (the mark of a quote with no words) are
    /// left out.
    pub fn segments(&self, part: usize, text: &str, entities: &[TextEntity]) -> Vec<Segment<'_>> {
        let mut out = Vec::new();
        let mut from = 0;
        let push_text = |out: &mut Vec<Segment<'_>>, range: std::ops::Range<usize>| {
            let Some(words) = text.get(range.clone()) else {
                return;
            };
            if words.trim_matches(['\n', ' ', '❝']).is_empty() {
                return;
            }
            // Empty lines beside the media are its own gap.
            let start = range.start + (words.len() - words.trim_start_matches('\n').len());
            let words = words.trim_matches('\n');
            let range = start..start + words.len();
            out.push(Segment::Text {
                text: words.to_string(),
                entities: parse::entities_within(entities, range),
            });
        };
        for placed in self.placed.iter().filter(|placed| placed.part == part) {
            let at = placed.at.clamp(from, text.len());
            if at > from {
                push_text(&mut out, from..at);
                // The newline between the line before and the one after.
                from = match text.get(at..).is_some_and(|rest| rest.starts_with('\n')) {
                    true => at + 1,
                    false => at,
                };
            }
            out.push(Segment::Media(&placed.media));
        }
        push_text(&mut out, from..text.len());
        out
    }
}

/// Number the items of an article in reading order.
pub(super) fn number_items(blocks: &mut [RichBlock]) {
    let items = blocks
        .iter_mut()
        .filter_map(|block| match block {
            RichBlock::WithMedia(block) => Some(&mut block.placed),
            _ => None,
        })
        .flatten()
        .flat_map(|placed| placed.media.items_mut());
    for (index, item) in items.enumerate() {
        item.index = index;
    }
}

/// Every item of an article, in reading order.
pub fn article_items(blocks: &[RichBlock]) -> impl Iterator<Item = &ArticleItem> {
    blocks
        .iter()
        .filter_map(|block| match block {
            RichBlock::WithMedia(block) => Some(block.placed.as_slice()),
            _ => None,
        })
        .flatten()
        .flat_map(|placed| placed.media.items())
}

/// `content`, then the contents of an article's items when it is one: what
/// a reader of a message's media looks at.
pub fn with_article_items(content: &MessageContent) -> impl Iterator<Item = &MessageContent> {
    let blocks: &[RichBlock] = match content {
        MessageContent::RichMessage(rich) => &rich.blocks,
        _ => &[],
    };
    std::iter::once(content).chain(article_items(blocks).map(|item| &item.content))
}

/// What an article item belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArticleOwner {
    Message(MessageId),
    /// An Instant View page, by [`ArticleOwner::page`].
    Page(i64),
}

/// An item id is no message's: TDLib's are below 2^51 (a 31-bit server id
/// shifted by 20), and a saved track's is negative.
const ITEM_BIT: i64 = 1 << 61;
const PAGE_BIT: i64 = 1 << 62;
const OWNER_MASK: i64 = (1 << 51) - 1;
const INDEX_BITS: u32 = 10;
const INDEX_MASK: i64 = (1 << INDEX_BITS) - 1;

/// The most items of one article that get an id, and so show their media.
pub const ARTICLE_ITEMS_MAX: usize = 1 << INDEX_BITS;

impl ArticleOwner {
    /// The owner of the items of the page at `url`, the same each time.
    pub fn page(url: &str) -> Self {
        // FNV-1a: a stable hash, kept to the bits an id has for it.
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self::Page((hash >> 1) as i64 & OWNER_MASK)
    }

    /// The id item `index` is known by to what works per message: the
    /// players, the spoilers shown, the viewer.
    pub fn item_id(self, index: usize) -> MessageId {
        let (owner, page) = match self {
            Self::Message(id) => (id.0, 0),
            Self::Page(hash) => (hash, PAGE_BIT),
        };
        let index = i64::try_from(index).unwrap_or(INDEX_MASK).min(INDEX_MASK);
        MessageId(ITEM_BIT | page | ((owner & OWNER_MASK) << INDEX_BITS) | index)
    }
}

/// The article and the place in it that `id` stands for; `None` for a
/// message's own id.
pub fn item_of_id(id: MessageId) -> Option<(ArticleOwner, usize)> {
    if id.0 < 0 || id.0 & ITEM_BIT == 0 {
        return None;
    }
    let owner = (id.0 >> INDEX_BITS) & OWNER_MASK;
    let owner = match id.0 & PAGE_BIT {
        0 => ArticleOwner::Message(MessageId(owner)),
        _ => ArticleOwner::Page(owner),
    };
    Some((owner, (id.0 & INDEX_MASK) as usize))
}

/// The file that tells an item from the others: an edit may move it, and
/// then another item has its index. `None` for a place.
pub fn item_file(content: &MessageContent) -> Option<crate::ids::FileId> {
    match content {
        MessageContent::Photo(photo) => photo.open_file_id(),
        content => crate::upload_view::upload_file_id(content),
    }
}

/// The message `id` is in: its own, or the article's. `None` for an item
/// of an Instant View page.
pub fn message_of_id(id: MessageId) -> Option<MessageId> {
    match item_of_id(id) {
        None => Some(id),
        Some((ArticleOwner::Message(owner), _)) => Some(owner),
        Some((ArticleOwner::Page(_), _)) => None,
    }
}

/// The message content `block` would have as a message of its own, parsed
/// by the message parser. `None` for a block that is not media.
fn item_content(block: &Value) -> Option<(MessageContent, Vec<ParsedFile>)> {
    let field = |name: &str| block.get(name).cloned().unwrap_or(Value::Null);
    let message = match block.get("@type").and_then(Value::as_str)? {
        "pageBlockPhoto" => json!({"@type": "messagePhoto", "photo": field("photo"),
            "has_spoiler": field("has_spoiler")}),
        "pageBlockVideo" => json!({"@type": "messageVideo", "video": field("video"),
            "has_spoiler": field("has_spoiler")}),
        "pageBlockAnimation" => json!({"@type": "messageAnimation",
            "animation": field("animation"), "has_spoiler": field("has_spoiler")}),
        "pageBlockAudio" => json!({"@type": "messageAudio", "audio": field("audio")}),
        // A page block has no "listened" state to report.
        "pageBlockVoiceNote" => json!({"@type": "messageVoiceNote",
            "voice_note": field("voice_note"), "is_listened": true}),
        "pageBlockDocument" => json!({"@type": "messageDocument",
            "document": field("document")}),
        "pageBlockMap" => json!({"@type": "messageLocation", "location": field("location")}),
        _ => return None,
    };
    let (content, files) = parse_content(Some(&message));
    has_media(&content).then_some((content, files))
}

/// Whether there is something to show: TDLib may leave a block's media out.
fn has_media(content: &MessageContent) -> bool {
    match content {
        MessageContent::Photo(photo) => photo.open_file_id().is_some_and(|id| id.0 != 0),
        MessageContent::Video(video) => video.file_id.0 != 0,
        MessageContent::Animation(animation) => animation.file_id.0 != 0,
        MessageContent::Audio(audio) => audio.file_id.0 != 0,
        MessageContent::VoiceNote(note) => note.file_id.0 != 0,
        MessageContent::Document(document) => document.file_id.0 != 0,
        MessageContent::Location(_) => true,
        _ => false,
    }
}

fn item(block: &Value) -> Option<ArticleItem> {
    let (content, _) = item_content(block)?;
    let flag = |name: &str| block.get(name).and_then(Value::as_bool).unwrap_or(false);
    Some(ArticleItem {
        index: 0,
        content,
        autoplay: flag("need_autoplay"),
        looped: flag("is_looped"),
        url: block
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

/// The media of `block`; `None` for a block that holds none of its own.
/// A collage past [`COLLAGE_MAX_ITEMS`] is several, the last with the
/// caption (tdesktop `SplitGroupedMediaBlock`). Only photos, videos and
/// GIFs are grouped; anything else TDLib puts in a group follows it.
pub(super) fn block_media(block: &Value) -> Option<Vec<ArticleMedia>> {
    let (caption, caption_entities) = parse::caption_and_credit(block);
    let captioned = |show| ArticleMedia {
        show,
        caption: caption.clone(),
        caption_entities: caption_entities.clone(),
    };
    let bare = |show| ArticleMedia {
        show,
        caption: String::new(),
        caption_entities: Vec::new(),
    };
    let kind = block.get("@type").and_then(Value::as_str)?;
    let slideshow = match kind {
        "pageBlockPhoto" | "pageBlockVideo" | "pageBlockAnimation" | "pageBlockAudio"
        | "pageBlockVoiceNote" | "pageBlockDocument" | "pageBlockMap" => {
            let show = item(block).map_or(ArticleShow::Missing, |item| {
                ArticleShow::One(Box::new(item))
            });
            return Some(vec![captioned(show)]);
        }
        "pageBlockCollage" => false,
        "pageBlockSlideshow" => true,
        _ => return None,
    };
    let (pictures, others): (Vec<_>, Vec<_>) = block
        .get("blocks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(item)
        .partition(|item| {
            matches!(
                item.content,
                MessageContent::Photo(_) | MessageContent::Video(_) | MessageContent::Animation(_)
            )
        });
    let mut groups: Vec<ArticleShow> = match slideshow {
        _ if pictures.is_empty() => Vec::new(),
        true => vec![ArticleShow::Slideshow(pictures)],
        false => pictures
            .chunks(COLLAGE_MAX_ITEMS)
            .map(|items| ArticleShow::Collage(items.to_vec()))
            .collect(),
    };
    groups.extend(
        others
            .into_iter()
            .map(|item| ArticleShow::One(Box::new(item))),
    );
    let last = groups.pop().unwrap_or(ArticleShow::Missing);
    Some(
        groups
            .into_iter()
            .map(bare)
            .chain(std::iter::once(captioned(last)))
            .collect(),
    )
}

/// The files of every media block in `message` (a `richMessage` or a
/// `webPageInstantView`), however deep, for the session's file map.
pub fn rich_message_files(message: &Value) -> Vec<ParsedFile> {
    fn walk(blocks: Option<&Value>, depth: usize, files: &mut Vec<ParsedFile>) {
        // TDLib nests blocks up to 16 deep; serde stops at 128.
        if depth > 64 {
            return;
        }
        for block in blocks.and_then(Value::as_array).into_iter().flatten() {
            if let Some((_, found)) = item_content(block) {
                files.extend(found);
            }
            walk(block.get("blocks"), depth + 1, files);
            for item in block
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                walk(item.get("blocks"), depth + 1, files);
            }
            if let Some(cover) = block.get("cover") {
                walk(Some(&Value::Array(vec![cover.clone()])), depth + 1, files);
            }
        }
    }
    let mut files = Vec::new();
    walk(message.get("blocks"), 0, &mut files);
    files
}

#[cfg(test)]
#[path = "article_tests.rs"]
mod tests;
