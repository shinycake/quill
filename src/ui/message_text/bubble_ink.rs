//! The colors a style chooses among the theme's for what stands in a bubble:
//! the time and its checks (`message.time.color`), code
//! (`message.code.color`, `message.code.fill`) and a link's preview (`message.link_preview.fill`).
//! Each is made darker or lighter until it can be read on the bubble.
#![deny(clippy::indexing_slicing)]

use crate::ui::chat_theme::{
    accent, bg_bubble_incoming, bg_code, fill_muted, success, text_bright,
};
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
#[derive(Clone, Copy, Default)]
struct Around {
    code: Option<Bubble>,
    code_color: Option<Hsla>,
    block: Option<Bubble>,
    block_color: Option<Hsla>,
    block_line: Option<Hsla>,
    preview: Option<Bubble>,
}

impl Around {
    /// What a style draws of code and previews in this `bubble`. A code color
    /// is read on what is right behind it: the code's own fill, or the bubble.
    fn of(sizes: &BubbleSizes, bubble: Bubble) -> Self {
        let filled = |fill: Rgba| Bubble {
            fill,
            text: text_bright().into(),
        };
        let code = match sizes.code_fill {
            CodeFill::Filled => filled(fill_muted()),
            CodeFill::None => bubble,
        };
        let block = match sizes.code_block_fill {
            CodeFill::Filled => filled(bg_code()),
            CodeFill::None => bubble,
        };
        Self {
            code: (sizes.code_fill == CodeFill::None).then_some(bubble),
            code_color: code.code(sizes.code_color),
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
            block: None,
            block_color: None,
            block_line: None,
            preview: None,
        })
    };
}

/// Puts back what was around before, however the row's builder ends.
pub(in crate::ui) struct InBubble(Around);

impl Drop for InBubble {
    fn drop(&mut self) {
        AROUND.with(|around| around.set(self.0));
    }
}

/// What is built until the result is dropped is in this bubble. `None` where
/// the style leaves code and previews as they are.
pub(in crate::ui) fn enter(look: &BubbleLook, outgoing: bool, cx: &App) -> Option<InBubble> {
    let sizes = &look.sizes;
    let plain = sizes.code_fill == CodeFill::Filled
        && sizes.code_block_fill == CodeFill::Filled
        && sizes.code_color == CodeColor::Text
        && sizes.code_block_color == CodeColor::Text
        && sizes.code_block_line == Shown::Hidden
        && sizes.preview_fill == PreviewFill::Own;
    if plain {
        return None;
    }
    let around = Around::of(sizes, Bubble::of(look, outgoing, cx));
    Some(InBubble(AROUND.with(|now| now.replace(around))))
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
