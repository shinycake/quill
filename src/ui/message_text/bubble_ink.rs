//! The colors a style chooses among the theme's for what stands in a bubble:
//! the time and its checks (`message.time.color`), code
//! (`message.code.color`, `message.code.fill`) and a link's preview (`message.link_preview.fill`).
//! Each is made darker or lighter until it can be read on the bubble.
#![deny(clippy::indexing_slicing)]

use super::selection_ink::{self, OnSurface};
use crate::ui::chat_theme::{accent, bg_bubble_incoming, bg_code, success, text_bright};
use crate::ui::synthetic::BubbleLook;
use gpui_kit::{App, Hsla, Rgba};
use quill::style::{BubbleSizes, CodeColor, CodeFill, MetaColor, PreviewFill, Shown};
use quill::theme_colorize::{WCAG_AA, contrast};
use std::cell::Cell;

/// The time's colors; `None` is the one it always had.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::ui) struct MetaInk {
    pub(super) time: Option<Hsla>,
    pub(super) checks: Option<Hsla>,
}

impl MetaInk {
    pub(in crate::ui) fn of(look: &BubbleLook, outgoing: bool, cx: &App) -> Self {
        let time = match outgoing {
            true => look.sizes.outgoing_time_color,
            false => look.sizes.incoming_time_color,
        };
        let checks = look.sizes.checks_color;
        if (time, checks) == (MetaColor::Quiet, MetaColor::Quiet) {
            return Self::default();
        }
        let bubble = Bubble::of(look, outgoing, cx);
        Self {
            time: bubble.meta(time),
            checks: bubble.meta(checks),
        }
    }
}

/// A bubble's fill and the text on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bubble {
    pub(super) fill: Rgba,
    pub(super) text: Hsla,
}

impl Bubble {
    fn of(look: &BubbleLook, outgoing: bool, cx: &App) -> Self {
        use gpui_kit::component::ActiveTheme as _;
        match (look.plain, outgoing) {
            (true, _) => Self {
                fill: cx.theme().background.into(),
                text: look.text,
            },
            (false, true) => Self {
                fill: look.outgoing_fill(),
                text: look.outgoing_text(),
            },
            (false, false) => Self {
                fill: bg_bubble_incoming(),
                text: text_bright().into(),
            },
        }
    }

    fn meta(&self, color: MetaColor) -> Option<Hsla> {
        match color {
            MetaColor::Quiet => None,
            MetaColor::Text => Some(self.text),
            MetaColor::Accent => Some(self.readable(accent())),
            MetaColor::Green => Some(self.readable(success())),
            MetaColor::Muted => Some(self.muted()),
        }
    }

    /// `color` of code as it is on this bubble; `None` is the text's own.
    fn code(&self, color: CodeColor) -> Option<Hsla> {
        let accent = accent();
        match color {
            CodeColor::Text => None,
            CodeColor::Accent => Some(self.readable(accent)),
            CodeColor::SoftAccent => {
                let text = Rgba::from(self.text);
                let half = |a: f32, b: f32| (a + b) / 2.;
                Some(self.readable(Rgba {
                    r: half(accent.r, text.r),
                    g: half(accent.g, text.g),
                    b: half(accent.b, text.b),
                    a: 1.,
                }))
            }
        }
    }

    /// The fill with enough of the text's color in it: a soft tint of the
    /// bubble, such as a light blue on a blue one and grey on a plain one.
    /// The time is a side note, so it takes the contrast of large text
    /// ([`WCAG_LARGE`]); high contrast has the text itself.
    fn muted(&self) -> Hsla {
        if crate::ui::chat_theme::high_contrast() {
            return self.text;
        }
        let (fill, text) = (self.fill, Rgba::from(self.text));
        (MUTED_FROM..=STEPS)
            .map(|step| {
                let share = step as f32 / STEPS as f32;
                let mix = |from: f32, to: f32| from + (to - from) * share;
                Rgba {
                    r: mix(fill.r, text.r),
                    g: mix(fill.g, text.g),
                    b: mix(fill.b, text.b),
                    a: 1.,
                }
            })
            .find(|mixed| contrast(hex(*mixed), hex(fill)) >= WCAG_LARGE)
            .map_or(self.text, Hsla::from)
    }

