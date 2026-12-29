//! What a style file says about code that is the same in every bubble: the
//! monospace font, the line at a block's left and the line over it. Drawing
//! and measuring both read it, so they agree.
#![deny(clippy::indexing_slicing)]

use super::MONO_FONT;
use gpui_kit::{App, SharedString};
use quill::style::{CodeHeader, Shape, Shown};
use std::cell::Cell;

/// The width of the line at a block's left.
pub(super) const LINE_WIDTH: f32 = 3.;

#[derive(Clone, Default)]
struct CodeLook {
    /// `None` is [`MONO_FONT`].
    font: Option<SharedString>,
    line: bool,
    header: bool,
}

thread_local! {
    static LOOK: Cell<Option<CodeLook>> = const { Cell::new(None) };
}

fn look() -> CodeLook {
    LOOK.with(|look| {
        let now = look.take().unwrap_or_default();
        look.set(Some(now.clone()));
        now
    })
}

/// Draw code as `shape` says from now on. A font that is not installed is the
/// usual one.
pub(in crate::ui) fn apply(shape: &Shape, cx: &App) {
    let name: &str = &shape.message_code_font.0;
    let font = (!name.is_empty() && crate::ui::appearance_power::has_font(name, cx))
        .then(|| SharedString::from(name.to_string()));
    let next = CodeLook {
        font,
        line: shape.message_code_block_line == Shown::Shown,
        header: shape.message_code_block_header == CodeHeader::Always,
    };
    LOOK.with(|look| look.set(Some(next)));
}

/// The font code is set in.
pub(in crate::ui) fn font() -> SharedString {
    look().font.unwrap_or_else(|| SharedString::from(MONO_FONT))
}

/// What the line at a block's left takes of its width.
pub(in crate::ui) fn line_width() -> f32 {
    match look().line {
        true => LINE_WIDTH,
        false => 0.,
    }
}

/// Whether every block has a line over it, with "Copy" where no language is.
pub(in crate::ui) fn header_always() -> bool {
    look().header
}
