//! The limits on every recipe, in every built-in theme:
//!
//! - over flat black, grey, white and saturated backdrops, secondary text
//!   keeps its floor (`text_floor`, 4:1 on cards, bars and dark menus and 3:1
//!   elsewhere, where the theme's grey allows it) at any Frost dial: glass thickens for it;
//! - over the same backdrops primary text keeps 3:1, and 4.5:1 over a mid
//!   grey (mixed content behind the labels) at the reference dials;
//! - over a backdrop its secondary text already reads on, glass is exactly
//!   the look the dials ask for;
//! - media glass, which sits over video that can be a flat white frame,
//!   keeps the full rule over pure black and white by its frost alone. A
//!   role that holds only icons keeps 3:1.
//!
//! (High contrast never draws glass: it resolves to the solid look,
//! `quill::glass::resolve`.)

use super::legible::{SECONDARY_FLOOR, SMALL_TEXT_FLOOR, contrast, fainter, floor_on, luminance};
use super::*;
use crate::ui::app_theme::kit_colors;
use quill::app_theme::BuiltinTheme;

impl GlassRole {
    /// Whether the role carries text (4.5:1) or only icons (3:1).
    fn holds_text(self) -> bool {
        self != GlassRole::MediaIcon
    }

    fn is_media(self) -> bool {
        is_media(self)
    }

    const ALL: [GlassRole; 9] = [
        GlassRole::Menu,
        GlassRole::Panel,
        GlassRole::Card,
        GlassRole::Control,
        GlassRole::MediaIcon,
        GlassRole::MediaText,
        GlassRole::Bar,
        GlassRole::Selection,
        GlassRole::Highlight,
    ];
}

/// The recipe in a theme whose surfaces hold the kit's grey alone.
fn recipe(role: GlassRole, colors: &ThemeColor, t: &GlassTuning) -> LensStyle {
    super::recipe(role, colors, colors.muted_foreground, t)
}

/// The floor of `role`'s secondary text.
fn floor_of(role: GlassRole, colors: &ThemeColor, text: Hsla, tint: Hsla) -> f32 {
    floor_on(text, tint, text_floor(role, is_dark(colors)))
}

/// The labels a recipe has to keep readable: primary text and the
/// secondary text and icons.
#[derive(Clone, Copy, Debug)]
struct Labels {
    primary: Hsla,
    secondary: Hsla,
}

/// The labels `role` draws in a theme.
fn labels(role: GlassRole, colors: &ThemeColor) -> Labels {
    match role {
        GlassRole::Menu | GlassRole::Panel => Labels {
            primary: colors.popover_foreground,
            secondary: colors.muted_foreground,
        },
        GlassRole::Control => Labels {
            primary: colors.foreground,
            secondary: colors.muted_foreground,
        },
        GlassRole::Bar | GlassRole::Card => Labels {
            primary: colors.sidebar_foreground,
            secondary: colors.muted_foreground,
        },
        GlassRole::MediaIcon => Labels {
            primary: gpui_kit::white(),
            secondary: gpui_kit::white(),
        },
        GlassRole::MediaText => Labels {
            primary: gpui_kit::white(),
            secondary: Hsla {
                a: 0.8,
                ..gpui_kit::white()
            },
        },
        GlassRole::Selection => Labels {
            primary: colors.foreground,
            secondary: colors.muted_foreground,
        },
        GlassRole::Highlight => Labels {
            primary: colors.popover_foreground,
            secondary: colors.muted_foreground,
        },
    }
}

/// The colour the middle of the glass settles to over a flat `backdrop`:
/// the frost (thickened for its text, `LensStyle::frost_over`) mixes the tint over it in the sRGB-encoded space the optics
/// work in; tinted glass is its own colour.
fn settled_over(style: &LensStyle, backdrop: Rgba) -> Rgba {
    let tint = Rgba::from(style.color);
    match style.material {
        LensMaterial::Tinted { .. } => Rgba { a: 1.0, ..tint },
        LensMaterial::Clear { .. } => {
            let frost = style.frost_over(backdrop);
            let mix = |b: f32, t: f32| b + (t - b) * frost.clamp(0.0, 1.0);
            Rgba {
                r: mix(backdrop.r, tint.r),
                g: mix(backdrop.g, tint.g),
                b: mix(backdrop.b, tint.b),
                a: 1.0,
            }
        }
    }
}

fn grey(v: f32) -> Rgba {
    Rgba {
        r: v,
        g: v,
        b: v,
        a: 1.0,
    }
}

