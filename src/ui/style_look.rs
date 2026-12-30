//! What the style says about parts whose builders know no window: a bot's
//! buttons, the pills between messages, the star without stars and the circle
//! in place of a missing picture. One style draws every window, so this is set
//! where the appearance is applied, and drawing and measuring both read it.
#![deny(clippy::indexing_slicing)]

use crate::quill_assets::OUTLINED;
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Icon;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::*;
use quill::style::{
    AvatarFill, ButtonsFill, ButtonsPlace, ButtonsWidth, Corner, IconSet, Paddings, ServiceFill,
    Shape, Shown,
};
use quill::theme_colorize::{WCAG_AA, contrast};
use std::cell::Cell;

/// How a bot's buttons are drawn, those under a message and its keyboard's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) struct ButtonsLook {
    pub(in crate::ui) place: ButtonsPlace,
    pub(in crate::ui) width: ButtonsWidth,
    pub(in crate::ui) fill: ButtonsFill,
}

/// The pills with dates and notices.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PillLook {
    size: f32,
    weight: f32,
    padding: Paddings,
    corner: Corner,
    fill: ServiceFill,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Parts {
    buttons: ButtonsLook,
    pill: PillLook,
    star_zero: Shown,
    avatar: AvatarFill,
    /// The set of the chat list's icons, and the one of all others.
    row_icons: IconSet,
    icons: IconSet,
}

impl Parts {
    fn of(shape: &Shape) -> Self {
        Self {
            buttons: ButtonsLook {
                place: shape.message_buttons_place,
                width: shape.message_buttons_width,
                fill: shape.message_buttons_fill,
            },
            pill: PillLook {
                size: shape.service_text_size,
                weight: shape.service_text_weight,
                padding: shape.service_padding,
                corner: shape.service_corner,
                fill: shape.service_fill,
            },
            star_zero: shape.reaction_star_zero,
            avatar: shape.avatar_fill,
            row_icons: shape.chat_list_icon_set,
            icons: shape.icon_set,
        }
    }
}

thread_local! {
    static PARTS: Cell<Option<Parts>> = const { Cell::new(None) };
}

fn look() -> Parts {
    PARTS
        .with(Cell::get)
        .unwrap_or_else(|| Parts::of(quill::style::classic(quill::density::Density::Standard)))
}

/// Draw these parts as `shape` says from now on.
pub(in crate::ui) fn apply(shape: &Shape) {
    PARTS.with(|look| look.set(Some(Parts::of(shape))));
}

/// The buttons under a message.
pub(in crate::ui) fn message_buttons() -> ButtonsLook {
    look().buttons
}

/// Whether the buttons of a message stand in its bubble, where they count for
/// its size and for what shares the time's line.
pub(in crate::ui) fn buttons_in_bubble() -> bool {
    look().buttons.place == ButtonsPlace::InBubble
}

/// Whether a star reaction without stars says so with a 0.
pub(in crate::ui) fn star_zero() -> bool {
    look().star_zero == Shown::Shown
}

/// The circle in place of a missing picture has a strong color. High contrast
/// keeps the soft one, whose letters stand out more.
pub(in crate::ui) fn bright_avatars() -> bool {
    look().avatar == AvatarFill::Bright && !super::chat_theme::high_contrast()
}

/// An icon in a row of the chat list, from the list's own set
/// (`chat_list.icon.set`). The app's hook draws every other icon, and leaves
/// these paths alone.
pub(in crate::ui) fn row_icon(name: IconName) -> Icon {
    let Parts {
        row_icons, icons, ..
    } = look();
    if row_icons == icons {
        return Icon::new(name);
    }
    let path = name.path();
    match row_icons {
        IconSet::Filled => match quill::filled_icons::path_for(&path) {
            Some(filled) => Icon::empty().path(filled),
            None => Icon::new(name),
        },
        IconSet::Outlined => match path.strip_prefix("icons/") {
            Some(icon) => Icon::empty().path(format!("{OUTLINED}{icon}")),
            None => Icon::new(name),
        },
    }
}

/// The corners of a pill whose corners the style leaves.
#[derive(Clone, Copy)]
pub(in crate::ui) enum PillKind {
    /// Round ends: a date.
    Date,
    /// Of 12, as it may have more lines: a notice.
    Notice,
}

