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

/// What a filled button of a bot stands on, which it has to be told from.
#[derive(Clone, Copy)]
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
    let depth = match ground {
        ButtonGround::Chat => 0.12,
        ButtonGround::Bubble => 0.22,
    };
    let fill = |deeper: f32| {
        let grey = theme
            .background
            .blend(theme.foreground.opacity(depth + deeper));
        super::chat_palette::service_bg(grey)
    };
    // The kit draws a trace of a button's own color at rest: name the fill.
    button
        .custom(
            ButtonCustomVariant::new(cx)
                .color(fill(0.))
                .foreground(theme.foreground)
                .hover(fill(HOVERED))
                .active(fill(PRESSED)),
        )
        .bg(fill(0.))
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
    use super::BRIGHT;

    #[test]
    fn white_letters_are_read_on_every_bright_circle() {
        for color in BRIGHT {
            let contrast = quill::theme_colorize::contrast(color, 0xffffff);
            assert!(contrast >= 3., "{color:06x} {contrast}");
        }
    }
}
