//! The viewer over the whole of its window. tdesktop's is a window of its
//! own, so the window behind it loses activation and its animations pause
//! (`isGifPausedAtLeastFor`). Quill's is an overlay: once it has faded in,
//! what shows through its backdrop holds still (no ticks).

use super::VIEWER_SHOW_MS;
use crate::ui::app::QuillApp;
use gpui_kit::Context;
use quill::clock::Instant;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Opening {
    open_gen: u64,
    shown_at: Instant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::ui) struct ViewerCover {
    open: Option<Opening>,
}

impl ViewerCover {
    pub(in crate::ui) fn follow(self, open_gen: Option<u64>, now: Instant) -> Self {
        let open = open_gen.map(|open_gen| match self.open {
            Some(open) if open.open_gen == open_gen => open,
            _ => Opening {
                open_gen,
                shown_at: now + Duration::from_millis(VIEWER_SHOW_MS),
            },
        });
        Self { open }
    }

    /// Whether the viewer has faded in, so what is behind it holds still.
    pub(in crate::ui) fn holds_still_at(self, now: Instant) -> bool {
        self.open.is_some_and(|open| now >= open.shown_at)
    }
}

impl QuillApp {
    /// As a window renders, the main one or a chat window: note its
    /// viewer's opening, for the animations behind it.
    pub(in crate::ui) fn follow_viewer_cover(&self, cx: &mut Context<Self>) {
        let opening = self
            .viewer
            .state
            .is_open()
            .then_some(self.viewer.state.opened().get());
        let cover = &self.slices.window.viewer_cover;
        cover.set(cover.get().follow(opening, cx.background_executor().now()));
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "cover_tests.rs"]
mod tests;
