//! Where the reaction button and its column sit on a bubble
//! (`reactionCornerCenter`, `updateExpandDirection`): on its outer lower
//! corner, moved only as far as it takes to cover nothing a reader needs
//! (docs/decisions/reaction-hover-button.md).
#![deny(clippy::indexing_slicing)]

use gpui_kit::{Bounds, Pixels, point, px, size};
use quill::corner_buttons;

/// `reactionCornerSize`, `reactionCornerImage`.
pub(super) const WIDTH: f32 = 36.;
pub(super) const HEIGHT: f32 = 32.;
/// `reactionCornerCenter`: out from the bubble's side, up from its bottom.
const CENTER: (f32, f32) = (7., -9.);
/// Half the button with its shadow: its center stays that far inside.
const MIN_SKIP: f32 = 22.;
/// Left between the button and what it moved off.
const CLEARANCE: f32 = 2.;
/// The farthest the button moves; with nothing clear that near it is hidden.
pub(super) const NEARBY: f32 = 40.;
/// The farthest the column steps aside as it opens, so that the pointer that
/// opened it stays on it.
const LEAN: i32 = 16;
/// Between the bubble and the room kept beside it for the button.
const LANE_GAP: f32 = 4.;
/// Kept free at the edges of what a reader sees of the history.
const EDGE: f32 = 2.;
/// From one reaction of the column to the next (`reactionCornerSkip` -4).
pub(super) const STEP: f32 = 28.;
/// `reactionCornerAddedHeightMax`.
pub(super) const ADDED_MAX: f32 = 100.;
/// `reactionExpandedSkip`.
pub(super) const EXPANDED_SKIP: f32 = 2.;

/// The room beside `bubble` that the corner buttons stand past, level with
/// its bottom: `left` is the side, `safe` what a reader sees of the history
/// less its scrollbar. `None` when the gutter cannot hold it with the corner
/// buttons beyond.
pub(super) fn lane(
    bubble: Bounds<Pixels>,
    safe: Bounds<Pixels>,
    left: bool,
) -> Option<Bounds<Pixels>> {
    let x = if left {
        f32::from(bubble.left()) - LANE_GAP - WIDTH
    } else {
        f32::from(bubble.right()) + LANE_GAP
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
    Some(Bounds::new(
        point(px(x), px(y)),
        size(px(WIDTH), px(HEIGHT)),
    ))
}

/// What the button is placed by.
#[derive(Clone, Copy)]
pub(super) struct Beside<'a> {
    pub(super) bubble: Bounds<Pixels>,
    /// What a reader sees of the history, less its scrollbar.
    pub(super) safe: Bounds<Pixels>,
    /// The button is on the bubble's left side.
    pub(super) left: bool,
    /// The round share button is there: no step outwards.
    pub(super) flush: bool,
    /// What the button may not cover, as drawn.
    pub(super) clear: &'a [Bounds<Pixels>],
}

/// Whether the round-ended `button` comes within `gap` of `other`. Its empty
/// corners cover nothing.
fn touches(button: Bounds<Pixels>, other: &Bounds<Pixels>, gap: f32) -> bool {
    let radius = button.size.width.min(button.size.height) / 2.;
    let core = button.dilate(-radius);
    let apart = |from: Pixels, to: Pixels, other_from: Pixels, other_to: Pixels| {
        f32::from((other_from - to).max(from - other_to)).max(0.)
    };
    let x = apart(core.left(), core.right(), other.left(), other.right());
    let y = apart(core.top(), core.bottom(), other.top(), other.bottom());
    x.hypot(y) < f32::from(radius) + gap
}

fn covers(button: Bounds<Pixels>, clear: &[Bounds<Pixels>], gap: f32) -> bool {
    clear.iter().any(|other| touches(button, other, gap))
}

