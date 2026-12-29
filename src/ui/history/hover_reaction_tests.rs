//! UI tests of the reaction button on the hovered message, on the reaction
//! chips demo.

use super::reaction_chip_tests::{bounds, frames, open, open_with, play_for, settle};
use crate::ui::app::QuillApp;
use gpui_kit::test::TestWindowExt;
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

fn shows(vcx: &mut VisualTestContext, id: &'static str) -> bool {
    vcx.update(|window, _| window.try_find(id).is_some())
}

/// The button's height, the pointer moved and no time passed.
fn glide(vcx: &mut VisualTestContext, at: gpui_kit::Point<Pixels>) {
    vcx.simulate_mouse_move(at, None, Modifiers::default());
    vcx.run_until_parked();
    vcx.update(|window, cx| window.render_frame(cx));
}

#[gpui_kit::test]
fn the_button_comes_and_goes_with_the_reply_arrow(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = on_message(&mut vcx);
    let arrow = "message-reply-9603";
    assert!(button(&mut vcx).is_none() && !shows(&mut vcx, arrow));
    // No clock moves: the same frames.
    glide(&mut vcx, at);
    glide(&mut vcx, at);
    assert!(shows(&mut vcx, arrow), "the arrow");
    let shown = button(&mut vcx).expect("and the button");
    // Small until the pointer nears it (`ScaleForState`).
    assert!((f32::from(shown.size.width) - 24.).abs() < 0.5, "{shown:?}");
    // At the button the message stays hovered, so both stay.
    glide(&mut vcx, shown.center());
    glide(&mut vcx, shown.center());
    assert!(shows(&mut vcx, arrow) && button(&mut vcx).is_some());
    glide(&mut vcx, point(px(5.), px(5.)));
    glide(&mut vcx, point(px(5.), px(5.)));
    assert!(!shows(&mut vcx, arrow) && button(&mut vcx).is_none());
}

/// A pointer sweeping down the messages' button corners, a move each 8 ms,
/// opens no column.
#[gpui_kit::test]
fn a_fast_pass_over_messages_opens_no_strip(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let corner = show_button(&app, &mut vcx).center();
    let mut over_a_button = 0;
    for step in -60..40 {
        let at = corner + point(px(0.), px(step as f32 * 4.));
        vcx.executor().advance_clock(Duration::from_millis(8));
        glide(&mut vcx, at);
        if let Some(shown) = button(&mut vcx) {
            assert!(shown.size.height <= px(32.), "step {step}: {shown:?}");
            over_a_button += u32::from(shown.contains(&at));
        }
    }
    assert!(
        over_a_button > 3,
        "the pass crossed buttons: {over_a_button}"
    );
}

/// A pick takes the button away until the pointer leaves the message.
#[gpui_kit::test]
fn after_a_pick_the_button_stays_away_from_that_message(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    move_to(&mut vcx, at);
    vcx.simulate_click(at, Modifiers::default());
    settle(&app, &mut vcx);
    let message = on_message(&mut vcx);
    move_to(&mut vcx, message);
    advance(&app, &mut vcx, 400);
    assert!(button(&mut vcx).is_none());
    move_to(&mut vcx, point(px(5.), px(5.)));
    move_to(&mut vcx, message);
    assert!(button(&mut vcx).is_some(), "back on it");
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

/// The cell that holds the reaction is the button's own box, rim and all:
/// laid out inside the rim it sat a point low and right.
#[gpui_kit::test]
fn the_reaction_sits_in_the_middle_of_the_button(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let small = show_button(&app, &mut vcx);
    let near = |a: Bounds<Pixels>, b: Bounds<Pixels>| {
        let off = a.center() - b.center();
        f32::from(off.x).abs() <= 0.5 && f32::from(off.y).abs() <= 0.5
    };
    let cell = bounds(&mut vcx, "hover-reaction-item-0").expect("the cell");
    assert!(near(cell, small), "small: {cell:?} in {small:?}");
    move_to(&mut vcx, small.center());
    advance(&app, &mut vcx, 25);
    advance(&app, &mut vcx, 300);
    let open = button(&mut vcx).expect("open");
    let cell = bounds(&mut vcx, "hover-reaction-item-0").expect("the cell");
    assert!(
        f32::from(cell.center().x - open.center().x).abs() <= 0.5,
        "{cell:?} in {open:?}"
    );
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

/// The file of the demo's `select_animation`.
const SELECT_FILE: i32 = 7_607;
const CUSTOM_ID: i64 = 8_901;

fn height(vcx: &mut VisualTestContext) -> f32 {
    f32::from(button(vcx).expect("the button").size.height)
}

/// Move the timers' clock alone and draw, waiting for no clip.
fn tick(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, ms: u64) {
    vcx.executor().advance_clock(Duration::from_millis(ms));
    app.update(vcx, |_, cx| cx.notify());
    frames(vcx);
}

fn offered(app: &Entity<QuillApp>, vcx: &VisualTestContext) -> bool {
    app.read_with(vcx, |app, _| {
        app.session().is_some_and(|s| {
            s.stickers
                .message_reaction_options
                .state(CHAT, COUNTS)
                .is_some()
        })
    })
}

fn turn_off(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update(vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.settings.media_prefs.corner_reaction = false;
        }
        cx.notify();
    });
    settle(app, vcx);
}

