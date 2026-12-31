//! Two moderation gaps (issue #1839), through the real window over a driver
//! whose `tdjson` only records: a Restrict that would take nothing away
//! sends nothing, and a refused ban or restriction shows its reason once,
//! where it was asked for.

use super::admin_ui_tests::{ADA, BASIC, BOB, GROUP, Rig, Viewer, admin, member};
use crate::ui::message_menu_ui::ModerationOffer;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{SharedString, TestAppContext};
use quill::add_special::SpecialRole;
use quill::composer::DeleteConfirm;
use quill::ids::MessageId;
use quill::moderation::{ModerateOptions, RestrictUntil};
use quill::state::Submit;
use quill::telegram::envelope::{ChatPermissions, MessageActions};
use serde_json::{Value, json};

/// Every place a refusal is drawn that currently holds one.
fn shown(rig: &mut Rig) -> Vec<&'static str> {
    rig.app.read_with(&rig.vcx, |app, _| {
        let mut places = Vec::new();
        if app
            .screen
            .connection
            .status_note()
            .contains("member status")
        {
            places.push("note");
        }
        if app
            .session()
            .is_some_and(|s| s.groups.member_action_error(GROUP.0).is_some())
        {
            places.push("lists");
        }
        if app
            .admin
            .restrict_dialog
            .as_ref()
            .is_some_and(|d| matches!(d.submit, Submit::Failed(_)))
        {
            places.push("box");
        }
        places
    })
}

fn refuse(rig: &mut Rig, kind: &str) {
    rig.answer(
        kind,
        json!({"@type": "error", "code": 400, "message": "USER_ADMIN_INVALID"}),
    );
}

fn accept(rig: &mut Rig, kind: &str) {
    rig.answer(kind, json!({"@type": "ok"}));
}

/// Every toast on screen or waiting.
fn toasts(rig: &mut Rig) -> Vec<String> {
    rig.app
        .read_with(&rig.vcx, |app, _| app.screen.connection.toasts.texts())
}

fn confirmations(rig: &mut Rig) -> Vec<String> {
    toasts(rig)
        .into_iter()
        .filter(|text| text.starts_with("Member "))
        .collect()
}

fn plain(id: i64) -> Value {
    member(id)
}

fn standing(id: i64, status: &str) -> Value {
    json!({"@type": "chatMember", "member_id": {"@type": "messageSenderUser", "user_id": id},
        "tag": "", "status": {"@type": status}})
}

/// Answer the `getChatMember` asked before a restriction goes out.
fn answer_lookup(rig: &mut Rig, member: Value) {
    rig.answer("getChatMember", member);
}

fn statuses(rig: &mut Rig) -> Vec<Value> {
    rig.sent("setChatMemberStatus")
}

// Gap 1: Restrict that takes nothing away.

fn defaults(rig: &mut Rig, permissions: ChatPermissions) {
    rig.take(json!({"@type": "updateChatPermissions", "chat_id": GROUP.0,
        "permissions": permissions.to_json()}));
}

fn assert_nothing_sent_and_box_stays(rig: &mut Rig) {
    rig.click("g1-restrict-submit");
    assert_eq!(statuses(rig), Vec::<Value>::new(), "no request");
    assert_eq!(rig.shown(), Some("Restrict"), "the box stays");
    let note = rig.app.read_with(&rig.vcx, |app, _| {
        app.screen.connection.status_note().to_string()
    });
    assert!(!note.contains("restricted"), "no success: {note}");
    assert!(!note.contains("member status"), "no failure either: {note}");
}

#[gpui_kit::test]
fn an_untouched_restrict_of_an_unrestricted_member_sends_nothing(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    defaults(&mut rig, ChatPermissions::all());
    rig.member_menu("Restrict user");
    answer_lookup(&mut rig, plain(ADA));
    assert_nothing_sent_and_box_stays(&mut rig);
}

#[gpui_kit::test]
fn so_does_one_in_a_group_whose_defaults_already_forbid_something(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    defaults(
        &mut rig,
        ChatPermissions {
            can_send_polls: false,
            can_pin_messages: false,
            ..ChatPermissions::all()
        },
    );
    rig.member_menu("Restrict user");
    answer_lookup(&mut rig, plain(ADA));
    assert_nothing_sent_and_box_stays(&mut rig);
    // Allowing what the group forbids takes nothing away either.
    rig.app.update(&mut rig.vcx, |app, cx| {
        if let Some(dialog) = app.admin.restrict_dialog.as_mut() {
            dialog.permissions = ChatPermissions::all();
        }
        cx.notify();
    });
    assert_nothing_sent_and_box_stays(&mut rig);
}