/// Flat backdrops from black to white, and saturated ones.
fn backdrops() -> Vec<Rgba> {
    let steps = [0.0, 0.25, 0.5, 0.75, 1.0];
    let mut all = Vec::new();
    for r in steps {
        for g in steps {
            for b in steps {
                all.push(Rgba { r, g, b, a: 1.0 });
            }
        }
    }
    all
}

fn frost(style: &LensStyle) -> Option<f32> {
    match style.material {
        LensMaterial::Clear { frost, .. } => Some(frost),
        LensMaterial::Tinted { .. } => None,
    }
}

/// The dials the floors are held at: the shipped look, the references, and
/// no frost at all.
fn dials() -> [(&'static str, GlassTuning); 3] {
    [
        ("shipped", GlassTuning::default()),
        ("reference", GlassTuning::reference()),
        (
            "no frost",
            GlassTuning::default().with(GlassDial::Frost, 0.0),
        ),
    ]
}

/// What the lens's three steps may miss of a floor over a saturated
/// backdrop (over a grey they land on it).
const ROUNDING: f32 = 0.07;

#[test]
fn text_keeps_its_floor_over_every_backdrop() {
    let mut failures = Vec::new();
    for (theme, colors) in themes() {
        for (dial, tuning) in dials() {
            for role in GlassRole::ALL {
                let style = recipe(role, &colors, &tuning);
                let labels = labels(role, &colors);
                let secondary_floor = match role.is_media() {
                    true => 3.0,
                    false => floor_of(role, &colors, labels.secondary, style.color),
                };
                let primary_floor = match role.is_media() && role.holds_text() {
                    true => 4.5,
                    false => 3.0,
                };
                for backdrop in backdrops() {
                    let glass = settled_over(&style, backdrop);
                    let primary = contrast(labels.primary, glass);
                    let secondary = contrast(labels.secondary, glass);
                    if primary < primary_floor || secondary < secondary_floor - ROUNDING {
                        failures.push(format!(
                            "{theme} {dial} {role:?} over {backdrop:?}: primary {primary:.2}:1, \
                             secondary {secondary:.2}:1 of {secondary_floor:.2}"
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Every surface that rests over the wallpaper or the chat keeps 3:1, and the
/// chat list and dark menus more; only a menu's lit row, tinted towards the
/// accent, may ask for less.
#[test]
fn the_secondary_floor_is_above_three_to_one_in_every_theme() {
    for (theme, colors) in themes() {
        for role in GlassRole::ALL {
            if role.is_media() || role == GlassRole::Highlight {
                continue;
            }
            let tint = recipe(role, &colors, &GlassTuning::default()).color;
            let floor = floor_of(role, &colors, colors.muted_foreground, tint);
            match text_floor(role, is_dark(&colors)) == SMALL_TEXT_FLOOR {
                true => assert!(floor >= 3.4, "{theme} {role:?}: {floor}"),
                false => assert_eq!(floor, SECONDARY_FLOOR, "{theme} {role:?}"),
            }
        }
    }
}

/// Quill's own grey in the dark (`chat_theme::text_muted`) is fainter than
/// the kit's: a menu's last line and the chat list, which hold it, keep their
/// floor over a white wallpaper too.
#[test]
fn quill_s_own_grey_keeps_the_floor_where_it_is_the_fainter_one() {
    let colors = ThemeColor::dark();
    let own = Hsla::from(gpui_kit::rgb(0x8b949e));
    for role in [
        GlassRole::Menu,
        GlassRole::Panel,
        GlassRole::Card,
        GlassRole::Bar,
    ] {
        let style = super::recipe(role, &colors, own, &GlassTuning::default());
        assert_eq!(fainter(colors.muted_foreground, own, style.color), own);
        let ratio = contrast(own, settled_over(&style, grey(1.0)));
        assert!(
            ratio >= SMALL_TEXT_FLOOR - ROUNDING,
            "{role:?}: {ratio:.2}:1"
        );
    }
}

#[test]
fn primary_text_keeps_aa_over_mixed_content() {
    for (theme, colors) in themes() {
        for role in GlassRole::ALL {
            let style = recipe(role, &colors, &GlassTuning::reference());
            let ratio = contrast(
                labels(role, &colors).primary,
                settled_over(&style, grey(0.5)),
            );
            let floor = if role.holds_text() { 4.5 } else { 3.0 };
            assert!(ratio >= floor, "{theme} {role:?}: {ratio:.2}:1");
        }
    }
}

/// Where its text reads as it is, glass keeps the look the dials ask for,
/// to the bit; and that is so over every backdrop on the theme's own side
/// of a mid tone, which is what the theme's own wallpapers are.
#[test]
fn glass_over_a_readable_backdrop_is_unchanged() {
    for (theme, colors) in themes() {
        for (dial, tuning) in dials() {
            for role in GlassRole::ALL {
                let style = recipe(role, &colors, &tuning);
                let resting = resting(role, &colors, &tuning);
                assert_eq!(
                    LensStyle {
                        legible: None,
                        ..style
                    },
                    resting,
                    "{theme} {dial} {role:?}: only the legible level is added"
                );
                let labels = labels(role, &colors);
                let floor = floor_of(role, &colors, labels.secondary, style.color);
                for backdrop in backdrops() {
                    let reads =
                        contrast(labels.secondary, settled_over(&resting, backdrop)) >= floor;
                    let on_side = (luminance(labels.secondary.into())
                        < luminance(settled_over(&resting, backdrop)))
                        == (luminance(labels.secondary.into()) < luminance(style.color.into()));
                    if role.is_media() || (reads && on_side) {
                        assert_eq!(
                            Some(style.frost_over(backdrop)),
                            frost(&resting),
                            "{theme} {dial} {role:?} over {backdrop:?}"
                        );
                    }
                }
            }
        }
        // The shipped look, over the theme's own brightness.
        let own = if is_dark(&colors) {
            [0.0, 0.1, 0.2]
        } else {
            [0.8, 0.9, 1.0]
        };
        for role in [GlassRole::Card, GlassRole::Menu, GlassRole::Control] {
            let style = recipe(role, &colors, &GlassTuning::default());
            for v in own {
                assert_eq!(
                    Some(style.frost_over(grey(v))),
                    frost(&style),
                    "{theme} {role:?} over {v}"
                );
            }
        }
    }
}

/// The frost is a function of the backdrop alone, and a small change behind
/// the glass is a small change of the frost: content that moves under it
/// never makes it jump between two thicknesses.
#[test]
fn glass_thickens_without_a_jump() {
    const STEPS: u16 = 1000;
    for (theme, colors) in themes() {
        for role in GlassRole::ALL {
            let style = recipe(role, &colors, &GlassTuning::default());
            let mut before = style.frost_over(grey(0.0));
            for step in 1..=STEPS {
                let now = style.frost_over(grey(f32::from(step) / f32::from(STEPS)));
                assert!(
                    (now - before).abs() < 0.01,
                    "{theme} {role:?} at {step}: {before} to {now}"
                );
                before = now;
            }
        }
    }
}

/// The renderer is told a level only where some backdrop needs more frost,
/// so glass that reads over anything costs no more than before.
#[test]
fn glass_that_always_reads_asks_nothing_of_the_shader() {
    use gpui_kit::{BackdropLens, Bounds, ContentMask, ScaledPixels, size};
    let body = Bounds::new(
        point(ScaledPixels(0.0), ScaledPixels(0.0)),
        size(ScaledPixels(200.0), ScaledPixels(100.0)),
    );
    let side = |role, colors: &ThemeColor| {
        let style = recipe(role, colors, &GlassTuning::default());
        let mask = ContentMask::rect(body);
        BackdropLens::new(body, ScaledPixels(8.0), body, mask, 1.0, &style).legible_side
    };
    let (light, dark) = (ThemeColor::light(), ThemeColor::dark());
    assert_eq!(side(GlassRole::Card, &light), 1.0);
    assert_eq!(side(GlassRole::Card, &dark), -1.0);
    assert_eq!(side(GlassRole::Menu, &light), 0.0);
    assert_eq!(side(GlassRole::MediaText, &dark), 0.0);
}

/// Floating's cards run the window's height: their rim light stays below
/// a menu's, or the edge reads as a glowing frame.
#[test]
fn a_card_keeps_a_quieter_rim_than_a_menu() {
    for colors in [ThemeColor::light(), ThemeColor::dark()] {
        let card = recipe(GlassRole::Card, &colors, &GlassTuning::default());
        let menu = recipe(GlassRole::Menu, &colors, &GlassTuning::default());
        assert!(card.tune.rim < menu.tune.rim && card.tune.fresnel < menu.tune.fresnel);
    }
}

/// The solid selected tab's label stays readable on its accent-leaning
/// capsule.
#[test]
fn the_solid_selection_keeps_its_label_readable() {
    for (theme, colors) in [("light", ThemeColor::light()), ("dark", ThemeColor::dark())] {
        let ratio = contrast(
            colors.tab_active_foreground,
            Rgba::from(selection_fill(&colors)),
        );
        assert!(ratio >= 4.5, "{theme}: {ratio:.2}:1");
    }
}

/// The default dials draw the shipped look; a dial moves every role's
/// value together, and media glass keeps its frost whatever the dial.
#[test]
fn the_dials_scale_the_shipped_look() {
    fn radial(style: &LensStyle) -> Option<f32> {
        match style.material {
            LensMaterial::Clear {
                bend: LensBend::Radial { amount },
                ..
            } => Some(f32::from(amount)),
            _ => None,
        }
    }
    let colors = ThemeColor::light();
    let shipped = GlassTuning::reference();
    let bent = shipped.with(GlassDial::Bend, 160.0);
    let clear = shipped.with(GlassDial::Frost, 0.0);
    assert_eq!(
        radial(&recipe(GlassRole::Menu, &colors, &shipped)),
        Some(BEND)
    );
    assert_eq!(
        radial(&recipe(GlassRole::Bar, &colors, &shipped)),
        Some(BAR_BEND)
    );
    assert_eq!(
        radial(&recipe(GlassRole::Menu, &colors, &bent)),
        Some(BEND * 2.0)
    );
    assert_eq!(
        radial(&recipe(GlassRole::Card, &colors, &bent)),
        Some(CARD_BEND * 2.0)
    );
    assert_eq!(frost(&recipe(GlassRole::Menu, &colors, &clear)), Some(0.0));
    for role in [GlassRole::MediaText, GlassRole::MediaIcon] {
        assert_eq!(
            frost(&recipe(role, &colors, &clear)),
            frost(&recipe(role, &colors, &shipped)),
        );
    }
}

#[test]
fn the_contrast_arithmetic_matches_wcag() {
    let black = Hsla::from(Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let white = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    assert!((contrast(black, white) - 21.0).abs() < 0.01);
}

#[test]
fn light_glass_menus_stay_bright_and_readable_with_default_tuning() {
    let colors = ThemeColor::light();
    let default = GlassTuning::default();
    for role in [GlassRole::Menu, GlassRole::Panel] {
        let style = recipe(role, &colors, &default);
        let label = labels(role, &colors);
        for (name, backdrop) in [
            ("black", grey(0.0)),
            ("mid grey", grey(0.5)),
            ("white", grey(1.0)),
        ] {
            let glass = settled_over(&style, backdrop);
            assert!(
                luminance(glass) > 0.55,
                "{role:?} over {name} too dark: lum={:.3}",
                luminance(glass)
            );
            let primary = contrast(label.primary, glass);
            let secondary = contrast(label.secondary, glass);
            assert!(
                primary >= 4.5,
                "{role:?} over {name}: primary {primary:.2}:1"
            );
            assert!(
                secondary >= 3.0,
                "{role:?} over {name}: secondary {secondary:.2}:1"
            );
        }
        // Fallback quad alpha (0.55 + 0.45 * frost) stays bright over dark content.
        if let LensMaterial::Clear { frost, .. } = style.material {
            assert!(
                0.55 + 0.45 * frost >= 0.90,
                "{role:?} fallback alpha too translucent: {frost}"
            );
        }
    }
}

#[test]
fn dark_glass_menus_keep_dark_surface_with_default_tuning() {
    let colors = ThemeColor::dark();
    let default = GlassTuning::default();
    for role in [GlassRole::Menu, GlassRole::Panel] {
        let style = recipe(role, &colors, &default);
        let label = labels(role, &colors);
        let over_black = settled_over(&style, grey(0.0));
        assert!(
            luminance(over_black) < 0.20,
            "{role:?} dark mode over black too bright: lum={:.3}",
            luminance(over_black)
        );
        let over_mid = settled_over(&style, grey(0.5));
        assert!(
            contrast(label.primary, over_mid) >= 4.5,
            "{role:?} dark mode over mid grey: primary {:.2}:1",
            contrast(label.primary, over_mid)
        );
    }
}

/// The kit's two themes and every built-in one.
fn themes() -> Vec<(String, ThemeColor)> {
    let mut all = vec![
        ("light".to_string(), *ThemeColor::light()),
        ("dark".to_string(), *ThemeColor::dark()),
    ];
    for theme in BuiltinTheme::ALL {
        let mut colors = ThemeColor::default();
        kit_colors::apply(&mut colors, &theme.palette_with_accent(None));
        all.push((format!("{theme:?}"), colors));
    }
    all
}
