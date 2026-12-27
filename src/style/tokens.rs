//! The one table of values a style decides. Adding a value is one entry
//! here and the place that draws it.
//!
//! Sizes are pixels at the kit's fixed 16px rem; the interface scale zooms
//! whole windows after them.

use super::Situation;
use crate::density::Density;
use crate::layout_style::Look;

/// The kit component size (`gpui_kit::Size`) of buttons, tabs and fields.
/// Core has no kit types; the UI maps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlSize {
    Medium,
    Small,
}

/// An entry gives Classic's value and Floating's, each as
/// `standard | compact`. Classic's are also what a Floating window draws
/// while it is too narrow for cards.
macro_rules! tokens {
    ($(
        $(#[doc = $help:literal])+
        $field:ident: $ty:ty = classic $c:expr, $cc:expr; floating $f:expr, $fc:expr;
    )+) => {
        /// The finished values of a style for one [`Situation`]: what
        /// drawing code reads.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Shape {
            /// The situation these values were finished for.
            pub at: Situation,
            $( $(#[doc = $help])+ pub $field: $ty, )+
        }

        impl Shape {
            /// Classic's values for lines, Floating's for cards.
            pub(super) fn built_in(at: Situation) -> Self {
                Self {
                    at,
                    $( $field: match (at.look, at.density) {
                        (Look::Lines, Density::Standard) => $c,
                        (Look::Lines, Density::Compact) => $cc,
                        (Look::Cards, Density::Standard) => $f,
                        (Look::Cards, Density::Compact) => $fc,
                    }, )+
                }
            }
        }
    };
}

tokens! {
    /// Buttons, tabs and fields of the side bar, the title bar and the message field.
    controls: ControlSize =
        classic ControlSize::Medium, ControlSize::Small;
        floating ControlSize::Medium, ControlSize::Small;
    /// Height of every window's title bar.
    title_bar_height: f32 = classic 34., 26.; floating 34., 26.;

    /// Space left and right of everything in the side bar.
    sidebar_side_padding: f32 = classic 12., 8.; floating 12., 8.;
    /// Space above and below everything in the side bar.
    sidebar_vertical_padding: f32 = classic 12., 8.; floating 12., 8.;
    /// Space between the side bar's header, folder tabs, search field and list.
    sidebar_gap: f32 = classic 8., 4.; floating 8., 4.;

    /// Height of a chat's row with two lines of text.
    chat_row_height: f32 = classic 64., 40.; floating 72., 40.;
    /// What each line of text past the second adds to the row.
    chat_row_extra_line: f32 = classic 16., 20.; floating 16., 20.;
    /// What the strip of folder tags adds to the row.
    chat_row_tags: f32 = classic 24., 24.; floating 24., 24.;
    /// The chat's picture in its row.
    chat_row_photo: f32 = classic 46., 32.; floating 54., 32.;
    /// Space left and right inside a row.
    chat_row_side_padding: f32 = classic 8., 4.; floating 8., 4.;
    /// Space between the picture and the text.
    chat_row_gap: f32 = classic 12., 8.; floating 12., 8.;
    /// Space between the title and the line under it.
    chat_row_text_gap: f32 = classic 2., 0.; floating 2., 0.;
    /// Height of one line of a row's text; none is the font's own.
    chat_row_line_height: Option<f32> = classic None, Some(18.); floating None, Some(18.);
    /// The picture of the Archived chats row and of a community shown as one chat.
    archive_row_photo: f32 = classic 46., 32.; floating 46., 32.;

    /// Height of a topic's row in a forum's list of topics.
    topic_row_height: f32 = classic 64., 40.; floating 64., 40.;
    /// The topic's icon in its row.
    topic_row_photo: f32 = classic 46., 32.; floating 46., 32.;

    /// Space left and right in the bar above a chat.
    header_side_padding: f32 = classic 16., 12.; floating 16., 12.;
    /// Space above and below the title and buttons in that bar.
    header_vertical_padding: f32 = classic 8., 4.; floating 8., 4.;
    /// Height of one line of the title and status; none is the font's own.
    header_line_height: Option<f32> = classic None, Some(18.); floating None, Some(18.);

    /// Height of the pinned message bar, with the line under it.
    pinned_bar_height: f32 = classic 55., 37.; floating 55., 37.;
    /// Height of the stripe that shows which pinned message is on.
    pinned_bar_stripe: f32 = classic 34., 32.; floating 34., 32.;
    /// Height of one line of text in the pinned bar; none is the font's own.
    pinned_bar_line_height: Option<f32> = classic None, Some(16.); floating None, Some(16.);

    /// Height of the message field's bar while the message has one line.
    composer_height: f32 = classic 56., 40.; floating 56., 40.;
    /// Space between the message field and the buttons beside it.
    composer_gap: f32 = classic 8., 4.; floating 8., 4.;
    /// Height of the bar a channel shows in place of the message field.
    channel_bar_height: f32 = classic 52., 36.; floating 52., 36.;

    /// Space under each message.
    message_gap: f32 = classic 4., 0.; floating 4., 0.;
    /// Extra space above the first message of another sender.
    message_run_gap: f32 = classic 8., 4.; floating 8., 4.;

    /// Height of the search field over the chat list.
    search_height: f32 = classic 40., 24.; floating 44., 24.;
    /// The picture of a search result.
    search_result_photo: f32 = classic 40., 32.; floating 40., 32.;
    /// Space above and below in a search result.
    search_result_vertical_padding: f32 = classic 6., 2.; floating 6., 2.;
    /// Space between search results.
    search_result_gap: f32 = classic 4., 0.; floating 4., 0.;
    /// The picture of a frequent contact in the empty search.
    frequent_contact_photo: f32 = classic 46., 32.; floating 46., 32.;

    /// Space around the cards.
    card_margin: f32 = classic 0., 0.; floating 16., 16.;
    /// Space between bars that float one over another.
    card_gap: f32 = classic 0., 0.; floating 8., 8.;
    /// Roundness of cards and bars, in multiples of the theme's own corner.
    card_corner: f32 = classic 0., 0.; floating 4., 4.;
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
    /// Two lines of text in the pinned bar.
    fn pinned_text(&self) -> f32 {
        self.pinned_bar_line_height
            .map_or(NATURAL_TEXT, |line| 2. * line)
    }

    /// Above and below the pinned bar's text.
    pub fn pinned_bar_padding(&self) -> f32 {
        let content = self.pinned_text().max(self.pinned_bar_stripe);
        ((self.pinned_bar_height - PINNED_LINE - content) / 2.).max(0.)
    }

    /// The pinned bar's height for the frame before it was ever laid out.
    /// At the font's own line height it always guessed 7 short.
    pub fn pinned_bar_first_guess(&self) -> f32 {
        match self.pinned_bar_line_height {
            None => self.pinned_bar_height - 7.,
            Some(_) => self.pinned_bar_height,
        }
    }

    /// Above and below what the message field's bar holds.
    pub fn composer_padding(&self) -> f32 {
        ((self.composer_height - COMPOSER_CONTENT) / 2.).max(0.)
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
