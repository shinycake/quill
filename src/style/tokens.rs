//! The one table of values a style decides. Adding a value is one entry
//! here and the place that draws it.
//!
//! Sizes are pixels at the kit's fixed 16px rem; the interface scale zooms
//! whole windows after them.

use super::resolve::Table;
use super::value::{Kind, choices, device_pixels, limits};
use crate::layout_style::LayoutStyle;

choices! {
    /// The kit component size (`gpui_kit::Size`) of buttons, tabs and fields.
    /// Core has no kit types; the UI maps it.
    pub enum ControlSize {
        Medium = "medium",
        Small = "small",
    }
}

/// Declare a table of tokens: the struct drawing code reads, and beside
/// each field all a style file needs to know about it.
///
/// An entry is its help, the field and its type, the name in a file, the
/// kind with its limits, the Quill version that first had it, and
/// `standard | compact` for Classic and for Floating. Classic's are also
/// what a Floating window draws while it is too narrow for cards. Then,
/// where wanted, `only` for a value one base alone draws, `sum` for values
/// that are added up to one length, and `was` for names it had before.
macro_rules! tokens {
    (
        $(#[$meta:meta])*
        pub struct $Table:ident;
        removed $removed:expr;
        settle $settle:expr;
        $(
            $(#[doc = $help:literal])+
            $field:ident: $ty:ty = $name:literal, $kind:expr, since $since:expr,
                classic $c:expr, $cc:expr; floating $f:expr, $fc:expr;
                $(only $only:expr;)? $(sum $sum:literal;)? $(was $was:expr;)?
        )+
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $Table {
            /// The situation these values were finished for.
            pub at: $crate::style::Situation,
            /// Set when the values that differ from the base's are whole
            /// device pixels of a window drawn at this scale.
            pub scale: Option<f32>,
            $( $(#[doc = $help])+ pub $field: $ty, )+
        }

        impl $crate::style::resolve::Table for $Table {
            const TOKENS: &'static [$crate::style::resolve::Token<Self>] = &[$(
                $crate::style::resolve::Token {
                    name: $name,
                    old_names: { let _names: &'static [&'static str] = &[]; $(let _names: &'static [&'static str] = $was;)? _names },
                    kind: $kind,
                    help: &[$($help,)+],
                    since: $since,
                    only: { let _only: Option<$crate::layout_style::LayoutStyle> = None; $(let _only = Some($only);)? _only },
                    sum: { let _sum: Option<&'static str> = None; $(let _sum = Some($sum);)? _sum },
                    read: |shape| $crate::style::value::Field::value(&shape.$field),
                    write: |shape, value| {
                        if let Some(value) = $crate::style::value::Field::from_value(value) {
                            shape.$field = value;
                        }
                    },
                },
            )+];

            const REMOVED: &'static [&'static str] = $removed;

            fn built_in(at: $crate::style::Situation) -> Self {
                use $crate::{density::Density, layout_style::Look};
                Self {
                    at,
                    scale: None,
                    $( $field: match (at.look, at.density) {
                        (Look::Lines, Density::Standard) => $c,
                        (Look::Lines, Density::Compact) => $cc,
                        (Look::Cards, Density::Standard) => $f,
                        (Look::Cards, Density::Compact) => $fc,
                    }, )+
                }
            }

            fn at_scale(&mut self, scale: f32) {
                self.scale = Some(scale);
            }

            fn settle(&mut self, changes: &mut $crate::style::resolve::Changes<'_>) {
                let settle: fn(&mut Self, &mut $crate::style::resolve::Changes<'_>) = $settle;
                settle(self, changes);
            }
        }
    };
}
#[cfg(test)]
pub(super) use tokens;

const fn length(least: f32, most: f32) -> Kind {
    Kind::Length(limits(least, most))
}

const fn line_height(least: f32, most: f32) -> Kind {
    Kind::LineHeight(limits(least, most))
}

/// The Quill version style files came with.
const FIRST: &str = "2026.1227";

tokens! {
    /// The finished values of a style for one [`Situation`](super::Situation):
    /// what drawing code reads.
    pub struct Shape;
    removed &[];
    settle Shape::apply_rules;

    /// Buttons, tabs and fields of the side bar, the title bar and the message field.
    controls: ControlSize = "controls.size", Kind::Choice(ControlSize::NAMES), since FIRST,
        classic ControlSize::Medium, ControlSize::Small;
        floating ControlSize::Medium, ControlSize::Small;
    /// Height of every window's title bar.
    title_bar_height: f32 = "title_bar.height", length(24., 48.), since FIRST,
        classic 34., 26.; floating 34., 26.;

    /// Space left and right of everything in the side bar but the chats.
    sidebar_side_padding: f32 = "sidebar.side_padding", length(4., 20.), since FIRST,
        classic 12., 8.; floating 12., 8.;
    /// Space above and below everything in the side bar.
    sidebar_vertical_padding: f32 = "sidebar.vertical_padding", length(0., 24.), since FIRST,
        classic 12., 8.; floating 12., 8.;
    /// Space between the side bar's header, folder tabs, search field and list.
    sidebar_gap: f32 = "sidebar.gap", length(0., 24.), since FIRST,
        classic 8., 4.; floating 8., 4.;

    /// Space left and right of the chats' rows; at 0 they run from edge to edge.
    chat_list_side_padding: f32 = "chat_list.side_padding", length(0., 20.), since FIRST,
        classic 12., 8.; floating 12., 8.;
    /// Height of a chat's row with two lines of text.
    chat_row_height: f32 = "chat_row.height", length(32., 120.), since FIRST,
        classic 64., 40.; floating 72., 40.; sum "chat row";
    /// What each line of text past the second adds to the row.
    chat_row_extra_line: f32 = "chat_row.extra_line", length(12., 40.), since FIRST,
        classic 16., 20.; floating 16., 20.; sum "chat row";
    /// What the strip of folder tags adds to the row.
    chat_row_tags: f32 = "chat_row.tags", length(24., 48.), since FIRST,
        classic 24., 24.; floating 24., 24.; sum "chat row";
    /// The chat's picture in its row.
    chat_row_photo: f32 = "chat_row.photo", length(24., 72.), since FIRST,
        classic 46., 32.; floating 54., 32.;
    /// Space left and right inside a row.
    chat_row_side_padding: f32 = "chat_row.side_padding", length(0., 20.), since FIRST,
        classic 8., 4.; floating 8., 4.;
    /// Space between the picture and the text.
    chat_row_gap: f32 = "chat_row.gap", length(4., 20.), since FIRST,
        classic 12., 8.; floating 12., 8.;
    /// Space between the title and the line under it.
    chat_row_text_gap: f32 = "chat_row.text.gap", length(0., 12.), since FIRST,
        classic 2., 0.; floating 2., 0.;
    /// Height of one line of a row's text; auto is the font's own.
    chat_row_line_height: Option<f32> = "chat_row.text.line_height", line_height(16., 32.), since FIRST,
        classic None, Some(18.); floating None, Some(18.);
    /// The picture of the Archived chats row and of a community shown as one chat.
    archive_row_photo: f32 = "archive_row.photo", length(24., 72.), since FIRST,
        classic 46., 32.; floating 46., 32.;

    /// Height of a topic's row in a forum's list of topics.
    topic_row_height: f32 = "topic_row.height", length(32., 120.), since FIRST,
        classic 64., 40.; floating 64., 40.;
    /// The topic's icon in its row.
    topic_row_photo: f32 = "topic_row.photo", length(24., 72.), since FIRST,
        classic 46., 32.; floating 46., 32.;

    /// Space left and right in the bar above a chat.
    header_side_padding: f32 = "header.side_padding", length(0., 40.), since FIRST,
        classic 16., 12.; floating 16., 12.;
    /// Space above and below the title and buttons in that bar.
    header_vertical_padding: f32 = "header.vertical_padding", length(0., 24.), since FIRST,
        classic 8., 4.; floating 8., 4.;
    /// Height of one line of the title and status; auto is the font's own.
    header_line_height: Option<f32> = "header.text.line_height", line_height(16., 32.), since FIRST,
        classic None, Some(18.); floating None, Some(18.);

    /// Height of the pinned message bar, with the line under it. In Floating it has no line and 4 more under the text.
    pinned_bar_height: f32 = "pinned_bar.height", length(33., 80.), since FIRST,
        classic 55., 37.; floating 55., 37.;
    /// Height of the stripe that shows which pinned message is on.
    pinned_bar_stripe: f32 = "pinned_bar.stripe", length(16., 64.), since FIRST,
        classic 34., 32.; floating 34., 32.;
    /// Height of one line of text in the pinned bar; auto is the font's own.
    pinned_bar_line_height: Option<f32> = "pinned_bar.text.line_height", line_height(16., 32.), since FIRST,
        classic None, Some(16.); floating None, Some(16.);

    /// Height of the message field's bar while the message has one line, without the line above it.
    composer_height: f32 = "composer.height", length(32., 80.), since FIRST,
        classic 56., 40.; floating 56., 40.;
    /// Space between the message field and the buttons beside it.
    composer_gap: f32 = "composer.gap", length(0., 24.), since FIRST,
        classic 8., 4.; floating 8., 4.;
    /// Height of a channel's bar with Mute in place of the message field, with the line above it. The bar with Join follows `composer.height`.
    channel_bar_height: f32 = "channel_bar.height", length(32., 80.), since FIRST,
        classic 52., 36.; floating 52., 36.;

    /// Space under each message.
    message_gap: f32 = "message.gap", length(0., 24.), since FIRST,
        classic 4., 0.; floating 4., 0.;
    /// Extra space above the first message of another sender.
    message_run_gap: f32 = "message.run_gap", length(0., 40.), since FIRST,
        classic 8., 4.; floating 8., 4.;

    /// Height of the search field over the chat list.
    search_height: f32 = "search.height", length(24., 56.), since FIRST,
        classic 40., 24.; floating 44., 24.;
    /// The picture of a search result.
    search_result_photo: f32 = "search_result.photo", length(24., 64.), since FIRST,
        classic 40., 32.; floating 40., 32.;
    /// Space above and below in a search result.
    search_result_vertical_padding: f32 = "search_result.vertical_padding", length(0., 16.), since FIRST,
        classic 6., 2.; floating 6., 2.;
    /// Space between search results.
    search_result_gap: f32 = "search_result.gap", length(0., 16.), since FIRST,
        classic 4., 0.; floating 4., 0.;
    /// The picture of a frequent contact in the empty search.
    frequent_contact_photo: f32 = "frequent_contact.photo", length(24., 64.), since FIRST,
        classic 46., 32.; floating 46., 32.;

    /// Space around the cards.
    card_margin: f32 = "card.margin", length(4., 32.), since FIRST,
        classic 0., 0.; floating 16., 16.; only LayoutStyle::Floating;
    /// Space between bars that float one over another.
    card_gap: f32 = "card.gap", length(0., 24.), since FIRST,
        classic 0., 0.; floating 8., 8.; only LayoutStyle::Floating;
    /// Roundness of cards and bars, in multiples of the theme's own corner.
    card_corner: f32 = "card.corner", Kind::Ratio(limits(0., 6.)), since FIRST,
        classic 0., 0.; floating 4., 4.; only LayoutStyle::Floating;
}

/// The tallest thing in the message field's bar beside a one-line field: a
/// Medium icon button (`size_8`).
const COMPOSER_CONTENT: f32 = 32.;
/// The line under the pinned bar.
const PINNED_LINE: f32 = 1.;
/// Two lines of text at the font's own line height: a title at 14 and a
/// smaller line at 12, each 1.618 (the golden ratio) times its size, whole
/// pixels as laid out.
const NATURAL_TEXT: f32 = 42.;
/// Each side of a frequent contact's photo (tdesktop `topPeers.photoLeft`).
const FREQUENT_CONTACT_SIDE: f32 = 10.;
/// Above a frequent contact's photo and the name under it (tdesktop
/// `topPeers.height`, 78, less its photo, 46).
const FREQUENT_CONTACT_NAME: f32 = 32.;

impl ControlSize {
    /// Edge of a kit icon button of this size (`size_8`, `size_6`).
    pub fn icon_button(self) -> f32 {
        match self {
            Self::Medium => 32.,
            Self::Small => 24.,
        }
    }

    /// A labelled tab's horizontal padding plus its share of the segmented
    /// bar (`TabVariant::Segmented`).
    pub fn tab_padding(self) -> f32 {
        match self {
            Self::Medium => 34.,
            Self::Small => 30.,
        }
    }
}

impl Shape {
    /// The base's own values for the same situation.
    fn base(&self) -> &'static Self {
        super::built_in(self.at.look, self.at.density)
    }

    /// The least height of the pinned bar: what it holds and its line.
    pub(super) fn pinned_bar_content(&self) -> f32 {
        let text = self
            .pinned_bar_line_height
            .map_or(NATURAL_TEXT, |line| 2. * line);
        text.max(self.pinned_bar_stripe) + PINNED_LINE
    }

    /// Above and below `content` in a bar `height` high. The base's own
    /// height splits evenly; one a file gives in whole device pixels stays
    /// that high, with an odd pixel under the content.
    fn around(&self, height: f32, base: f32, content: f32) -> (f32, f32) {
        let Some(scale) = self.scale.filter(|_| height != base) else {
            let room = (height - content).max(0.);
            return (room / 2., room / 2.);
        };
        let room = (device_pixels(height, scale) - device_pixels(content, scale)).max(0.);
        let above = (room / 2.).floor();
        (above / scale, (room - above) / scale)
    }

    /// Above and below the pinned bar's text.
    pub fn pinned_bar_padding(&self) -> (f32, f32) {
        let base = self.base().pinned_bar_height;
        self.around(self.pinned_bar_height, base, self.pinned_bar_content())
    }

    /// The pinned bar's height for the frame before it was ever laid out.
    /// The built-in Standard bar always guessed 7 short.
    pub fn pinned_bar_first_guess(&self) -> f32 {
        let base = self.base();
        match base.pinned_bar_line_height {
            None if self.pinned_bar_height == base.pinned_bar_height => self.pinned_bar_height - 7.,
            _ => self.pinned_bar_height,
        }
    }

    /// Above and below what the message field's bar holds.
    pub fn composer_padding(&self) -> (f32, f32) {
        let base = self.base().composer_height;
        self.around(self.composer_height, base, COMPOSER_CONTENT)
    }

    /// Whether topic rows hold their height in a list longer than its pane.
    /// The built-in ones are squeezed there down to their content; a height
    /// from a file is what is drawn.
    pub fn topic_row_holds(&self) -> bool {
        self.topic_row_height != self.base().topic_row_height
    }

    /// The least height of the message field: a field shorter than the
    /// buttons beside it is centred on them.
    pub fn composer_field_min_height(&self) -> Option<f32> {
        match self.controls {
            ControlSize::Medium => None,
            ControlSize::Small => Some(COMPOSER_CONTENT),
        }
    }

    /// A frequent contact's tile width: the photo with its side margins.
    pub fn frequent_contact_width(&self) -> f32 {
        self.frequent_contact_photo + 2. * FREQUENT_CONTACT_SIDE
    }

    /// One row of frequent contacts.
    pub fn frequent_contact_height(&self) -> f32 {
        self.frequent_contact_photo + FREQUENT_CONTACT_NAME
    }
}
