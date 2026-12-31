//! The tag filter of Saved Messages with real clicks, over a demo history
//! long enough to scroll.

use super::{Held, TagPlace};
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::saved_sublists::SavedMode;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Entity, Focusable as _, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, px, size,
};
use quill::density::Density;
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::ids::{ChatId, ChatMessage, MessageId};
use quill::layout_style::LayoutStyle;
use quill::telegram::client::copy_and_parse;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

/// The demo chat, made Saved Messages by `open`.
const CHAT: ChatId = ChatId(11);
/// The messages added here: 9701 to 9760, the even ones tagged 👍 ("work").
const FIRST: i64 = 9_701;
const LAST: i64 = 9_760;
/// The one tagged with a tag that has no name.
const UNNAMED: i64 = 9_751;

fn apply(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, update: serde_json::Value) {
    app.update(vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("demo session");
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let seq = AtomicU64::new(session.last_seq + 1);
        let json = update.to_string();
        session.apply(copy_and_parse(&json, &seq, &sink).expect("parses"));
        cx.notify();
    });
}

fn message(id: i64, tag: Option<&str>, sending: bool) -> serde_json::Value {
    let reactions: Vec<_> = tag
        .iter()
        .map(|emoji| {
            serde_json::json!({"@type": "messageReaction",
                "type": {"@type": "reactionTypeEmoji", "emoji": emoji},
                "total_count": 1, "is_chosen": true, "recent_sender_ids": []})
        })
        .collect();
    let mut message = serde_json::json!({
        "id": id, "chat_id": CHAT.0, "is_outgoing": true, "date": 1_760_000_100,
        "sender_id": {"@type": "messageSenderUser", "user_id": CHAT.0},
        "content": {"@type": "messageText",
            "text": {"@type": "formattedText", "text": format!("Note {id}"), "entities": []}},
        "interaction_info": {"@type": "messageInteractionInfo", "view_count": 0,
            "forward_count": 0, "reactions": {"@type": "messageReactions",
            "reactions": reactions, "are_tags": true, "paid_reactors": [],
            "can_get_added_reactions": false}}});
    if sending {
        message["sending_state"] = serde_json::json!({"@type": "messageSendingStatePending"});
    }
    serde_json::json!({"@type": "updateNewMessage", "message": message})
}

