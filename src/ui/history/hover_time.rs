//! `message.media.time: on_hover`: the time of a photo or video without a
//! bubble is drawn while the pointer is on the picture or the keyboard's
//! focus in it. It is in the tree all the time, so a screen reader reads it.
#![deny(clippy::indexing_slicing)]

use crate::ui::synthetic::media_footer_pill;
use gpui_kit::*;
use quill::ids::ChatId;
use quill::style::{BubbleSizes, TimePlace};
use quill::telegram::envelope::MessageContent;
use std::rc::Rc;

/// Whether the time of `content`, drawn without a bubble, shows on hover.
pub(in crate::ui) fn hides(sizes: &BubbleSizes, content: &MessageContent) -> bool {
    sizes.media_time == TimePlace::OnHover
        && matches!(
            content,
            MessageContent::Photo(_)
                | MessageContent::Video(_)
                | MessageContent::Animation(_)
                | MessageContent::Document(_)
        )
}

/// What the pointer and the keyboard have to do with one picture.
struct Over {
    focus: FocusHandle,
    pointer: bool,
}

/// `media` with its time on it, out of sight until wanted.
#[derive(IntoElement)]
pub(in crate::ui) struct HoverTime {
    /// Whose picture this is: message ids repeat from chat to chat.
    pub(in crate::ui) chat: ChatId,
    pub(in crate::ui) id: u64,
    pub(in crate::ui) media: AnyElement,
    pub(in crate::ui) footer: AnyElement,
    pub(in crate::ui) rebuild: Option<Rc<dyn Fn() -> Option<AnyElement>>>,
}

impl RenderOnce for HoverTime {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ElementId::Name(format!("media-time-over-{}-{}", self.chat.0, self.id).into());
        let over = window.use_keyed_state(key.clone(), cx, |_, cx| Over {
            focus: cx.focus_handle(),
            pointer: false,
        });
        let (focus, pointer) = {
            let now = over.read(cx);
            (now.focus.clone(), now.pointer)
        };
        let shown = pointer || focus.contains_focused(window, cx);
        let pill = match shown {
            true => media_footer_pill(self.footer, self.rebuild),
            // No copy above a playing video either.
            false => div()
                .absolute()
                .inset_0()
                .opacity(0.)
                .child(media_footer_pill(self.footer, None))
                .into_any_element(),
        };
        div()
            .id(key)
            .relative()
            .track_focus(&focus)
            .on_hover(move |hovered, _, cx| {
                let hovered = *hovered;
                over.update(cx, |over, cx| {
                    over.pointer = hovered;
                    cx.notify();
                });
            })
            .child(self.media)
            .child(pill)
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "hover_time_tests.rs"]
mod tests;