#[gpui_kit::test]
fn settings_cover_the_button_and_take_it_away(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    show_button(&app, &mut vcx);
    app.update(&mut vcx, |app, cx| {
        app.open_settings(None, cx);
        cx.notify();
    });
    settle(&app, &mut vcx);
    assert!(button(&mut vcx).is_none());
    assert!(!offered(&app, &vcx), "dropped, not only hidden");
}

#[gpui_kit::test]
fn the_growing_button_keeps_its_picture(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    // Another size would have to be decoded anew: none can.
    let _release = super::reaction_strip_tests::hold_back(&app, &vcx, SELECT_FILE);
    assert!(bounds(&mut vcx, "reaction-art-0-still").is_some(), "before");
    // Near, not on it: it grows to full size.
    move_to(&mut vcx, at + point(px(23.), px(0.)));
    for _ in 0..3 {
        tick(&app, &mut vcx, 40);
        assert!(bounds(&mut vcx, "reaction-art-0-glyph").is_none());
        assert!(bounds(&mut vcx, "reaction-art-0-still").is_some());
    }
}

#[gpui_kit::test]
fn the_column_stays_shut_once_the_pointer_left_the_button(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    move_to(&mut vcx, at);
    // Still near, no longer on it.
    move_to(&mut vcx, at + point(px(23.), px(0.)));
    advance(&app, &mut vcx, 25);
    advance(&app, &mut vcx, 300);
    assert!(height(&mut vcx) <= 32.);
    move_to(&mut vcx, at);
    vcx.simulate_event(gpui_kit::MouseExitEvent {
        position: at,
        pressed_button: None,
        modifiers: Modifiers::default(),
    });
    frames(&mut vcx);
    advance(&app, &mut vcx, 25);
    assert!(button(&mut vcx).is_none(), "gone with the pointer");
}

#[gpui_kit::test]
fn a_chat_switch_gives_the_options_back(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    show_button(&app, &mut vcx);
    assert!(offered(&app, &vcx));
    app.update(&mut vcx, |app, cx| {
        app.leave_chat_ui(cx);
        cx.notify();
    });
    assert!(!offered(&app, &vcx));
}

#[gpui_kit::test]
fn closing_a_chat_window_gives_the_options_back(cx: &mut TestAppContext) {
    let (app, mut main) = open(cx);
    let mut vcx = super::reaction_strip_tests::open_chat_window(&app, &mut main);
    seed(&app, &mut vcx);
    show_button(&app, &mut vcx);
    assert!(offered(&app, &vcx));
    vcx.update(|window, _| window.remove_window());
    main.run_until_parked();
    settle(&app, &mut main);
    assert!(!offered(&app, &main));
}

#[gpui_kit::test]
fn closing_a_menu_keeps_the_options_another_windows_button_reads(cx: &mut TestAppContext) {
    let (app, mut main) = open(cx);
    let mut vcx = super::reaction_strip_tests::open_chat_window(&app, &mut main);
    seed(&app, &mut vcx);
    show_button(&app, &mut vcx);
    // A chat shows in one window, so the main window's menu on that
    // message is set up directly: one it still held as the chat moved.
    app.update(&mut main, |app, cx| {
        app.message_ui
            .menu
            .open_at(crate::ui::menu_states::MessageMenuState {
                chat_id: CHAT,
                message_id: COUNTS,
                position: point(px(500.), px(200.)),
            });
        app.dismiss_context_menus(cx);
    });
    settle(&app, &mut vcx);
    assert!(
        offered(&app, &vcx),
        "the other window's button lost its options"
    );
}

#[gpui_kit::test]
fn the_full_selector_keeps_the_options_it_reads(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    show_button(&app, &mut vcx);
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_reaction_selector(CHAT, COUNTS, point(px(420.), px(160.)), window, cx);
        });
    });
    turn_off(&app, &mut vcx);
    advance(&app, &mut vcx, 400);
    assert!(button(&mut vcx).is_none());
    assert!(offered(&app, &vcx));
}

