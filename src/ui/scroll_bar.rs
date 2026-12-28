//! The kit's scrollbar on anything that scrolls up and down, in one call.
//!
//! The bar goes in a box of no size, inside the element that scrolls or
//! beside a virtual list: it draws itself over the scroll viewport's right
//! edge wherever that box is, so nothing changes size or place, the content
//! gains no scroll room, and ids, padding and fills stay the element's own.
//! It shows and hides as the system says, and not at all when the content
//! fits.
#![deny(clippy::indexing_slicing)]

use gpui_kit::base::{VirtualList, VirtualListScrollHandle};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle};
use gpui_kit::*;
use std::panic::Location;
use std::sync::Arc;

/// The key of what a call site keeps: the place in the source, and under
/// it the area's own id where it has one, so two areas made by one line (or
/// one area under a new id) never share a scroll place.
fn key(at: &'static Location<'static>, area: Option<ElementId>) -> ElementId {
    let at = ElementId::CodeLocation(*at);
    match area {
        Some(area) => ElementId::NamedChild(Arc::new(area), at.to_string().into()),
        None => at,
    }
}

fn boxed<H: ScrollbarHandle + Clone>(scroll: &H, id: ElementId) -> Div {
    // Left at its static position, inside the area's padding: pinned to a
    // corner of the area it would count as room to scroll over the padding.
    div().absolute().size_0().child(
        Scrollbar::vertical(scroll)
            // A row's button at the edge stays a button.
            .thumb_press_only(true)
            .id(id),
    )
}

/// The bar of a virtual list: a child to put beside the list, after it.
#[track_caller]
pub(in crate::ui) fn scroll_bar<H: ScrollbarHandle + Clone>(scroll: &H) -> Div {
    boxed(scroll, key(Location::caller(), None))
}

pub(in crate::ui) trait ScrollBarred:
    StatefulInteractiveElement + ParentElement + Styled + IntoElement + Sized + 'static
{
    /// The bar for an element nothing else scrolls. Its place is kept for
    /// as long as it is drawn, as without a bar. Children added after this
    /// still go under the bar.
    #[track_caller]
    fn with_scrollbar(self) -> Barred<Self> {
        Barred {
            area: self,
            scroll: None,
            at: Location::caller(),
        }
    }

    /// [`Self::scrollbar_for`] where the caller only sometimes has the
    /// element tracked.
    #[track_caller]
    fn scrollbar_maybe(self, scroll: Option<&ScrollHandle>) -> Barred<Self> {
        match scroll {
            Some(scroll) => self.scrollbar_for(scroll),
            None => self.with_scrollbar(),
        }
    }

    /// The bar for `scroll`, which tracks this element.
    #[track_caller]
    fn scrollbar_for(self, scroll: &ScrollHandle) -> Barred<Self> {
        Barred {
            area: self.track_scroll(scroll),
            scroll: Some(scroll.clone()),
            at: Location::caller(),
        }
    }
}

impl<E> ScrollBarred for E where
    E: StatefulInteractiveElement + ParentElement + Styled + IntoElement + Sized + 'static
{
}

/// See [`ScrollBarred`]. Still its element to build on: the bar is added as
/// it is drawn, after every child.
#[derive(IntoElement)]
pub(in crate::ui) struct Barred<E: ScrollBarred> {
    area: E,
    scroll: Option<ScrollHandle>,
    at: &'static Location<'static>,
}

impl<E: ScrollBarred> Styled for Barred<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.area.style()
    }
}

impl<E: ScrollBarred> ParentElement for Barred<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.area.extend(elements);
    }
}

impl<E: ScrollBarred> InteractiveElement for Barred<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.area.interactivity()
    }
}

impl<E: ScrollBarred> StatefulInteractiveElement for Barred<E> {}

impl<E: ScrollBarred> RenderOnce for Barred<E> {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = key(self.at, self.area.interactivity().element_id.clone());
        let (area, scroll) = match self.scroll {
            Some(scroll) => (self.area, scroll),
            None => {
                let scroll = window
                    .use_keyed_state(key.clone(), cx, |_, _| ScrollHandle::new())
                    .read(cx)
                    .clone();
                (self.area.track_scroll(&scroll), scroll)
            }
        };
        let bar = boxed(&scroll, key);
        area.child(bar)
    }
}

/// A virtual list nothing else scrolls, with its bar. Its place is kept for
/// as long as it is drawn.
#[derive(IntoElement)]
pub(in crate::ui) struct BarredList {
    pub(in crate::ui) id: &'static str,
    pub(in crate::ui) list: VirtualList,
}

impl RenderOnce for BarredList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window
            .use_keyed_state(self.id, cx, |_, _| VirtualListScrollHandle::new())
            .read(cx)
            .clone();
        div()
            .size_full()
            .child(self.list.track_scroll(&scroll))
            .child(scroll_bar(&scroll))
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "scroll_bar_tests.rs"]
pub(in crate::ui) mod tests;