fn open(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    quill::power_saving::isolate_for_tests();
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(800.)), move |window, cx| {
        let view = cx.new(|cx| {
            let demo = ScreenshotDemo::named("ready-reaction-chips");
            QuillApp::new_with_demo(window, cx, None, Some(demo))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let focus = view.focus_handle(cx);
        window.focus(&focus, cx);
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut vcx);
    // The demo chat becomes Saved Messages, with one named tag.
    apply(
        &app,
        &mut vcx,
        serde_json::json!({"@type": "updateOption", "name": "my_id",
            "value": {"@type": "optionValueInteger", "value": CHAT.0.to_string()}}),
    );
    apply(
        &app,
        &mut vcx,
        serde_json::json!({"@type": "updateSavedMessagesTags", "saved_messages_topic_id": 0,
            "tags": {"@type": "savedMessagesTags", "tags": [{"@type": "savedMessagesTag",
                "tag": {"@type": "reactionTypeEmoji", "emoji": "👍"},
                "label": "work", "count": 30}]}}),
    );
    apply(
        &app,
        &mut vcx,
        serde_json::json!({"@type": "updateOption", "name": "is_premium",
            "value": {"@type": "optionValueBoolean", "value": true}}),
    );
    for id in FIRST..=LAST {
        let tag = match id {
            UNNAMED => Some("🦄"),
            _ if id % 2 == 0 => Some("👍"),
            _ => None,
        };
        apply(&app, &mut vcx, message(id, tag, false));
    }
    settle(&mut vcx);
    (app, vcx)
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// Past the crossing and whatever a landing corrects.
fn settle(vcx: &mut VisualTestContext) {
    frames(vcx);
    vcx.executor().advance_clock(Duration::from_millis(400));
    frames(vcx);
}

fn mode(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<SavedMode> {
    app.read_with(vcx, |app, _| app.saved_mode())
}

/// Where `id`'s row starts on the screen.
fn row_on_screen(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, id: i64) -> f32 {
    app.update(vcx, |_, _| {
        let at = ChatMessage::new(CHAT, MessageId(id));
        let row = crate::ui::vanish::painted_now(at).expect("painted").0;
        f32::from(row.top())
    })
}

/// How far below the view's top `id`'s row starts.
fn row_top(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, id: i64) -> Option<f32> {
    app.update(vcx, |app, _| {
        let view = app.history.viewport.get()?.readable;
        let at = ChatMessage::new(CHAT, MessageId(id));
        let row = crate::ui::vanish::painted_now(at)?.0;
        Some(f32::from(row.top() - view.top()))
    })
}

/// A tagged message whose chip is in the upper middle of the view, so that
/// there is room to keep it there.
fn chip(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> (i64, &'static str) {
    let id = (FIRST..=LAST)
        .filter(|id| id % 2 == 0)
        .find(|id| {
            // Drawn in this window now, in the upper part of the view.
            let chip = format!("reaction-chip-{id}-0").leak();
            row_top(app, vcx, *id).is_some_and(|top| top > 60. && top < 420.)
                && vcx.debug_bounds(chip).is_some()
        })
        .expect("a tagged message in view");
    (id, format!("reaction-chip-{id}-0").leak())
}

/// The reader scrolls back, so that plenty of tagged messages follow
/// whatever is clicked then.
fn scroll_back(vcx: &mut VisualTestContext) {
    let view = vcx
        .debug_bounds("conversation-composer-row")
        .expect("the pane");
    vcx.simulate_event(gpui_kit::ScrollEvent {
        position: gpui_kit::point(view.center().x, px(300.)),
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(1500.))),
        ..Default::default()
    });
    settle(vcx);
}

fn click(vcx: &mut VisualTestContext, selector: &'static str) {
    let at = vcx.debug_bounds(selector).expect(selector).center();
    vcx.simulate_click(at, Modifiers::default());
    settle(vcx);
}

fn composer(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> (bool, String, bool) {
    let shown = app.read_with(vcx, |app, _| app.composer_available(app.pane_mode()));
    let (text, focused) = vcx.update(|window, cx| {
        let composer = &app.read(cx).composer;
        (
            composer.read(cx).value().to_string(),
            composer.focus_handle(cx).is_focused(window),
        )
    });
    (shown, text, focused)
}

fn draft(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, text: &str) {
    app.update_in(vcx, |app, window, cx| {
        app.composer.update(cx, |input, cx| input.focus(window, cx));
    });
    frames(vcx);
    vcx.simulate_input(text);
    frames(vcx);
}

#[gpui_kit::test]
fn the_composer_and_its_draft_stay_through_the_filter(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    draft(&app, &mut vcx, "half a thought");
    let before = composer(&app, &mut vcx);
    assert_eq!(before, (true, "half a thought".to_string(), true));
    let (_, chip) = chip(&app, &mut vcx);
    click(&mut vcx, chip);
    assert_eq!(mode(&app, &mut vcx), Some(SavedMode::Tag));
    assert_eq!(composer(&app, &mut vcx), before, "while filtered");
    click(&mut vcx, chip);
    assert_eq!(mode(&app, &mut vcx), None, "the same tag again");
    assert_eq!(composer(&app, &mut vcx), before, "after");
}

#[gpui_kit::test]
fn the_clicked_message_stays_where_it_was_both_ways(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    scroll_back(&mut vcx);
    let (id, chip) = chip(&app, &mut vcx);
    let before = row_top(&app, &mut vcx, id).expect("on screen");
    let screen = row_on_screen(&app, &mut vcx, id);
    click(&mut vcx, chip);
    let now = row_on_screen(&app, &mut vcx, id);
    assert!((now - screen).abs() <= 1., "on screen: {screen} to {now}");
    let filtered = row_top(&app, &mut vcx, id).expect("still on screen");
    assert!((filtered - before).abs() <= 1., "{before} to {filtered}");
    assert_eq!(
        app.read_with(&vcx, |app, _| app.chat_ui.tag_place),
        TagPlace::Filtered(Held {
            message: MessageId(id),
            from_top: before
        })
    );
    // All three ways back: the same tag, Escape, and the last tag removed.
    click(&mut vcx, chip);
    let back = row_top(&app, &mut vcx, id).expect("on screen");
    assert!((back - before).abs() <= 1., "{before} to {back}");

    click(&mut vcx, chip);
    vcx.simulate_keystrokes("escape");
    settle(&mut vcx);
    assert_eq!(mode(&app, &mut vcx), None, "Escape");
    let back = row_top(&app, &mut vcx, id).expect("on screen");
    assert!((back - before).abs() <= 1., "Escape: {before} to {back}");
}

#[gpui_kit::test]
fn the_header_says_what_is_shown(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let status = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.update(vcx, |app, _| app.saved_tag_status().map(|(line, _)| line))
    };
    let (_, chip) = chip(&app, &mut vcx);
    click(&mut vcx, chip);
    let tagged = (FIRST..=LAST).filter(|id| id % 2 == 0).count();
    // The demo's own messages may carry the tag too.
    let line = status(&app, &mut vcx).expect("filtered");
    let count: usize = line
        .strip_suffix(" messages tagged")
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{line}"));
    assert!(count >= tagged, "{line}");
    assert!(
        vcx.debug_bounds("saved-filter-tag").is_some(),
        "its picture"
    );
    click(&mut vcx, chip);
    assert_eq!(status(&app, &mut vcx), None);

    // A tag with no name is its picture alone, never "Tag tag".
    app.update(&mut vcx, |app, cx| {
        let tag = quill::telegram::envelope::ReactionType::emoji("🦄");
        app.click_saved_tag(tag, None, cx);
    });
    settle(&mut vcx);
    assert_eq!(status(&app, &mut vcx).as_deref(), Some("1 message tagged"));
}

#[gpui_kit::test]
fn a_tags_label_says_what_a_click_and_a_right_click_do(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let (_, chip) = chip(&app, &mut vcx);
    vcx.update(|window, _| window.set_a11y_forced(true));
    settle(&mut vcx);
    let says = |vcx: &mut VisualTestContext, label: &str| {
        vcx.update(|window, _| {
            format!("{:?}", window.a11y_tree_snapshot().expect("a tree").nodes).contains(label)
        })
    };
    let show = "👍 1. Show messages with this tag. Right-click to remove it.";
    let all = "👍 1. Show all messages. Right-click to remove the tag.";
    assert!(says(&mut vcx, show));
    assert!(!says(&mut vcx, all));
    click(&mut vcx, chip);
    assert!(says(&mut vcx, all));
    assert!(!says(&mut vcx, show));
}

/// The filter's crossing runs on the test clock, and with motion reduced
/// there is none: the message keeps its place all the same.
#[gpui_kit::test]
fn the_views_cross_unless_motion_is_off(cx: &mut TestAppContext) {
    let _motion = crate::ui::surface_reveal::enable_test_motion();
    for reduced in [false, true] {
        let (app, mut vcx) = open(cx);
        vcx.update(|window, cx| {
            window.activate_window();
            cx.set_reduce_motion(reduced);
        });
        frames(&mut vcx);
        let crossing = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
            app.read_with(vcx, |app, _| app.history.saved_cross.crossing().is_some())
        };
        scroll_back(&mut vcx);
        let (id, chip) = chip(&app, &mut vcx);
        let before = row_top(&app, &mut vcx, id).expect("on screen");
        let at = vcx.debug_bounds(chip).expect("the chip").center();
        vcx.simulate_click(at, Modifiers::default());
        frames(&mut vcx);
        assert_eq!(crossing(&app, &mut vcx), !reduced, "reduced {reduced}");
        settle(&mut vcx);
        assert!(!crossing(&app, &mut vcx), "it ends");
        let after = row_top(&app, &mut vcx, id).expect("on screen");
        assert!((after - before).abs() <= 1., "{before} to {after}");
    }
}

#[gpui_kit::test]
fn a_send_leaves_the_filter_and_shows_the_message(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let (_, chip) = chip(&app, &mut vcx);
    click(&mut vcx, chip);
    draft(&app, &mut vcx, "a new note");
    // What TDLib tells of a message this client is sending.
    apply(&app, &mut vcx, message(9_999, None, true));
    settle(&mut vcx);
    assert_eq!(mode(&app, &mut vcx), None);
    let new = row_top(&app, &mut vcx, 9_999).expect("the new message is on screen");
    let previous = row_top(&app, &mut vcx, LAST).expect("after the last one");
    assert!(new > previous && new > 300., "at the bottom: {new}");
    assert!(composer(&app, &mut vcx).0);
}

/// A message from another of the user's devices arrives already sent: the
/// filter stays.
#[gpui_kit::test]
fn a_message_from_elsewhere_keeps_the_filter(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let (_, chip) = chip(&app, &mut vcx);
    click(&mut vcx, chip);
    apply(&app, &mut vcx, message(9_999, None, false));
    settle(&mut vcx);
    assert_eq!(mode(&app, &mut vcx), Some(SavedMode::Tag));
}

#[gpui_kit::test]
fn removing_tags_in_the_filter_lets_messages_go(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    app.update(&mut vcx, |app, cx| {
        let tag = quill::telegram::envelope::ReactionType::emoji("🦄");
        app.click_saved_tag(tag, None, cx);
    });
    settle(&mut vcx);
    let shown = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| {
            app.saved_history().map_or(0, |(_, h)| h.messages.len())
        })
    };
    assert_eq!(shown(&app, &mut vcx), 1);
    // The chosen tag picked again takes it off, as in the message's menu.
    app.update(&mut vcx, |app, cx| {
        let choice = quill::state::ReactionChoice::Emoji("🦄".into());
        app.toggle_reaction(CHAT, MessageId(UNNAMED), choice, cx);
    });
    settle(&mut vcx);
    assert_eq!(mode(&app, &mut vcx), None, "the last one closes the filter");
    assert!(composer(&app, &mut vcx).0);
}