/// The menu offers no Restrict in a basic group; the box itself still must
/// not claim anything.
#[gpui_kit::test]
fn so_does_one_in_a_basic_group(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    rig.basic_group();
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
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
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.open_restrict_dialog(BASIC, ADA, false, window, cx);
    });
    rig.frame();
    answer_lookup(&mut rig, plain(ADA));
    assert_nothing_sent_and_box_stays(&mut rig);
}

#[gpui_kit::test]
fn switching_one_permission_off_sends_that_restriction(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    defaults(&mut rig, ChatPermissions::all());
    rig.member_menu("Restrict user");
    answer_lookup(&mut rig, plain(ADA));
    rig.click("g1-restrict-permission-0");
    rig.click("g1-restrict-submit");
    answer_lookup(&mut rig, plain(ADA));
    let asks = statuses(&mut rig);
    assert_eq!(asks.len(), 1);
    let status = &asks[0]["status"];
    assert_eq!(status["@type"], "chatMemberStatusRestricted");
    assert_eq!(status["permissions"]["can_send_basic_messages"], false);
    assert_eq!(status["permissions"]["can_send_photos"], true);
}

fn restricted(id: i64) -> Value {
    let permissions = ChatPermissions {
        can_send_photos: false,
        ..ChatPermissions::all()
    };
    json!({"@type": "chatMember", "member_id": {"@type": "messageSenderUser", "user_id": id},
        "tag": "", "status": {"@type": "chatMemberStatusRestricted", "is_member": true,
            "restricted_until_date": 0, "permissions": permissions.to_json()}})
}

/// Switching everything back on lifts an existing restriction.
#[gpui_kit::test]
fn an_existing_restriction_is_still_lifted_by_allowing_everything(cx: &mut TestAppContext) {
    let mut rig = open_on_a_muted_row(cx);
    rig.click("g1-restrict-permission-3");
    rig.click("g1-restrict-submit");
    answer_lookup(&mut rig, restricted(ADA));
    let asks = statuses(&mut rig);
    assert_eq!(asks.len(), 1, "the lift goes out");
    assert_eq!(asks[0]["status"]["permissions"]["can_send_photos"], true);
    accept(&mut rig, "setChatMemberStatus");
    assert_eq!(confirmations(&mut rig), ["Member unbanned"]);
}

// Gap 2: a refused ban or restriction shows once, where it was asked.

/// The delete box for `count` messages of Ada's.
fn open_delete_box(rig: &mut Rig, count: i64) {
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(GROUP, window, cx);
        let ids: Vec<MessageId> = (1..=count).map(|n| MessageId(n << 20)).collect();
        let confirm = DeleteConfirm {
            chat_id: GROUP,
            message_id: MessageId(1 << 20),
            revoke: false,
            can_revoke: false,
        };
        let offer = ModerationOffer {
            chat_id: GROUP,
            user_id: ADA,
            user_name: "Ada".into(),
            options: ModerateOptions {
                report_spam: false,
                delete_all: false,
                delete_reactions: false,
                ban_or_restrict: true,
            },
            can_restrict_instead: true,
        };
        app.open_delete_dialog_with(confirm, ids, Some(offer), window, cx);
    });
    rig.frame();
}

/// The box with "Ban" ticked and, when asked, "only restrict" under it,
/// confirmed.
fn delete_and_moderate_then(rig: &mut Rig, count: i64, restrict: bool) {
    open_delete_box(rig, count);
    rig.click("delete-moderate-ban");
    if restrict {
        rig.click("delete-moderate-restrict");
    }
    rig.click("ok");
}

/// The same, with a restriction's lookup answered: the request went out.
fn delete_and_moderate(rig: &mut Rig, count: i64, restrict: bool) {
    delete_and_moderate_then(rig, count, restrict);
    if restrict {
        answer_lookup(rig, plain(ADA));
    }
    assert_eq!(statuses(rig).len(), 1, "the ban or restriction went out");
}

fn delete_box_refusal(cx: &mut TestAppContext, count: i64, restrict: bool) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    delete_and_moderate(&mut rig, count, restrict);
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["note"]);
}

#[gpui_kit::test]
fn a_refused_ban_from_the_delete_box_shows_once(cx: &mut TestAppContext) {
    delete_box_refusal(cx, 1, false);
}

