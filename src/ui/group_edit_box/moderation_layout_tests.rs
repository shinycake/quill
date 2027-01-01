//! The new and changed moderation boxes keep their buttons on screen in
//! every look (layout, material, density, theme), in the smallest window
//! and a wide one.

use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::shell_layout::{WINDOW_MIN_HEIGHT, WINDOW_MIN_WIDTH};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::{Root, ThemeMode};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, px, size};
use quill::density::Density;
use quill::glass::Material;

fn every_look(cx: &mut TestAppContext, demo: &str, buttons: &[&'static str]) {
    let _prefs = own_appearance_prefs(&format!("quill-moderation-looks-{demo}"));
    cx.update(gpui_kit::init);
    for (width, height) in [(WINDOW_MIN_WIDTH, WINDOW_MIN_HEIGHT), (1400., 1000.)] {
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot_in = slot.clone();
        let demo_name = demo.to_string();
        let handle = cx.open_window(size(px(width), px(height)), move |window, cx| {
            let demo = ScreenshotDemo::named(&demo_name);
            let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
            *slot_in.borrow_mut() = Some(view.clone());
            let shell = cx.new(|_| QuillShell::new(view));
            Root::new(shell, window, cx)
        });
        let app = slot.borrow().clone().expect("the app view");
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);
        vcx.update(|_, cx| cx.set_reduce_motion(true));
        vcx.run_until_parked();
        for bits in 0..16_u8 {
            let floating = bits & 1 != 0;
            let glass = bits & 2 != 0;
            let compact = bits & 4 != 0;
            let dark = bits & 8 != 0;
            app.act(&mut vcx, |app, cx| {
                app.set_floating_layout(floating, cx);
                app.set_appearance(cx, |a| {
                    a.material = if glass {
                        Material::Glass
                    } else {
                        Material::default()
                    };
                    a.density = if compact {
                        Density::Compact
                    } else {
                        Density::Standard
                    };
                });
            });
            vcx.update(|window, cx| {
                let mode = if dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                };
                crate::ui::chat_theme::set_theme_mode(mode, Some(window), cx);
            });
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                window.render_frame(cx);
                window.render_frame(cx);
                for id in buttons {
                    let bounds = window.find(*id).bounds();
                    let case = format!(
                        "{demo} {id} {width}x{height} floating={floating} glass={glass} \
                         compact={compact} dark={dark}: {bounds:?}"
                    );
                    assert!(
                        bounds.origin.x >= px(0.) && bounds.origin.y >= px(0.),
                        "{case}"
                    );
                    assert!(bounds.right() <= px(width), "{case}");
                    assert!(bounds.bottom() <= px(height), "{case}");
                }
            });
        }
    }
}

#[gpui_kit::test]
fn the_restrict_box_fits(cx: &mut TestAppContext) {
    every_look(
        cx,
        "group-restrict-muted",
        &["g1-restrict-cancel", "g1-restrict-submit"],
    );
}

#[gpui_kit::test]
fn the_upgrade_warning_fits(cx: &mut TestAppContext) {
    every_look(
        cx,
        "group-restrict-upgrade",
        &["g1-restrict-upgrade-cancel", "g1-restrict-upgrade-confirm"],
    );
}

#[gpui_kit::test]
fn the_selection_box_with_several_senders_fits(cx: &mut TestAppContext) {
    every_look(cx, "group-moderate-selection", &["ok", "cancel"]);
}

#[gpui_kit::test]
fn the_selection_box_with_one_sender_fits(cx: &mut TestAppContext) {
    every_look(cx, "group-moderate-selection-one", &["ok", "cancel"]);
}
