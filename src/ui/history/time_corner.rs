//! Where a bubble's time stands with `message.time.place: in_corner`: in the
//! free room at the bottom right of what ends the bubble, or on its picture,
//! instead of on a line of its own.
#![deny(clippy::indexing_slicing)]

use super::bubble_width::{self, BubbleRoom, TimeWidth};
use super::picture_row::has_caption;
use crate::ui::message_text::caption_above_media;
use crate::ui::synthetic::BubbleLook;
use gpui_kit::*;
use quill::state::HistoryMessage;
use quill::style::TimeStand;
use quill::telegram::envelope::{MessageContent, SpeechRecognition, effective_content};

/// What of a row takes the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum TimeHost {
    /// The last line of the message's text.
    Text,
    /// The last line of the caption under the media.
    Caption,
    /// The picture, on a pill.
    Picture,
    /// The file, music or voice message itself.
    File,
}

/// The room a row keeps for its time at the end of its last line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) struct CornerRoom {
    pub(in crate::ui) width: Pixels,
    pub(in crate::ui) line: Pixels,
}

/// The line of a time beside each pixel of its size.
const LINE: f32 = 1.4;

/// The room for the time in a row, or `None` where it is too wide to share a
/// line: then it keeps its own.
pub(in crate::ui) fn room_for(
    look: &BubbleLook,
    room: BubbleRoom,
    time: TimeWidth,
) -> Option<CornerRoom> {
    if look.sizes.time_stand == TimeStand::OwnLine
        || f32::from(time.room) > room.padded() as f32 / 2.
    {
        return None;
    }
    Some(CornerRoom {
        width: time.room,
        line: px(look.sizes.time * LINE),
    })
}

/// What of `message` takes its time, where something can. The caller has
/// already ruled out a row whose reactions carry the time and one without a
/// bubble, which has it on the picture anyway.
pub(in crate::ui) fn host(
    message: &HistoryMessage,
    look: &BubbleLook,
    room: BubbleRoom,
    time: TimeWidth,
    now_ms: u64,
) -> Option<TimeHost> {
    room_for(look, room, time)?;
    // Lines of their own come after the content.
    if message.date <= 0
        || message.extras.fact_check.is_some()
        || message.self_destruct_badge(now_ms).is_some()
        || message.auto_delete_chip(now_ms).is_some()
    {
        return None;
    }
    let content = effective_content(&message.content, message.ephemeral.as_ref());
    let (caption, _) = bubble_width::caption_parts(content);
    let leads = crate::ui::message_media::leads_with_media(content)
        && !matches!(content, MessageContent::Widget(_));
    // A right-to-left last line ends at the left: the time goes under it.
    let ltr = !super::picture_row::ends_rtl(message);
    if !caption.is_empty() && !(has_caption(message) && caption_above_media(content)) {
        return ltr.then_some(TimeHost::Caption);
    }
    if leads {
        return Some(TimeHost::Picture);
    }
    match content {
        MessageContent::Text(text) => {
            let card_below = text
                .link_preview
                .as_ref()
                .is_some_and(|preview| !preview.show_above_text && preview.has_card());
            (ltr && !card_below).then_some(TimeHost::Text)
        }
        MessageContent::Document(_) | MessageContent::Audio(_) => Some(TimeHost::File),
        // A transcript under the waveform is the row's last text.
        MessageContent::VoiceNote(note) => (!matches!(
            note.transcription,
            Some(SpeechRecognition::Text { .. } | SpeechRecognition::Pending { .. })
        ))
        .then_some(TimeHost::File),
        _ => None,
    }
}

/// `content` with `footer` in its lower right corner. The content keeps the
/// room free itself.
pub(in crate::ui) fn in_corner(content: AnyElement, footer: AnyElement) -> AnyElement {
    div()
        .relative()
        .child(content)
        .child(
            div()
                .id("time-place")
                .test_support()
                .absolute()
                .right_0()
                // As on a text's last line: a little under it.
                .bottom(px(-1.))
                .child(footer),
        )
        .into_any_element()
}

/// The room at the end of a flex-wrapping line: it moves to a line of its own
/// where the line has no more space, so the time covers nothing.
pub(in crate::ui) fn spacer(room: CornerRoom) -> Div {
    div().flex_none().w(room.width).h(room.line)
}