/// Point 6: what covers the button takes the pointer from it.
#[gpui_kit::test]
fn a_covered_button_does_not_open(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_reaction_selector(CHAT, COUNTS, point(px(20.), px(20.)), window, cx);
        });
    });
    settle(&app, &mut vcx);
    move_to(&mut vcx, at);
    advance(&app, &mut vcx, 25);
    advance(&app, &mut vcx, 300);
    assert!(button(&mut vcx).is_none_or(|b| b.size.height <= px(32.)));
}

#[gpui_kit::test]
fn a_custom_quick_reaction_leads_even_if_not_listed(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let custom = ReactionChoice::CustomEmoji(CUSTOM_ID);
    app.update(&mut vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.payments.premium_option = Some(true);
            session.stickers.default_reaction = Some(custom.clone());
            if let Some(options) = session
                .stickers
                .message_reaction_options
                .ready_mut(CHAT, COUNTS)
            {
                options.allow_custom_emoji = true;
            }
        }
        cx.notify();
    });
    vcx.update(|window, _| window.set_a11y_forced(true));
    show_button(&app, &mut vcx);
    // The closed button holds the first item alone.
    let tree =
        vcx.update(|window, _| format!("{:?}", window.a11y_tree_snapshot().expect("a tree").nodes));
    let label = quill::lang::tr(quill::lang::keys::Q_MISC_REACT_WITH_CUSTOM_EMOJI);
    assert!(tree.contains(label), "the custom favourite leads");
}

#[gpui_kit::test]
fn a_column_reopened_while_closing_goes_on_from_there(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let column = open_column(&app, &mut vcx);
    let inside = point(column.center().x, column.bottom() - px(10.));
    // Off it, still on the message.
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    advance(&app, &mut vcx, 100);
    let closing = height(&mut vcx);
    assert!(closing > 40. && closing < 132., "{closing}");
    move_to(&mut vcx, inside);
    assert!(height(&mut vcx) > 40., "it does not jump shut");
    advance(&app, &mut vcx, 25);
    advance(&app, &mut vcx, 300);
    assert_eq!(height(&mut vcx), 132.);
}

#[gpui_kit::test]
fn a_closed_column_forgets_how_far_it_was_scrolled(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let column = open_column(&app, &mut vcx);
    let first = bounds(&mut vcx, "hover-reaction-item-2").expect("third");
    vcx.simulate_event(gpui_kit::ScrollEvent {
        position: column.center(),
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(56.))),
        ..Default::default()
    });
    frames(&mut vcx);
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    advance(&app, &mut vcx, 400);
    open_column_again(&app, &mut vcx);
    let again = bounds(&mut vcx, "hover-reaction-item-2").expect("third");
    assert_eq!(again.top(), first.top());
}

fn open_column_again(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    let at = button(vcx).expect("still shown").center();
    move_to(vcx, at);
    advance(app, vcx, 25);
    advance(app, vcx, 300);
}

#[gpui_kit::test]
fn a_screen_reader_keeps_react_on_the_hovered_row(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    vcx.update(|window, _| window.set_a11y_forced(true));
    settle(&app, &mut vcx);
    let label = quill::lang::tr(quill::lang::keys::Q_MEDIA_REACT_2);
    let count = |vcx: &mut VisualTestContext| {
        vcx.update(|window, _| {
            format!("{:?}", window.a11y_tree_snapshot().expect("a tree").nodes)
                .matches(label)
                .count()
        })
    };
    let before = count(&mut vcx);
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    settle(&app, &mut vcx);
    // The row keeps its own, and the button on the corner names its pick.
    assert_eq!(count(&mut vcx), before + 1);
}

/// A screen reader's Click is a mouse click at the node's middle unless the
/// element listens for it: "React" must open the menu, not press whatever
/// lies over it.
#[gpui_kit::test]
fn a_screen_readers_react_opens_the_message_menu(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    vcx.update(|window, _| window.set_a11y_forced(true));
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    settle(&app, &mut vcx);
    let label = quill::lang::tr(quill::lang::keys::Q_MEDIA_REACT_2);
    let react = vcx.update(|window, cx| {
        let more = window.find("message-actions-9603").bounds().center();
        window.draw(cx).clear(cx);
        let tree = window.a11y_tree_snapshot().expect("a tree");
        // Every row has one: the hovered row's is beside its "…".
        tree.nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label))
            .filter_map(|node| Some((node.id, node.bounds?.center())))
            .min_by_key(|(_, center)| {
                let (dx, dy) = (center.x - more.x, center.y - more.y);
                (f32::from(dx).abs() + f32::from(dy).abs()) as i64
            })
            .expect("the hovered row's React")
            .0
    });
    vcx.update(|window, cx| {
        window.simulate_a11y_action(react, gpui_kit::accesskit::Action::Click, None, cx);
    });
    settle(&app, &mut vcx);
    app.read_with(&vcx, |app, _| {
        assert!(app.chat_ui.reply().is_none(), "no reply started");
        assert_eq!(
            app.message_ui.menu.at().map(|menu| menu.message_id),
            Some(COUNTS),
            "the message menu opened"
        );
    });
}