/// The text, paddings and corners of a pill between messages.
pub(in crate::ui) fn service_pill<E: Styled>(pill: E, kind: PillKind) -> E {
    let PillLook {
        size,
        weight,
        padding,
        corner,
        ..
    } = look().pill;
    let pill = pill
        .pt(px(padding.top))
        .pr(px(padding.right))
        .pb(px(padding.bottom))
        .pl(px(padding.left))
        .text_size(px(size))
        .font_weight(FontWeight(weight));
    match (corner, kind) {
        (Corner::Pixels(corner), _) => pill.rounded(px(corner)),
        (Corner::Round, _) | (Corner::Auto, PillKind::Date) => pill.rounded_full(),
        (Corner::Auto, PillKind::Notice) => pill.rounded_xl(),
    }
}

/// The fill of such a pill: `own` as it is, or its grey.
pub(in crate::ui) fn service_fill(own: Hsla) -> Hsla {
    match look().pill.fill {
        ServiceFill::Own => own,
        ServiceFill::Neutral => Hsla { s: 0., ..own },
    }
}

/// The fill of a reply strip that lies on the wallpaper: the date pills'
/// (`msgServiceBg`, toned by the wallpaper), opaque over `background`, and
/// moved as far as `text` needs to be read on it.
pub(in crate::ui) fn reply_pill(background: Hsla, secondary: Hsla, text: Hsla) -> Hsla {
    let pill = service_fill(super::chat_palette::service_bg(secondary));
    fill_under(background.blend(pill), text)
}

/// What a filled button of a bot stands on, which it has to be told from.
#[derive(Clone, Copy, Debug)]
pub(in crate::ui) enum ButtonGround {
    /// The chat's background, or the bar of the message field.
    Chat,
    Bubble,
}

/// A bot's button that has no color of its own, with the style's fill.
pub(in crate::ui) fn bot_button(
    button: Button,
    fill: ButtonsFill,
    ground: ButtonGround,
    cx: &App,
) -> Button {
    if fill == ButtonsFill::Own {
        return button;
    }
    let theme = cx.theme();
    let [rest, hover, active] = bot_button_fills(theme.background, theme.foreground, ground);
    // The kit draws a trace of a button's own color at rest: name the fill.
    button
        .custom(
            ButtonCustomVariant::new(cx)
                .color(rest)
                .foreground(theme.foreground)
                .hover(hover)
                .active(active),
        )
        .bg(rest)
}

/// The fills of such a button at rest, under the pointer and pressed: a grey
/// between the theme's `background` and its `text`, in the tone of the
/// wallpaper where the button stands on it. The text is read on each
/// ([`WCAG_AA`]), whatever the wallpaper.
fn bot_button_fills(background: Hsla, text: Hsla, ground: ButtonGround) -> [Hsla; 3] {
    [0., HOVERED, PRESSED].map(|deeper| match ground {
        ButtonGround::Chat => {
            let grey = background.blend(text.opacity(0.12 + deeper));
            fill_under(super::chat_palette::service_bg(grey), text)
        }
        // In a bubble there is no wallpaper to go with.
        ButtonGround::Bubble => fill_under(background.blend(text.opacity(0.22 + deeper)), text),
    })
}

/// `fill`, or as little darker or lighter as `text` needs to be read on it. It
/// goes to black or white, whichever is further from the text: one of the two
/// is far enough from any color.
fn fill_under(fill: Hsla, text: Hsla) -> Hsla {
    let text = rgb_of(text);
    let end = match contrast(text, 0x000000) >= contrast(text, 0xffffff) {
        true => gpui_kit::black(),
        false => gpui_kit::white(),
    };
    (0..=STEPS)
        .map(|step| fill.blend(end.opacity(step as f32 / STEPS as f32)))
        .find(|fill| contrast(rgb_of(*fill), text) >= WCAG_AA)
        .unwrap_or(end)
}

/// The steps from a fill to black or white.
const STEPS: u8 = 50;

/// A color as it is drawn: 0xRRGGBB.
fn rgb_of(color: Hsla) -> u32 {
    let color = Rgba::from(color);
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    (byte(color.r) << 16) | (byte(color.g) << 8) | byte(color.b)
}

/// How much more of the text's color a filled button takes under the pointer,
/// and while it is pressed.
const HOVERED: f32 = 0.05;
const PRESSED: f32 = 0.1;

/// The strong colors of the circles in place of a picture, for the twelve
/// hues a name can have. White letters keep 3:1 on each, enough for their size.
pub(in crate::ui) const BRIGHT: [u32; 12] = [
    0xe0567a, 0xdc5a48, 0xd4681c, 0xbf7c00, 0x6f9420, 0x2f9a59, 0x16988a, 0x1c90b4, 0x3b82de,
    0x6a74e0, 0x9465d6, 0xc257b8,
];

