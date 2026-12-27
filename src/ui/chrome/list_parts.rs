//! Parts of the chat list in each layout: the search field's shape (the
//! chat list's, the in-chat search's and Settings') and
//! the folder tabs' indicator (docs/decisions/floating-layout.md).

use crate::ui::chat_theme::high_contrast;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::theme::Theme;
use gpui_kit::{Hsla, Pixels, Styled, px};
use quill::layout_style::Look;
use quill::style::{Corner, FieldFill, Shape};

/// A corner of a style in this theme; `Auto` is the theme's own.
pub(in crate::ui) fn corner(corner: Corner, theme: &Theme) -> Pixels {
    match corner {
        Corner::Auto => theme.radius,
        // GPUI holds a corner to half the height.
        Corner::Round => px(9999.),
        Corner::Pixels(corner) => px(corner),
    }
}

/// A search field with the style's corners and fill. The kit draws the line
/// of a focused field over both.
pub(in crate::ui) fn search_field<E: Styled>(this: E, shape: &Shape, theme: &Theme) -> E {
    let this = this.rounded(corner(shape.search_corner, theme));
    match shape.search_fill {
        FieldFill::Outlined => this,
        // Neutral on whatever is under it, a card's glass included.
        FieldFill::Filled if high_contrast() => this.bg(filled_field(theme)),
        FieldFill::Filled => this
            .bg(filled_field(theme))
            .border_color(filled_field(theme).opacity(0.)),
    }
}

fn filled_field(theme: &Theme) -> Hsla {
    theme.foreground.opacity(0.06)
}

/// The folder tabs' indicator: Classic's underline, or a pill that slides
/// between tabs (the kit's Pill variant), glass when glass effects are on.
pub(in crate::ui) fn folder_tabs(bar: TabBar, shape: &Shape) -> TabBar {
    match folder_tabs_pill(shape) {
        false => bar.underline(),
        true => bar.pill().glass_selection(),
    }
}

/// The Chats / Contacts / Calls bar (a segmented `TabBar`): Classic's
/// rounded rectangle, or a capsule like Floating's search field and folder
/// pills. The kit keeps its selected pill concentric with either.
pub(in crate::ui) fn segmented_tabs(bar: TabBar, shape: &Shape, theme: &Theme) -> TabBar {
    match shape.at.look {
        Look::Lines => bar,
        Look::Cards => bar.bar_radius(theme.radius_full()),
    }
}

/// Whether the folder tabs' selection is a pill.
pub(in crate::ui) fn folder_tabs_pill(shape: &Shape) -> bool {
    match shape.at.look {
        Look::Lines => false,
        Look::Cards => true,
    }
}