/// Nothing of the column shows outside its rounded shape: the fades over
/// its ends are cut by the shape too (a plain `overflow_hidden` clips to
/// the square).
#[gpui_kit::test]
fn the_fades_keep_inside_the_columns_rounded_ends(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let column = open_column(&app, &mut vcx);
    // Scrolled, so both ends go on.
    vcx.simulate_event(gpui_kit::ScrollEvent {
        position: column.center(),
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(28.))),
        ..Default::default()
    });
    frames(&mut vcx);
    let fades: Vec<f32> = vcx.update(|window, _| {
        let scale = window.scale_factor();
        // `reactionGradientSize` over the column's 36px.
        let (width, height) = (36. * scale, 24. * scale);
        window
            .rendered_scene()
            .quads
            .iter()
            .filter(|quad| {
                (quad.bounds.size.width.0 - width).abs() < 0.5
                    && (quad.bounds.size.height.0 - height).abs() < 0.5
            })
            // How wide the shape that cuts it is (0: not cut).
            .map(|quad| {
                let shape = quad.content_mask.rounded;
                if shape.is_none() {
                    0.
                } else {
                    shape.bounds.size.width.0 / scale
                }
            })
            .collect()
    });
    // Both fades are cut to the shape inside the 1px rim.
    assert_eq!(fades, [34., 34.]);
}

/// The history moving under a pointer at the button lets its row go.
#[gpui_kit::test]
fn a_row_scrolled_from_under_the_button_is_let_go(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    seed(&app, &mut vcx);
    let at = show_button(&app, &mut vcx).center();
    move_to(&mut vcx, at);
    assert!(shows(&mut vcx, "message-reply-9603"));
    app.update(&mut vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("demo session");
        for id in 9_701..9_704 {
            let json = serde_json::json!({"@type": "updateNewMessage", "message": {
                "id": id, "chat_id": CHAT.0, "is_outgoing": false, "date": 1_760_000_100,
                "sender_id": {"@type": "messageSenderUser", "user_id": CHAT.0},
                "content": {"@type": "messageText", "text": {"@type": "formattedText",
                    "text": "pushes the rows up\n\n\n\n", "entities": []}}}});
            let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> =
                app.demo_ui.sink.clone();
            let update =
                quill::telegram::client::copy_and_parse(&json.to_string(), &app.demo_ui.seq, &sink);
            session.apply(update.expect("parses"));
        }
        cx.notify();
    });
    settle(&app, &mut vcx);
    settle(&app, &mut vcx);
    assert!(!shows(&mut vcx, "message-reply-9603"));
}

/// The chat's allowed reactions, as an update says them.
fn allow(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, emoji: &[&str]) {
    app.update(vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("demo session");
        session.stickers.default_reaction = Some(ReactionChoice::Emoji("👍".into()));
        let reactions: Vec<_> = emoji
            .iter()
            .map(|emoji| serde_json::json!({"@type": "reactionTypeEmoji", "emoji": emoji}))
            .collect();
        let json = serde_json::json!({"@type": "updateChatAvailableReactions", "chat_id": CHAT.0,
            "available_reactions": {"@type": "chatAvailableReactionsSome",
                "reactions": reactions, "max_reaction_count": 11}});
        let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
        let update =
            quill::telegram::client::copy_and_parse(&json.to_string(), &app.demo_ui.seq, &sink);
        session.apply(update.expect("parses"));
        cx.notify();
    });
    settle(app, vcx);
}

#[gpui_kit::test]
fn a_chat_with_no_reactions_shows_no_button(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    allow(&app, &mut vcx, &[]);
    let at = on_message(&mut vcx);
    move_to(&mut vcx, at);
    assert!(button(&mut vcx).is_none());
}

/// Before the options answer, the button gives only what the chat allows.
#[gpui_kit::test]
fn the_stand_in_reaction_is_one_the_chat_allows(cx: &mut TestAppContext) {
    for (allowed, given) in [(&["🔥", "👎"], "🔥"), (&["🔥", "👍"], "👍")] {
        let (app, mut vcx) = open(cx);
        vcx.update(|window, _| window.activate_window());
        allow(&app, &mut vcx, allowed);
        let at = on_message(&mut vcx);
        move_to(&mut vcx, at);
        let at = button(&mut vcx).expect("the button").center();
        vcx.simulate_click(at, Modifiers::default());
        frames(&mut vcx);
        assert!(chosen(&app, &vcx, given), "{allowed:?}");
    }
}
