//! The sizes of a message's bubble: what draws it, what measures the text in
//! it and what lays media out in it all read this one value.

/// The clear line the kit draws around a bubble's content.
const BORDER: f32 = 1.;
/// Between the text and the time that shares its last line.
const BEFORE_TIME: f32 = 8.;

/// A bubble's sizes, finished for one row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BubbleSizes {
    /// From the bubble's edge to its text, left and right.
    pub side: f32,
    /// From the bubble's edge to its text, above and below.
    pub vertical: f32,
    /// The corner where bubbles of one sender join.
    pub small_corner: f32,
    /// A line's height for each pixel of its text.
    pub line: f32,
    /// Size of the time.
    pub time: f32,
}

impl BubbleSizes {
    pub const BUILT_IN: Self = Self {
        side: 13.,
        vertical: 9.,
        small_corner: 5.,
        line: 1.4,
        time: 12.,
    };

    /// What a padded bubble adds to the width of its content.
    pub const fn chrome(&self) -> f32 {
        2. * self.side
    }

    /// The same in whole pixels, never less.
    pub const fn whole_chrome(&self) -> i32 {
        let whole = self.chrome() as i32;
        if (whole as f32) < self.chrome() {
            whole + 1
        } else {
            whole
        }
    }

    /// What a bubble led by a picture adds to the picture's width.
    pub const fn led_chrome(&self) -> f32 {
        2. * BORDER
    }

    /// Padding inside the bubble's line: left and right, above and below.
    pub fn padding(&self) -> (f32, f32) {
        (self.side - BORDER, self.vertical - BORDER)
    }

    /// Left and right of a caption, reactions and other text under a
    /// picture that fills the bubble.
    pub fn beside_picture(&self) -> f32 {
        8.
    }

    /// Where the time stands, from the inside of the bubble's line: the
    /// text's right edge, a little under the text's last line.
    pub fn time_place(&self) -> (f32, f32) {
        (self.side - BORDER, self.vertical - 2. * BORDER)
    }

    /// The room the text leaves on its last line for a time `measured` wide.
    /// `usual` is what such a time takes at 12: every bubble leaves at least
    /// that, so those of one run do not differ by a digit's width.
    pub fn time_room(&self, measured: f32, usual: f32) -> f32 {
        (measured + BEFORE_TIME).max(usual * self.time / 12.)
    }

    /// A corner of the bubble as a picture filling it has it.
    pub fn picture_corner(corner: f32) -> f32 {
        (corner - BORDER).max(0.)
    }
}
