//! Where the reaction button and its column sit beside a bubble
//! (`updateExpandDirection`). Never on the bubble: what it holds, its time
//! and its ticks stay readable (docs/decisions/reaction-hover-button.md).
#![deny(clippy::indexing_slicing)]

use gpui_kit::{Bounds, Pixels, point, px, size};
use quill::corner_buttons;

/// `reactionCornerSize`, `reactionCornerImage`.
pub(super) const WIDTH: f32 = 36.;
pub(super) const HEIGHT: f32 = 32.;
/// Between the bubble and the button.
const BUBBLE_GAP: f32 = 4.;
/// Kept free at the edges of what a reader sees of the history.
const EDGE: f32 = 2.;
/// From one reaction of the column to the next (`reactionCornerSkip` -4).
pub(super) const STEP: f32 = 28.;
/// `reactionCornerAddedHeightMax`.
pub(super) const ADDED_MAX: f32 = 100.;
/// `reactionExpandedSkip`.
pub(super) const EXPANDED_SKIP: f32 = 2.;

/// Where the button's parts are, in window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geometry {
    /// The collapsed box.
    pub(super) base: Bounds<Pixels>,
    /// The column opens upwards.
    pub(super) up: bool,
    /// Its full added height, and what of it shows when open.
    pub(super) added: f32,
    pub(super) visible: f32,
}

impl Geometry {
    /// `updateExpandDirection`: `left` puts the button on the bubble's left
    /// side, its bottom level with the bubble's. `safe` is what a reader sees
    /// of the history less its scrollbar. `None` when the gutter on that side
    /// cannot hold the button with the corner buttons beyond it.
    pub(super) fn new(
        bubble: Bounds<Pixels>,
        safe: Bounds<Pixels>,
        left: bool,
        count: usize,
    ) -> Option<Self> {
        let x = if left {
            f32::from(bubble.left()) - BUBBLE_GAP - WIDTH
        } else {
            f32::from(bubble.right()) + BUBBLE_GAP
        };
        let beyond = corner_buttons::GAP + corner_buttons::SIZE;
        let (from, to) = if left {
            (x - beyond, x + WIDTH)
        } else {
            (x, x + WIDTH + beyond)
        };
        if from < f32::from(safe.left()) + EDGE || to > f32::from(safe.right()) - EDGE {
            return None;
        }
        let y = f32::from(bubble.bottom()) - HEIGHT;
        let base = Bounds::new(point(px(x), px(y)), size(px(WIDTH), px(HEIGHT)));
        let view = safe;
        let added = if count > 1 {
            (count - 1) as f32 * STEP + 2. * EXPANDED_SKIP
        } else {
            0.
        };
        let visible = added.min(ADDED_MAX);
        let up = f32::from(base.top()) - visible >= f32::from(view.top())
            || f32::from(base.bottom()) + visible > f32::from(view.bottom());
        Some(Self {
            base,
            up,
            added,
            visible,
        })
    }

    /// The box with `open` (0 to 1) of the column showing.
    pub(super) fn open_box(&self, open: f32) -> Bounds<Pixels> {
        let extra = px(self.visible * open);
        let mut bounds = self.base;
        if self.up {
            bounds.origin.y -= extra;
        }
        bounds.size.height += extra;
        bounds
    }

    pub(super) fn max_scroll(&self) -> f32 {
        self.added - self.visible
    }
}

#[cfg(test)]
mod tests {
    use super::{ADDED_MAX, BUBBLE_GAP, EDGE, Geometry, HEIGHT, STEP, WIDTH};
    use gpui_kit::{Bounds, Pixels, point, px, size};
    use quill::corner_buttons::{Area, Beside, GAP, SIZE, Side, place};

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn area(b: Bounds<Pixels>) -> Area {
        Area {
            left: b.left().into(),
            top: b.top().into(),
            right: b.right().into(),
            bottom: b.bottom().into(),
        }
    }

    #[test]
    fn the_button_stands_outside_the_lower_corner() {
        let view = bounds(0., 0., 800., 600.);
        let bubble = bounds(100., 200., 200., 50.);
        let base = |left| Geometry::new(bubble, view, left, 5).expect("room").base;
        assert_eq!(base(false), bounds(304., 218., WIDTH, HEIGHT));
        assert_eq!(base(true), bounds(60., 218., WIDTH, HEIGHT));
    }

