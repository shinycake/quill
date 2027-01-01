//! Deleting several selected messages with the moderator checkboxes, through
//! the real window over a driver whose `tdjson` only records.

use super::admin_ui_tests::{ADA, BOB, CY, GROUP, Rig, Viewer, member};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use quill::ids::MessageId;
use serde_json::{Value, json};

const CHANNEL: i64 = -1_000_999;

fn user_sender(id: i64) -> Value {
    json!({"@type": "messageSenderUser", "user_id": id})
}

/// The selection's delete box over one message per entry of `senders`.
fn select(cx: &mut TestAppContext, senders: &[Value]) -> Rig {
    let mut rig = Rig::new(cx, Viewer::Owner);
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(GROUP, window, cx);
    });
    rig.frame();
    let mut ids = Vec::new();
    for (index, sender) in senders.iter().enumerate() {
        let id = (index as i64 + 1) << 20;
        let own = sender["user_id"] == 1;
        rig.take(
            json!({"@type": "updateNewMessage", "message": {"@type": "message",
            "id": id, "chat_id": GROUP.0, "date": 1, "is_outgoing": own,
            "sender_id": sender,
            "content": {"@type": "messageText",
                "text": {"@type": "formattedText", "text": "hi", "entities": []}}}}),
        );
        ids.push(MessageId(id));
    }
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        app.confirm_delete_ids(GROUP, ids, false, window, cx);
    });
    rig.frame();
    rig
}

fn confirm(rig: &mut Rig) {
    rig.click("ok");
    rig.app.act(&mut rig.vcx, |app, cx| app.poll_pass(cx));
}

fn toasts(rig: &mut Rig) -> Vec<String> {
    rig.app
        .peek(&rig.vcx, |app, _| app.screen.connection.toasts.texts())
}

/// The toasts that report a ban or restriction.
fn outcomes(rig: &mut Rig) -> Vec<String> {
    toasts(rig)
        .into_iter()
        .filter(|text| {
            [
                "Member ",
                "Banned",
                "Restricted",
                "Couldn't ban",
                "member status",
            ]
            .iter()
            .any(|part| text.contains(part))
        })
        .collect()
}

/// Answer the `nth` request of `kind`.
fn answer_nth(rig: &mut Rig, kind: &str, nth: usize, mut answer: Value) {
    let ask = rig.sent(kind)[nth].clone();
    answer["@extra"] = ask["@extra"].clone();
    rig.take(answer);
}

fn ok() -> Value {
    json!({"@type": "ok"})
}

fn error() -> Value {
    json!({"@type": "error", "code": 400, "message": "USER_ADMIN_INVALID"})
}

fn banned(rig: &mut Rig) -> Vec<Value> {
    rig.sent("setChatMemberStatus")
        .into_iter()
        .map(|ask| ask["member_id"].clone())
        .collect()
}

#[gpui_kit::test]
fn one_sender_is_named_and_banned_once(cx: &mut TestAppContext) {
    let mut rig = select(cx, &[user_sender(ADA), user_sender(ADA)]);
    assert!(rig.labelled("Delete all from Ada"));
    assert!(
        !rig.has(("delete-moderate-person", 0usize)),
        "no list for one"
    );
    rig.click("delete-moderate-ban");
    rig.click("delete-moderate-spam");
    confirm(&mut rig);
    assert_eq!(banned(&mut rig), [user_sender(ADA)]);
    assert_eq!(rig.sent("reportSupergroupSpam").len(), 1);
    assert_eq!(rig.sent("deleteMessages").len(), 1);
    assert_eq!(outcomes(&mut rig), Vec::<String>::new(), "not before");
    answer_nth(&mut rig, "setChatMemberStatus", 0, ok());
    assert_eq!(outcomes(&mut rig), ["Member banned"]);
}

#[gpui_kit::test]
fn several_senders_each_have_their_outcome_reported(cx: &mut TestAppContext) {
    let mut rig = select(cx, &[user_sender(ADA), user_sender(BOB), user_sender(CY)]);
    assert!(
        rig.has(("delete-moderate-person", 2usize)),
        "everyone is listed"
    );
    rig.click("delete-moderate-ban");
    rig.click("delete-moderate-all");
    confirm(&mut rig);
    assert_eq!(banned(&mut rig).len(), 3);
    assert_eq!(rig.sent("deleteChatMessagesBySender").len(), 3);
    answer_nth(&mut rig, "setChatMemberStatus", 0, ok());
    answer_nth(&mut rig, "setChatMemberStatus", 1, error());
    assert_eq!(outcomes(&mut rig), Vec::<String>::new(), "one is still out");
    answer_nth(&mut rig, "setChatMemberStatus", 2, ok());
    let shown = outcomes(&mut rig);
    assert!(shown.contains(&"Banned: Ada, Cy".to_string()), "{shown:?}");
    assert!(
        shown
            .iter()
            .any(|line| line.starts_with("Couldn't ban: Bob (")),
        "{shown:?}"
    );
    assert_eq!(shown.len(), 2);
}

