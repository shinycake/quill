//! Whole tasks around the message menu, the selection bar and their keys
//! (issue #1689).
#![cfg(all(test, feature = "demo-capture"))]
use super::audit_pickers_tests::{GROUP, Live, field, frames, typed};
use gpui_kit::TestAppContext;
use quill::ids::MessageId;
use serde_json::json;

const FIRST: i64 = 1_048_576;
const SECOND: i64 = 2_097_152;

/// A group with one message of someone else's and one of ours, on screen.
fn group(cx: &mut TestAppContext) -> Live {
    let mut rig = Live::new(cx);
    rig.open(GROUP);
    for (id, mine, user, text) in [(FIRST, false, 81, "first one"), (SECOND, true, 1, "mine")] {
        rig.take(
            json!({"@type": "updateNewMessage", "message": {"@type": "message",
            "id": id, "chat_id": GROUP.0, "is_outgoing": mine, "date": 1_790_000_000,
            "sender_id": {"@type": "messageSenderUser", "user_id": user},
            "content": {"@type": "messageText",
                "text": {"@type": "formattedText", "text": text, "entities": []}}}}),
        );
    }
    rig
}

fn select(rig: &mut Live, id: i64) {
    rig.app.update(&mut rig.vcx, |app, cx| {
        app.toggle_forward_select(GROUP, MessageId(id), false, cx)
    });
    frames(&mut rig.vcx);
}

fn keys(rig: &mut Live, keys: &str) {
    rig.vcx.simulate_keystrokes(keys);
    frames(&mut rig.vcx);
}

fn clipboard(rig: &mut Live) -> String {
    rig.vcx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

/// M1. tdesktop `HistoryInner::keyPressEvent`: Delete or Backspace asks to
/// delete the selected messages.
#[gpui_kit::test]
fn the_delete_key_deletes_the_selection(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    select(&mut rig, SECOND);
    keys(&mut rig, "delete");
    let dialog = rig.vcx.update(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx)
    });
    assert!(dialog, "no delete box");
}

/// M2. Ctrl/Cmd+C copies the selected messages.
#[gpui_kit::test]
fn the_copy_key_copies_the_selection(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    select(&mut rig, FIRST);
    keys(&mut rig, "secondary-c");
    assert!(
        clipboard(&mut rig).contains("first one"),
        "clipboard: {:?}",
        clipboard(&mut rig)
    );
}

/// M3. An edit half-done outlives a look at another chat.
#[gpui_kit::test]
fn an_edit_is_still_there_after_a_chat_switch(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        let edit = app
            .session()
            .and_then(|session| session.last_editable_message(GROUP))
            .expect("an own message");
        app.begin_edit(edit, window, cx);
    });
    frames(&mut rig.vcx);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, " and better");
    rig.open(super::audit_pickers_tests::CHANNEL);
    rig.open(GROUP);
    assert_eq!(field(&app, &mut rig.vcx), "mine and better");
    assert!(app.read_with(&rig.vcx, |app, _| app.chat_ui.is_editing()));
}

/// M4. Up in an empty field edits the last own message; with a reply set it
/// does not.
#[gpui_kit::test]
fn up_edits_the_last_message(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "");
    keys(&mut rig, "up");
    assert_eq!(field(&app, &mut rig.vcx), "mine");
}

/// M5. Ctrl/Cmd+Up replies to the last message.
#[gpui_kit::test]
fn ctrl_up_replies_to_the_last_message(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "");
    keys(&mut rig, "secondary-up");
    assert!(app.read_with(&rig.vcx, |app, _| app.chat_ui.has_reply()));
}

/// M6. A reply set in a group is still there after a look at another chat.
#[gpui_kit::test]
fn a_reply_survives_a_chat_switch(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.begin_reply_from_message(GROUP, MessageId(FIRST), window, cx)
    });
    frames(&mut rig.vcx);
    rig.open(super::audit_pickers_tests::CHANNEL);
    rig.open(GROUP);
    assert!(
        rig.app
            .read_with(&rig.vcx, |app, _| app.chat_ui.has_reply())
    );
}

fn edit_mine(rig: &mut Live) {
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        let edit = app
            .session()
            .and_then(|session| session.last_editable_message(GROUP))
            .expect("an own message");
        app.begin_edit(edit, window, cx);
    });
    frames(&mut rig.vcx);
}

fn editing(rig: &mut Live) -> bool {
    rig.app
        .read_with(&rig.vcx, |app, _| app.chat_ui.is_editing())
}

/// A Save sent, the chat left, the answer while away: accepted, the edit is
/// over; refused, it is said at once and the text waits to be fixed.
#[gpui_kit::test]
fn a_sent_save_is_settled_while_the_chat_is_away(cx: &mut TestAppContext) {
    for refused in [false, true] {
        let mut rig = group(cx);
        edit_mine(&mut rig);
        let app = rig.app.clone();
        typed(&app, &mut rig.vcx, " too");
        keys(&mut rig, "enter");
        let save = rig.sent("editMessageText").pop().expect("the save");
        rig.open(super::audit_pickers_tests::CHANNEL);
        assert!(!editing(&mut rig));
        rig.take(if refused {
            json!({"@type": "error", "code": 400, "message": "MESSAGE_ID_INVALID",
                "@extra": save["@extra"]})
        } else {
            json!({"@type": "ok", "@extra": save["@extra"]})
        });
        rig.app
            .update(&mut rig.vcx, |app, cx| app.settle_kept_edits(cx));
        rig.open(GROUP);
        assert_eq!(editing(&mut rig), refused);
        let expected = if refused { "mine too" } else { "" };
        // Enter may leave its newline in the field after the send.
        assert_eq!(field(&app, &mut rig.vcx).trim_end(), expected);
    }
}

/// Formatting comes back with the edit, and cancelling then restores the
/// draft that was set aside.
#[gpui_kit::test]
fn a_kept_edit_keeps_its_formatting_and_the_draft_under_it(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "a draft");
    edit_mine(&mut rig);
    keys(&mut rig, "secondary-a");
    keys(&mut rig, "secondary-b");
    let spans = |rig: &mut Live| {
        rig.app.read_with(&rig.vcx, |app, cx| {
            app.composer_formatted(cx).entities.len()
        })
    };
    assert_eq!(spans(&mut rig), 1, "bold");
    rig.open(super::audit_pickers_tests::CHANNEL);
    rig.open(GROUP);
    assert_eq!(spans(&mut rig), 1, "still bold");
    rig.app
        .update_in(&mut rig.vcx, |app, window, cx| app.clear_edit(window, cx));
    assert_eq!(field(&app, &mut rig.vcx), "a draft");
}

/// Logging out drops the edits kept for the account.
#[gpui_kit::test]
fn a_log_out_drops_kept_edits(cx: &mut TestAppContext) {
    let mut rig = group(cx);
    edit_mine(&mut rig);
    rig.open(super::audit_pickers_tests::CHANNEL);
    rig.app.update(&mut rig.vcx, |app, _| {
        let account = app.session().expect("a session").account.clone();
        app.forget_account_sends(&account);
    });
    rig.open(GROUP);
    assert!(!editing(&mut rig));
}
