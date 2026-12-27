//! "Send when online" stands in the Send button's menu where the other
//! person's online time is known (tdesktop `CanScheduleUntilOnline`).
#![cfg(test)]
#![cfg(feature = "demo-capture")]

use super::task_rig_tests::*;
use gpui_kit::{TestAppContext, point, px};
use quill::ids::ChatId;
use quill::lang::{keys, tr};
use serde_json::{Value, json};

const ALICE: ChatId = ChatId(81);

/// A private chat with Alice, whose status is `status`.
fn rig(cx: &mut TestAppContext, status: Value) -> Live {
    let mut rig = Live::new(cx);
    rig.take(json!({"@type": "updateUserStatus", "user_id": 81, "status": status}));
    rig.take(
        json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": 81,
        "title": "Alice", "unread_count": 0,
        "type": {"@type": "chatTypePrivate", "user_id": 81},
        "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
            "order": "99", "is_pinned": false}]}}),
    );
    rig
}

/// Open `chat`, type, right-click Send; the labels the screen then reads.
fn send_menu(rig: &mut Live, chat: ChatId) -> Vec<String> {
    rig.open(chat);
    typed(&rig.app.clone(), &mut rig.vcx, "see you");
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.open_send_menu(point(px(900.), px(700.)), true, window, cx)
    });
    frames(&mut rig.vcx);
    rig.vcx.update(|window, cx| {
        window.set_a11y_forced(true);
        window.draw(cx).clear(cx);
        window
            .a11y_tree_snapshot()
            .expect("a tree")
            .nodes
            .iter()
            .filter_map(|node| node.label.as_ref().map(ToString::to_string))
            .collect()
    })
}

fn offered(labels: &[String]) -> bool {
    labels
        .iter()
        .any(|label| label == tr(keys::SCHEDULED_SEND_UNTIL_ONLINE))
}

#[gpui_kit::test]
fn the_menu_entry_sends_when_the_person_is_online(cx: &mut TestAppContext) {
    let mut rig = rig(
        cx,
        json!({"@type": "userStatusOffline", "was_online": 1_790_000_000}),
    );
    let labels = send_menu(&mut rig, ALICE);
    assert!(offered(&labels), "{labels:?}");
    // Silent, Schedule, Send when online.
    rig.vcx.simulate_keystrokes("down down down enter");
    frames(&mut rig.vcx);
    let sent = rig.sent("sendMessage").pop().expect("it went");
    assert_eq!(
        sent["options"]["scheduling_state"]["@type"], "messageSchedulingStateSendWhenOnline",
        "{sent}"
    );
}

#[gpui_kit::test]
fn the_menu_entry_is_absent_when_the_online_time_is_unknown(cx: &mut TestAppContext) {
    let mut rig = rig(
        cx,
        json!({"@type": "userStatusRecently", "by_my_privacy_settings": false}),
    );
    let labels = send_menu(&mut rig, ALICE);
    assert!(
        labels
            .iter()
            .any(|label| label == tr(keys::SEND_SILENT_MESSAGE)),
        "the menu is open: {labels:?}"
    );
    assert!(!offered(&labels), "{labels:?}");
}

#[gpui_kit::test]
fn the_menu_entry_is_absent_in_groups_and_with_bots(cx: &mut TestAppContext) {
    let mut rig = rig(
        cx,
        json!({"@type": "userStatusOnline", "expires": 1_790_000_000}),
    );
    for chat in [GROUP, BOT_CHAT] {
        let labels = send_menu(&mut rig, chat);
        assert!(
            labels
                .iter()
                .any(|label| label == tr(keys::SEND_SILENT_MESSAGE)),
            "the menu is open: {labels:?}"
        );
        assert!(!offered(&labels), "{chat:?}: {labels:?}");
        rig.app
            .update(&mut rig.vcx, |app, cx| app.close_send_menu(cx));
    }
}