#[gpui_kit::test]
fn a_refused_restriction_from_the_delete_box_shows_once(cx: &mut TestAppContext) {
    delete_box_refusal(cx, 1, true);
}

#[gpui_kit::test]
fn a_refused_ban_with_several_messages_shows_once(cx: &mut TestAppContext) {
    delete_box_refusal(cx, 3, false);
}

#[gpui_kit::test]
fn a_refused_restriction_with_several_messages_shows_once(cx: &mut TestAppContext) {
    delete_box_refusal(cx, 3, true);
}

/// Opening the member list while the delete box's ban is out keeps the
/// reason coming.
#[gpui_kit::test]
fn a_delete_box_refusal_survives_opening_the_member_list(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    delete_and_moderate(&mut rig, 1, false);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.open_member_dialog(GROUP, window, cx);
    });
    rig.frame();
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["note"]);
}

#[gpui_kit::test]
fn a_successful_ban_from_the_delete_box_shows_no_error(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    delete_and_moderate(&mut rig, 1, false);
    assert_eq!(confirmations(&mut rig), Vec::<String>::new(), "not before");
    accept(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), Vec::<&str>::new());
    assert_eq!(confirmations(&mut rig), ["Member banned"]);
}

/// The member list's Ban or Restrict (tabs, Administrators included).
fn member_box(cx: &mut TestAppContext, item: &str) -> Rig {
    let mut rig = Rig::new(cx, Viewer::Owner);
    defaults(&mut rig, ChatPermissions::all());
    rig.member_menu(item);
    if item == "Restrict user" {
        answer_lookup(&mut rig, plain(ADA));
        rig.click("g1-restrict-permission-0");
    }
    rig.click("g1-restrict-submit");
    if item == "Restrict user" {
        answer_lookup(&mut rig, plain(ADA));
    }
    rig
}

#[gpui_kit::test]
fn a_refused_ban_from_the_member_list_shows_once_in_its_box(cx: &mut TestAppContext) {
    let mut rig = member_box(cx, "Ban");
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["box"]);
}

#[gpui_kit::test]
fn a_refused_restriction_from_the_member_list_shows_once_in_its_box(cx: &mut TestAppContext) {
    let mut rig = member_box(cx, "Restrict user");
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["box"]);
}

#[gpui_kit::test]
fn a_successful_restriction_shows_no_error(cx: &mut TestAppContext) {
    let mut rig = member_box(cx, "Restrict user");
    assert_eq!(confirmations(&mut rig), Vec::<String>::new(), "not before");
    accept(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), Vec::<&str>::new());
    assert_eq!(rig.shown(), Some("Member"));
    assert_eq!(confirmations(&mut rig), ["Member restricted"]);
}

#[gpui_kit::test]
fn a_successful_ban_from_the_member_list_is_confirmed(cx: &mut TestAppContext) {
    let mut rig = member_box(cx, "Ban");
    assert_eq!(confirmations(&mut rig), Vec::<String>::new(), "not before");
    accept(&mut rig, "setChatMemberStatus");
    assert_eq!(confirmations(&mut rig), ["Member banned"]);
}

#[gpui_kit::test]
fn a_refusal_after_its_box_was_cancelled_shows_as_a_note(cx: &mut TestAppContext) {
    let mut rig = member_box(cx, "Ban");
    rig.click("g1-restrict-cancel");
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["note"]);
}

#[gpui_kit::test]
fn a_refused_remove_from_the_member_list_shows_once_on_the_list(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    rig.member_menu("Remove from Group");
    rig.click("g1-confirm-submit");
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["lists"]);
}

/// The members block of the info panel has the same menu and no line of
/// its own.
#[gpui_kit::test]
fn a_refused_remove_from_the_info_panel_shows_as_a_note(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(GROUP, window, cx);
        app.run_member_action(
            GROUP,
            ADA,
            quill::moderation::MemberAction::Remove,
            "",
            window,
            cx,
        );
    });
    rig.frame();
    rig.click("g1-confirm-submit");
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["note"]);
}

#[gpui_kit::test]
fn a_refused_remove_user_pick_shows_once_as_a_note(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(GROUP, window, cx);
        app.open_add_special(GROUP, SpecialRole::Kicked, window, cx);
    });
    rig.frame();
    rig.answer(
        "getSupergroupMembers",
        json!({"@type": "chatMembers", "total_count": 1, "members": [member(BOB)]}),
    );
    let row = rig
        .vcx
        .debug_bounds("add-special-6")
        .expect("the member's row");
    rig.vcx
        .simulate_click(row.center(), gpui_kit::Modifiers::default());
    rig.frame();
    rig.click("add-special-confirm");
    refuse(&mut rig, "setChatMemberStatus");
    assert_eq!(shown(&mut rig), ["note"]);
}

