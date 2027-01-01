//! The media of an article (`quill::rich::ArticleMedia`) in a message's
//! bubble and in the Instant View reader: each item is drawn by the row or
//! picture an ordinary message of its kind has, under an id of its own
//! (`ArticleOwner::item_id`), so the players, the spoilers shown, downloads
//! and the viewer work on it as on a message.
//!
//! [`QuillApp::article_art`] draws the media of a whole article in reading
//! order, and [`blocks`] places it among the article's words.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::history::bubble_width::{BubbleRoom, longest_line_width};
use super::message_media::{
    DocOrigin, MediaCorners, MediaFit, animation_attachment, audio_row, document_chip,
    fading_spoiler, location_row, photo_attachment, spoiler_cover, video_attachment,
    voice_note_row,
};
use super::spoiler_fx::MediaCover;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::album::{ALBUM_MAX_WIDTH, ALBUM_MIN_WIDTH, ALBUM_SPACING, AlbumRect};
use quill::ids::{ChatId, MessageId};
use quill::lang::{keys, tr};
use quill::rich::{
    ARTICLE_ITEMS_MAX, ArticleItem, ArticleMedia, ArticleOwner, ArticleShow, MediaBlock, RichBlock,
    article_items, item_file,
};
use quill::state::{HistoryMessage, SendState};
use quill::telegram::envelope::{MessageContent, effective_content};
use std::collections::VecDeque;

mod blocks;
pub(in crate::ui) mod demo;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod edit_tests;
mod slideshow;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod tests;
mod viewer;
pub(in crate::ui) use blocks::media_block_element;
pub(in crate::ui) use slideshow::ArticleSlides;

/// The space beside what a quote, a collapsible block's body and a list's
/// marker hold.
pub(in crate::ui) const QUOTE_INSET: i32 = 10;
pub(in crate::ui) const DETAILS_INSET: i32 = 16;
pub(in crate::ui) const MARKER_GAP: i32 = 8;

/// A picture is never drawn lower than this (tdesktop `minPhotoSize`).
const PICTURE_MIN_HEIGHT: i32 = 100;

/// The article being drawn and the room it has.
#[derive(Clone, Copy)]
pub(in crate::ui) struct ArticleHost {
    /// The message's chat; for a page, the chat of the window it is read
    /// in, whose download rules and players it uses.
    pub(in crate::ui) chat: ChatId,
    pub(in crate::ui) owner: ArticleOwner,
    pub(in crate::ui) outgoing: bool,
    /// The bubble's room; a page has the plain look.
    pub(in crate::ui) room: BubbleRoom,
    /// The article's width: what a picture at its top level takes.
    pub(in crate::ui) width: i32,
    /// Files may be shown with Quick Look.
    pub(in crate::ui) can_preview: bool,
}

/// An article's drawn media in reading order, taken one by one as its
/// blocks are laid out.
pub(in crate::ui) type ArticleArt = VecDeque<AnyElement>;

/// `content` of item `id` as a message of its own, for the rows and
/// players that take one.
fn item_message(host: &ArticleHost, id: MessageId, content: MessageContent) -> HistoryMessage {
    HistoryMessage {
        sender: None,
        id,
        chat_id: host.chat,
        is_outgoing: host.outgoing,
        date: 0,
        content,
        send: SendState::Delivered,
        reply_to: None,
        forward_info: None,
        extras: Default::default(),
        interaction_info: None,
        is_pinned: false,
        media_album_id: 0,
        reply_markup: None,
        self_destruct: None,
        auto_delete: None,
        author_signature: None,
        ephemeral: None,
    }
}

/// The pixels of a photo, video or GIF; `None` while they are not known.
fn picture_size(content: &MessageContent) -> Option<(i32, i32)> {
    let (width, height) = match content {
        MessageContent::Photo(photo) => photo
            .largest_size()
            .or_else(|| photo.thumb_size())
            .map(|size| (size.width, size.height))?,
        MessageContent::Video(video) => (video.width, video.height),
        MessageContent::Animation(animation) => (animation.width, animation.height),
        _ => return None,
    };
    (width > 0 && height > 0).then_some((width, height))
}

