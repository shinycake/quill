//! UI tests of the reaction button on the hovered message, on the reaction
//! chips demo.

use super::reaction_chip_tests::{bounds, frames, open, open_with, play_for, settle};
use crate::ui::app::QuillApp;
use gpui_kit::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px};
use quill::ids::{ChatId, MessageId};
use quill::state::ReactionChoice;
use std::time::Duration;

const CHAT: ChatId = ChatId(11);
const COUNTS: MessageId = MessageId(9_603);

/// The options of the demo's messages, with 👍 as the quick reaction.
fn seed(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    vcx.update(|window, _| window.activate_window());
    app.update(vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.stickers.default_reaction = Some(ReactionChoice::Emoji("👍".into()));
            for message in 9_601..9_605 {
                crate::ui::demos::reaction_fixtures::seed_reaction_options(
                    session,
                    CHAT,
                    MessageId(message),
                );
            }
        }
        cx.notify();
    });
    settle(app, vcx);
}

/// Move both clocks: the timers' and the clips'.
fn advance(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, ms: u64) {
    vcx.executor().advance_clock(Duration::from_millis(ms));
    play_for(app, vcx, Duration::from_millis(ms));
}

fn move_to(vcx: &mut VisualTestContext, at: gpui_kit::Point<Pixels>) {
    vcx.simulate_mouse_move(at, None, Modifiers::default());
    frames(vcx);
}

/// A point of the counts message's bubble.
fn on_message(vcx: &mut VisualTestContext) -> gpui_kit::Point<Pixels> {
    let chip = bounds(vcx, "reaction-chip-9603-0").expect("the chip");
    point(chip.center().x, chip.top() - px(12.))
}

fn button(vcx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    bounds(vcx, "hover-reaction")
}

/// Rest the pointer on the counts message until the button shows.
fn show_button(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Bounds<Pixels> {
    let at = on_message(vcx);
    move_to(vcx, at);
    advance(app, vcx, 300);
    advance(app, vcx, 200);
    button(vcx).expect("the button")
}

/// Point at the button until its column is open.
fn open_column(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Bounds<Pixels> {
    let at = show_button(app, vcx).center();
    move_to(vcx, at);
    advance(app, vcx, 25);
    advance(app, vcx, 300);
    button(vcx).expect("open")
}

fn chosen(app: &Entity<QuillApp>, vcx: &VisualTestContext, emoji: &str) -> bool {
    app.read_with(vcx, |app, _| {
        app.session()
            .and_then(|s| s.loaded_message(CHAT, COUNTS))
            .is_some_and(|m| m.chosen_reaction(&ReactionChoice::Emoji(emoji.into())))
    })
}

#[gpui_kit::test]
fn the_button_waits_for_the_pointer_to_rest(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    advance(&app, &mut vcx, 200);
    assert!(button(&mut vcx).is_none());
    // Moving starts the wait again.
    move_to(&mut vcx, at + point(px(3.), px(0.)));
    advance(&app, &mut vcx, 200);
    assert!(button(&mut vcx).is_none());
    advance(&app, &mut vcx, 150);
    advance(&app, &mut vcx, 200);
    let shown = button(&mut vcx).expect("shown");
    // Small until the pointer nears it (`ScaleForState`).
    assert!((f32::from(shown.size.width) - 24.).abs() < 0.5, "{shown:?}");
}

#[gpui_kit::test]
fn a_click_on_the_button_gives_the_quick_reaction(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    move_to(&mut vcx, at);
    vcx.simulate_click(at, Modifiers::default());
    settle(&app, &mut vcx);
    assert!(chosen(&app, &vcx, "👍"));
    assert!(
        bounds(&mut vcx, "reaction-flight").is_some(),
        "and it flies"
    );
    advance(&app, &mut vcx, 400);
    assert!(button(&mut vcx).is_none(), "gone after the pick");
}

#[gpui_kit::test]
fn pointing_at_the_button_opens_a_column_to_pick_from(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let column = open_column(&app, &mut vcx);
    // 32 and at most 100 more (`reactionCornerAddedHeightMax`).
    assert_eq!(column.size.height, px(132.));
    // The quick reaction first, then the chat's order: ❤, 🔥.
    let third = bounds(&mut vcx, "hover-reaction-item-2").expect("the third");
    assert!(third.top() < column.bottom() - px(56.), "upwards");
    move_to(&mut vcx, third.center());
    advance(&app, &mut vcx, 300);
    assert!(!chosen(&app, &vcx, "🔥"));
    vcx.simulate_click(third.center(), Modifiers::default());
    settle(&app, &mut vcx);
    assert!(chosen(&app, &vcx, "🔥"));
}

#[gpui_kit::test]
fn the_wheel_moves_the_column(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let column = open_column(&app, &mut vcx);
    let before = bounds(&mut vcx, "hover-reaction-item-2").expect("third");
    vcx.simulate_event(gpui_kit::ScrollEvent {
        position: column.center(),
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(28.))),
        ..Default::default()
    });
    frames(&mut vcx);
    let after = bounds(&mut vcx, "hover-reaction-item-2").expect("third");
    assert_eq!((after.top() - before.top()).abs(), px(28.));
}

