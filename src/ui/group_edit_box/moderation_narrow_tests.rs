//! The Restrict box at the smallest window, in every language Quill ships, in
//! Classic and Floating; a normal window draws as before.

use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::shell_layout::{WINDOW_MIN_HEIGHT, WINDOW_MIN_WIDTH};
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, Window, px, size,
};
use quill::lang::prefs::{LanguageChoice, build_snapshot};

const LANGUAGES: [&str; 5] = ["en", "it", "ru", "zh-hans", "zh-hant"];

fn speak(language: &str) {
    quill::lang::isolate_thread();
    let choice = LanguageChoice {
        pack_id: language.into(),
        plural_code: language.into(),
        ..Default::default()
    };
    quill::lang::install(Some(build_snapshot(&choice, &[], &[])));
}

fn restrict_box(
    cx: &mut TestAppContext,
    (width, height): (f32, f32),
    floating: bool,
) -> (Entity<QuillApp>, VisualTestContext) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(width), px(height)), move |window, cx| {
        let demo = ScreenshotDemo::named("group-restrict");
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("the app view");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    app.update(&mut vcx, |app, cx| app.set_floating_layout(floating, cx));
    vcx.run_until_parked();
    vcx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    });
    (app, vcx)
}

fn permission(window: &Window, index: usize) -> Bounds<Pixels> {
    let id = gpui_kit::SharedString::from(format!("g1-restrict-permission-{index}"));
    window.find(id).bounds()
}

#[gpui_kit::test]
fn every_label_is_inside_the_narrow_box(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-restrict-narrow");
    cx.update(gpui_kit::init);
    for language in LANGUAGES {
        speak(language);
        for floating in [false, true] {
            let case = format!("{language} floating={floating}");
            let (app, mut vcx) = restrict_box(cx, (WINDOW_MIN_WIDTH, WINDOW_MIN_HEIGHT), floating);
            vcx.update(|window, cx| {
                window.render_frame(cx);
                let area = window.find("dialog-body-scroll").bounds();
                let inside = |what: String, bounds: Bounds<Pixels>| {
                    assert!(
                        bounds.left() >= area.left() && bounds.right() <= area.right(),
                        "{case} {what}: {bounds:?} outside {area:?}"
                    );
                };
                let first = permission(window, 0);
                for index in 0..16 {
                    let bounds = permission(window, index);
                    assert_eq!(bounds.left(), first.left(), "{case}: one column");
                    inside(format!("permission {index}"), bounds);
                }
                for index in 0..5_usize {
                    let choice = window.find(("g1-restrict-until-choice", index)).bounds();
                    inside(format!("duration {index}"), choice);
                }
            });
            app.read_with(&vcx, |app, _| {
                let dialog = app.admin.restrict_dialog.as_ref().expect("the box");
                assert!(
                    crate::ui::group_moderation::more_below(&dialog.scroll),
                    "{case}: the fade says the box goes on"
                );
            });
        }
    }
}

#[gpui_kit::test]
fn a_normal_window_keeps_two_columns_and_one_row_of_tabs(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-restrict-wide");
    cx.update(gpui_kit::init);
    speak("en");
    for floating in [false, true] {
        let (_, mut vcx) = restrict_box(cx, (1400., 1000.), floating);
        vcx.update(|window, cx| {
            window.render_frame(cx);
            let (first, second) = (permission(window, 0), permission(window, 1));
            assert_eq!(first.top(), second.top(), "two to a row");
            assert!(second.left() > first.right());
            assert!(
                window
                    .try_find(("g1-restrict-until-choice", 0_usize))
                    .is_none()
            );
        });
    }
}
