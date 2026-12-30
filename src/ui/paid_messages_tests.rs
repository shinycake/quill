//! Paid messages on a demo `QuillApp`: the gate, the confirmation before a
//! paid send, the Messages price and Remove Fee. No Stars ever move: the
//! demo session has no sender.

use super::paid_messages_state::{PaidConfirmStage, PriceSource};
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::chat_bottom_bar::BottomBar;
use quill::ids::ChatId;
use quill::paid_messages::{CanSend, SendGate};
use quill::privacy::{NewChatPrivacy, NewChatPrivacyState};
use quill::state::UserFullInfoData;
use quill::telegram::envelope::{ChannelMemberStatus, SupergroupFullAdmin};

fn new_app(cx: &mut TestAppContext, demo: &str) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named(demo);
    let handle = cx.open_window(size(px(1100.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().unwrap();
    let vcx = VisualTestContext::from_window(handle.into(), cx);
    (app, vcx)
}

/// Chat 11 is a private chat with user 11 that charges `stars`.
fn charge_in_chat(app: &mut QuillApp, stars: i64) {
    let session = app.demo_session.as_mut().expect("demo session");
    session.open_chat(ChatId(11));
    session
        .payments
        .paid_messages
        .record_answer(11, CanSend::HasPaidMessages { stars }, 1, false);
}

#[gpui_kit::test]
fn a_paid_chat_asks_once_then_sends_with_the_price(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        charge_in_chat(app, 25);
        assert!(app.paid_send_waits(ChatId(11), "hello", Default::default(), None, cx));
    });
    app.read_with(vcx, |app, _| {
        let confirm = &app
            .paid_messages
            .confirm
            .composer()
            .expect("asks first")
            .ask;
        assert_eq!(confirm.per_message, 25);
        assert_eq!(confirm.total(), 25);
        assert_eq!(confirm.text, "hello");
    });
    // "Don't ask me again" for this price makes the next send go through.
    app.update_in(vcx, |app, _, _| {
        let session = app.demo_session.as_mut().unwrap();
        session.payments.paid_messages.remember_trust(11, 25);
        app.paid_messages.confirm = PaidConfirmStage::None;
    });
    app.update_in(vcx, |app, _, cx| {
        assert!(!app.paid_send_waits(ChatId(11), "again", Default::default(), None, cx));
    });
    // A lower price is covered, a higher one asks again.
    app.update_in(vcx, |app, _, cx| {
        charge_in_chat(app, 10);
        assert!(!app.paid_send_waits(ChatId(11), "x", Default::default(), None, cx));
        charge_in_chat(app, 30);
        assert!(app.paid_send_waits(ChatId(11), "x", Default::default(), None, cx));
    });
}

/// The agreement a resubmit carries covers its own price only: the guard lets
/// it through at that price, and asks again for another price or without it.
#[gpui_kit::test]
fn the_agreed_price_covers_only_its_own_resubmit(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        charge_in_chat(app, 25);
        let agreed = Some((11, 25));
        assert!(!app.paid_send_waits(ChatId(11), "hello", Default::default(), agreed, cx));
        assert!(
            app.paid_send_waits(ChatId(11), "again", Default::default(), None, cx),
            "the next send asks again: nothing was left behind"
        );
        app.cancel_paid_confirm(cx);
        let other_price = Some((11, 10));
        assert!(app.paid_send_waits(ChatId(11), "x", Default::default(), other_price, cx));
    });
}

/// Pay on a priced chat sends the text once, opens no second box, and the
/// next send asks again.
#[gpui_kit::test]
fn pay_sends_the_composer_text_and_asks_again_next_time(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, window, cx| {
        charge_in_chat(app, 25);
        assert!(app.paid_send_waits(ChatId(11), "hello", Default::default(), None, cx));
        assert!(app.paid_messages.confirm.composer().is_some(), "asked");
        app.confirm_paid_send(window, cx);
        assert!(
            matches!(app.paid_messages.confirm, PaidConfirmStage::None),
            "Pay did not reopen the box"
        );
        assert!(
            app.paid_send_waits(ChatId(11), "again", Default::default(), None, cx),
            "the next send asks again"
        );
    });
}

