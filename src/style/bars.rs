//! The sizes of the bars around a chat and of the folders: what draws them
//! and what reckons with their height read the same values here.

use super::{ControlSize, Corner, RowText, Shape};

/// A round or square button with a picture in one of the bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarButton {
    /// The width it takes in its bar.
    pub width: f32,
    /// The square that lights under the pointer, and takes the click.
    pub press: f32,
    pub corner: Corner,
}

impl BarButton {
    /// Left and right of the press area.
    pub fn beside(&self) -> f32 {
        ((self.width - self.press) / 2.).max(0.)
    }
}

/// The counter on a folder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CounterSizes {
    pub height: f32,
    pub side: f32,
    pub text: RowText,
}

/// The column of folders beside the chat list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailSizes {
    /// With the folders' names.
    pub width: f32,
    /// With their pictures alone.
    pub icons_width: f32,
    pub text: RowText,
}

/// The strip of folders over the chat list: the mark under the open one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabMark {
    pub height: f32,
}

/// Beside a folder's name in the column, both sides together, less than which
/// it never keeps.
const BESIDE_RAIL_NAME: f32 = 14.;

impl RailSizes {
    /// The widest a folder's name gets before it goes on in a second line.
    pub fn name_width(&self) -> f32 {
        self.width - BESIDE_RAIL_NAME
    }

    /// Height of one line of a name.
    pub fn line(&self) -> f32 {
        self.text.size * 1.2
    }
}

impl Shape {
    pub fn rail_sizes(&self) -> RailSizes {
        RailSizes {
            width: 68.,
            icons_width: 52.,
            text: RowText {
                size: 10.,
                weight: 400.,
            },
        }
    }

    pub fn folder_counter(&self) -> CounterSizes {
        CounterSizes {
            height: 16.,
            side: 4.,
            text: RowText {
                size: 10.,
                weight: 600.,
            },
        }
    }

    pub fn tab_mark(&self) -> TabMark {
        TabMark { height: 2. }
    }

    /// The buttons beside the message field, Send among them.
    pub fn composer_button(&self) -> BarButton {
        BarButton {
            width: 32.,
            press: 32.,
            corner: Corner::Auto,
        }
    }

    /// The newsfeed's header: its small buttons with the header's space over
    /// and under them.
    pub fn newsfeed_header_height(&self) -> f32 {
        self.controls.icon_button() + 2. * self.header_vertical_padding
    }

    /// The least height of the message field: a field shorter than the
    /// buttons beside it is centred on them.
    pub fn composer_field_min_height(&self) -> Option<f32> {
        match self.controls {
            ControlSize::Medium => None,
            ControlSize::Small => Some(self.composer_button().press),
        }
    }
}
