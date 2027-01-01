//! Restrict in a basic group: a warning, then the upgrade, then the
//! restriction in the new supergroup.

use super::admin_ui_tests::{ADA, BASIC, Rig, Viewer, member};
use crate::ui::dialogs::RestrictRefusal;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use quill::ids::ChatId;
use serde_json::{Value, json};

const UPGRADED: ChatId = ChatId(-1_000_088);

/// The owner's basic group, open, with Ada's Restrict box up from the menu.
fn restrict_box(cx: &mut TestAppContext) -> Rig {
    let mut rig = Rig::new(cx, Viewer::Owner);
    rig.basic_group();
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(BASIC, window, cx);
        app.open_member_dialog(BASIC, window, cx);
        cx.notify();
    });
    rig.frame();
    rig.answer(
        "getBasicGroupFullInfo",
        json!({"@type": "basicGroupFullInfo", "description": "", "creator_user_id": 1,
            "members": [member(ADA)]}),
    );
    rig.click(SharedString::from("g1-member-more-5"));
    rig.click_label("Restrict user");
    assert_eq!(rig.shown(), Some("Restrict"));
    rig.answer("getChatMember", member(ADA));
    rig
}

fn warned(cx: &mut TestAppContext) -> Rig {
    let mut rig = restrict_box(cx);
    rig.click("g1-restrict-permission-0");
    rig.click("g1-restrict-submit");
    assert!(rig.has("g1-restrict-upgrade-warning"));
    rig
}

fn upgrades(rig: &mut Rig) -> usize {
    rig.sent("upgradeBasicGroupChatToSupergroupChat").len()
}

/// TDLib's updates and answer for a finished upgrade.
fn upgrade(rig: &mut Rig) {
    let chat = json!({"@type": "chat", "id": UPGRADED.0, "title": "Family", "unread_count": 0,
        "type": {"@type": "chatTypeSupergroup", "supergroup_id": 88, "is_channel": false},
        "positions": []});
    rig.take(
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
        "id": 88, "member_count": 3,
        "status": {"@type": "chatMemberStatusCreator", "is_member": true}}}),
    );
    rig.take(json!({"@type": "updateNewChat", "chat": chat.clone()}));
    rig.answer("upgradeBasicGroupChatToSupergroupChat", chat);
}

fn error() -> Value {
    json!({"@type": "error", "code": 400, "message": "CHAT_ADMIN_REQUIRED"})
}

fn toasts(rig: &mut Rig) -> Vec<String> {
    rig.app
        .peek(&rig.vcx, |app, _| app.screen.connection.toasts.texts())
}

#[gpui_kit::test]
fn an_untouched_save_never_upgrades(cx: &mut TestAppContext) {
    let mut rig = restrict_box(cx);
    rig.click("g1-restrict-submit");
    assert!(!rig.has("g1-restrict-upgrade-warning"));
    assert_eq!(upgrades(&mut rig), 0);
    rig.app.peek(&rig.vcx, |app, _| {
        let error = app.admin.restrict_dialog.as_ref().and_then(|d| d.error);
        assert!(matches!(error, Some(RestrictRefusal::NothingSwitchedOff)));
    });
}

#[gpui_kit::test]
fn nothing_is_sent_before_the_warning_is_confirmed(cx: &mut TestAppContext) {
    let mut rig = warned(cx);
    assert_eq!(upgrades(&mut rig), 0);
    assert!(rig.sent("setChatMemberStatus").is_empty());
    rig.click("g1-restrict-upgrade-cancel");
    assert!(rig.has("g1-restrict-permission-0"), "back on the box");
    assert_eq!(upgrades(&mut rig), 0);
    assert!(rig.sent("setChatMemberStatus").is_empty());
}

#[gpui_kit::test]
fn confirming_upgrades_then_restricts_in_the_new_group(cx: &mut TestAppContext) {
    let mut rig = warned(cx);
    rig.click("g1-restrict-upgrade-confirm");
    assert_eq!(upgrades(&mut rig), 1);
    assert!(rig.sent("setChatMemberStatus").is_empty(), "not yet");
    upgrade(&mut rig);
    rig.answer("getChatMember", member(ADA));
    let sent = rig.sent("setChatMemberStatus");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["chat_id"], UPGRADED.0);
    assert_eq!(sent[0]["status"]["is_member"], true);
    assert_eq!(
        sent[0]["status"]["permissions"]["can_send_basic_messages"],
        false
    );
    let open = rig.app.peek(&rig.vcx, |app, _| {
        app.main_session().and_then(|s| s.open_chat_id())
    });
    assert_eq!(open, Some(UPGRADED), "the open chat moved");
    rig.answer("setChatMemberStatus", json!({"@type": "ok"}));
    assert!(toasts(&mut rig).contains(&"Member restricted".to_string()));
}

#[gpui_kit::test]
fn a_refused_upgrade_sends_nothing_else_and_says_why(cx: &mut TestAppContext) {
    let mut rig = warned(cx);
    let lookups = rig.sent("getChatMember").len();
    rig.click("g1-restrict-upgrade-confirm");
    rig.answer("upgradeBasicGroupChatToSupergroupChat", error());
    assert!(rig.sent("setChatMemberStatus").is_empty());
    assert_eq!(rig.sent("getChatMember").len(), lookups, "nothing else");
    let shown = toasts(&mut rig);
    let errors: Vec<_> = shown
        .iter()
        .filter(|t| t.contains("upgrade") || t.contains("group setting"))
        .collect();
    assert_eq!(errors.len(), 1, "{shown:?}");
    assert!(
        errors[0].starts_with("Couldn't upgrade the group: "),
        "{shown:?}"
    );
}

#[gpui_kit::test]
fn a_restriction_refused_after_the_upgrade_says_exactly_that(cx: &mut TestAppContext) {
    let mut rig = warned(cx);
    rig.click("g1-restrict-upgrade-confirm");
    upgrade(&mut rig);
    rig.answer("getChatMember", member(ADA));
    rig.answer("setChatMemberStatus", error());
    let shown = toasts(&mut rig);
    let refused: Vec<_> = shown
        .iter()
        .filter(|t| t.starts_with("The group was upgraded to a supergroup, but"))
        .collect();
    assert_eq!(refused.len(), 1, "{shown:?}");
}

/// The Restrict box's capture states open what they are named for.
#[gpui_kit::test]
fn the_restrict_demo_states_open(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for (name, id) in [
        ("group-restrict", "g1-restrict-submit"),
        ("group-restrict-muted", "g1-restrict-submit"),
        ("group-restrict-lookup-failed", "g1-restrict-retry"),
        ("group-restrict-upgrade", "g1-restrict-upgrade-confirm"),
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
            assert!(window.try_find(id).is_some(), "{name}");
        });
    }
}
