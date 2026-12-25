//! The attach menu's sends go only where they can, to the place they were
//! asked from, and a refused poll is not lost.
#![cfg(test)]
#![cfg(feature = "demo-capture")]

use super::forum_rig_tests::{act, sent, slow_club};
use super::task_rig_tests::*;
use crate::ui::app::QuillApp;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use quill::ids::ChatId;
use serde_json::json;

const PERSON: ChatId = ChatId(81);

fn poll_box(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> bool {
    app.read_with(vcx, |app, _| app.chat_ui.poll_dialog.is_some())
}

fn open_poll(rig: &mut Live, chat: ChatId) -> bool {
    rig.open(chat);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.close_poll_dialog(cx);
        app.open_poll_dialog(window, cx);
    });
    frames(&mut rig.vcx);
    poll_box(&rig.app.clone(), &mut rig.vcx)
}

/// tdesktop `canCreatePolls`: not to a person; yes to a bot.
#[gpui_kit::test]
fn a_poll_is_not_offered_to_a_person(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.take(
        json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": PERSON.0,
        "title": "Alice", "unread_count": 0,
        "type": {"@type": "chatTypePrivate", "user_id": PERSON.0}}}),
    );
    assert!(!open_poll(&mut rig, PERSON), "a person takes no poll");
    assert!(open_poll(&mut rig, BOT_CHAT), "a bot does");
}

/// A group's default rights bind members, not its owner.
#[gpui_kit::test]
fn an_owner_sends_polls_where_members_may_not(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    let no_polls = json!({"@type": "updateChatPermissions", "chat_id": GROUP.0,
        "permissions": {"@type": "chatPermissions", "can_send_basic_messages": true}});
    rig.take(no_polls);
    assert!(!open_poll(&mut rig, GROUP), "a member may not");
    rig.take(
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
        "id": 17, "is_forum": false, "is_channel": false,
        "status": {"@type": "chatMemberStatusCreator", "is_member": true}}}),
    );
    assert!(open_poll(&mut rig, GROUP), "the owner may");
}

/// Refused by the server, the box stays with what was typed; it closes on
/// the answer, and one Create is one poll.
#[gpui_kit::test]
fn a_refused_poll_stays_in_its_box(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.take(json!({"@type": "updateChatPermissions", "chat_id": GROUP.0,
        "permissions": {"@type": "chatPermissions", "can_send_basic_messages": true,
            "can_send_polls": true}}));
    assert!(open_poll(&mut rig, GROUP));
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        if let Some(dialog) = app.chat_ui.poll_dialog.as_ref() {
            dialog
                .question_input
                .update(cx, |input, cx| input.set_value("Lunch?", window, cx));
            for (row, text) in dialog.options.iter().zip(["Tacos", "Soup"]) {
                row.input
                    .update(cx, |input, cx| input.set_value(text, window, cx));
            }
        }
        app.submit_poll_dialog(window, cx);
        app.submit_poll_dialog(window, cx);
    });
    frames(&mut rig.vcx);
    assert_eq!(rig.sent("sendMessage").len(), 1, "one poll");
    let app = rig.app.clone();
    assert!(poll_box(&app, &mut rig.vcx), "waits for the answer");
    rig.answer(
        "sendMessage",
        json!({"@type": "error", "code": 400, "message": "POLL_OPTION_INVALID"}),
    );
    let typed = app.read_with(&rig.vcx, |app, cx| {
        app.chat_ui
            .poll_dialog
            .as_ref()
            .map(|dialog| dialog.question_input.read(cx).value().to_string())
    });
    assert_eq!(typed.as_deref(), Some("Lunch?"));
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.submit_poll_dialog(window, cx)
    });
    rig.answer(
        "sendMessage",
        json!({"@type": "message", "id": 5, "chat_id": GROUP.0, "is_outgoing": true,
            "date": 1_790_000_000,
            "sender_id": {"@type": "messageSenderUser", "user_id": 1},
            "content": {"@type": "messageText", "text":
                {"@type": "formattedText", "text": "poll", "entities": []}}}),
    );
    assert!(!poll_box(&app, &mut rig.vcx));
}

/// What a mini app sends from the attach menu lands in the open topic.
#[gpui_kit::test]
fn an_attach_bot_opens_for_the_open_topic(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(FORUM);
    rig.app
        .update(&mut rig.vcx, |app, cx| app.select_topic_ui(3, cx));
    frames(&mut rig.vcx);
    rig.app.update(&mut rig.vcx, |app, _| {
        if let Some(live) = app.live.as_mut() {
            let theme = quill::web_app::theme::ThemeParams::light_default();
            assert!(
                live.driver
                    .open_web_app(
                        FORUM,
                        71,
                        "",
                        quill::web_app::LaunchSource::AttachmentMenu,
                        &theme,
                        None,
                    )
                    .is_ok()
            );
        }
    });
    let asked = rig.sent("openWebApp");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["topic_id"]["forum_topic_id"], 3, "{asked:#?}");
}

/// Dice go under the same right as stickers.
#[gpui_kit::test]
fn a_member_without_stickers_rolls_no_dice(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.take(json!({"@type": "updateChatPermissions", "chat_id": GROUP.0,
        "permissions": {"@type": "chatPermissions", "can_send_basic_messages": true}}));
    rig.open(GROUP);
    rig.app
        .update(&mut rig.vcx, |app, cx| app.roll_dice("\u{1f3b2}", cx));
    frames(&mut rig.vcx);
    assert_eq!(rig.sent("sendMessage").len(), 0);
}

/// tdesktop refuses the recording itself during the wait, not only its send.
#[gpui_kit::test]
fn slow_mode_refuses_a_recording_before_it_starts(cx: &mut TestAppContext) {
    let mut forum = slow_club(cx, 60);
    act(&mut forum, |app, _, cx| {
        app.start_video_note_recording(false, cx)
    });
    let note = forum.app.read_with(&forum.vcx, |app, _| {
        app.connection.status_note().to_string()
    });
    assert!(note.contains("Slow mode"), "{note}");
    assert_eq!(sent(&mut forum, "sendMessage").len(), 0);
}

/// Enter goes on to the next field, not a new line in the question.
#[gpui_kit::test]
fn enter_in_the_poll_box_goes_to_the_next_field(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    assert!(open_poll(&mut rig, BOT_CHAT));
    let app = rig.app.clone();
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        if let Some(dialog) = app.chat_ui.poll_dialog.as_ref() {
            dialog
                .question_input
                .clone()
                .update(cx, |input, cx| input.focus(window, cx));
        }
    });
    frames(&mut rig.vcx);
    rig.vcx.simulate_input("Lunch?");
    rig.vcx.update(|window, cx| window.press("enter", cx));
    frames(&mut rig.vcx);
    rig.vcx.simulate_input("team");
    frames(&mut rig.vcx);
    let (question, description) = app.read_with(&rig.vcx, |app, cx| {
        app.chat_ui
            .poll_dialog
            .as_ref()
            .map_or_else(Default::default, |dialog| {
                (
                    dialog.question_input.read(cx).value().to_string(),
                    dialog.description_input.read(cx).value().to_string(),
                )
            })
    });
    assert_eq!(
        (question.as_str(), description.as_str()),
        ("Lunch?", "team")
    );
}