/// The button's box: `old` when that covers nothing, else the nearest clear
/// one, outwards before inwards. `None` when nothing near is clear.
fn resting(beside: &Beside, old: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    let Beside {
        bubble,
        safe,
        left,
        clear,
        ..
    } = *beside;
    if !covers(old, clear, 0.) {
        return Some(old);
    }
    let outward = if left { -1. } else { 1. };
    // Never past the room the corner buttons stand beyond.
    let limit = lane(bubble, safe, left).map(|lane| match left {
        true => (lane.left(), safe.right()),
        false => (safe.left(), lane.right()),
    });
    let reach = NEARBY as i32;
    let allowed = |moved: Bounds<Pixels>, dy: i32| {
        let center = f32::from(moved.center().x);
        center >= f32::from(safe.left()) + MIN_SKIP
            && center <= f32::from(safe.right()) - MIN_SKIP
            && limit.is_none_or(|(from, to)| moved.left() >= from && moved.right() <= to)
            && (dy <= 0 || moved.bottom() <= safe.bottom().max(old.bottom()))
    };
    let mut best: Option<((i32, bool, i32), Bounds<Pixels>)> = None;
    for dx in -reach..=reach {
        for dy in -reach..=reach {
            let rank = (dx * dx + dy * dy, (dx as f32) * outward < 0., dy.abs());
            if rank.0 > reach * reach || best.is_some_and(|(found, _)| found <= rank) {
                continue;
            }
            let mut moved = old;
            moved.origin += point(px(dx as f32), px(dy as f32));
            if allowed(moved, dy) && !covers(moved, clear, CLEARANCE) {
                best = Some((rank, moved));
            }
        }
    }
    best.map(|(_, moved)| moved)
}

/// How far the column steps aside, outwards first, so that all of it (`open`)
/// covers nothing; 0 when it does already or no small step helps.
fn lean(beside: &Beside, open: Bounds<Pixels>) -> f32 {
    if !covers(open, beside.clear, 0.) {
        return 0.;
    }
    let outward = if beside.left { -1. } else { 1. };
    let lane = lane(beside.bubble, beside.safe, beside.left);
    let fits = |moved: Bounds<Pixels>| {
        moved.left() >= beside.safe.left()
            && moved.right() <= beside.safe.right()
            && lane.is_none_or(|lane| match beside.left {
                true => moved.left() >= lane.left(),
                false => moved.right() <= lane.right(),
            })
    };
    (1..=LEAN)
        .flat_map(|step| [step as f32 * outward, -(step as f32) * outward])
        .find(|&step| {
            let mut moved = open;
            moved.origin.x += px(step);
            fits(moved) && !covers(moved, beside.clear, CLEARANCE)
        })
        .unwrap_or(0.)
}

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
    /// How far the open column stands aside from the collapsed box.
    pub(super) lean: f32,
}

impl Geometry {
    /// `updateExpandDirection` and `reactionButtonParameters`. `None` when the
    /// button would cover something and nowhere near it is clear.
    pub(super) fn new(beside: Beside, count: usize) -> Option<Self> {
        let Beside {
            bubble,
            safe,
            left,
            flush,
            ..
        } = beside;
        let out = if flush { 0. } else { CENTER.0 };
        let x = if left {
            f32::from(bubble.left()) - out
        } else {
            f32::from(bubble.right()) + out
        };
        let x = x
            .min(f32::from(safe.right()) - MIN_SKIP)
            .max(f32::from(safe.left()) + MIN_SKIP);
        let y = f32::from(bubble.bottom()) + CENTER.1;
        let old = Bounds::new(
            point(px(x - WIDTH / 2.), px(y - HEIGHT / 2.)),
            size(px(WIDTH), px(HEIGHT)),
        );
        let base = resting(&beside, old)?;
        let added = if count > 1 {
            (count - 1) as f32 * STEP + 2. * EXPANDED_SKIP
        } else {
            0.
        };
        let visible = added.min(ADDED_MAX);
        let up = f32::from(base.top()) - visible >= f32::from(safe.top())
            || f32::from(base.bottom()) + visible > f32::from(safe.bottom());
        let mut geometry = Self {
            base,
            up,
            added,
            visible,
            lean: 0.,
        };
        if visible > 0. {
            geometry.lean = lean(&beside, geometry.open_box(1.));
        }
        Some(geometry)
    }

    /// The box with `open` (0 to 1) of the column showing.
    pub(super) fn open_box(&self, open: f32) -> Bounds<Pixels> {
        let extra = px(self.visible * open);
        let mut bounds = self.base;
        bounds.origin.x += px(self.lean * open);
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
#[path = "hover_reaction_geometry_tests.rs"]
mod tests;
