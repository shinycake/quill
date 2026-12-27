//! A profile picture is decoded for the device pixels it is drawn on: at
//! every size, at every scale and wherever in the window it stands.

use super::super::{Sharpness, VariantPick, pick_variant};
use super::drawn_edge;
use gpui_kit::px;

#[test]
fn the_edge_is_the_box_in_device_pixels_less_its_line() {
    assert_eq!(drawn_edge(px(46.), px(1.), 1.), 44);
    assert_eq!(drawn_edge(px(46.), px(0.), 1.), 46);
    assert_eq!(drawn_edge(px(54.), px(1.), 2.), 104);
    // 67.5 pixels are 67, and the line of 1.25 is 1.
    assert_eq!(drawn_edge(px(54.), px(1.), 1.25), 65);
    // A line never vanishes.
    assert_eq!(drawn_edge(px(20.), px(1.), 0.75), 13);
}

#[test]
fn a_larger_decode_does_not_stand_in_for_a_profile_picture() {
    let pick = |loaded: &[u32]| pick_variant(44, loaded, Sharpness::Exact);
    assert_eq!(pick(&[46, 60]), VariantPick::Decode(Some(46)));
    assert_eq!(pick(&[46, 44]), VariantPick::Reuse(44));
}

#[cfg(feature = "demo-capture")]
mod drawn {
    use crate::ui::appearance::test_window::{Named, follow, frames, open_demo};
    use gpui_kit::{Bounds, Pixels, TestAppContext, VisualTestContext, px};

    /// The size of each picture in `area` as it is drawn and as it was
    /// decoded, in device pixels.
    fn pictures(
        vcx: &mut VisualTestContext,
        area: Bounds<Pixels>,
    ) -> Vec<((i32, i32), (i32, i32))> {
        vcx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .rendered_scene()
                .polychrome_sprites
                .iter()
                .filter(|sprite| area.scale(scale).contains(&sprite.bounds.center()))
                .map(|sprite| {
                    let (drawn, tile) = (sprite.bounds.size, sprite.tile.bounds.size);
                    let whole = |side: f32| {
                        assert_eq!(side, side.round(), "on whole pixels");
                        side as i32
                    };
                    (
                        (whole(drawn.width.as_f32()), whole(drawn.height.as_f32())),
                        (i32::from(tile.width), i32::from(tile.height)),
                    )
                })
                .collect()
        })
    }

    /// Every chat's picture in the list, ringed or not, in both looks.
    #[gpui_kit::test]
    fn a_picture_is_decoded_for_the_pixels_it_is_drawn_on(cx: &mut TestAppContext) {
        let _prefs = crate::ui::appearance::own_appearance_prefs("quill-style-prefs-sharp");
        let (app, mut vcx) = open_demo(cx, "ready-showcase", 900.);
        let vcx = &mut vcx;
        let file = Named::new("sharp-pictures");
        for base in ["classic", "floating"] {
            for line in ["shown", "hidden"] {
                file.write(&format!("base: {base}; avatar.line: {line};"));
                follow(&app, vcx, &file);
                for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 3.] {
                    vcx.simulate_scale_factor_change(scale);
                    frames(vcx);
                    frames(vcx);
                    let list = app.read_with(vcx, |app, _| app.chat_list.scroll.bounds());
                    let photos =
                        Bounds::new(list.origin, gpui_kit::size(px(90.), list.size.height));
                    let pictures = pictures(vcx, photos);
                    assert!(pictures.len() > 4, "{} pictures", pictures.len());
                    for (drawn, decoded) in pictures {
                        assert_eq!(drawn, decoded, "{base} {line} at {scale}");
                    }
                }
            }
        }
    }
}
