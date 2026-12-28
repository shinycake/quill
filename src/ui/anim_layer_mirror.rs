//! Copies of what a row paints over content the layer draws.
#![deny(clippy::indexing_slicing)]

use super::{Content, Layer, Layered};
use gpui_kit::*;
use std::rc::Rc;

/// What the row does with its own while the layer draws the copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum RowCopy {
    /// Does not paint it: a translucent pill would darken twice.
    Left,
    /// Paints it all the same: it takes clicks, the wheel and the focus,
    /// which only something painted does. What it holds itself was registered
    /// from `holds` on, and is not something it stands over.
    Kept { holds: usize },
}

impl RowCopy {
    pub(super) fn holds_from(&mut self, first: usize) {
        if let Self::Kept { holds } = self {
            *holds = first;
        }
    }

    /// Whether the mirror stands over the item registered as number `at`.
    pub(super) fn is_over(self, at: usize) -> bool {
        match self {
            Self::Left => true,
            Self::Kept { holds } => at < holds,
        }
    }
}

impl Layer {
    /// How many items the slice registered so far.
    pub(super) fn registered(&self) -> usize {
        self.read(|frame| frame.items().len()).unwrap_or_default()
    }
}

/// `child`, which the slice paints over layered content: the layer redraws
/// a copy (`build`) above whatever it draws under it.
pub(in crate::ui) fn mirror(
    child: impl IntoElement,
    build: impl Fn() -> AnyElement + 'static,
) -> Layered {
    mirrored(child, build, RowCopy::Left)
}

/// [`mirror`] for something that is used, not only looked at. `child` may
/// hold layered content itself, which the layer draws above the copy.
pub(in crate::ui) fn mirror_above(
    child: impl IntoElement,
    build: impl Fn() -> AnyElement + 'static,
) -> Layered {
    mirrored(child, build, RowCopy::Kept { holds: 0 })
}

fn mirrored(
    child: impl IntoElement,
    build: impl Fn() -> AnyElement + 'static,
    row: RowCopy,
) -> Layered {
    Layered::new(
        Content::Mirror {
            build: Rc::new(move |_| Some(build())),
            row,
        },
        Some(child.into_any_element()),
    )
}
