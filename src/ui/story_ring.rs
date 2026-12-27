//! Story ring around a chat-list avatar (tdesktop
//! `Dialogs::Row::PaintCornerBadgeFrame`, `dialogs/dialogs_row.cpp:520-580`).
//! Geometry lives in `quill::story_ring`; this paints it.
#![deny(clippy::indexing_slicing)]

use super::chat_theme::accent_strong;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::story_ring::{READ_WIDTH, RingArc, StoryRing, UNREAD_WIDTH, arcs};
use quill::story_upload_ring::{RingFrame, RingInk};

/// Unread arcs: the accent, lighter towards the top right
/// (`Ui::UnreadStoryOutlineGradient` runs top-right to bottom-left).
fn unread_fill() -> Background {
    let base: Hsla = accent_strong().into();
    let light = hsla(
        (base.h + 0.07).fract(),
        base.s,
        (base.l + 0.14).min(0.85),
        base.a,
    );
    linear_gradient(
        225.,
        linear_color_stop(light, 0.),
        linear_color_stop(base, 1.),
    )
}

/// Read arcs: `dialogsUnreadBgMuted`, the muted grey of read badges.
fn read_fill(muted: Hsla) -> Background {
    muted.opacity(0.55).into()
}

/// The fill of a story's arc. `on_fill` is the one colour marks take on a
/// solid row, where the accent cannot be seen; read arcs stay fainter there
/// too, and thinner.
fn arc_fill(unread: bool, muted: Hsla, on_fill: Option<Hsla>) -> Background {
    match (unread, on_fill) {
        (true, Some(color)) => color.into(),
        (true, None) => unread_fill(),
        (false, _) => read_fill(muted),
    }
}

fn arc_points(center: Point<Pixels>, radius: f32, arc: &RingArc) -> Vec<Point<Pixels>> {
    let steps = ((arc.sweep / 4.).ceil() as usize).max(2);
    (0..=steps)
        .map(|step| {
            // Counter-clockwise from 3 o'clock; screen y points down.
            let angle = (arc.start + arc.sweep * step as f32 / steps as f32).to_radians();
            point(
                center.x + px(radius * angle.cos()),
                center.y - px(radius * angle.sin()),
            )
        })
        .collect()
}

const PAD: f32 = 2.;
const CUTOUT_PAD: f32 = 1.5;

/// `inner(size)` builds the avatar at the shrunken size; the ring is
/// painted over a `size` box so rows keep their layout. `muted` is the
/// read-arc colour (theme muted foreground); `on_fill` the colour of marks
/// on a solid row.
pub(super) fn with_story_ring(
    inner: impl FnOnce(f32) -> AnyElement,
    ring: StoryRing,
    size: f32,
    muted: Hsla,
    on_fill: Option<Hsla>,
) -> AnyElement {
    let (unread, read) = (UNREAD_WIDTH, READ_WIDTH);
    with_story_ring_sized(inner, ring, size, unread, read, None, muted, on_fill)
}

/// Like [`with_story_ring`], with explicit arc stroke widths and an optional
/// circular background cutout behind overlapping mini story thumbs.
#[allow(clippy::too_many_arguments)]
pub(super) fn with_story_ring_sized(
    inner: impl FnOnce(f32) -> AnyElement,
    ring: StoryRing,
    size: f32,
    unread_width: f32,
    read_width: f32,
    cutout_bg: Option<Hsla>,
    muted: Hsla,
    on_fill: Option<Hsla>,
) -> AnyElement {
    let avatar = StoryRing::avatar_size_with(size, unread_width);
    let segments = arcs(ring);
    let pad = (unread_width / 2.0).ceil() + 1.0;
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .when_some(cutout_bg, |this, bg| {
            this.child(
                div()
                    .absolute()
                    .top(px(-CUTOUT_PAD))
                    .left(px(-CUTOUT_PAD))
                    .size(px(size + 2. * CUTOUT_PAD))
                    .rounded_full()
                    .bg(bg),
            )
        })
        .child(inner(avatar))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    // The stroke is centred on the photo's edge, like
                    // `outline = QRectF(0, 0, photoSize, photoSize)`.
                    let radius = size / 2.;
                    for arc in &segments {
                        let width = if arc.unread { unread_width } else { read_width };
                        if width <= 0. {
                            continue;
                        }
                        let mut path = PathBuilder::stroke(px(width));
                        path.add_polygon(&arc_points(center, radius, arc), arc.sweep >= 360.);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, arc_fill(arc.unread, muted, on_fill));
                        }
                    }
                },
            )
            // The stroke straddles the photo's edge, so the canvas has a
            // little room on every side.
            .absolute()
            .top(px(-pad))
            .left(px(-pad))
            .size(px(size + 2. * pad)),
        )
        .into_any_element()
}

/// [`with_story_ring`] for a post on its way: the upload arc (or the red
/// ring of a failed post, in `attention`) instead of the story segments.
pub(super) fn with_upload_ring(
    inner: impl FnOnce(f32) -> AnyElement,
    frame: RingFrame,
    size: f32,
    attention: Hsla,
) -> AnyElement {
    let avatar = StoryRing::avatar_size(size);
    let arc = RingArc {
        start: frame.start,
        sweep: frame.sweep.clamp(0., 360.),
        unread: true,
    };
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .child(inner(avatar))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let mut path = PathBuilder::stroke(px(UNREAD_WIDTH));
                    path.add_polygon(
                        &arc_points(bounds.center(), size / 2., &arc),
                        arc.sweep >= 360.,
                    );
                    let Ok(path) = path.build() else {
                        return;
                    };
                    let fill = if frame.ink == RingInk::Attention {
                        attention.opacity(frame.opacity).into()
                    } else {
                        unread_fill().opacity(frame.opacity)
                    };
                    window.paint_path(path, fill);
                },
            )
            .absolute()
            .top(px(-PAD))
            .left(px(-PAD))
            .size(px(size + 2. * PAD)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{arc_fill, unread_fill};
    use gpui_kit::{Hsla, white};

    /// On a solid row unread arcs take the row's text colour, and read ones
    /// are still another colour.
    #[test]
    fn rings_on_a_solid_row_are_not_the_accent() {
        let text: Hsla = white();
        let muted = text.opacity(0.9);
        let unread = arc_fill(true, muted, Some(text));
        assert_eq!(unread.as_solid(), Some(text));
        let read = arc_fill(false, muted, Some(text));
        assert!(read.as_solid().is_some_and(|read| read.a < 0.6));
        assert_eq!(arc_fill(true, muted, None), unread_fill());
    }
}