// Point 5: an existing mute is recognized.

/// Open Ada's Restrict box from a full-list row that says she is muted.
fn open_on_a_muted_row(cx: &mut TestAppContext) -> Rig {
    let mut rig = Rig::new(cx, Viewer::Owner);
    defaults(&mut rig, ChatPermissions::all());
    rig.edit_group(GROUP);
    rig.click("g1-open-members");
    rig.answer(
        "getSupergroupMembers",
        json!({"@type": "chatMembers", "total_count": 1, "members": [restricted(ADA)]}),
    );
    rig.click(SharedString::from("g1-member-more-5"));
    rig.click_label("Restrict user");
    answer_lookup(&mut rig, restricted(ADA));
    rig
}

#[gpui_kit::test]
fn saving_a_muted_members_box_untouched_keeps_the_mute(cx: &mut TestAppContext) {
    let mut rig = open_on_a_muted_row(cx);
    rig.click("g1-restrict-submit");
    answer_lookup(&mut rig, restricted(ADA));
    let asks = statuses(&mut rig);
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0]["status"]["permissions"]["can_send_photos"], false);
}

// Point 4: restricting never adds anyone.

/// "Only restrict" from the delete box, with TDLib saying the author is
/// `found`: the `is_member` sent.
fn restrict_from_the_delete_box(cx: &mut TestAppContext, found: Value) -> Value {
    let mut rig = Rig::new(cx, Viewer::Owner);
    delete_and_moderate_then(&mut rig, 1, true);
    assert_eq!(statuses(&mut rig), Vec::<Value>::new(), "asked first");
    answer_lookup(&mut rig, found);
    statuses(&mut rig)[0]["status"]["is_member"].clone()
}

#[gpui_kit::test]
fn someone_who_left_is_restricted_without_being_added(cx: &mut TestAppContext) {
    let sent = restrict_from_the_delete_box(cx, standing(ADA, "chatMemberStatusLeft"));
    assert_eq!(sent, false);
}

#[gpui_kit::test]
fn a_current_member_is_restricted_without_being_removed(cx: &mut TestAppContext) {
    assert_eq!(restrict_from_the_delete_box(cx, plain(ADA)), true);
}

#[gpui_kit::test]
fn a_restricted_non_member_stays_out(cx: &mut TestAppContext) {
    let mut out = restricted(ADA);
    out["status"]["is_member"] = json!(false);
    assert_eq!(restrict_from_the_delete_box(cx, out), false);
}

#[gpui_kit::test]
fn a_failed_membership_lookup_sends_no_restriction(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    delete_and_moderate_then(&mut rig, 1, true);
    refuse(&mut rig, "getChatMember");
    assert_eq!(statuses(&mut rig), Vec::<Value>::new());
    assert_eq!(shown(&mut rig), ["note"]);
}

/// A ban the driver will not send is not a success.
#[gpui_kit::test]
fn a_ban_the_driver_refuses_to_send_says_so(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(GROUP, window, cx);
    });
    // The right is gone by the time the box answers.
    open_delete_box(&mut rig, 1);
    rig.click("delete-moderate-ban");
    rig.supergroup(json!({"@type": "chatMemberStatusMember"}));
    rig.click("ok");
    rig.app.update(&mut rig.vcx, |app, cx| app.poll_pass(cx));
    assert_eq!(statuses(&mut rig), Vec::<Value>::new());
    assert!(
        toasts(&mut rig).contains(&"Couldn't update member status".to_string()),
        "{:?}",
        toasts(&mut rig)
    );
}

// Point 5: what the box starts from.

/// Point the info panel or a search at Ada with no current list holding her.
fn open_unheld(rig: &mut Rig) {
    defaults(rig, ChatPermissions::all());
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(GROUP, window, cx);
        app.open_restrict_dialog(GROUP, ADA, false, window, cx);
    });
    rig.frame();
}

