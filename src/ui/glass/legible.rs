//! Glass that thickens where its text would be hard to read
//! (docs/decisions/glass-effects.md, "Glass that thickens by itself").
//!
//! A recipe's frost is the person's look, and it stays as it is over every
//! backdrop its secondary text reads on. Over the others (a dark wallpaper
//! behind light glass, a bright one behind dark glass) the lens shader adds
//! the least frost that brings the text back to its floor. This
//! file only says how light or dark the glass has to be for that; the
//! renderer, which sees the backdrop, picks the frost (`LensStyle::frost_over`).
#![deny(clippy::indexing_slicing)]

use gpui_kit::{Hsla, LensLegible, Rgba};

/// The contrast secondary text keeps on glass over any backdrop. 3:1 is what
/// media glass already held, and WCAG's floor for large text and controls.
pub(super) const SECONDARY_FLOOR: f32 = 3.0;

/// The same where the text is small and lies over a whole wallpaper: the
/// chat list's previews and times, and the last line of a dark menu. The
/// solid cards' own grey is about 4.5:1, so asking for AA here would make
/// the glass solid over every backdrop that is not the theme's own.
pub(super) const SMALL_TEXT_FLOOR: f32 = 3.5;

/// The most of the solid surface's own contrast the floor may ask for, so a
/// theme with a faint grey keeps some glass instead of turning solid.
pub(super) const SOLID_SHARE: f32 = 0.85;

/// The floor for `text` on glass tinted `tint` that should keep `wanted`.
pub(super) fn floor_on(text: Hsla, tint: Hsla, wanted: f32) -> f32 {
    wanted.min(contrast(text, tint.into()) * SOLID_SHARE)
}

/// The one of two greys that is harder to read on `tint`.
pub(super) fn fainter(a: Hsla, b: Hsla, tint: Hsla) -> Hsla {
    let tint = Rgba::from(tint);
    if contrast(a, tint) < contrast(b, tint) {
        a
    } else {
        b
    }
}

/// How light or dark glass tinted `tint` has to settle for `text` to keep
/// the floor for `wanted`.
pub(super) fn for_text(text: Hsla, tint: Hsla, wanted: f32) -> LensLegible {
    let floor = floor_on(text, tint, wanted);
    let tint = Rgba::from(tint);
    let ink = luminance(over(text, tint));
    if ink < luminance(tint) {
        LensLegible::AtLeast(encoded(floor * (ink + 0.05) - 0.05))
    } else {
        LensLegible::AtMost(encoded((ink + 0.05) / floor - 0.05))
    }
}

/// WCAG contrast of `fg` (blended over `bg` by its alpha) against `bg`.
pub(super) fn contrast(fg: Hsla, bg: Rgba) -> f32 {
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

fn over(fg: Hsla, bg: Rgba) -> Rgba {
    let fg = Rgba::from(fg);
    let blend = |f: f32, b: f32| b + (f - b) * fg.a.clamp(0.0, 1.0);
    Rgba {
        r: blend(fg.r, bg.r),
        g: blend(fg.g, bg.g),
        b: blend(fg.b, bg.b),
        a: 1.0,
    }
}

pub(super) fn luminance(color: Rgba) -> f32 {
    let channel = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// The sRGB grey of a luminance.
fn encoded(luminance: f32) -> f32 {
    let y = luminance.clamp(0.0, 1.0);
    if y <= 0.003_130_8 {
        y * 12.92
    } else {
        1.055 * y.powf(1.0 / 2.4) - 0.055
    }
}
