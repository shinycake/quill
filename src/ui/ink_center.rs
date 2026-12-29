//! A reaction centred by what is seen of it. An emoji's text box is not
//! symmetric about its picture, and every platform's emoji font differs, so
//! the hover button centres the visible pixels, not the box.
#![deny(clippy::indexing_slicing)]

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Faint edges and shadows do not count as the shape.
const SEEN: u8 = 64;

/// How far `image`'s visible middle is from the middle of the image, as a
/// share of its width and height. `None` for an image with nothing to see.
fn image_off_center(image: &RenderImage) -> Option<(f32, f32)> {
    let size = image.size(0);
    let width = usize::try_from(size.width.0).ok().filter(|w| *w > 0)?;
    let height = usize::try_from(size.height.0).ok().filter(|h| *h > 0)?;
    off_center(image.as_bytes(0)?, width, height)
}

/// [`image_off_center`] over four bytes a pixel, the alpha last.
fn off_center(bytes: &[u8], width: usize, height: usize) -> Option<(f32, f32)> {
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (ix, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
        if pixel.get(3).is_some_and(|alpha| *alpha > SEEN) {
            let (x, y) = (ix % width, ix / width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    (right > left).then(|| {
        (
            (left + right) as f32 / (2. * width as f32) - 0.5,
            (top + bottom) as f32 / (2. * height as f32) - 0.5,
        )
    })
}

/// `picture`, `side` square and showing `still` (or a clip that starts on
/// it), moved so that the still's visible middle is the middle of its box.
pub(super) fn centered_picture(
    picture: Div,
    still: Option<&Arc<RenderImage>>,
    side: Pixels,
) -> Div {
    thread_local! {
        static OFF: RefCell<HashMap<ImageId, (f32, f32)>> = RefCell::new(HashMap::new());
    }
    let off = still.and_then(|still| {
        OFF.with(|off| {
            let mut off = off.try_borrow_mut().ok()?;
            if off.len() > 512 {
                off.clear();
            }
            let entry = off.entry(still.id);
            Some(*entry.or_insert_with(|| image_off_center(still).unwrap_or_default()))
        })
    });
    picture.when_some(off, |picture, (x, y)| {
        picture.relative().left(side * -x).top(side * -y)
    })
}

/// One emoji of the system's font at `size`, its visible middle in the
/// middle of the element, which takes its parent's whole box.
pub(super) fn centered_glyph(
    emoji: SharedString,
    size: Pixels,
    font: Option<SharedString>,
) -> Glyph {
    Glyph { emoji, size, font }
}

pub(super) struct Glyph {
    emoji: SharedString,
    size: Pixels,
    /// The platform's colour emoji font, where the default is not it.
    font: Option<SharedString>,
}

/// The glyph of an emoji the font has one picture for. A joined emoji it
/// has none for shapes as its parts, and one of them alone would be another
/// reaction.
fn lone_emoji(runs: &[ShapedRun]) -> Option<Shaped> {
    let mut glyphs = runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(move |glyph| (run.font_id, glyph)));
    let (font, glyph) = glyphs.next()?;
    (glyphs.next().is_none() && glyph.is_emoji).then_some(Shaped {
        font,
        glyph: glyph.id,
    })
}

/// An emoji as the font shaped it.
#[derive(Clone, Copy)]
pub(super) struct Shaped {
    font: FontId,
    glyph: GlyphId,
}

impl Element for Glyph {
    type RequestLayoutState = ();
    type PrepaintState = (Option<Shaped>, ShapedLine);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        let mut font = window.text_style().font();
        if let Some(family) = self.font.clone() {
            font.family = family;
        }
        let run = TextRun {
            len: self.emoji.len(),
            font,
            color: window.text_style().color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(self.emoji.clone(), self.size, &[run], None);
        (lone_emoji(&line.runs), line)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        (shaped, line): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let inked = shaped.and_then(|shaped| Some((shaped, ink(shaped, self.size, window)?)));
        match inked {
            Some((shaped, ink)) => {
                let origin = bounds.center() - ink.center();
                let _ = window.paint_emoji(origin, shaped.font, shaped.glyph, self.size);
            }
            // Not one picture glyph: as text, in the middle of the box.
            None => {
                let height = self.size * 1.25;
                let origin = bounds.center() - point(line.width / 2., height / 2.);
                let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
            }
        }
    }
}

/// [`Window::emoji_ink_bounds`], kept: a glyph is rasterized once per size
/// and scale.
fn ink(shaped: Shaped, size: Pixels, window: &Window) -> Option<Bounds<Pixels>> {
    type Key = (FontId, GlyphId, u32, u32);
    thread_local! {
        static INK: RefCell<HashMap<Key, Option<Bounds<Pixels>>>> = RefCell::new(HashMap::new());
    }
    let key = (
        shaped.font,
        shaped.glyph,
        f32::from(size).to_bits(),
        window.scale_factor().to_bits(),
    );
    let kept = INK.with(|ink| ink.try_borrow().ok()?.get(&key).copied());
    if let Some(kept) = kept {
        return kept;
    }
    let found = window.emoji_ink_bounds(shaped.font, shaped.glyph, size);
    INK.with(|ink| {
        if let Ok(mut ink) = ink.try_borrow_mut() {
            if ink.len() > 512 {
                ink.clear();
            }
            ink.insert(key, found);
        }
    });
    found
}

#[cfg(test)]
mod tests {
    use super::{lone_emoji, off_center};
    use gpui_kit::{FontId, GlyphId, Pixels, Point, ShapedGlyph, ShapedRun};

    fn run(emoji: &[bool]) -> ShapedRun {
        let glyphs = emoji
            .iter()
            .enumerate()
            .map(|(index, is_emoji)| ShapedGlyph {
                id: GlyphId(7),
                position: Point::<Pixels>::default(),
                index,
                is_emoji: *is_emoji,
            })
            .collect();
        ShapedRun {
            font_id: FontId(1),
            glyphs: gpui_kit::ShapedGlyphs::from_vec(glyphs),
        }
    }

    #[test]
    fn only_a_single_emoji_glyph_is_centred_by_its_picture() {
        assert!(lone_emoji(&[run(&[true])]).is_some());
        // A joined emoji with no picture of its own: its parts.
        assert!(lone_emoji(&[run(&[true, true])]).is_none());
        assert!(lone_emoji(&[run(&[true]), run(&[true])]).is_none());
        // A text glyph.
        assert!(lone_emoji(&[run(&[false])]).is_none());
        assert!(lone_emoji(&[]).is_none());
    }

    /// An 8x8 image with one opaque block.
    fn image(x: usize, y: usize, side: usize, alpha: u8) -> Vec<u8> {
        let mut bytes = vec![0; 8 * 8 * 4];
        for (ix, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (px, py) = (ix % 8, ix / 8);
            if (x..x + side).contains(&px)
                && (y..y + side).contains(&py)
                && let Some(last) = pixel.last_mut()
            {
                *last = alpha;
            }
        }
        bytes
    }

    #[test]
    fn the_visible_middle_is_measured_against_the_images() {
        assert_eq!(off_center(&image(2, 2, 4, 255), 8, 8), Some((0., 0.)));
        assert_eq!(off_center(&image(3, 4, 4, 255), 8, 8), Some((0.125, 0.25)));
        assert_eq!(
            off_center(&image(0, 0, 2, 255), 8, 8),
            Some((-0.375, -0.375))
        );
        // A faint glow is not the shape.
        assert_eq!(off_center(&image(0, 0, 8, 16), 8, 8), None);
    }
}
