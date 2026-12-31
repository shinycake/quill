//! What the Restrict box does in a narrow window (under [`NARROW`] wide):
//! one column of permissions, durations that wrap, and a fade where the box
//! goes on below. A wider window draws as it always has.
#![deny(clippy::indexing_slicing)]

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// Below this width two columns and a row of five durations do not fit.
const NARROW: Pixels = px(480.);
/// How tall the fade over the cut-off content is.
const FADE: Pixels = px(32.);

/// `wide`, or `narrow` in a window too narrow for it.
#[derive(IntoElement)]
pub(super) struct ByWidth {
    pub(super) wide: AnyElement,
    pub(super) narrow: AnyElement,
}

impl RenderOnce for ByWidth {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        if window.viewport_size().width < NARROW {
            self.narrow
        } else {
            self.wide
        }
    }
}

/// Whether `scroll`'s area holds more below what it shows.
pub(in crate::ui) fn more_below(scroll: &ScrollHandle) -> bool {
    scroll.max_offset().y + scroll.offset().y > px(1.)
}

/// A fade over the bottom of `scroll`'s area while there is more below it.
/// Takes no room, and reads the area after it was laid out, so it shows from
/// the first frame: give it after the scrolling element.
pub(super) fn more_below_fade(scroll: ScrollHandle) -> impl IntoElement {
    let fade = canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            if !more_below(&scroll) {
                return;
            }
            let area = scroll.bounds();
            let over = cx.theme().background;
            window.paint_quad(fill(
                Bounds::new(
                    point(area.left(), area.bottom() - FADE),
                    size(area.size.width, FADE),
                ),
                linear_gradient(
                    180.,
                    linear_color_stop(over.opacity(0.), 0.),
                    linear_color_stop(over, 1.),
                ),
            ));
        },
    );
    div().absolute().size_0().child(fade.size_full())
}