#[gpui_kit::test]
fn the_button_leaves_after_the_pointer_does(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    show_button(&app, &mut vcx);
    move_to(&mut vcx, point(px(5.), px(5.)));
    advance(&app, &mut vcx, 200);
    assert!(button(&mut vcx).is_some(), "it waits 300ms");
    advance(&app, &mut vcx, 150);
    advance(&app, &mut vcx, 200);
    assert!(button(&mut vcx).is_none());
}

#[gpui_kit::test]
fn the_setting_takes_the_button_away(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    app.update(&mut vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.settings.media_prefs.corner_reaction = false;
        }
        cx.notify();
    });
    settle(&app, &mut vcx);
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    advance(&app, &mut vcx, 500);
    assert!(button(&mut vcx).is_none());
}

#[gpui_kit::test]
fn under_reduced_motion_the_button_neither_grows_nor_eases(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    advance(&app, &mut vcx, 300);
    let shown = button(&mut vcx).expect("shown");
    assert_eq!(shown.size.width, px(36.));
    move_to(&mut vcx, shown.center());
    advance(&app, &mut vcx, 25);
    assert_eq!(button(&mut vcx).expect("open").size.height, px(132.));
}

#[gpui_kit::test]
fn a_resting_button_asks_for_no_frames(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_with(cx, true);
    seed(&app, &mut vcx);
    let tick = |vcx: &mut VisualTestContext| {
        vcx.executor().advance_clock(Duration::from_millis(50));
        vcx.run_until_parked();
        vcx.update(|window, cx| window.simulate_next_frame(cx));
        vcx.run_until_parked();
    };
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    for _ in 0..30 {
        tick(&mut vcx);
        app.read_with(&vcx, |app, _| app.players.stickers.settle());
    }
    assert!(button(&mut vcx).is_some());
    let _ = crate::ui::frame_clock::take_slice_renders();
    for _ in 0..10 {
        tick(&mut vcx);
    }
    let drawn = crate::ui::frame_clock::take_slice_renders();
    assert_eq!(drawn.get("app").copied().unwrap_or(0), 0, "{drawn:?}");
}

#[gpui_kit::test]
fn the_button_replaces_the_one_that_opened_the_menu(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    assert!(bounds(&mut vcx, "message-react-9603").is_none());
    move_to(&mut vcx, at);
    vcx.simulate_click(at, Modifiers::default());
    settle(&app, &mut vcx);
    app.read_with(&vcx, |app, _| {
        assert!(!app.message_ui.menu.is_open(), "it reacts, no menu");
    });
}

#[gpui_kit::test]
fn a_message_with_no_reaction_to_give_gets_no_button(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    app.update(&mut vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.stickers.message_reaction_options.set(
                CHAT,
                COUNTS,
                quill::state::MessageReactionsState::Unavailable,
            );
        }
        cx.notify();
    });
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    advance(&app, &mut vcx, 500);
    assert!(button(&mut vcx).is_none());
}

#[gpui_kit::test]
fn an_open_menu_takes_the_button_away(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let shown = show_button(&app, &mut vcx);
    let at = on_message(&mut vcx);
    vcx.simulate_mouse_down(at, gpui_kit::MouseButton::Right, Modifiers::default());
    settle(&app, &mut vcx);
    app.read_with(&vcx, |app, _| assert!(app.message_ui.menu.is_open()));
    assert!(button(&mut vcx).is_none(), "{shown:?}");
}

#[gpui_kit::test]
fn the_button_works_in_a_chat_window(cx: &mut TestAppContext) {
    let (app, mut main) = open(cx);
    let mut vcx = super::reaction_strip_tests::open_chat_window(&app, &mut main);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    move_to(&mut vcx, at);
    vcx.simulate_click(at, Modifiers::default());
    settle(&app, &mut vcx);
    assert!(chosen(&app, &vcx, "👍"));
}

/// In Saved Messages the reactions are tags, in their own order
/// (`LookupPossibleReactions`): the quick reaction is not moved to the front.
#[gpui_kit::test]
fn saved_messages_tags_keep_their_order(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    app.update(&mut vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.my_user_id = Some(CHAT.0);
        }
        cx.notify();
    });
    settle(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    move_to(&mut vcx, at);
    vcx.simulate_click(at, Modifiers::default());
    settle(&app, &mut vcx);
    assert!(!chosen(&app, &vcx, "👍"), "not the quick reaction");
    // The first offered is ❤, chosen already on this message.
    assert!(!chosen(&app, &vcx, "❤"));
}

#[gpui_kit::test]
fn a_chat_windows_button_goes_when_the_setting_does(cx: &mut TestAppContext) {
    let (app, mut main) = open(cx);
    let mut vcx = super::reaction_strip_tests::open_chat_window(&app, &mut main);
    seed(&app, &mut vcx);
    show_button(&app, &mut vcx);
    app.update(&mut vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.settings.media_prefs.corner_reaction = false;
        }
        cx.notify();
    });
    settle(&app, &mut vcx);
    assert!(button(&mut vcx).is_none());
}
