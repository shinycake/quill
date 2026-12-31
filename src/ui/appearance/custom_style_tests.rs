//! The Custom Style switch at the bottom of Appearance, in the drawn window:
//! off until used, on for who had a style, and what it opens and hides.

use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::layout_style::LayoutStyle;
use quill::settings_catalog::Page;
use quill::style::start::StartWith;
use quill::style::store;

/// Every control of the styles, as the section draws them with one chosen.
const CONTROLS: [&str; 6] = [
    "style-option-Flat",
    "style-import",
    "style-new-classic",
    "style-new-floating",
    "style-show-file",
    "style-remove",
];

fn open(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    quill::settings::use_isolated_app_root(quill::scratch::process_dir("quill-custom-style"));
    cx.update(gpui_kit::init);
    crate::ui::interface_zoom::set_initial_zoom(1.);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named("ready-chats");
    let handle = cx.open_window(size(px(1200.), px(4000.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut vcx);
    app.update(&mut vcx, |app, cx| {
        app.open_settings(Some(Page::Appearance), cx);
    });
    frames(&mut vcx);
    (app, vcx)
}

fn frames(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

fn exists(vcx: &mut VisualTestContext, id: &'static str) -> bool {
    vcx.debug_bounds(id).is_some() || vcx.update(|window, _| window.try_find(id).is_some())
}

/// A style in the folder, as an import leaves it.
fn keep_a_style(body: &str) {
    let folder = QuillApp::styles_folder();
    std::fs::create_dir_all(&folder).expect("dir");
    let text = format!("format: 1; name: \"Flat\"; {body}");
    std::fs::write(store::path(&folder, "Flat"), text).expect("written");
}

fn flip(vcx: &mut VisualTestContext) {
    vcx.update(|window, cx| window.click("appearance-custom-style", cx));
    frames(vcx);
}

#[gpui_kit::test]
fn a_fresh_start_shows_no_style_controls(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-custom-style-fresh");
    keep_a_style("");
    let (app, mut vcx) = open(cx);
    let vcx = &mut vcx;
    assert!(exists(vcx, "custom-style-section"));
    assert!(exists(vcx, "layout-option-floating"));
    for id in CONTROLS.iter().chain(&["style-copy-prompt"]) {
        assert!(!exists(vcx, id), "{id} shows while off");
    }
    app.read_with(vcx, |app, _| assert!(!app.appearance.custom_style_on()));
}

#[gpui_kit::test]
fn who_had_a_style_keeps_it_and_off_keeps_the_file(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-custom-style-older");
    keep_a_style("base: floating; chat_row.height: 90;");
    // Settings written before the switch.
    let prefs = quill::settings::AppearancePrefs {
        layout: LayoutStyle::Floating,
        style_name: Some("Flat".into()),
        ..Default::default()
    };
    quill::settings::save_appearance_prefs(&QuillApp::appearance_paths(), &prefs);
    let (app, mut vcx) = open(cx);
    let vcx = &mut vcx;
    let row =
        |vcx: &mut VisualTestContext| app.read_with(vcx, |app, _| app.shape().chat_row_height);
    assert_eq!(row(vcx), 90.);
    for id in CONTROLS.iter().chain(&["style-copy-prompt"]) {
        assert!(exists(vcx, id), "{id} is missing while on");
    }

    flip(vcx);
    assert_eq!(row(vcx), 72., "Floating's own rows");
    for id in CONTROLS.iter().chain(&["style-copy-prompt"]) {
        assert!(!exists(vcx, id), "{id} shows while off");
    }
    assert!(store::path(&QuillApp::styles_folder(), "Flat").exists());
    // Choosing a built-in layout meanwhile keeps the style waiting.
    app.update(vcx, |app, cx| app.choose_layout(LayoutStyle::Classic, cx));
    frames(vcx);
    assert_eq!(row(vcx), 64.);
    let stored = QuillApp::load_appearance();
    assert_eq!(stored.style_name.as_deref(), Some("Flat"));
    assert_eq!(stored.custom_style, Some(false));

    flip(vcx);
    assert_eq!(row(vcx), 90.);
    assert!(exists(vcx, "style-option-Flat"));
}

#[gpui_kit::test]
fn the_setup_prompt_is_copied(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-custom-style-prompt");
    let (_app, mut vcx) = open(cx);
    let vcx = &mut vcx;
    flip(vcx);
    vcx.update(|window, cx| window.click("style-copy-prompt", cx));
    frames(vcx);
    let copied = vcx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, Some(quill::agent::cli::style_setup_prompt()));
    let copied = copied.unwrap_or_default();
    for part in ["install-style-skill --print", "check-style", "Ask me"] {
        assert!(copied.contains(part), "{part}: {copied}");
    }
}

/// Floating's preview holds its messages in the middle of the chat, Classic's
/// at its edges.
#[gpui_kit::test]
fn the_floating_preview_centres_its_messages(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-custom-style-preview");
    let (_app, mut vcx) = open(cx);
    let vcx = &mut vcx;
    let mut margins = |tile: &'static str, incoming: &'static str, outgoing: &'static str| {
        let tile = vcx.debug_bounds(tile).expect("tile");
        let left = vcx.debug_bounds(incoming).expect("incoming");
        let right = vcx.debug_bounds(outgoing).expect("outgoing");
        // The chat pane starts after the list, 340 of the 1200 modelled.
        let chat = tile.left() + tile.size.width * (340. / 1200.);
        (left.left() - chat, tile.right() - right.right())
    };
    let classic = margins(
        "layout-option-classic",
        "miniature-classic-incoming",
        "miniature-classic-outgoing",
    );
    let floating = margins(
        "layout-option-floating",
        "miniature-floating-incoming",
        "miniature-floating-outgoing",
    );
    assert!((floating.0 - floating.1).abs() < px(6.), "{floating:?}");
    assert!(
        floating.0 > classic.0 + px(8.) && floating.1 > classic.1 + px(8.),
        "classic {classic:?}, floating {floating:?}"
    );
}

/// Started with Classic, the switch is a choice again: what it turns on shows.
#[gpui_kit::test]
fn the_switch_ends_a_start_with_classic(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-custom-style-classic");
    keep_a_style("base: floating; chat_row.height: 90;");
    let (app, mut vcx) = open(cx);
    let vcx = &mut vcx;
    let row =
        |vcx: &mut VisualTestContext| app.read_with(vcx, |app, _| app.shape().chat_row_height);
    app.update(vcx, |app, cx| app.choose_style("Flat".into(), cx));
    frames(vcx);
    assert_eq!(row(vcx), 90.);
    // As `--start-classic` leaves it.
    app.update(vcx, |app, cx| app.start_with_classic(cx));
    frames(vcx);
    assert_eq!(row(vcx), 64.);

    flip(vcx);
    assert_eq!(row(vcx), 72., "off: the layout under the style");
    app.read_with(vcx, |app, _| {
        assert_eq!(app.appearance.start_with, StartWith::Stored);
    });
    flip(vcx);
    assert_eq!(row(vcx), 90., "on: the style");
}