/// Reacting, from the menu's strip, never opens the filter or takes the
/// composer: a reaction in Saved Messages is a tag.
#[gpui_kit::test]
fn adding_and_removing_a_reaction_keeps_the_view(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    draft(&app, &mut vcx, "kept");
    let id = LAST - 1;
    for _ in 0..2 {
        let row = format!("reaction-strip-{}", 1);
        let at = app
            .update(&mut vcx, |_, _| {
                let at = ChatMessage::new(CHAT, MessageId(id));
                crate::ui::vanish::painted_now(at).and_then(|p| p.1)
            })
            .expect("the bubble")
            .center();
        vcx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        vcx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        frames(&mut vcx);
        app.update(&mut vcx, |app, cx| {
            let session = app.demo_session.as_mut().expect("demo session");
            crate::ui::demos::reaction_fixtures::seed_reaction_options(
                session,
                CHAT,
                MessageId(id),
            );
            cx.notify();
        });
        frames(&mut vcx);
        let cell = vcx.debug_bounds(row.leak()).expect("a strip cell");
        vcx.simulate_click(cell.center(), Modifiers::default());
        settle(&mut vcx);
        assert_eq!(mode(&app, &mut vcx), None);
        let (shown, text, _) = composer(&app, &mut vcx);
        assert!(shown && text == "kept", "{shown} {text:?}");
    }
}

