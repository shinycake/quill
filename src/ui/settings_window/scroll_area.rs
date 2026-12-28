//! The scroll areas of the settings window and of the privacy screens over it, each with the kit's scrollbar over
//! its right edge, as the page list has. The bar lies on top of the area,
//! so the content keeps its place and width when it shows.
#![deny(clippy::indexing_slicing)]

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;

/// `area`, which scrolls vertically and is tracked by `scroll`, inside
/// `frame` with its scrollbar. `frame` takes the area's place in the layout.
pub(super) fn with_scrollbar(
    frame: Stateful<Div>,
    area: Stateful<Div>,
    scroll: &ScrollHandle,
) -> Stateful<Div> {
    frame
        .relative()
        .child(area.track_scroll(scroll))
        .vertical_scrollbar(scroll)
}

/// [`with_scrollbar`] for an area nothing else scrolls: it keeps its place
/// for as long as it is drawn.
#[derive(IntoElement)]
pub(in crate::ui) struct Scrolled {
    pub(in crate::ui) id: &'static str,
    pub(in crate::ui) frame: Div,
    pub(in crate::ui) area: Stateful<Div>,
}

impl RenderOnce for Scrolled {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window
            .use_keyed_state(self.id, cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        with_scrollbar(self.frame.id(self.id), self.area, &scroll)
    }
}
