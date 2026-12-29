//! What a row puts around its picture: the time it carries itself (on it,
//! beside it, or waiting for the pointer), and a sticker's reply beside it.
#![deny(clippy::indexing_slicing)]

use super::bubble_width::BubbleRoom;
use super::{around_picture, hover_time};
use crate::ui::message_media::sticker_box;
use crate::ui::message_text::{FooterMeta, message_footer_meta};
use crate::ui::synthetic::{BubbleLook, media_footer_pill};
use gpui_kit::*;
use quill::state::HistoryMessage;
use quill::style::ReplyPlace;
use quill::telegram::envelope::MessageContent;
use std::rc::Rc;

/// The least width a reply keeps beside a sticker, and the most it takes.
const LEAST_REPLY: f32 = 128.;
const REPLY_BESIDE: f32 = 240.;

/// How a picture carries its time.
pub(super) struct MediaTime {
    pub(super) bubbleless: bool,
    pub(super) time_beside: bool,
    /// The time is on the picture.
    pub(super) overlay: bool,
    /// A time on the picture's own pill, also in a bubble (`time_corner`).
    pub(super) pill: Option<AnyElement>,
}

impl MediaTime {
    /// `media` with its time, so reactions under it don't push it off.
    pub(super) fn on(
        self,
        media: AnyElement,
        message: &HistoryMessage,
        content: &MessageContent,
        footer_meta: &FooterMeta,
        look: &BubbleLook,
    ) -> AnyElement {
        if self.time_beside {
            return around_picture::with_time_beside(
                media,
                message_footer_meta(&footer_meta.on_picture()),
                quill::chat_wide::has_right_layout(message.is_outgoing, look.wide),
            );
        }
        if !self.bubbleless && self.pill.is_none() {
            return media;
        }
        let shown = self.overlay && self.bubbleless;
        if shown
            && hover_time::hides(&look.sizes, content)
            && let Some(footer) = message_footer_meta(&footer_meta.on_picture())
        {
            let meta = footer_meta.mirrored();
            return hover_time::HoverTime {
                chat: message.chat_id,
                id: message.id.0 as u64,
                media,
                footer,
                rebuild: Some(Rc::new(move || message_footer_meta(&meta))),
            }
            .into_any_element();
        }
        let pill = self
            .pill
            .or_else(|| {
                shown
                    .then(|| message_footer_meta(&footer_meta.on_picture()))
                    .flatten()
            })
            .map(|footer| {
                let meta = footer_meta.mirrored();
                media_footer_pill(footer, Some(Rc::new(move || message_footer_meta(&meta))))
            });
        div()
            .relative()
            .child(media)
            .children(pill)
            .into_any_element()
    }
}

/// `media` with its reply beside it where it is a sticker, the style says so
/// (`reply.sticker.place`) and there is room; `header` is taken then.
pub(super) fn reply_beside(
    media: AnyElement,
    header: &mut Option<AnyElement>,
    message: &HistoryMessage,
    content: &MessageContent,
    look: &BubbleLook,
    room: BubbleRoom,
) -> AnyElement {
    let MessageContent::Sticker(sticker) = content else {
        return media;
    };
    let (width, _) = sticker_box(sticker.width, sticker.height);
    let beside = look.sizes.sticker_reply == ReplyPlace::Beside
        && message.forward_info.is_none()
        && f32::from(width) + LEAST_REPLY <= room.media(false) as f32;
    let Some(reply) = header.take_if(|_| beside) else {
        return media;
    };
    let id = message.id.0;
    let strip = div()
        .debug_selector(move || format!("sticker-reply-{id}"))
        .min_w_0()
        .max_w(px(REPLY_BESIDE))
        .child(reply);
    let row = div().flex().items_start().gap_2();
    // The reply is on the side the sticker does not hang on.
    match quill::chat_wide::has_right_layout(message.is_outgoing, look.wide) {
        true => row.child(strip).child(media),
        false => row.child(media).child(strip),
    }
    .into_any_element()
}
