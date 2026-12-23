//! UI tests of the message menu's reaction strip, on the reaction chips
//! demo: its animations, the growth under the pointer, and the keys.

use super::reaction_chip_tests::{bounds, frames, open, open_with, play_for, settle};
use crate::ui::app::QuillApp;
use crate::ui::menu_states::MessageMenuState;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use quill::ids::{ChatId, MessageId};
use quill::state::ReactionChoice;
use std::time::Duration;

const CHAT: ChatId = ChatId(11);
const COUNTS: MessageId = MessageId(9_603);

/// Press `key` and let go: a keyboard click completes on key up.
fn press(vcx: &mut VisualTestContext, key: &str) {
    vcx.simulate_keystrokes(key);
    vcx.simulate_event(gpui_kit::KeyUpEvent {
        keystroke: gpui_kit::Keystroke::parse_with_os(key, crate::ui::host_os::HOST_OS)
            .expect("a known key"),
    });
    vcx.run_until_parked();
}

fn open_menu(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            if let Some(session) = app.demo_session.as_mut() {
                crate::ui::demos::reaction_fixtures::seed_reaction_options(session, CHAT, COUNTS);
            }
            app.open_message_menu(
                MessageMenuState {
                    chat_id: CHAT,
                    message_id: COUNTS,
                    position: point(px(500.), px(300.)),
                },
                window,
                cx,
            );
        });
    });
    settle(app, vcx);
}

/// Move both clocks: the clips' and the one growth runs on.
fn advance(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, ms: u64) {
    vcx.executor().advance_clock(Duration::from_millis(ms));
    play_for(app, vcx, Duration::from_millis(ms));
}

fn width(vcx: &mut VisualTestContext, name: &'static str) -> f32 {
    f32::from(bounds(vcx, name).expect(name).size.width)
}

fn hover(vcx: &mut VisualTestContext, name: &'static str) {
    let at = bounds(vcx, name).expect(name).center();
    vcx.simulate_mouse_move(at, None, Modifiers::default());
    frames(vcx);
}

fn chosen(app: &Entity<QuillApp>, vcx: &VisualTestContext, emoji: &str) -> bool {
    app.read_with(vcx, |app, _| {
        app.session()
            .and_then(|s| s.loaded_message(CHAT, COUNTS))
            .is_some_and(|m| m.chosen_reaction(&ReactionChoice::Emoji(emoji.into())))
    })
}

#[gpui_kit::test]
fn the_strips_emoji_appear_once_and_rest(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    open_menu(&app, &mut vcx);
    // The first cell shows its picture at once; the others appear.
    assert!(bounds(&mut vcx, "reaction-art-0-still").is_some());
    assert!(bounds(&mut vcx, "reaction-art-1-appear").is_some());
    advance(&app, &mut vcx, 1_500);
    assert!(bounds(&mut vcx, "reaction-art-1-appear").is_none());
    assert!(bounds(&mut vcx, "reaction-art-1-still").is_some());
    advance(&app, &mut vcx, 1_500);
    assert!(bounds(&mut vcx, "reaction-art-1-appear").is_none(), "once");
}

#[gpui_kit::test]
fn the_cell_under_the_pointer_grows_and_plays(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    open_menu(&app, &mut vcx);
    advance(&app, &mut vcx, 1_500);
    hover(&mut vcx, "reaction-strip-1");
    advance(&app, &mut vcx, 100);
    let midway = width(&mut vcx, "reaction-art-1-select");
    assert!(midway > 26.5 && midway < 32., "{midway}");
    advance(&app, &mut vcx, 150);
    assert!((width(&mut vcx, "reaction-art-1-select") - 26. * 1.24).abs() < 0.6);
    assert!((width(&mut vcx, "reaction-art-0-still") - 26.).abs() < 0.6);
    // Once: it rests while the pointer stays.
    advance(&app, &mut vcx, 1_500);
    assert!(bounds(&mut vcx, "reaction-art-1-select").is_none());
    assert!((width(&mut vcx, "reaction-art-1-still") - 26. * 1.24).abs() < 0.6);
    hover(&mut vcx, "reaction-strip-2");
    advance(&app, &mut vcx, 300);
    assert!((width(&mut vcx, "reaction-art-1-still") - 26.).abs() < 0.6);
}

