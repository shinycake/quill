//! UI tests of the effect around an added reaction, on the same demo.

use super::reaction_chip_art::around_head;
use super::reaction_chip_tests::{
    add_thumb, bounds, layer_draws_at_rest, only, open, open_with, play_for,
};
use crate::ui::app::QuillApp;
use gpui_kit::{Entity, TestAppContext, VisualTestContext, px};
use quill::ids::{ChatId, MessageId};
use std::time::Duration;

const CHAT: ChatId = ChatId(11);
const COUNTS: i64 = 9_603;
const AROUND_FILE: i32 = 7_605;

fn played(app: &Entity<QuillApp>, vcx: &VisualTestContext) -> Option<(Duration, Duration)> {
    app.read_with(vcx, |app, _| {
        app.players
            .stickers
            .head_progress(around_head(CHAT, MessageId(COUNTS), "👍", 1), AROUND_FILE)
    })
}

#[gpui_kit::test]
fn an_added_reaction_bursts_around_its_chip_once(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    assert!(bounds(&mut vcx, "reaction-art-9603-0-around").is_none());
    add_thumb(&app, &mut vcx);
    let around = bounds(&mut vcx, "reaction-art-9603-0-around").expect("the effect");
    let chip = bounds(&mut vcx, "reaction-chip-9603-0").expect("the chip");
    assert_eq!(around.size.width, px(64.));
    assert_eq!(around.center().y, chip.center().y);
    assert!(played(&app, &vcx).is_some_and(|(at, total)| at < total));
    play_for(&app, &mut vcx, Duration::from_millis(1500));
    assert!(played(&app, &vcx).is_some_and(|(at, total)| at >= total));
    assert!(
        bounds(&mut vcx, "reaction-art-9603-0-around").is_none(),
        "gone once played"
    );
}

#[gpui_kit::test]
fn the_effect_over_leaves_nothing_ticking(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_with(cx, true);
    only(&app, &mut vcx, &[COUNTS]);
    add_thumb(&app, &mut vcx);
    app.read_with(&vcx, |app, _| app.history.reaction_fly.set(None));
    vcx.executor().advance_clock(Duration::from_secs(2));
    assert_eq!(layer_draws_at_rest(&app, &mut vcx), 0);
}

#[gpui_kit::test]
fn with_effects_off_no_burst(cx: &mut TestAppContext) {
    quill::power_saving::isolate_for_tests();
    let (app, mut vcx) = open(cx);
    quill::power_saving::set(quill::power_saving::Flag::ChatEffects.bit());
    add_thumb(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-9603-0").is_some());
    assert!(bounds(&mut vcx, "reaction-art-9603-0-around").is_none());
}