    /// No clamping onto the bubble: a gutter too narrow for the button and
    /// the corner buttons beyond it has no button at all.
    #[test]
    fn a_gutter_too_narrow_has_no_button() {
        let view = bounds(0., 0., 800., 600.);
        let needs = BUBBLE_GAP + WIDTH + GAP + SIZE + EDGE;
        for (gutter, shown) in [(0., false), (needs - 1., false), (needs, true)] {
            let incoming = bounds(10., 200., 790. - gutter, 50.);
            assert_eq!(Geometry::new(incoming, view, false, 3).is_some(), shown);
            let outgoing = bounds(gutter, 200., 790. - gutter, 50.);
            assert_eq!(Geometry::new(outgoing, view, true, 3).is_some(), shown);
        }
    }

    #[test]
    fn the_column_opens_up_unless_only_down_has_room() {
        let view = bounds(0., 100., 800., 500.);
        let up =
            |y, count| Geometry::new(bounds(100., y, 200., 40.), view, false, count).expect("room");
        assert!(up(300., 8).up);
        assert!(!up(110., 8).up);
        assert_eq!(up(300., 8).visible, ADDED_MAX);
        assert_eq!(up(300., 8).max_scroll(), 7. * STEP + 4. - ADDED_MAX);
        assert_eq!(up(300., 1).visible, 0.);
    }

    /// Panes, bubbles and sides: the collapsed and open button never touch the
    /// bubble, stay in sight across, and share no point with a corner button.
    #[test]
    fn button_bubble_and_corner_buttons_never_overlap() {
        let (mut shown, mut hidden) = (0, 0);
        for pane in (260..=1600).step_by(20) {
            let pane = pane as f32;
            // The history less its scrollbar.
            let safe = bounds(0., 0., pane - 12., 600.);
            for share in [0.1_f32, 0.3, 0.5, 0.7, 0.8, 0.95, 1.] {
                let width = (pane - 24.) * share;
                for height in [20., 33., 52., 200., 900.] {
                    for top in [-700., -10., 0., 120., 400., 580.] {
                        for left in [false, true] {
                            let x = if left { pane - 12. - width } else { 12. };
                            let bubble = bounds(x, top, width, height);
                            if top + height <= 0. || top >= 600. {
                                continue;
                            }
                            for count in [1, 3, 12] {
                                let geometry = Geometry::new(bubble, safe, left, count);
                                let corner = geometry.map(|g| area(g.base));
                                let side = if left { Side::Left } else { Side::Right };
                                for buttons in 1..=4 {
                                    let placed = place(
                                        buttons,
                                        Beside {
                                            bubble: area(bubble),
                                            safe: area(safe),
                                            side,
                                            reaction: corner,
                                        },
                                    );
                                    let at = format!("{bubble:?} {left} {count} {buttons}");
                                    // With the button there is room for them.
                                    assert!(geometry.is_none() || placed.is_some(), "{at}");
                                    for open in [0., 0.5, 1.] {
                                        let Some(g) = geometry else { break };
                                        let box_ = area(g.open_box(open));
                                        assert!(!box_.overlaps(&area(bubble)), "{at}");
                                        assert!(
                                            box_.left >= 0. && box_.right <= pane - 12.,
                                            "{at}"
                                        );
                                        let gap = if left {
                                            f32::from(bubble.left()) - box_.right
                                        } else {
                                            box_.left - f32::from(bubble.right())
                                        };
                                        assert!(gap >= BUBBLE_GAP - 0.01, "{at}");
                                        assert!(
                                            placed.is_none_or(|p| !p.area.overlaps(&box_)),
                                            "{at}"
                                        );
                                    }
                                    if let Some(placed) = placed {
                                        assert!(!placed.area.overlaps(&area(bubble)), "{at}");
                                    }
                                }
                                match geometry {
                                    Some(_) => shown += 1,
                                    None => hidden += 1,
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(shown > 0 && hidden > 0, "{shown} {hidden}");
    }
}