/// "Don't ask me again" belongs to the confirmation it was ticked on:
/// Cancel clears it, and a confirmation for another price shows it off,
/// so Pay there trusts nothing.
#[gpui_kit::test]
fn dont_ask_again_stays_with_its_confirmation(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        charge_in_chat(app, 25);
        assert!(app.paid_send_waits(ChatId(11), "hello", Default::default(), None, cx));
        app.set_paid_confirm_trust(true, (11, 25));
        assert!(app.paid_confirm_trusted());
        app.cancel_paid_confirm(cx);
        assert!(matches!(app.paid_messages.confirm, PaidConfirmStage::None));
        assert!(app.paid_send_waits(ChatId(11), "hello", Default::default(), None, cx));
        assert!(!app.paid_confirm_trusted(), "the next box opens unticked");
        // Ticked for 25, then the price on screen becomes 30: the new
        // confirmation is a new stage, unticked.
        app.set_paid_confirm_trust(true, (11, 25));
        app.paid_messages.confirm = PaidConfirmStage::None;
        charge_in_chat(app, 30);
        assert!(app.paid_send_waits(ChatId(11), "hello", Default::default(), None, cx));
        assert!(
            !app.paid_confirm_trusted(),
            "another confirmation is unticked"
        );
        // A tick left on a held send names its price: another price is not
        // trusted.
        app.paid_messages.confirm = PaidConfirmStage::Held { trusted: (11, 25) };
        assert!(
            !app.paid_confirm_trusted(),
            "a tick for 25 is not one for 30 (and nothing is held here)"
        );
    });
}

#[gpui_kit::test]
fn free_chats_never_wait(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        let session = app.demo_session.as_mut().unwrap();
        session.open_chat(ChatId(11));
        assert!(!app.paid_send_waits(ChatId(11), "hi", Default::default(), None, cx));
        assert!(app.paid_messages.confirm.composer().is_none());
    });
}

#[gpui_kit::test]
fn restricted_user_replaces_the_composer_with_the_premium_bar(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, _| {
        let session = app.demo_session.as_mut().unwrap();
        session.open_chat(ChatId(11));
        session.payments.premium_option = Some(false);
        session
            .payments
            .paid_messages
            .record_answer(11, CanSend::RestrictsNewChats, 1, false);
        assert_eq!(session.send_gate(ChatId(11)), SendGate::PremiumRequired);
        assert_eq!(app.bottom_action(), Some(BottomBar::PremiumRequired));
    });
    // Premium lifts the gate.
    app.update_in(vcx, |app, _, _| {
        let session = app.demo_session.as_mut().unwrap();
        session.payments.premium_option = Some(true);
        assert_eq!(app.bottom_action(), None);
    });
}

#[gpui_kit::test]
fn charging_starts_only_with_save(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-privacy");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        let session = app.demo_session.as_mut().unwrap();
        session.settings.privacy_data.new_chat = Some(NewChatPrivacyState::Ready(NewChatPrivacy {
            allow_from_unknown: true,
            incoming_paid_message_star_count: 0,
        }));
        session.payments.premium_option = Some(true);
        session.payments.paid_messages.can_enable = Some(true);
        app.open_charge_draft(cx);
        let draft = app.paid_messages.charge.as_mut().expect("slider opens");
        assert_eq!(draft.price, 10, "starts on the tdesktop default");
        draft.price = 40;
    });
    app.read_with(vcx, |app, _| {
        let data = &app.demo_session.as_ref().unwrap().settings.privacy_data;
        assert!(matches!(
            data.new_chat,
            Some(NewChatPrivacyState::Ready(s)) if s.incoming_paid_message_star_count == 0
        ));
    });
    app.update_in(vcx, |app, _, cx| app.save_charge_price(cx));
    app.read_with(vcx, |app, _| {
        let data = &app.demo_session.as_ref().unwrap().settings.privacy_data;
        assert!(matches!(
            data.new_chat,
            Some(NewChatPrivacyState::Ready(s))
                if s.incoming_paid_message_star_count == 40 && s.allow_from_unknown
        ));
        assert!(app.paid_messages.charge.is_none());
    });
    // Everybody ends the charge.
    app.update_in(vcx, |app, _, cx| {
        app.pick_messages_policy(quill::paid_messages::MessagesPolicy::Everybody, cx);
    });
    app.read_with(vcx, |app, _| {
        let data = &app.demo_session.as_ref().unwrap().settings.privacy_data;
        assert!(matches!(
            data.new_chat,
            Some(NewChatPrivacyState::Ready(s)) if s.incoming_paid_message_star_count == 0
        ));
    });
}