#[cfg(test)]
mod tests {
    use super::{BRIGHT, ButtonGround, bot_button_fills, reply_pill, rgb_of};
    use crate::ui::chat_palette::{ChatPalette, with_palette};
    use gpui_kit::component::theme::ThemeColor;
    use gpui_kit::{Hsla, rgb};
    use quill::app_theme::BuiltinTheme;
    use quill::theme_colorize::{WCAG_AA, contrast};

    #[test]
    fn white_letters_are_read_on_every_bright_circle() {
        for color in BRIGHT {
            let contrast = quill::theme_colorize::contrast(color, 0xffffff);
            assert!(contrast >= 3., "{color:06x} {contrast}");
        }
    }

    const GROUNDS: [ButtonGround; 2] = [ButtonGround::Chat, ButtonGround::Bubble];

    /// The least contrast of `text` on the three fills over a wallpaper.
    fn least(background: Hsla, text: Hsla, ground: ButtonGround, tone: Option<u32>) -> f64 {
        let palette = ChatPalette::build(None, tone, false, 0x0969da, None);
        let fills = with_palette(palette, false, || {
            bot_button_fills(background, text, ground)
        });
        let on = |fill: Hsla| contrast(rgb_of(fill), rgb_of(text));
        fills.map(on).into_iter().fold(f64::MAX, f64::min)
    }

    /// What a window has in `theme`: the kit's own colors, or the palette's.
    fn drawn(theme: BuiltinTheme) -> ThemeColor {
        let mut colors = match theme.is_dark() {
            true => *ThemeColor::dark(),
            false => *ThemeColor::light(),
        };
        if !theme.is_quill() {
            let palette = theme.palette_with_accent(None);
            crate::ui::app_theme::kit_colors::apply(&mut colors, &palette);
        }
        colors
    }

    #[test]
    fn a_reply_pill_is_solid_and_read_on_every_theme_and_wallpaper() {
        let mut themes: Vec<ThemeColor> = BuiltinTheme::ALL.into_iter().map(drawn).collect();
        // High contrast draws the dark kit under white text.
        themes.push(*ThemeColor::dark());
        // A theme file whose greys are too close to its text.
        let mut washed = *ThemeColor::light();
        washed.secondary = Hsla::from(rgb(0x777777)).opacity(0.3);
        washed.foreground = rgb(0x666666).into();
        themes.push(washed);
        for colors in themes {
            for tone in [
                None,
                Some(0x000000),
                Some(0xffffff),
                Some(0x2e7d32),
                Some(0xf06292),
            ] {
                let palette = ChatPalette::build(None, tone, false, 0x0969da, None);
                let fill = with_palette(palette, false, || {
                    reply_pill(colors.background, colors.secondary, colors.foreground)
                });
                assert_eq!(fill.a, 1., "nothing of the wallpaper shows through");
                let read = contrast(rgb_of(fill), rgb_of(colors.foreground));
                assert!(read >= WCAG_AA, "{tone:?} {read}");
            }
        }
    }

    #[test]
    fn a_filled_button_is_read_on_every_wallpaper() {
        for name in BuiltinTheme::ALL {
            let theme = drawn(name);
            for tone in [
                None,
                Some(0xffe600),
                Some(0x70e000),
                Some(0x00d4ff),
                Some(0x88b473),
            ] {
                for ground in GROUNDS {
                    let least = least(theme.background, theme.foreground, ground, tone);
                    assert!(least >= WCAG_AA, "{name:?} {tone:06x?} {ground:?} {least}");
                }
            }
        }
    }

    /// A theme's text may be anything between black and white.
    #[test]
    fn a_filled_button_is_read_with_any_text() {
        for text in [0x767676, 0x0000ff, 0xff0000, 0x808000, 0x7f7fff] {
            for background in [0x000000, 0x777777, 0xffffff] {
                for ground in GROUNDS {
                    let (background, text) = (rgb(background).into(), rgb(text).into());
                    let least = least(background, text, ground, Some(0xffe600));
                    assert!(least >= WCAG_AA, "{text:?} {background:?} {least}");
                }
            }
        }
    }

    /// Where nothing is in the way the three states are the plain greys, apart
    /// from each other.
    #[test]
    fn a_plain_filled_button_keeps_its_greys() {
        for theme in [ThemeColor::light(), ThemeColor::dark()] {
            for (ground, depth) in GROUNDS.into_iter().zip([0.12, 0.22]) {
                let fills = bot_button_fills(theme.background, theme.foreground, ground);
                for (fill, deeper) in fills.into_iter().zip([0., 0.05, 0.1]) {
                    let grey = theme.foreground.opacity(depth + deeper);
                    assert_eq!(rgb_of(fill), rgb_of(theme.background.blend(grey)));
                }
            }
        }
    }
}
