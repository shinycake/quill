//! Dragging the reaction selector out of the way of the message it covers:
//! a press on its header holds it, the pointer carries it, and it stays
//! where the button let go until it closes. Only the selector for a message
//! moves.
//!
//! The press is the handle's; the moves and the release are heard by the
//! window, wherever the pointer is. A move redraws the window's own view
//! and no slice, so the chats behind replay their last frame. GPUI's
//! `on_drag` is not used: with one active, a change in what the pointer is
//! over redraws everything.
#![deny(clippy::indexing_slicing)]

use super::mode::PanelMode;
use crate::ui::app::QuillApp;
use gpui_kit::component::StyledExt as _;
use gpui_kit::*;
use quill::lang::{keys, tr};

/// The room kept between the panel and the window's edges, as
/// `DismissLayer` keeps for a popup.
const MARGIN: f32 = 8.;

/// Where the reaction selector stands. Each selector starts [`Self::Usual`]:
/// the place is part of its mode, so it goes when the panel closes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::ui) enum SelectorPlace {
    /// Where the message menu was.
    #[default]
    Usual,
    /// The header is pressed. `grab` is the pointer's offset from the
    /// panel's corner; `at` is that corner once the panel has moved.
    Held {
        grab: Point<Pixels>,
        at: Option<Point<Pixels>>,
    },
    /// Left here by a drag.
    Moved(Point<Pixels>),
}

impl SelectorPlace {
    /// The panel's corner, `None` while it is in its usual place.
    pub(in crate::ui) fn at(self) -> Option<Point<Pixels>> {
        match self {
            Self::Usual => None,
            Self::Held { at, .. } => at,
            Self::Moved(at) => Some(at),
        }
    }

    /// The header pressed at `pointer`, the panel drawn at `drawn`.
    fn press(self, pointer: Point<Pixels>, drawn: Point<Pixels>) -> Self {
        Self::Held {
            grab: pointer - drawn,
            at: self.at(),
        }
    }

    /// The pointer at `pointer` with the button down: a held panel, `size`
    /// big and drawn at `drawn`, follows it inside `viewport`.
    fn drag(
        self,
        pointer: Point<Pixels>,
        drawn: Point<Pixels>,
        size: Size<Pixels>,
        viewport: Size<Pixels>,
    ) -> Self {
        let Self::Held { grab, at } = self else {
            return self;
        };
        let to = keep_inside(pointer - grab, size, viewport);
        // A press that has moved nothing yet leaves the usual place.
        let at = (at.is_some() || to != drawn).then_some(to);
        Self::Held { grab, at }
    }

    /// The button let go.
    fn release(self) -> Self {
        match self {
            Self::Held { at: Some(at), .. } => Self::Moved(at),
            Self::Held { at: None, .. } => Self::Usual,
            place => place,
        }
    }
}

/// `corner` moved so that a panel `size` big stays in `viewport`. In a
/// window too small for it the top and left edges win, as the header is at
/// the top.
fn keep_inside(corner: Point<Pixels>, size: Size<Pixels>, viewport: Size<Pixels>) -> Point<Pixels> {
    let margin = px(MARGIN);
    let axis = |at: Pixels, size: Pixels, room: Pixels| at.min(room - size - margin).max(margin);
    point(
        axis(corner.x, size.width, viewport.width),
        axis(corner.y, size.height, viewport.height),
    )
}

impl QuillApp {
    /// The selector's header for a message: the title and the room beside it
    /// drag the panel, the close button stays a button.
    pub(super) fn selector_drag_header(
        &self,
        close: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .child(
                div()
                    .id("reaction-selector-handle")
                    .debug_selector(|| "reaction-selector-handle".into())
                    .flex_1()
                    .self_stretch()
                    .flex()
                    .items_center()
                    .pl_2()
                    .pt_2()
                    .child(
                        div()
                            .px_1()
                            .text_sm()
                            .font_semibold()
                            .child(tr(keys::Q_MEDIA_REACTIONS)),
                    )
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_selector)),
            )
            .child(div().pr_2().pt_2().child(close))
    }

    /// The selector's panel, measured where it is drawn and hearing the
    /// pointer while the selector for a message is open. Anything else the
    /// selector layer hosts is returned as it is.
    pub(in crate::ui) fn movable_selector(
        &self,
        panel: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.pickers.media_panel.reaction().is_none() {
            return panel;
        }
        let app = cx.weak_entity();
        let drawn = self.pickers.media_panel.selector_drawn.clone();
        let watch = canvas(
            move |bounds, _, _| drawn.set(bounds),
            move |_, _, window, _| {
                let moving = app.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = moving.update(cx, |app, cx| {
                            app.drag_selector(event, window.viewport_size(), cx)
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = app.update(cx, |app, _| app.release_selector());
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .relative()
            .child(panel)
            .child(watch)
            .into_any_element()
    }

    fn press_selector(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The search field keeps the keyboard.
        window.prevent_default();
        cx.stop_propagation();
        let drawn = self.pickers.media_panel.selector_drawn.get();
        let place = self.pickers.media_panel.selector_place();
        self.set_selector_place(place.press(event.position, drawn.origin));
    }

    fn drag_selector(
        &mut self,
        event: &MouseMoveEvent,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let place = self.pickers.media_panel.selector_place();
        if !matches!(place, SelectorPlace::Held { .. }) {
            return;
        }
        // The release went elsewhere (another window took the pointer).
        if event.pressed_button != Some(MouseButton::Left) {
            self.release_selector();
            return;
        }
        let drawn = self.pickers.media_panel.selector_drawn.get();
        let next = place.drag(event.position, drawn.origin, drawn.size, viewport);
        if next != place {
            self.set_selector_place(next);
            self.redraw_window_alone(cx);
        }
    }

    /// Nothing to redraw: the panel stands where the last move drew it.
    fn release_selector(&mut self) {
        let place = self.pickers.media_panel.selector_place();
        if place.release() != place {
            self.set_selector_place(place.release());
        }
    }

    fn set_selector_place(&mut self, place: SelectorPlace) {
        if let Some(target) = self.pickers.media_panel.reaction() {
            self.set_media_panel_mode(PanelMode::Reaction(target, place));
        }
    }

    /// Draw the window in place again while its slices replay. A plain
    /// notify of the app would draw every one of them.
    fn redraw_window_alone(&self, cx: &mut Context<Self>) {
        match self.windows.view_in_place().or(self.slices.app_only_id()) {
            Some(view) => {
                let app: &mut App = cx;
                app.notify(view);
            }
            None => cx.notify(),
        }
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "selector_drag_tests.rs"]
mod tests;