#[gpui_kit::test]
fn charging_needs_premium(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-privacy");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        let session = app.demo_session.as_mut().unwrap();
        session.settings.privacy_data.new_chat = Some(NewChatPrivacyState::Ready(NewChatPrivacy {
            allow_from_unknown: true,
            incoming_paid_message_star_count: 0,
        }));
        session.payments.premium_option = Some(false);
        app.open_charge_draft(cx);
        assert!(app.paid_messages.charge.is_none());
        assert!(app.connection.status_note().contains("Premium"));
    });
}

#[gpui_kit::test]
fn remove_fee_clears_the_bar_and_the_price(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        let session = app.demo_session.as_mut().unwrap();
        session.open_chat(ChatId(11));
        let mut info = UserFullInfoData::default();
        info.extras.incoming_paid_message_star_count = 5;
        session.users_state.user_full_infos.insert(11, info);
        assert_eq!(session.user_pays_me(ChatId(11)), 5);
        app.open_remove_fee(11, cx);
        assert!(app.paid_messages.remove_fee.is_some());
        app.confirm_remove_fee(cx);
    });
    app.read_with(vcx, |app, _| {
        let session = app.demo_session.as_ref().unwrap();
        assert_eq!(session.user_pays_me(ChatId(11)), 0);
        assert!(app.paid_messages.remove_fee.is_none());
    });
}

#[gpui_kit::test]
fn only_the_owner_of_a_channel_sees_direct_messages(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        let session = app.demo_session.as_mut().unwrap();
        let supergroup = session.chat_supergroup(ChatId(13)).expect("demo channel");
        session.groups.supergroup_full_infos.insert(
            supergroup,
            quill::state::SupergroupFullInfoData {
                admin: SupergroupFullAdmin {
                    can_enable_paid_messages: true,
                    ..SupergroupFullAdmin::default()
                },
                ..quill::state::SupergroupFullInfoData::default()
            },
        );
        // Not the owner: no box opens from the row's action.
        assert!(!session.chat_is_owner(ChatId(13)));
        session
            .chats
            .get_mut(&13)
            .unwrap()
            .assume_member_status(Some(ChannelMemberStatus::Creator));
        app.open_direct_messages(ChatId(13), cx);
        let boxed = app.paid_messages.direct.as_ref().expect("opens");
        assert!(!boxed.enabled);
        assert_eq!(boxed.price.steps.first(), Some(&0));
    });
}

/// The box opened before the channel's price arrived shows the default;
/// once the price lands the slider moves to it, so Save is not armed with
/// a price nobody chose.
#[gpui_kit::test]
fn the_direct_messages_box_takes_the_price_when_it_arrives(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        let session = app.demo_session.as_mut().unwrap();
        let supergroup = session.chat_supergroup(ChatId(13)).expect("demo channel");
        session.groups.supergroup_full_infos.insert(
            supergroup,
            quill::state::SupergroupFullInfoData {
                direct_messages_chat_id: 13,
                admin: SupergroupFullAdmin {
                    can_enable_paid_messages: true,
                    ..SupergroupFullAdmin::default()
                },
                ..quill::state::SupergroupFullInfoData::default()
            },
        );
        session
            .chats
            .get_mut(&13)
            .unwrap()
            .assume_member_status(Some(ChannelMemberStatus::Creator));
        app.open_direct_messages(ChatId(13), cx);
        let boxed = app.paid_messages.direct.as_ref().expect("opens");
        assert!(boxed.enabled);
        assert_eq!(
            boxed.source,
            PriceSource::Default,
            "the price is still on its way"
        );
        let session = app.demo_session.as_mut().unwrap();
        session
            .payments
            .paid_messages
            .dm_price
            .insert(supergroup, 50);
        app.seed_direct_messages_price(cx);
        let boxed = app.paid_messages.direct.as_ref().expect("still open");
        assert_eq!(boxed.price.price, 50);
        assert_eq!(boxed.source, PriceSource::Channel);
    });
}