/// A tag filter inside a sublist is that sublist's: no composer, as without.
#[gpui_kit::test]
fn a_sublists_filter_stays_read_only(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    app.update(&mut vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("demo session");
        session.open_saved_sublist(CHAT.0);
        session
            .begin_saved_tag_search(CHAT.0, quill::telegram::envelope::ReactionType::emoji("👍"));
        cx.notify();
    });
    settle(&mut vcx);
    assert_eq!(mode(&app, &mut vcx), Some(SavedMode::Tag));
    assert!(!composer(&app, &mut vcx).0);
}

/// Both looks, both densities and a narrow window.
#[gpui_kit::test]
fn the_composer_stays_in_every_look_and_a_chat_window(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-tag-looks");
    for style in [LayoutStyle::Classic, LayoutStyle::Floating] {
        for (density, width) in [(Density::default(), 560.), (Density::Compact, 1100.)] {
            let (app, mut vcx) = open(cx);
            app.update(&mut vcx, |app, cx| {
                app.appearance.layout = style;
                app.appearance.density = density;
                cx.notify();
            });
            vcx.simulate_resize(size(px(width), px(800.)));
            settle(&mut vcx);
            draft(&app, &mut vcx, "kept");
            let before = composer(&app, &mut vcx);
            let (_, chip) = chip(&app, &mut vcx);
            click(&mut vcx, chip);
            assert_eq!(mode(&app, &mut vcx), Some(SavedMode::Tag), "{style:?}");
            assert_eq!(composer(&app, &mut vcx), before, "{style:?} {width}");
        }
    }
}

#[gpui_kit::test]
fn a_chat_windows_filter_keeps_its_composer(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let main = vcx.update(|window, _| window.window_handle());
    app.update_in(&mut vcx, |app, window, cx| {
        app.open_chat_in_new_window(CHAT, window, cx);
    });
    settle(&mut vcx);
    let other = vcx
        .windows()
        .into_iter()
        .find(|handle| handle.window_id() != main.window_id())
        .expect("the chat's window");
    let mut own = VisualTestContext::from_window(other, &vcx);
    settle(&mut own);
    // The newest tagged message is on screen there.
    let at = own.debug_bounds("reaction-chip-9760-0").expect("a chip");
    own.simulate_click(at.center(), Modifiers::default());
    settle(&mut own);
    let (filtered, available) = app.update(&mut own, |app, cx| {
        app.in_window_scope(app.window_at(Some(CHAT)), cx, |app, _| {
            (app.saved_mode(), app.composer_available(app.pane_mode()))
        })
        .expect("the window")
    });
    assert_eq!((filtered, available), (Some(SavedMode::Tag), true));
}

#[path = "saved_tag_views_tests.rs"]
mod views;
