//! The color behind selected message text, from what the text stands on.
//! An outgoing bubble is the accent itself, so the accent over it is no
//! highlight at all.
//!
//! One rule for every bubble, card and code block: the usual accent tint
//! where it can be seen and read, else a translucent black or white, which
//! darkens or lightens a gradient and a tinted quote along with the fill.
#![deny(clippy::indexing_slicing)]

use crate::ui::chat_theme::{accent, accent_info, bg_canvas, fill_muted, text_bright};
use gpui_kit::{Hsla, Rgba};
use quill::theme_colorize::contrast;
use std::cell::Cell;

/// How far the highlight must be from the fill, as a WCAG contrast ratio.
/// The received messages of the default themes, which read well, are at 1.54
/// and above, so they keep their color; a highlight under this is hard to
/// find (the dark theme's outgoing one was 1.2, the light theme's 1.0).
pub(super) const STANDOUT: f64 = 1.5;

/// How readable the text on the highlight stays: WCAG AA's 4.5 less the
/// little by which the Night theme's received messages, which keep their
/// color, fall short of it (4.4).
pub(super) const READABLE: f64 = 4.35;

/// WCAG AA for a link's text, on the bubble and on the selection.
const LINK_READABLE: f64 = 4.5;

/// How far a code chip is from its bubble: faint, and still seen.
const CHIP_STANDOUT: f64 = 1.15;

/// The most colors a bubble's gradient has.
const FILLS: usize = 4;

/// What selectable text stands on: the fill (several colors for a gradient)
/// and the text's own color.
#[derive(Clone, Copy)]
struct Surface {
    fills: [Rgba; FILLS],
    count: usize,
    text: Hsla,
    /// An outgoing bubble or something in one: links and code chips take
    /// their ink from the surface there.
    outgoing: bool,
}

impl Surface {
    fn fills(&self) -> &[Rgba] {
        self.fills.get(..self.count).unwrap_or(&self.fills)
    }
}

thread_local! {
    static SURFACE: Cell<Option<Surface>> = const { Cell::new(None) };
}

/// Puts the surface that was there back.
pub(in crate::ui) struct OnSurface(Option<Surface>);

impl Drop for OnSurface {
    fn drop(&mut self) {
        SURFACE.with(|surface| surface.set(self.0));
    }
}

/// What is built until the result is dropped is in a bubble of `fills`.
pub(super) fn in_bubble(fills: &[Rgba], text: Hsla, outgoing: bool) -> OnSurface {
    let under: Rgba = bg_canvas();
    let mut surface = Surface {
        fills: [under; FILLS],
        count: fills.len().clamp(1, FILLS),
        text,
        outgoing,
    };
    for (slot, fill) in surface.fills.iter_mut().zip(fills) {
        *slot = over(under, *fill);
    }
    OnSurface(SURFACE.with(|now| now.replace(Some(surface))))
}

/// The ink of text on `fill`, a fill of its own on the surface around (a
/// quote, a code block). The bubble's text color is no use there: an outgoing
/// one is white, and the fill of a light theme nearly so. The theme's bright
/// text where it reads, else black or white.
pub(super) fn ink_on(fill: Hsla) -> Hsla {
    let under = SURFACE
        .with(Cell::get)
        .map_or_else(bg_canvas, |surface| surface.fills[0]);
    let fill = over(under, fill.into());
    let usual = text_bright();
    if ratio(over(fill, usual), fill) >= LINK_READABLE {
        return usual.into();
    }
    [gpui_kit::black(), gpui_kit::white()]
        .into_iter()
        .max_by(|a, b| ratio((*a).into(), fill).total_cmp(&ratio((*b).into(), fill)))
        .unwrap_or_else(|| usual.into())
}

/// The color of the text around what is built now; `None` outside a bubble,
/// where it is the theme's.
pub(super) fn text() -> Option<Hsla> {
    SURFACE.with(Cell::get).map(|surface| surface.text)
}

/// Whether what is built now is in an outgoing bubble.
pub(super) fn outgoing() -> bool {
    SURFACE
        .with(Cell::get)
        .is_some_and(|surface| surface.outgoing)
}

/// What is built until the result is dropped is on `fill`, itself over the
/// surface around it (a card, a code block).
pub(super) fn on_fill(fill: Hsla, text: Hsla) -> OnSurface {
    let around = SURFACE.with(Cell::get);
    let under = bg_canvas();
    let mut surface = around.unwrap_or(Surface {
        fills: [under; FILLS],
        count: 1,
        text,
        outgoing: false,
    });
    for slot in &mut surface.fills {
        *slot = over(*slot, Rgba::from(fill));
    }
    surface.text = text;
    OnSurface(SURFACE.with(|now| now.replace(Some(surface))))
}

/// A link's color, and whether only an underline tells it from the text.
#[derive(Clone, Copy)]
pub(super) struct LinkInk {
    pub(super) color: Hsla,
    pub(super) underline: bool,
}