#[gpui_kit::test]
fn a_resting_strip_asks_for_no_frames(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_with(cx, true);
    open_menu(&app, &mut vcx);
    let tick = |vcx: &mut VisualTestContext| {
        vcx.executor().advance_clock(Duration::from_millis(50));
        vcx.run_until_parked();
        vcx.update(|window, cx| window.simulate_next_frame(cx));
        vcx.run_until_parked();
    };
    for _ in 0..40 {
        tick(&mut vcx);
        app.read_with(&vcx, |app, _| app.players.stickers.settle());
    }
    let _ = crate::ui::frame_clock::take_slice_renders();
    for _ in 0..10 {
        tick(&mut vcx);
    }
    let drawn = crate::ui::frame_clock::take_slice_renders();
    assert_eq!(drawn.get("app").copied().unwrap_or(0), 0, "{drawn:?}");
}

#[gpui_kit::test]
fn under_reduced_motion_the_strip_neither_moves_nor_grows(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    open_menu(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-1-still").is_some());
    hover(&mut vcx, "reaction-strip-1");
    advance(&app, &mut vcx, 300);
    assert!(bounds(&mut vcx, "reaction-art-1-select").is_none());
    assert!((width(&mut vcx, "reaction-art-1-still") - 26.).abs() < 0.6);
}

#[gpui_kit::test]
fn a_window_out_of_focus_leaves_nothing_in_mid_air(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    open_menu(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-1-appear").is_some());
    vcx.deactivate_window();
    settle(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-art-1-appear").is_none());
    assert!(bounds(&mut vcx, "reaction-art-1-still").is_some());
}

#[gpui_kit::test]
fn the_keys_reach_the_strip_and_pick(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    open_menu(&app, &mut vcx);
    advance(&app, &mut vcx, 1_500);
    assert!(!chosen(&app, &vcx, "👍"));
    // Up, from no row, enters the strip; Right moves along it.
    vcx.simulate_keystrokes("up right");
    settle(&app, &mut vcx);
    advance(&app, &mut vcx, 300);
    assert!(width(&mut vcx, "reaction-art-1-select") > 31., "selected");
    press(&mut vcx, "enter");
    settle(&app, &mut vcx);
    assert!(chosen(&app, &vcx, "👍"));
    assert!(
        bounds(&mut vcx, "reaction-flight").is_some(),
        "and it flies"
    );
    assert!(
        bounds(&mut vcx, "reaction-strip-1").is_none(),
        "menu closed"
    );
}

#[gpui_kit::test]
fn down_leaves_the_strip_for_the_menu_and_the_keys_open_the_grid(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    open_menu(&app, &mut vcx);
    let focused = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| {
            app.read_with(cx, |app, _| {
                app.message_ui
                    .menu
                    .open()
                    .and_then(|open| open.strip.focused_target(window))
            })
        })
    };
    vcx.simulate_keystrokes("up end");
    frames(&mut vcx);
    assert_eq!(focused(&app, &mut vcx), Some(7), "the chevron");
    vcx.simulate_keystrokes("down");
    frames(&mut vcx);
    assert_eq!(focused(&app, &mut vcx), None, "a menu row has it");
    vcx.simulate_keystrokes("up end");
    press(&mut vcx, "enter");
    settle(&app, &mut vcx);
    assert!(bounds(&mut vcx, "reaction-grid-0").is_some());
    assert_eq!(focused(&app, &mut vcx), Some(0), "the grid's first cell");
    vcx.simulate_keystrokes("down");
    frames(&mut vcx);
    // The row under the single "recently used" cell.
    assert_eq!(focused(&app, &mut vcx), Some(1));
}

#[gpui_kit::test]
fn a_click_in_the_strip_still_picks(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    open_menu(&app, &mut vcx);
    vcx.update(|window, cx| window.click("reaction-strip-1", cx));
    settle(&app, &mut vcx);
    assert!(chosen(&app, &vcx, "👍"));
}