    /// `color` as it can be read on the bubble.
    pub(super) fn readable(&self, color: Rgba) -> Hsla {
        readable_on(color, self.fill, self.text)
    }

    /// `color` as it can be read on [`Self::tint`].
    pub(super) fn readable_on_tint(&self, color: Rgba) -> Hsla {
        let fill = Hsla::from(self.fill).blend(self.tint()).into();
        Self { fill, ..*self }.readable(color)
    }

    /// The bubble with a little of its text's color over it.
    pub(super) fn tint(&self) -> Hsla {
        self.text.opacity(TINT)
    }

    pub(super) fn lit_tint(&self) -> Hsla {
        self.text.opacity(LIT_TINT)
    }
}

/// `color`, moved as far towards `text` as it takes to be read on `fill`. So it
/// gets lighter where the text is light, and darker where that is dark.
pub(in crate::ui) fn readable_on(color: Rgba, fill: Rgba, text: Hsla) -> Hsla {
    let to = Rgba::from(text);
    (0..STEPS)
        .map(|step| {
            let share = step as f32 / STEPS as f32;
            let mix = |from: f32, to: f32| from + (to - from) * share;
            Rgba {
                r: mix(color.r, to.r),
                g: mix(color.g, to.g),
                b: mix(color.b, to.b),
                a: 1.,
            }
        })
        .find(|mixed| contrast(hex(*mixed), hex(fill)) >= WCAG_AA)
        .map_or(text, Hsla::from)
}

const STEPS: u32 = 20;
/// The least share of the text in a muted time, in steps.
const MUTED_FROM: u32 = 11;
/// WCAG's contrast for large text and for what is not text to be read.
pub(super) const WCAG_LARGE: f64 = 3.;
const TINT: f32 = 0.08;
/// The same under the pointer.
const LIT_TINT: f32 = 0.14;

fn hex(color: Rgba) -> u32 {
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
}

/// The bubble around the text built now, where the style draws some of it on
/// the bubble itself or in its own colors.
#[derive(Clone, Copy)]
struct Around {
    code: Option<Bubble>,
    code_color: Option<Hsla>,
    /// The style's choice behind `code_color`, for a quote to read again.
    code_choice: CodeColor,
    block: Option<Bubble>,
    block_color: Option<Hsla>,
    block_line: Option<Hsla>,
    preview: Option<Bubble>,
}

impl Around {
    /// What a style draws of code and previews in this `bubble`. A code color
    /// is read on what is right behind it: the code's own fill, or the bubble.
    /// `chip` is what filled inline code stands on ([`code_chip_on`]).
    fn of(sizes: &BubbleSizes, bubble: Bubble, chip: Bubble) -> Self {
        let filled = |fill: Rgba| Bubble {
            fill,
            text: text_bright().into(),
        };
        let code = match sizes.code_fill {
            CodeFill::Filled => chip,
            CodeFill::None => bubble,
        };
        let block = match sizes.code_block_fill {
            CodeFill::Filled => filled(bg_code()),
            CodeFill::None => bubble,
        };
        Self {
            code: (sizes.code_fill == CodeFill::None).then_some(bubble),
            code_color: code.code(sizes.code_color),
            code_choice: sizes.code_color,
            block: (sizes.code_block_fill == CodeFill::None).then_some(bubble),
            block_color: block.code(sizes.code_block_color),
            block_line: (sizes.code_block_line == Shown::Shown).then(|| block.readable(accent())),
            preview: (sizes.preview_fill == PreviewFill::Bubble).then_some(bubble),
        }
    }
}