/// The ink of a link built now. In an outgoing bubble the usual color can be
/// the bubble's own: there it is kept only where it reads at WCAG AA on the
/// fill and on the selection, else the link takes the text's color (or black
/// or white) and an underline, as Telegram Desktop underlines its links.
pub(super) fn link() -> LinkInk {
    let usual = LinkInk {
        color: accent_info().into(),
        underline: false,
    };
    let Some(surface) = SURFACE.with(Cell::get).filter(|surface| surface.outgoing) else {
        return usual;
    };
    let selected = Rgba::from(selection());
    // The worst the ink reads anywhere it can stand.
    let worst = |ink: Rgba| {
        surface
            .fills()
            .iter()
            .flat_map(|fill| [*fill, over(*fill, selected)])
            .map(|under| ratio(over(under, ink), under))
            .fold(f64::MAX, f64::min)
    };
    if worst(usual.color.into()) >= LINK_READABLE {
        return usual;
    }
    let inks = [surface.text, gpui_kit::white(), gpui_kit::black()].map(Rgba::from);
    let ink = inks
        .into_iter()
        .find(|ink| worst(*ink) >= LINK_READABLE)
        .or_else(|| {
            inks.into_iter()
                .max_by(|a, b| worst(*a).total_cmp(&worst(*b)))
        });
    LinkInk {
        color: ink.map_or(surface.text, Hsla::from),
        underline: true,
    }
}

/// The fill behind inline code built now, where it has one. Received messages
/// keep theirs; in an outgoing bubble it is a little black or white over the
/// bubble, away from the text where that shows, which leaves the text on it
/// as readable and the selection over it in sight.
pub(super) fn code_chip() -> Hsla {
    let Some(surface) = SURFACE.with(Cell::get).filter(|surface| surface.outgoing) else {
        return fill_muted().into();
    };
    let text = Rgba::from(surface.text);
    let shows = |chip: Rgba| {
        surface.fills().iter().all(|fill| {
            let chipped = over(*fill, chip);
            ratio(chipped, *fill) >= CHIP_STANDOUT
                && ratio(text, chipped) >= READABLE.min(ratio(text, *fill))
        })
    };
    let away = away_is_white(surface.fills(), text);
    [away, !away]
        .into_iter()
        .flat_map(|white| (5..=20).map(move |step| shade(white, step as f32 * 0.02)))
        .find(|chip| shows(*chip))
        .unwrap_or_else(|| shade(away, 0.2))
        .into()
}

/// The selection color for text built now; the usual tint outside a bubble.
pub(in crate::ui) fn selection() -> Hsla {
    let preferred = Rgba {
        a: 0.35,
        ..accent()
    };
    SURFACE.with(Cell::get).map_or_else(
        || preferred.into(),
        |surface| highlight(surface.fills(), Rgba::from(surface.text), preferred).into(),
    )
}

/// `color`, with its alpha, painted over an opaque `fill`.
pub(super) fn over(fill: Rgba, color: Rgba) -> Rgba {
    let mix = |from: f32, to: f32| from + (to - from) * color.a;
    Rgba {
        r: mix(fill.r, color.r),
        g: mix(fill.g, color.g),
        b: mix(fill.b, color.b),
        a: 1.,
    }
}

pub(super) fn ratio(a: Rgba, b: Rgba) -> f64 {
    let hex = |color: Rgba| {
        let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
        (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
    };
    contrast(hex(a), hex(b))
}

/// Black or white at `alpha`.
fn shade(white: bool, alpha: f32) -> Rgba {
    let level = if white { 1. } else { 0. };
    Rgba {
        r: level,
        g: level,
        b: level,
        a: alpha,
    }
}

/// Whether away from `text`, seen from the first fill, is towards white.
fn away_is_white(fills: &[Rgba], text: Rgba) -> bool {
    fills
        .first()
        .is_some_and(|fill| ratio(text, shade(true, 1.)) > ratio(*fill, shade(true, 1.)))
}

/// The first of `preferred`, black or white away from the text, and the other
/// one, that stands out from every fill while the text on it stays readable:
/// [`READABLE`], or as readable as on the bare fill where that is already less.
fn highlight(fills: &[Rgba], text: Rgba, preferred: Rgba) -> Rgba {
    let standout = |color: Rgba| {
        fills
            .iter()
            .map(|fill| ratio(over(*fill, color), *fill))
            .fold(f64::MAX, f64::min)
    };
    let readable = |color: Rgba| {
        fills
            .iter()
            .all(|fill| ratio(text, over(*fill, color)) >= READABLE.min(ratio(text, *fill)))
    };
    // Away from the text first: the text only gets easier to read.
    let away = away_is_white(fills, text);
    let shades = [away, !away]
        .into_iter()
        .flat_map(|white| (3..=19).map(move |step| shade(white, step as f32 * 0.05)));
    let mut best = (preferred, 0.);
    for color in std::iter::once(preferred).chain(shades) {
        if !readable(color) {
            continue;
        }
        let seen = standout(color);
        if seen >= STANDOUT {
            return color;
        }
        if seen > best.1 {
            best = (color, seen);
        }
    }
    best.0
}

/// Tests: the colors each selectable text drawn on this thread was drawn in.
#[cfg(test)]
pub(in crate::ui) mod drawn {
    use gpui_kit::Hsla;
    use std::cell::Cell;

    #[derive(Clone, Debug)]
    pub(in crate::ui) struct Drawn {
        pub(in crate::ui) id: String,
        pub(in crate::ui) selection: Hsla,
        /// The text's own color, as it inherits it.
        pub(in crate::ui) ink: Hsla,
        /// Of its links.
        pub(in crate::ui) link: Hsla,
    }

    thread_local! {
        static DRAWN: Cell<Vec<Drawn>> = const { Cell::new(Vec::new()) };
    }

    pub(in crate::ui) fn note(entry: Drawn) {
        let mut drawn = DRAWN.take();
        drawn.push(entry);
        DRAWN.set(drawn);
    }

    pub(in crate::ui) fn take() -> Vec<Drawn> {
        DRAWN.take()
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "selection_ink_tests.rs"]
mod tests;

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "quote_code_ink_tests.rs"]
mod quote_code_tests;
