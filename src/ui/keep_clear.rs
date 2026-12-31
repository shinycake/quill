//! What the hovered message's reaction button may not cover: where the
//! history last painted its times, text lines, reaction chips, media badges
//! and corner buttons (docs/decisions/reaction-hover-button.md). Only what
//! is painted inside a history row is noted ([`rows`]).
#![deny(clippy::indexing_slicing)]

use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// What one window's history paint noted.
#[derive(Default)]
struct Noted {
    /// A history row is painting.
    in_row: bool,
    /// The frame last painted in, and its boxes.
    frame: u64,
    boxes: Vec<Bounds<Pixels>>,
}

thread_local! {
    static NOTED: RefCell<HashMap<WindowId, Noted>> = RefCell::new(HashMap::new());
}

/// `window`'s record; `None` on a conflict, which the next paint makes good.
fn noted<T>(window: &Window, with: impl FnOnce(&mut Noted) -> T) -> Option<T> {
    let id = window.window_handle().window_id();
    NOTED.with(|all| {
        let mut all = all.try_borrow_mut().ok()?;
        Some(with(all.entry(id).or_default()))
    })
}

/// Note `bounds` as something to keep clear of, when a history row paints.
pub(in crate::ui) fn note(bounds: Bounds<Pixels>, window: &Window) {
    if bounds.is_empty() {
        return;
    }
    noted(window, |noted| {
        if !noted.in_row {
            return;
        }
        noted.boxes.push(bounds);
    });
}

/// Note the lines of a message's `text` as drawn; `None` for other text. Large emoji on their own are
/// a picture, like a sticker.
pub(in crate::ui) fn note_text(
    text: Option<&str>,
    lines: impl FnOnce() -> Vec<Bounds<Pixels>>,
    window: &Window,
) {
    let Some(text) = text else {
        return;
    };
    let size = window.text_style().font_size.to_pixels(window.rem_size());
    let picture = f32::from(size) >= quill::bubble_layout::LARGE_EMOJI_SIZE as f32
        && quill::emoji_catalog::big_emoji_count(text).is_some();
    if !picture {
        for line in lines() {
            note(line, window);
        }
    }
}

/// The boxes of the window's last painted history that lie within `near`, in
/// reading order.
pub(in crate::ui) fn within(near: Bounds<Pixels>, window: WindowId) -> Vec<Bounds<Pixels>> {
    let mut found: Vec<Bounds<Pixels>> = NOTED.with(|all| {
        let Ok(all) = all.try_borrow() else {
            return Vec::new();
        };
        all.get(&window).map_or_else(Vec::new, |noted| {
            noted
                .boxes
                .iter()
                .filter(|b| b.intersects(&near))
                .copied()
                .collect()
        })
    });
    found.sort_by(|a, b| {
        let key = |b: &Bounds<Pixels>| [b.top(), b.left(), b.bottom(), b.right()].map(f32::from);
        key(a)
            .iter()
            .zip(key(b))
            .fold(std::cmp::Ordering::Equal, |order, (a, b)| {
                order.then_with(|| a.total_cmp(&b))
            })
    });
    found
}

pub(in crate::ui) fn window_closed(closed: WindowId) {
    NOTED.with(|all| {
        if let Ok(mut all) = all.try_borrow_mut() {
            all.remove(&closed);
        }
    });
}

/// An invisible child that notes its parent's box.
pub(in crate::ui) fn probe() -> impl IntoElement {
    canvas(|_, _, _| {}, |bounds, _, window, _| note(bounds, window))
        .absolute()
        .inset_0()
        .size_full()
}

#[derive(Clone, Copy)]
enum Role {
    /// A history row: what paints inside it is noted.
    Row,
    /// Its own box is noted.
    Box,
}

/// `child`, laid out as it is.
pub(in crate::ui) struct Marked {
    child: AnyElement,
    role: Role,
}

pub(in crate::ui) fn rows(child: impl IntoElement) -> Marked {
    Marked {
        child: child.into_any_element(),
        role: Role::Row,
    }
}

pub(in crate::ui) fn mark(child: impl IntoElement) -> Marked {
    Marked {
        child: child.into_any_element(),
        role: Role::Box,
    }
}

impl Element for Marked {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        match self.role {
            Role::Row => {
                // A new frame's first row drops the boxes of the last one,
                // whether or not anything is noted in this one.
                let frame = window.frame_number();
                let outer = noted(window, |noted| {
                    if noted.frame != frame {
                        noted.frame = frame;
                        noted.boxes.clear();
                    }
                    std::mem::replace(&mut noted.in_row, true)
                });
                self.child.paint(window, cx);
                noted(window, |noted| noted.in_row = outer.unwrap_or(false));
            }
            Role::Box => {
                note(bounds, window);
                self.child.paint(window, cx);
            }
        }
    }
}

#[cfg(test)]
#[path = "keep_clear_tests.rs"]
mod tests;