thread_local! {
    static AROUND: Cell<Around> = const {
        Cell::new(Around {
            code: None,
            code_color: None,
            code_choice: CodeColor::Text,
            block: None,
            block_color: None,
            block_line: None,
            preview: None,
        })
    };
}

/// Puts back what was around before, however the row's builder ends.
pub(in crate::ui) struct InBubble {
    was: Around,
    _surface: OnSurface,
}

impl Drop for InBubble {
    fn drop(&mut self) {
        AROUND.with(|around| around.set(self.was));
    }
}

/// What is built until the result is dropped is in this bubble: its fill
/// for the selection (`selection_ink`), and for what the style draws on it.
pub(in crate::ui) fn enter(look: &BubbleLook, outgoing: bool, cx: &App) -> InBubble {
    let bubble = Bubble::of(look, outgoing, cx);
    let gradient = look
        .out_fill
        .filter(|fill| outgoing && !look.plain && fill.is_gradient());
    let stops: Vec<Rgba> = gradient.map_or_else(
        || vec![bubble.fill],
        |fill| fill.colors().iter().map(|c| gpui_kit::rgb(*c)).collect(),
    );
    let surface = selection_ink::in_bubble(&stops, bubble.text, outgoing && !look.plain);
    // The chip is chosen from the surface, so that is entered first.
    let around = Around::of(&look.sizes, bubble, code_chip_on(bubble));
    InBubble {
        was: AROUND.with(|now| now.replace(around)),
        _surface: surface,
    }
}

/// What inline code with a fill of its own stands on in `bubble`, and the ink
/// there. In an outgoing bubble that is a tint over the bubble
/// (`selection_ink::code_chip`), under the bubble's text.
fn code_chip_on(bubble: Bubble) -> Bubble {
    let chip = selection_ink::over(bubble.fill, selection_ink::code_chip().into());
    let text = match selection_ink::outgoing() {
        true => bubble.text,
        false => text_bright().into(),
    };
    Bubble { fill: chip, text }
}

/// In an outgoing message's quote the inline code stands on the quote's
/// `fill`, not on the bubble, and its color is read there. Call it with the
/// quote's surface entered. Received messages stay as the bubble has them.
pub(super) fn in_quote(fill: Rgba, ink: Hsla) -> Option<InQuote> {
    if !selection_ink::outgoing() {
        return None;
    }
    let was = AROUND.with(Cell::get);
    let quote = Bubble { fill, text: ink };
    let under = match was.code {
        Some(_) => quote,
        None => code_chip_on(quote),
    };
    AROUND.with(|now| {
        now.set(Around {
            code_color: under.code(was.code_choice),
            ..was
        })
    });
    Some(InQuote(was))
}

/// Puts the bubble's own code color back after its quote.
pub(super) struct InQuote(Around);

impl Drop for InQuote {
    fn drop(&mut self) {
        AROUND.with(|around| around.set(self.0));
    }
}

/// The bubble inline code is drawn on without a fill of its own.
pub(super) fn under_code() -> Option<Bubble> {
    AROUND.with(Cell::get).code
}

/// The color of inline code, where the style gives it one.
pub(super) fn code_color() -> Option<Hsla> {
    AROUND.with(Cell::get).code_color
}

/// The bubble a code block is drawn on without a fill of its own.
pub(super) fn under_block() -> Option<Bubble> {
    AROUND.with(Cell::get).block
}

/// The color of a code block's plain text, where the style gives it one.
pub(super) fn block_color() -> Option<Hsla> {
    AROUND.with(Cell::get).block_color
}

/// The color of the line at a code block's left, where it has one.
pub(super) fn block_line() -> Option<Hsla> {
    AROUND.with(Cell::get).block_line
}

/// The bubble a link's preview takes its colors from.
pub(super) fn under_preview() -> Option<Bubble> {
    AROUND.with(Cell::get).preview
}

#[cfg(test)]
#[path = "bubble_ink_tests.rs"]
mod tests;
