//! UI tests of the outline of your own chip, on the same demo.

use super::reaction_chip_tests::{bounds, only, open, settle};
use gpui_kit::TestAppContext;
use gpui_kit::component::ThemeMode;

const CUSTOM: i64 = 9_602;

fn ringed_in(mode: ThemeMode, cx: &mut TestAppContext) -> bool {
    let (app, mut vcx) = open(cx);
    only(&app, &mut vcx, &[CUSTOM]);
    vcx.update(|window, cx| crate::ui::chat_theme::set_theme_mode(mode, Some(window), cx));
    app.update(&mut vcx, |_, cx| cx.notify());
    settle(&app, &mut vcx);
    bounds(&mut vcx, "reaction-chip-ring-9602-0").is_some()
}

#[gpui_kit::test]
fn your_chip_on_your_own_bubble_is_outlined_on_light(cx: &mut TestAppContext) {
    assert!(ringed_in(ThemeMode::Light, cx));
}

#[gpui_kit::test]
fn on_dark_it_already_has_an_edge(cx: &mut TestAppContext) {
    assert!(!ringed_in(ThemeMode::Dark, cx));
}