/// The box of a picture of `size` across an article `width` wide: its own
/// proportions, unless that makes it a strip (then it is cropped to
/// [`PICTURE_MIN_HEIGHT`]) or longer than two widths.
pub(in crate::ui) fn picture_frame(size: Option<(i32, i32)>, width: i32) -> (Pixels, Pixels) {
    let width = width.max(1);
    let (w, h) = size.unwrap_or((3, 2));
    let height = (f64::from(width) * f64::from(h.max(1)) / f64::from(w.max(1))).round();
    let height = height.clamp(
        f64::from(PICTURE_MIN_HEIGHT.min(width)),
        f64::from(width) * 2.,
    );
    (px(width as f32), px(height as f32))
}

/// How wide the marker of list item `index` is, so its media fits beside
/// it.
fn marker_width(block: &RichBlock, index: usize, font: Pixels, cx: &App) -> i32 {
    let RichBlock::List { ordered, items } = block else {
        return 0;
    };
    let marker = items.get(index).map_or_else(String::new, |item| {
        super::message_text::list_marker(*ordered, index, item)
    });
    longest_line_width(cx, &marker, font, FontWeight::NORMAL, 0)
}

/// The width left for media `part` of `block`, in an article `width` wide.
fn width_inside(block: &MediaBlock, part: usize, width: i32, font: Pixels, cx: &App) -> i32 {
    let inset = match &block.text {
        RichBlock::Paragraph { .. } => QUOTE_INSET,
        RichBlock::Collapsible { .. } => DETAILS_INSET,
        list @ RichBlock::List { .. } => marker_width(list, part, font, cx) + MARKER_GAP,
        RichBlock::Heading { .. }
        | RichBlock::Document { .. }
        | RichBlock::Photo { .. }
        | RichBlock::Video { .. }
        | RichBlock::Table { .. }
        | RichBlock::ButtonRow { .. }
        | RichBlock::Divider
        | RichBlock::WithMedia(_)
        | RichBlock::Empty
        | RichBlock::Unsupported { .. } => 0,
    };
    (width - inset).max(1)
}

/// The widest media of an Instant View page (tdesktop keeps the page in a
/// column of its own).
pub(in crate::ui) const PAGE_MAX_WIDTH: i32 = 720;

/// Both sides of the Instant View reader's padding (`p_4`).
const PAGE_PADDING: f32 = 32.;

impl QuillApp {
    /// The drawn media of `message`, when it is an article with any.
    pub(in crate::ui) fn message_article_art(
        &self,
        message: &HistoryMessage,
        room: BubbleRoom,
        look: &super::synthetic::BubbleLook,
        can_preview: bool,
        cx: &mut Context<Self>,
    ) -> Option<ArticleArt> {
        let content = effective_content(&message.content, message.ephemeral.as_ref());
        let MessageContent::RichMessage(rich) = content else {
            return None;
        };
        let host = ArticleHost {
            chat: message.chat_id,
            owner: ArticleOwner::Message(message.id),
            outgoing: message.is_outgoing && !look.plain,
            room,
            width: match room.is_plain() {
                true => room.outer(),
                false => room.padded(),
            },
            can_preview,
        };
        Some(self.article_art(&host, &rich.blocks, look.font, cx))
    }