#[gpui_kit::test]
fn an_unticked_sender_is_left_alone(cx: &mut TestAppContext) {
    let mut rig = select(cx, &[user_sender(ADA), user_sender(BOB)]);
    rig.click("delete-moderate-ban");
    rig.click(("delete-moderate-person", 1usize));
    confirm(&mut rig);
    assert_eq!(banned(&mut rig), [user_sender(ADA)]);
    assert_eq!(
        rig.sent("deleteMessages")[0]["message_ids"],
        json!([1 << 20, 2 << 20])
    );
}

#[gpui_kit::test]
fn restrict_instead_asks_about_each_and_reports_them_together(cx: &mut TestAppContext) {
    let mut rig = select(cx, &[user_sender(ADA), user_sender(CY)]);
    rig.click("delete-moderate-ban");
    rig.click("delete-moderate-restrict");
    confirm(&mut rig);
    assert_eq!(banned(&mut rig).len(), 0, "membership first");
    let mut cy = member(CY);
    cy["status"] = json!({"@type": "chatMemberStatusLeft"});
    answer_nth(&mut rig, "getChatMember", 0, member(ADA));
    answer_nth(&mut rig, "getChatMember", 1, cy);
    let sent = rig.sent("setChatMemberStatus");
    assert_eq!(sent[0]["status"]["is_member"], true);
    assert_eq!(sent[1]["status"]["is_member"], false);
    answer_nth(&mut rig, "setChatMemberStatus", 0, ok());
    answer_nth(&mut rig, "setChatMemberStatus", 1, ok());
    assert_eq!(outcomes(&mut rig), ["Restricted: Ada, Cy"]);
}

#[gpui_kit::test]
fn your_own_message_in_the_selection_takes_the_checkboxes_away(cx: &mut TestAppContext) {
    let mut rig = select(cx, &[user_sender(ADA), user_sender(1)]);
    assert!(!rig.has("delete-moderate-ban"));
    assert!(!rig.has("delete-moderate-all"));
    assert!(!rig.has("delete-moderate-spam"));
}

#[gpui_kit::test]
fn a_message_sent_as_the_group_takes_the_checkboxes_away(cx: &mut TestAppContext) {
    let group = json!({"@type": "messageSenderChat", "chat_id": GROUP.0});
    let mut rig = select(cx, &[user_sender(ADA), group]);
    assert!(!rig.has("delete-moderate-ban"));
}

#[gpui_kit::test]
fn another_channel_is_banned_and_not_offered_a_restriction(cx: &mut TestAppContext) {
    let channel = json!({"@type": "messageSenderChat", "chat_id": CHANNEL});
    let mut rig = select(cx, &[channel.clone(), channel.clone()]);
    rig.click("delete-moderate-ban");
    assert!(!rig.has("delete-moderate-restrict"));
    confirm(&mut rig);
    assert_eq!(banned(&mut rig), [channel]);
}

#[gpui_kit::test]
fn cancel_sends_nothing(cx: &mut TestAppContext) {
    let mut rig = select(cx, &[user_sender(ADA), user_sender(BOB)]);
    rig.click("delete-moderate-ban");
    rig.vcx.simulate_keystrokes("escape");
    rig.frame();
    assert!(banned(&mut rig).is_empty());
    assert!(rig.sent("deleteMessages").is_empty());
}

/// The capture states open the box they are named for.
#[gpui_kit::test]
fn the_demo_states_show_the_checkboxes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for (name, several) in [
        ("group-moderate-selection", true),
        ("group-moderate-selection-one", false),
    ] {
        let handle = cx.open_window(
            gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(1000.)),
            |window, cx| {
                let demo = crate::ui::screenshot_demo::ScreenshotDemo::named(name);
                let view = cx.new(|cx| {
                    crate::ui::app::QuillApp::new_with_demo(window, cx, None, Some(demo))
                });
                let shell = cx.new(|_| crate::ui::shell::QuillShell::new(view));
                gpui_kit::component::Root::new(shell, window, cx)
            },
        );
        let mut vcx = gpui_kit::VisualTestContext::from_window(handle.into(), cx);
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("delete-moderate-ban").is_some(), "{name}");
            let person = window.try_find(("delete-moderate-person", 0usize));
            assert_eq!(person.is_some(), several, "{name}");
        });
    }
}
