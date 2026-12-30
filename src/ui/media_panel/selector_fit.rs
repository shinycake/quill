//! Where the reaction selector opens: clear of the message being reacted to,
//! as near as that allows to where the person clicked.
//!
//! Telegram Desktop hangs its selector off the message menu at the click,
//! over the message. Quill opens a panel with a search field and every
//! reaction, so it keeps the message in sight instead.
#![deny(clippy::indexing_slicing)]

use gpui_kit::*;

/// The room kept to the window's edges.
const MARGIN: f32 = 8.;
/// The room kept to the message.
const GAP: f32 = 8.;
/// The lowest the panel is made to fit: its title, the search field and the
/// row of packs (about 115 px) around four rows of reactions. Lower than
/// this the grid is a strip to scroll through.
pub(in crate::ui) const MIN_HEIGHT: f32 = 300.;
/// Lower still, around two rows, and only where the panel would otherwise
/// cover the message.
const SQUEEZED_HEIGHT: f32 = 210.;

/// What the choice is made from, in window coordinates.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fit {
    pub window: Size<Pixels>,
    /// What a reader sees of the history.
    pub chat: Bounds<Pixels>,
    /// The message's box as painted; only what is inside `chat` counts.
    pub message: Bounds<Pixels>,
    /// The panel at its normal size.
    pub panel: Size<Pixels>,
    pub click: Point<Pixels>,
}

/// One place weighed against the others; the smallest wins, field by field.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Rank {
    /// Clear of the message: the normal size before a lower one, the chat's
    /// own area before the rest of the window, then nearest to the click.
    /// Below [`MIN_HEIGHT`] comes last.
    Free {
        squeezed: f32,
        lowered: bool,
        outside_chat: bool,
        distance: f32,
        shorter: f32,
    },
    /// No place is clear: the click stays in sight if it can, then as little
    /// of the message is covered as can be, by as tall a panel as that
    /// allows.
    Covering {
        squeezed: bool,
        hides_click: bool,
        covered: f32,
        shorter: f32,
        distance: f32,
    },
}

/// The panel's box, or `None` when none of the message is on screen.
pub(super) fn place(fit: Fit) -> Option<Bounds<Pixels>> {
    let message = fit.message.intersect(&fit.chat);
    if message.size.width <= px(0.) || message.size.height <= px(0.) {
        return None;
    }
    let (margin, gap) = (px(MARGIN), px(GAP));
    let room = size(
        (fit.window.width - margin * 2.).max(px(0.)),
        (fit.window.height - margin * 2.).max(px(0.)),
    );
    let width = fit.panel.width.min(room.width);
    let full = fit.panel.height.min(room.height);
    let lowest = px(MIN_HEIGHT).min(full);
    let squeezed = px(SQUEEZED_HEIGHT).min(full);
    let kept_clear = message.dilate(gap);

    // Every best place has each side against the window, the chat's edge,
    // the message or the click, or is centred on the click.
    let heights = [
        full,
        lowest,
        (message.top() - gap - margin).clamp(lowest, full),
        (fit.window.height - margin - message.bottom() - gap).clamp(lowest, full),
        (message.top() - gap - fit.chat.top()).clamp(lowest, full),
        (fit.chat.bottom() - message.bottom() - gap).clamp(lowest, full),
        (message.top() - gap - margin).clamp(squeezed, full),
        (fit.window.height - margin - message.bottom() - gap).clamp(squeezed, full),
    ];
    let lefts = [
        fit.click.x - width / 2.,
        message.left() - gap - width,
        message.right() + gap,
        fit.chat.left(),
        fit.chat.right() - width,
        margin,
        fit.window.width - margin - width,
        fit.click.x + gap,
        fit.click.x - gap - width,
    ];
    let mut best: Option<(Rank, Bounds<Pixels>)> = None;
    for height in heights {
        let tops = [
            fit.click.y - height / 2.,
            message.top() - gap - height,
            message.bottom() + gap,
            fit.chat.top(),
            fit.chat.bottom() - height,
            margin,
            fit.window.height - margin - height,
            fit.click.y + gap,
            fit.click.y - gap - height,
        ];
        for left in lefts {
            let left = left.min(fit.window.width - margin - width).max(margin);
            for top in tops {
                let top = top.min(fit.window.height - margin - height).max(margin);
                let at = Bounds::new(point(left, top), size(width, height));
                let rank = rank(&fit, kept_clear, message, at, full);
                if best.is_none_or(|(so_far, _)| rank < so_far) {
                    best = Some((rank, at));
                }
            }
        }
    }
    best.map(|(_, at)| at)
}

/// Whether two boxes share some area (touching edges do not).
pub(super) fn overlaps(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
}

fn rank(
    fit: &Fit,
    kept_clear: Bounds<Pixels>,
    message: Bounds<Pixels>,
    at: Bounds<Pixels>,
    full: Pixels,
) -> Rank {
    let along = |point: Pixels, from: Pixels, to: Pixels| {
        f32::from((from - point).max(point - to).max(px(0.)))
    };
    let distance =
        along(fit.click.x, at.left(), at.right()).hypot(along(fit.click.y, at.top(), at.bottom()));
    let shorter = f32::from(full - at.size.height);
    if !overlaps(at, kept_clear) {
        let inside = at.left() >= fit.chat.left()
            && at.right() <= fit.chat.right()
            && at.top() >= fit.chat.top()
            && at.bottom() <= fit.chat.bottom();
        return Rank::Free {
            squeezed: f32::from(px(MIN_HEIGHT).min(full) - at.size.height).max(0.),
            lowered: at.size.height < full,
            outside_chat: !inside,
            distance,
            shorter,
        };
    }
    let shared = at.intersect(&message);
    let covered = if overlaps(at, message) {
        f32::from(shared.size.width) * f32::from(shared.size.height)
    } else {
        0.
    };
    Rank::Covering {
        squeezed: at.size.height < px(MIN_HEIGHT).min(full),
        hides_click: distance < GAP,
        covered,
        shorter,
        distance,
    }
}

#[cfg(test)]
#[path = "selector_fit_tests.rs"]
mod tests;
