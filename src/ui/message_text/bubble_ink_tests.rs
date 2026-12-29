use super::{Around, Bubble, hex};
use crate::ui::chat_theme::{
    accent, accent_strong, bg_bubble_incoming, bg_code, fill_muted, set_high_contrast,
    set_theme_mode, text_bright, text_on_fill,
};
use gpui_kit::component::ThemeMode;
use gpui_kit::{Hsla, Rgba, TestAppContext};
use quill::style::{BubbleSizes, CodeColor, CodeFill, MetaColor, Shown};
use quill::theme_colorize::{WCAG_AA, contrast};

fn bubbles() -> [Bubble; 2] {
    [
        Bubble {
            fill: bg_bubble_incoming(),
            text: text_bright().into(),
        },
        Bubble {
            fill: accent_strong(),
            text: text_on_fill().into(),
        },
    ]
}

/// Whatever the choice, the time can be read: in light, dark and high
/// contrast, on their bubbles and on ours.
#[gpui_kit::test]
fn every_color_can_be_read_on_every_bubble(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for (mode, high) in [
        (ThemeMode::Light, false),
        (ThemeMode::Dark, false),
        (ThemeMode::Dark, true),
    ] {
        cx.update(|cx| set_theme_mode(mode, None, cx));
        set_high_contrast(high);
        for bubble in bubbles() {
            assert_eq!(bubble.meta(MetaColor::Quiet), None);
            for color in [MetaColor::Text, MetaColor::Accent, MetaColor::Green] {
                let ink = Rgba::from(bubble.meta(color).expect("a color"));
                let read = contrast(hex(ink), hex(bubble.fill));
                let best = contrast(hex(bubble.text.into()), hex(bubble.fill));
                assert!(
                    read >= WCAG_AA.min(best),
                    "{mode:?} {high} {color:?}: {read}"
                );
                // On the text's side of the fill, never on the other.
                let light = |color: Rgba| Hsla::from(color).l > Hsla::from(bubble.fill).l;
                assert_eq!(light(ink), light(bubble.text.into()), "{mode:?} {color:?}");
            }
            let tint = Rgba::from(Hsla::from(bubble.fill).blend(bubble.tint()));
            let label = Rgba::from(bubble.readable_on_tint(accent()));
            let text = contrast(hex(bubble.text.into()), hex(tint));
            assert!(contrast(hex(label), hex(tint)) >= WCAG_AA.min(text));
            assert!(text >= 3.8, "{mode:?} {high}: {text}");
        }
    }
    set_high_contrast(false);
}

/// `muted` is a tint of the bubble: between its fill and its text, readable
/// as a side note, and the text itself in high contrast.
#[gpui_kit::test]
fn muted_is_a_readable_tint_of_the_bubble(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        cx.update(|cx| set_theme_mode(mode, None, cx));
        for bubble in bubbles() {
            let ink = Rgba::from(bubble.meta(MetaColor::Muted).expect("a color"));
            let read = contrast(hex(ink), hex(bubble.fill));
            let full = contrast(hex(bubble.text.into()), hex(bubble.fill));
            assert!(read >= super::WCAG_LARGE.min(full), "{mode:?}: {read}");
            assert!(read < full, "{mode:?}: {read} is not muted beside {full}");
        }
    }
    set_high_contrast(true);
    for bubble in bubbles() {
        assert_eq!(bubble.meta(MetaColor::Muted), Some(bubble.text));
    }
    set_high_contrast(false);
}

/// Code with a fill of its own is read on that fill, not on the bubble: on an
/// outgoing bubble of a light theme the bubble's ink would be near white.
#[gpui_kit::test]
fn code_on_its_own_fill_can_be_read_there(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        cx.update(|cx| set_theme_mode(mode, None, cx));
        let [_, outgoing] = bubbles();
        for color in [CodeColor::Accent, CodeColor::SoftAccent] {
            let mut sizes = BubbleSizes::built_in();
            sizes.code_color = color;
            sizes.code_block_color = color;
            sizes.code_block_line = Shown::Shown;
            let around = Around::of(&sizes, outgoing);
            let read = |ink: Option<Hsla>, fill: Rgba| {
                let ink = Rgba::from(ink.expect("a color"));
                let best = contrast(hex(text_bright()), hex(fill));
                let read = contrast(hex(ink), hex(fill));
                assert!(read >= WCAG_AA.min(best), "{mode:?} {color:?}: {read}");
            };
            read(around.code_color, fill_muted());
            read(around.block_color, bg_code());
            read(around.block_line, bg_code());
            // Without its own fill it is read on the bubble, as before.
            let mut unfilled = sizes;
            unfilled.code_fill = CodeFill::None;
            unfilled.code_block_fill = CodeFill::None;
            let bare = Around::of(&unfilled, outgoing);
            assert_eq!(bare.code_color, outgoing.code(color));
            assert_eq!(bare.block_color, outgoing.code(color));
            assert_eq!(bare.block_line, Some(outgoing.readable(accent())));
        }
    }
}