/// A Remove Fee save for a user that holds the shared save slot says
/// nothing about this channel's Direct Messages save: the box does not
/// close as if it went through. Only the channel's own answer does.
#[gpui_kit::test]
fn another_targets_save_does_not_close_the_direct_messages_box(cx: &mut TestAppContext) {
    use quill::ids::RequestId;
    use quill::paid_messages::{PaidSave, PaidTarget};
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    app.update_in(vcx, |app, window, cx| {
        let session = app.demo_session.as_mut().unwrap();
        session
            .chats
            .get_mut(&13)
            .unwrap()
            .assume_member_status(Some(ChannelMemberStatus::Creator));
        let supergroup = session.chat_supergroup(ChatId(13)).expect("demo channel");
        session.groups.supergroup_full_infos.insert(
            supergroup,
            quill::state::SupergroupFullInfoData {
                admin: SupergroupFullAdmin {
                    can_enable_paid_messages: true,
                    ..SupergroupFullAdmin::default()
                },
                ..quill::state::SupergroupFullInfoData::default()
            },
        );
        app.open_direct_messages(ChatId(13), cx);
        // The box's own save is out; another target's, however it ends,
        // never settles it.
        if let Some(session) = app.demo_session.as_mut() {
            session
                .payments
                .paid_messages
                .save
                .begin(PaidTarget::Channel(13), RequestId(9));
        }
        let save = |app: &mut QuillApp, f: &dyn Fn(&mut PaidSave)| {
            if let Some(session) = app.demo_session.as_mut() {
                f(&mut session.payments.paid_messages.save);
            }
        };
        save(app, &|s| s.begin(PaidTarget::User(5), RequestId(1)));
        app.direct_messages_upkeep(window, cx);
        assert!(app.paid_messages.direct.is_some(), "still waiting");
        save(app, &|s| s.settle(RequestId(1)));
        app.direct_messages_upkeep(window, cx);
        assert!(
            app.paid_messages.direct.is_some(),
            "a user's save went through"
        );
        save(app, &|s| s.begin(PaidTarget::Channel(14), RequestId(2)));
        save(app, &|s| s.settle(RequestId(2)));
        app.direct_messages_upkeep(window, cx);
        assert!(app.paid_messages.direct.is_some(), "another channel's save");
        save(app, &|s| s.fail(RequestId(9), "no".into()));
        app.direct_messages_upkeep(window, cx);
        assert!(
            app.paid_messages.direct.is_some(),
            "its own refusal stays open"
        );
        let refused = app.session().is_some_and(|s| {
            s.payments
                .paid_messages
                .save
                .error_for(PaidTarget::Channel(13))
                == Some("no")
        });
        assert!(refused, "the refusal is drawn from the session");
        save(app, &|s| s.begin(PaidTarget::Channel(13), RequestId(10)));
        save(app, &|s| s.settle(RequestId(10)));
        app.direct_messages_upkeep(window, cx);
        assert!(app.paid_messages.direct.is_none(), "its own answer closes");
        let idle = app.session().is_some_and(|s| {
            s.payments
                .paid_messages
                .save
                .of(PaidTarget::Channel(13))
                .is_none()
        });
        assert!(idle, "the box took the outcome");
    });
}

/// Messages privacy offers the free messages link only while messages cost
/// Stars, and it opens your own QR code box, where the link is made.
#[gpui_kit::test]
fn charging_offers_the_free_messages_link_which_opens_your_qr_box(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx, "ready-privacy");
    let vcx = &mut vcx;
    let show = |vcx: &mut VisualTestContext, stars: i64| {
        app.update_in(vcx, |app, _, cx| {
            if let Some(session) = app.demo_session.as_mut() {
                session.settings.privacy_data.new_chat =
                    Some(NewChatPrivacyState::Ready(NewChatPrivacy {
                        allow_from_unknown: true,
                        incoming_paid_message_star_count: stars,
                    }));
            }
            app.open_new_chat_editor(cx);
        });
        vcx.run_until_parked();
        for _ in 0..3 {
            vcx.update(|window, cx| window.render_frame(cx));
        }
    };
    let offered = |vcx: &mut VisualTestContext| {
        vcx.update(|window, _| window.try_find("privacy-new-chat-free-link").is_some())
    };
    show(vcx, 0);
    assert!(!offered(vcx));
    show(vcx, 25);
    assert!(offered(vcx));
    assert!(app.read_with(vcx, |app, _| app.peer_qr.open.is_none()));
    vcx.update(|window, cx| window.click("privacy-new-chat-free-link", cx));
    assert!(app.read_with(vcx, |app, _| app.peer_qr.open.is_some()));
}
