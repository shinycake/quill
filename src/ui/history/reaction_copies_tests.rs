//! UI tests of an added custom emoji reaction: its effect and small copies.

use super::reaction_chip_tests::{bounds, only, open_with, settle};
use super::reaction_copies_paint::COPIES_DRAWN;
use crate::ui::app::QuillApp;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use quill::ids::{ChatId, MessageId};
use quill::state::ReactionChoice;

const CHAT: ChatId = ChatId(11);
const CUSTOM: i64 = 9_602;
const EMOJI: i64 = 8_901;

fn open_custom(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    let (app, mut vcx) = open_with(cx, true);
    only(&app, &mut vcx, &[CUSTOM]);
    vcx.update(|window, _| window.activate_window());
    settle(&app, &mut vcx);
    (app, vcx)
}

fn add(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update(vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("demo");
        session.stickers.reaction_art.added(
            CHAT,
            MessageId(CUSTOM),
            ReactionChoice::CustomEmoji(EMOJI),
        );
        cx.notify();
    });
    settle(app, vcx);
}

/// `ms` of the frame clock.
fn run(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, ms: u64) {
    for _ in 0..ms / 50 {
        app.read_with(vcx, |app, _| app.players.stickers.settle());
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        vcx.run_until_parked();
        vcx.update(|window, cx| window.simulate_next_frame(cx));
        vcx.run_until_parked();
    }
}

fn rebuild(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update(vcx, |_, cx| cx.notify());
    settle(app, vcx);
}

#[gpui_kit::test]
fn an_added_custom_reaction_bursts_and_throws_copies(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_custom(cx);
    add(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-9602-0-around").is_some());
    assert!(bounds(&mut vcx, "reaction-art-9602-0-copies").is_some());
    run(&app, &mut vcx, 400);
    assert!(COPIES_DRAWN.get() > 0, "in the air");
    // The longest lasts 1.4s.
    run(&app, &mut vcx, 1200);
    assert_eq!(COPIES_DRAWN.get(), 0, "all gone");
    rebuild(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-9602-0-around").is_none());
    assert!(bounds(&mut vcx, "reaction-art-9602-0-copies").is_none());
    assert!(
        bounds(&mut vcx, "reaction-art-9602-0").is_some(),
        "the emoji stays"
    );
}

#[gpui_kit::test]
fn with_effects_off_no_copies(cx: &mut TestAppContext) {
    quill::power_saving::isolate_for_tests();
    let (app, mut vcx) = open_custom(cx);
    quill::power_saving::set(quill::power_saving::Flag::ChatEffects.bit());
    add(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-9602-0").is_some());
    assert!(bounds(&mut vcx, "reaction-art-9602-0-around").is_none());
    assert!(bounds(&mut vcx, "reaction-art-9602-0-copies").is_none());
}

#[gpui_kit::test]
fn under_reduced_motion_no_copies(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_custom(cx);
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    add(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-9602-0-around").is_none());
    assert!(bounds(&mut vcx, "reaction-art-9602-0-copies").is_none());
}