#[gpui_kit::test]
fn an_unheld_member_is_looked_up_before_anything_can_be_saved(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    open_unheld(&mut rig);
    assert_eq!(rig.sent("getChatMember").len(), 1);
    rig.click("g1-restrict-permission-0");
    rig.app.read_with(&rig.vcx, |app, _| {
        let dialog = app.admin.restrict_dialog.as_ref().expect("the box");
        assert!(
            dialog.permissions.can_send_basic_messages,
            "nothing to edit yet"
        );
    });
    rig.click("g1-restrict-submit");
    assert_eq!(statuses(&mut rig), Vec::<Value>::new());

    // Ten days ahead on the app's clock.
    let until = rig.app.read_with(&rig.vcx, |_, cx| {
        crate::ui::wall_clock::WallClock::of(cx).now()
    }) + 10 * 86_400;
    let mut muted = restricted(ADA);
    muted["status"]["restricted_until_date"] = json!(until);
    answer_lookup(&mut rig, muted.clone());
    rig.app.read_with(&rig.vcx, |app, _| {
        let dialog = app.admin.restrict_dialog.as_ref().expect("the box");
        assert!(!dialog.permissions.can_send_photos, "the saved mute");
        assert_eq!(dialog.until, RestrictUntil::Custom(until));
    });
    rig.click("g1-restrict-submit");
    answer_lookup(&mut rig, muted);
    let asks = statuses(&mut rig);
    assert_eq!(asks[0]["status"]["permissions"]["can_send_photos"], false);
    let sent = asks[0]["status"]["restricted_until_date"]
        .as_i64()
        .unwrap_or(0);
    assert!((sent - until).abs() < 60, "the saved end date: {sent}");
}

#[gpui_kit::test]
fn a_failed_lookup_says_so_and_offers_retry(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    open_unheld(&mut rig);
    refuse(&mut rig, "getChatMember");
    assert!(rig.has("g1-restrict-retry"));
    assert!(!rig.has("g1-restrict-permission-0"));
    rig.click("g1-restrict-retry");
    assert_eq!(rig.sent("getChatMember").len(), 2);
    answer_lookup(&mut rig, plain(ADA));
    assert!(rig.has("g1-restrict-permission-0"));
}

// Point 6: after a confirmed change.

/// Mute Ada from the member list, confirm it, and reopen her box.
#[gpui_kit::test]
fn a_confirmed_mute_shows_and_survives_an_untouched_save(cx: &mut TestAppContext) {
    let mut rig = member_box(cx, "Restrict user");
    let lists = rig.sent("getSupergroupMembers").len();
    accept(&mut rig, "setChatMemberStatus");
    assert!(
        rig.sent("getSupergroupMembers").len() > lists,
        "the open list is asked again"
    );
    let muted = restricted(ADA);
    rig.answer(
        "getSupergroupMembers",
        json!({"@type": "chatMembers", "total_count": 1, "members": [muted.clone()]}),
    );
    rig.click(SharedString::from("g1-member-more-5"));
    rig.click_label("Restrict user");
    answer_lookup(&mut rig, muted.clone());
    rig.click("g1-restrict-submit");
    answer_lookup(&mut rig, muted);
    let asks = statuses(&mut rig);
    assert_eq!(asks.len(), 2);
    assert_eq!(asks[1]["status"]["permissions"]["can_send_photos"], false);
}

/// Before the list answers again, its old rows are not trusted.
#[gpui_kit::test]
fn a_stale_row_is_not_what_the_box_starts_from(cx: &mut TestAppContext) {
    let mut rig = member_box(cx, "Restrict user");
    accept(&mut rig, "setChatMemberStatus");
    let lookups = rig.sent("getChatMember").len();
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.open_restrict_dialog(GROUP, ADA, false, window, cx);
    });
    rig.frame();
    assert_eq!(rig.sent("getChatMember").len(), lookups + 1);
}

#[gpui_kit::test]
fn an_unrestrict_and_an_unban_are_confirmed_after_the_answer(cx: &mut TestAppContext) {
    let mut rig = open_on_a_muted_row(cx);
    rig.vcx.simulate_keystrokes("escape");
    rig.frame();
    rig.click(SharedString::from("g1-member-more-5"));
    rig.click_label("Unrestrict");
    assert_eq!(confirmations(&mut rig), Vec::<String>::new(), "not before");
    accept(&mut rig, "setChatMemberStatus");
    assert_eq!(confirmations(&mut rig), ["Member unbanned"]);
}

// Point 7: an administrator as the delete box's target.