    /// The drawn media of the Instant View page open in this window.
    pub(in crate::ui) fn page_article_art(
        &self,
        page: &quill::state::InstantViewPage,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ArticleArt {
        let width = (f32::from(window.viewport_size().width) - PAGE_PADDING) as i32;
        let host = ArticleHost {
            chat: self.open_chat_id().unwrap_or(ChatId(0)),
            owner: ArticleOwner::page(&page.url),
            outgoing: false,
            room: BubbleRoom::wide(true),
            width: width.clamp(1, PAGE_MAX_WIDTH),
            can_preview: window.can_preview_files(),
        };
        // Clips the page no longer draws stop.
        self.players
            .inline_videos
            .begin_panel_render(self.windows.scope, super::inline_players::Panel::Page);
        self.article_art(&host, &page.rich.blocks, self.msg_font(), cx)
    }

    /// The media of every block of `blocks`, in reading order.
    pub(in crate::ui) fn article_art(
        &self,
        host: &ArticleHost,
        blocks: &[RichBlock],
        font: Pixels,
        cx: &mut Context<Self>,
    ) -> ArticleArt {
        let mut art = ArticleArt::new();
        for block in blocks {
            let RichBlock::WithMedia(block) = block else {
                continue;
            };
            for placed in &block.placed {
                let width = width_inside(block, placed.part, host.width, font, cx);
                art.push_back(self.article_media_element(host, &placed.media, width, cx));
            }
        }
        art
    }

    fn article_media_element(
        &self,
        host: &ArticleHost,
        media: &ArticleMedia,
        width: i32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Past the last item id an item could not be told from another.
        if media
            .items()
            .last()
            .is_some_and(|item| item.index >= ARTICLE_ITEMS_MAX)
        {
            return div().into_any_element();
        }
        match &media.show {
            ArticleShow::One(item) => self.article_item_element(host, item, width, cx),
            ArticleShow::Collage(items) => match items.as_slice() {
                [item] => self.article_item_element(host, item, width, cx),
                items => self.article_collage(host, items, width, cx),
            },
            ArticleShow::Slideshow(items) => match items.as_slice() {
                [item] => self.article_item_element(host, item, width, cx),
                items => self.article_slideshow(host, items, width, cx),
            },
            ArticleShow::Missing => div().into_any_element(),
        }
    }

    /// One item across the article: a picture, or the row its kind has in a
    /// bubble.
    fn article_item_element(
        &self,
        host: &ArticleHost,
        item: &ArticleItem,
        width: i32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(session) = self.session() else {
            return div().into_any_element();
        };
        if matches!(
            item.content,
            MessageContent::Photo(_) | MessageContent::Video(_) | MessageContent::Animation(_)
        ) {
            let frame = picture_frame(picture_size(&item.content), width);
            return self.article_picture(host, item, frame, MediaCorners::small(), cx);
        }
        let id = host.owner.item_id(item.index);
        let row = id.0 as u64;
        let files = &session.media.files;
        let downloading = &session.media.downloads;
        let roots = &self.history.shared.media_roots;
        let room = host.room.inset(host.width - width);
        let index = item.index;
        let drawn = match &item.content {
            MessageContent::Audio(audio) => {
                let seek = self.seek_bar_view(host.chat, id, f64::from(audio.duration));
                let message = item_message(host, id, item.content.clone());
                audio_row(
                    &message,
                    audio,
                    files,
                    downloading,
                    roots,
                    &seek,
                    room,
                    None,
                    None,
                    cx,
                )
            }
            MessageContent::VoiceNote(note) => {
                let seek = self.seek_bar_view(host.chat, id, f64::from(note.duration));
                // `recognizeSpeech` takes a message, which this is not: no
                // transcription is offered, as in a secret chat.
                let no_transcription = true;
                voice_note_row(
                    host.chat,
                    id,
                    host.outgoing,
                    no_transcription,
                    note,
                    None,
                    false,
                    files,
                    downloading,
                    &seek,
                    room,
                    0,
                    None,
                    None,
                    cx,
                )
            }
            MessageContent::Document(document) => document_chip(
                row,
                document,
                host.outgoing,
                files,
                downloading,
                Some(&session.media.folder_saves),
                roots,
                session
                    .media
                    .downloads
                    .is_user(document.file_id.0)
                    .then(|| session.media.downloads.is_paused(document.file_id.0)),
                DocOrigin::Message(host.chat, id),
                room,
                host.can_preview && !session.chat_has_protected_content(host.chat),
                None,
                None,
                cx,
            ),
            MessageContent::Location(location) => location_row(
                row,
                &location.location,
                None,
                None,
                super::history::map_tile_path(Some(session), &location.location, files, roots),
                Some(px(width as f32)),
                cx,
            ),
            // `quill::rich` makes no item of any other content.
            _ => div().into_any_element(),
        };
        div()
            .debug_selector(move || format!("article-item-{index}"))
            .child(drawn)
            .into_any_element()
    }

    /// A photo, video or GIF filling `frame`, under its spoiler until that
    /// is clicked away.
    fn article_picture(
        &self,
        host: &ArticleHost,
        item: &ArticleItem,
        frame: (Pixels, Pixels),
        corners: MediaCorners,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(session) = self.session() else {
            return div().into_any_element();
        };
        let id = host.owner.item_id(item.index);
        let row = id.0 as u64;
        let (files, downloading) = (&session.media.files, &session.media.downloads);
        let roots = &self.history.shared.media_roots;
        let clip = matches!(
            item.content,
            MessageContent::Video(_) | MessageContent::Animation(_)
        );
        let clip_key = super::inline_players::clip_key(host.chat, id);
        if let Some(file) = item_file(&item.content).filter(|_| clip) {
            self.players.inline_videos.stand_for(clip_key, file);
        }
        self.tick_media_spoiler(host.chat, id, &item.content, cx);
        let cover = super::spoiler_fx::media_cover(
            &item.content,
            super::spoiler_fx::media_key(host.chat, id, &item.content),
            &self.message_ui.revealed,
        );
        let covering = |cx: &mut Context<Self>| {
            spoiler_cover(
                row,
                host.chat,
                id,
                &item.content,
                files,
                downloading,
                frame,
                corners,
                false,
                cx,
            )
        };
        // A picture's own layers fill its row; here the row is its frame.
        let index = item.index;
        let framed = div()
            .debug_selector(move || format!("article-item-{index}"))
            .relative()
            .flex_none()
            .w(frame.0)
            .h(frame.1);
        if cover == Some(MediaCover::Covered) {
            return framed.child(covering(cx)).into_any_element();
        }
        let plain = quill::media_spoiler::unveiled(&item.content);
        // Only a page's photo may carry a link (tdesktop `ParseRichPage`
        // reads `url` from `ParseSource::InstantViewPage` alone).
        let link = (matches!(host.owner, ArticleOwner::Page(_)) && !item.url.is_empty())
            .then(|| item.url.clone());
        let viewer = link.is_none().then_some((host.chat, id));
        let fit = MediaFit::Exact(frame.0, frame.1);
        // The author decides whether a clip starts by itself, and the
        // settings whether any does; a press plays it either way.
        let videos = &self.players.inline_videos;
        let asked = videos.demand(clip_key).is_some();
        let window = self.windows.scope;
        let on_page = clip && matches!(host.owner, ArticleOwner::Page(_));
        // Under a viewer no clip plays, and the page's have left the window.
        let covered = self.viewer.state.is_open() || self.stories.viewer.is_open();
        let in_view = !on_page || videos.page_clip_in_view(window, clip_key);
        let framed = framed.when(on_page && !covered, |this| {
            this.child(videos.page_clip_probe(window, clip_key, cx.entity_id()))
        });
        let inline = (clip && in_view && (item.autoplay || asked))
            .then(|| {
                let message = item_message(host, id, item.content.clone());
                self.inline_frame(&message, None, Some(frame), cx)
            })
            .flatten();
        let picture = match plain.as_ref().unwrap_or(&item.content) {
            MessageContent::Photo(photo) => photo_attachment(
                row,
                photo,
                files,
                downloading,
                roots,
                None,
                viewer,
                corners,
                fit,
                None,
                cx,
            ),
            MessageContent::Video(video) => video_attachment(
                id,
                video,
                files,
                downloading,
                roots,
                inline,
                None,
                viewer,
                corners,
                fit,
                None,
                cx,
            ),
            MessageContent::Animation(animation) => {
                let playing = self.gif_playing(host.chat, id);
                let gif = playing.then(|| self.playback.gif_play()).flatten();
                if let Some(gif) = gif.as_ref()
                    && super::anim_layer::current().is_none()
                    && gif.fps() > 0
                {
                    self.request_animation_tick(gif.fps(), cx);
                }
                animation_attachment(
                    id,
                    animation,
                    files,
                    downloading,
                    roots,
                    playing,
                    gif,
                    inline,
                    None,
                    viewer,
                    corners,
                    fit,
                    None,
                    cx,
                )
            }
            _ => div().into_any_element(),
        };
        let picture = match cover {
            Some(MediaCover::Fading(opacity)) => {
                // Built outside the animation layer, like a message's own.
                let cover = super::anim_layer::with_layer(None, || covering(cx));
                fading_spoiler(picture, cover, opacity)
            }
            _ => picture,
        };
        match link {
            None => framed.child(picture).into_any_element(),
            Some(url) => framed
                .child(picture)
                .child(
                    div()
                        .id(("article-photo-link", row))
                        .test_support()
                        .absolute()
                        .inset_0()
                        .role(Role::Link)
                        .aria_label(url.clone())
                        .tab_index(0)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_link(&url, cx);
                        })),
                )
                .into_any_element(),
        }
    }

    /// Several pictures in the album layout, across the article.
    fn article_collage(
        &self,
        host: &ArticleHost,
        items: &[ArticleItem],
        width: i32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sizes: Vec<(i32, i32)> = items
            .iter()
            .map(|item| picture_size(&item.content).unwrap_or((1, 1)))
            .collect();
        let (tiles, (box_w, box_h)) = collage_layout(&sizes, width);
        let mut mosaic = div()
            .id(format!("article-collage-{}", self.article_row(host, items)))
            .test_support()
            .relative()
            .w(px(box_w as f32))
            .h(px(box_h as f32))
            .overflow_hidden();
        for (item, tile) in items.iter().zip(&tiles) {
            let corners = MediaCorners::small().tile(
                tile.x <= 0,
                tile.y <= 0,
                tile.x + tile.width >= box_w,
                tile.y + tile.height >= box_h,
            );
            let frame = (px(tile.width as f32), px(tile.height as f32));
            mosaic = mosaic.child(
                div()
                    .absolute()
                    .left(px(tile.x as f32))
                    .top(px(tile.y as f32))
                    .child(self.article_picture(host, item, frame, corners, cx)),
            );
        }
        mosaic.into_any_element()
    }

    /// The element id of a group: its first item's.
    fn article_row(&self, host: &ArticleHost, items: &[ArticleItem]) -> i64 {
        host.owner
            .item_id(items.first().map_or(0, |item| item.index))
            .0
    }

    /// The `image/gif` file of an article that starts by itself: the first
    /// one on disk that is not covered (`maybe_autoplay_gif`).
    pub(in crate::ui) fn article_gif_to_autoplay(
        &self,
        message: &HistoryMessage,
    ) -> Option<(MessageId, quill::ids::FileId)> {
        let MessageContent::RichMessage(rich) = &message.content else {
            return None;
        };
        let owner = ArticleOwner::Message(message.id);
        article_items(&rich.blocks)
            .filter(|item| item.autoplay && item.index < ARTICLE_ITEMS_MAX)
            .find_map(|item| {
                let file = super::inline_playback::row_gif_file(&item.content)?;
                let id = owner.item_id(item.index);
                let covered = super::spoiler_fx::media_cover(
                    &item.content,
                    super::spoiler_fx::media_key(message.chat_id, id, &item.content),
                    &self.message_ui.revealed,
                )
                .is_some();
                (!covered && self.file_is_local(file)).then_some((id, file))
            })
    }
}

/// The album layout of pictures of `sizes` across `width`, and its box.
fn collage_layout(sizes: &[(i32, i32)], width: i32) -> (Vec<AlbumRect>, (i32, i32)) {
    let widest = width.max(ALBUM_MAX_WIDTH);
    let layout = quill::album::layout_media_group(sizes, widest, ALBUM_MIN_WIDTH, ALBUM_SPACING);
    let layout = quill::album::scale_layout(&layout, width, ALBUM_SPACING);
    let bounds = quill::album::layout_bounds(&layout);
    (layout, bounds)
}
