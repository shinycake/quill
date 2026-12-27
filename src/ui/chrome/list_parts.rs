//! Parts of the chat list in each layout: the search field's shape (the
//! chat list's, the in-chat search's and Settings') and
//! the folder tabs' indicator (docs/decisions/floating-layout.md).

use gpui_kit::Styled;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::theme::Theme;
use quill::layout_style::Look;
use quill::style::Shape;

/// The search field: Classic's field, or a pill.
pub(in crate::ui) fn search_field<E: Styled>(this: E, shape: &Shape) -> E {
    match shape.at.look {
        Look::Lines => this,
        Look::Cards => this.rounded_full(),
    }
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