#[gpui_kit::test]
fn the_delete_box_offers_no_ban_of_an_administrator_you_cannot_edit(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Moderator);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.select_listed_chat(GROUP, window, cx);
    });
    rig.frame();
    rig.take(
        json!({"@type": "updateNewMessage", "message": {"@type": "message",
        "id": 1 << 20, "chat_id": GROUP.0, "date": 1,
        "sender_id": {"@type": "messageSenderUser", "user_id": BOB},
        "content": {"@type": "messageText",
            "text": {"@type": "formattedText", "text": "hi", "entities": []}}}}),
    );
    let offered = |rig: &mut Rig| {
        rig.app.read_with(&rig.vcx, |app, _| {
            let message = app
                .session()
                .and_then(|s| s.histories.get(&GROUP.0))
                .and_then(|history| history.messages.get(&(1 << 20)))
                .cloned()
                .expect("Bob's message");
            let actions = MessageActions {
                can_be_deleted_for_all_users: true,
                ..MessageActions::default()
            };
            app.moderation_offer(GROUP, &message, Some(actions))
                .is_some_and(|offer| offer.options.ban_or_restrict)
        })
    };
    assert!(offered(&mut rig), "unknown: offered, and a refusal shows");
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.open_member_dialog(GROUP, window, cx);
    });
    rig.frame();
    let mut bob = admin(BOB);
    bob["status"]["can_be_edited"] = json!(false);
    rig.answer(
        "getSupergroupMembers",
        json!({"@type": "chatMembers", "total_count": 1, "members": [bob]}),
    );
    assert!(!offered(&mut rig), "an administrator you cannot edit");
}

// Point 10: one switch that mutes everything.

#[gpui_kit::test]
fn the_mute_switch_turns_off_everything_that_sends_and_back(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    let group = ChatPermissions {
        can_send_polls: false,
        ..ChatPermissions::all()
    };
    defaults(&mut rig, group);
    rig.member_menu("Restrict user");
    answer_lookup(&mut rig, plain(ADA));
    let shown = |rig: &mut Rig| {
        rig.app.read_with(&rig.vcx, |app, _| {
            app.admin
                .restrict_dialog
                .as_ref()
                .map(|dialog| dialog.permissions)
                .expect("the box")
        })
    };
    rig.click_label("Mute everything");
    let muted = shown(&mut rig);
    assert!(!muted.can_send_basic_messages && !muted.can_send_photos);
    assert!(!muted.can_add_link_previews && !muted.can_react_to_messages);
    assert!(muted.can_invite_users && muted.can_pin_messages && muted.can_edit_tag);
    // Off again: what the group allows, so polls stay off.
    rig.click_label("Mute everything");
    assert_eq!(shown(&mut rig), group);
    rig.click_label("Mute everything");
    rig.click("g1-restrict-submit");
    answer_lookup(&mut rig, plain(ADA));
    let asks = statuses(&mut rig);
    assert_eq!(asks[0]["status"]["permissions"], muted.to_json());
}

// The box never starts from a list alone: another moderator's change does not
// reach a loaded list.

#[gpui_kit::test]
fn a_current_list_is_only_a_preview_until_the_lookup_answers(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Viewer::Owner);
    defaults(&mut rig, ChatPermissions::all());
    rig.member_menu("Restrict user");
    assert_eq!(rig.sent("getChatMember").len(), 1, "asked on opening");
    let permissions = |rig: &mut Rig| {
        rig.app.read_with(&rig.vcx, |app, _| {
            app.admin
                .restrict_dialog
                .as_ref()
                .map(|dialog| dialog.permissions)
                .expect("the box")
        })
    };
    let submit_at = |rig: &mut Rig| {
        rig.vcx.update(|window, cx| {
            window.render_frame(cx);
            window.find("g1-restrict-submit").bounds()
        })
    };
    // Nothing can be edited or saved on the preview.
    let preview = submit_at(&mut rig);
    rig.click("g1-restrict-permission-7");
    rig.click_label("Mute everything");
    rig.click("g1-restrict-submit");
    assert_eq!(permissions(&mut rig), ChatPermissions::all());
    assert_eq!(statuses(&mut rig), Vec::<Value>::new());

    // Another moderator muted her meanwhile.
    answer_lookup(&mut rig, restricted(ADA));
    assert!(!permissions(&mut rig).can_send_photos);
    assert_eq!(submit_at(&mut rig), preview, "the box keeps its size");
    rig.click("g1-restrict-permission-7");
    rig.click("g1-restrict-submit");
    answer_lookup(&mut rig, restricted(ADA));
    let sent = &statuses(&mut rig)[0]["status"]["permissions"];
    assert_eq!(sent["can_send_polls"], false);
    assert_eq!(sent["can_send_photos"], false, "the other mute stays");
}
