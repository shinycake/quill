//! What Settings opens over itself belongs to it: closing Settings drops
//! Log out? and the privacy rule editor, a chat window's menu leaves the
//! main window's Settings open, Agent access from a chat window opens in
//! the main window, and the password check card draws its own field on
//! the Privacy page and in the 2FA box.

use crate::ui::app::QuillApp;
use crate::ui::frame_clock::frames_over;
use crate::ui::navigation::NavigationAction;
use crate::ui::privacy::PrivacyExceptionKind;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::ids::ChatId;
use quill::settings_catalog::Page;
use quill::telegram::envelope::PasswordState;

const OTHER: ChatId = ChatId(12);

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, AnyWindowHandle) {
    let root = quill::scratch::process_dir("quill-settings-close");
    let _ = std::fs::create_dir_all(&root);
    quill::settings::use_isolated_app_root(root);
    cx.update(gpui_kit::init);
    cx.update(crate::ui::bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(2400.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the app view");
    cx.run_until_parked();
    (app, handle.into())
}

fn frames(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    for _ in 0..2 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
    vcx.run_until_parked();
}

fn other_chat(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> ChatId {
    app.read_with(vcx, |app, _| {
        let open = app.session().and_then(|s| s.open_chat_id());
        app.session()
            .and_then(|s| {
                s.chats
                    .keys()
                    .map(|id| ChatId(*id))
                    .find(|id| Some(*id) != open)
            })
            .expect("a demo chat")
    })
}

fn open_chat_window(
    app: &Entity<QuillApp>,
    main: AnyWindowHandle,
    cx: &mut TestAppContext,
) -> AnyWindowHandle {
    cx.update_window(main, |_, window, cx| {
        app.update(cx, |app, cx| app.open_chat_in_new_window(OTHER, window, cx));
    })
    .expect("the main window");
    cx.run_until_parked();
    cx.windows()
        .into_iter()
        .find(|handle| handle.window_id() != main.window_id())
        .expect("the chat window opened")
}

/// Log out? goes with Settings: opening a chat closes both, and the next
/// Settings open shows no box.
#[gpui_kit::test]
fn closing_settings_drops_log_out(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let mut vcx = VisualTestContext::from_window(main, cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        app.demo_settings(Page::Account, cx);
        cx.notify();
    });
    frames(vcx);
    vcx.update(|window, cx| window.click("settings-row-log-out", cx));
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| {
        app.settings
            .box_open(crate::ui::settings_state::SettingsBox::LogOut)
    }));
    let chat = other_chat(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.select_listed_chat(chat, window, cx)
    });
    frames(vcx);
    app.update(vcx, |app, cx| {
        app.open_settings(None, cx);
        cx.notify();
    });
    frames(vcx);
    assert!(
        vcx.update(|window, _| window.try_find("log-out-confirm").is_none()),
        "no Log out?"
    );
    assert!(!app.read_with(vcx, |app, _| {
        app.settings
            .box_open(crate::ui::settings_state::SettingsBox::LogOut)
    }));
}

/// The privacy rule editor and its exceptions list close with Settings,
/// so nothing of them floats over the chat.
#[gpui_kit::test]
fn closing_settings_closes_the_privacy_editor(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let mut vcx = VisualTestContext::from_window(main, cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        app.demo_settings(Page::Account, cx);
        app.show_settings_page(Page::Privacy, cx);
    });
    frames(vcx);
    vcx.update(|window, cx| window.click("privacy-rule-userPrivacySettingShowStatus", cx));
    frames(vcx);
    assert!(vcx.update(|window, _| !window.find_all("privacy-close-editor").is_empty()));
    app.update(vcx, |app, cx| {
        let rule = app.privacy.layer.editor().expect("the rule editor is open");
        app.privacy
            .layer
            .open_exceptions(rule, PrivacyExceptionKind::Always);
        cx.notify();
    });
    frames(vcx);
    let chat = other_chat(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.select_listed_chat(chat, window, cx)
    });
    frames(vcx);
    app.read_with(vcx, |app, _| {
        assert!(!app.settings.open());
        assert!(app.privacy.layer.editor().is_none(), "the editor closed");
        assert!(
            app.privacy.layer.exceptions().is_none(),
            "the exceptions closed"
        );
    });
    assert!(vcx.update(|window, _| window.find_all("privacy-close-editor").is_empty()));
    assert!(vcx.update(|window, _| window.find_all("privacy-close-exceptions").is_empty()));
}

/// A chat window's ⋮ › Mute acts in that window: the main window keeps
/// its Settings page.
#[gpui_kit::test]
fn a_chat_window_menu_action_leaves_the_main_windows_settings_open(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let chat_window = open_chat_window(&app, main, cx);
    app.update(cx, |app, cx| {
        app.open_settings(Some(Page::Language), cx);
        cx.notify();
    });
    cx.run_until_parked();
    cx.update_window(chat_window, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
                app.navigate(NavigationAction::ChatMute, window, cx);
            });
        });
    })
    .expect("the chat window");
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        assert!(app.settings.open(), "Settings stays open");
        assert_eq!(app.settings.page(), Some(Page::Language));
    });
}

/// Agent access from a chat window's menu opens in the main window, which
/// draws Settings, and brings it forward.
#[gpui_kit::test]
fn agent_access_from_a_chat_window_opens_in_the_main_window(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let chat_window = open_chat_window(&app, main, cx);
    cx.update_window(chat_window, |_, window, _| window.activate_window())
        .expect("the chat window");
    cx.run_until_parked();
    let ran_in = app.update(cx, |app, cx| {
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
            app.open_agent_access_for_chat(OTHER.0, cx);
            app.settings.open()
        })
    });
    assert_eq!(ran_in, Some(false), "nothing opens in the chat window");
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        assert!(app.settings.open());
        assert_eq!(app.settings.page(), Some(Page::AgentAccess));
        assert_eq!(app.agent_ui.page.focus_chat, Some(OTHER.0));
    });
    let main_active = cx
        .update_window(main, |_, window, _| window.is_window_active())
        .expect("the main window");
    assert!(main_active, "the main window came forward");
}

/// Every Settings link goes through `open_settings`, which hands a chat
/// window's to the main window: the mute box's "Defaults for all chats"
/// opens Settings > Notifications there, brought forward.
#[gpui_kit::test]
fn a_settings_link_in_a_chat_windows_box_opens_in_the_main_window(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let chat_window = open_chat_window(&app, main, cx);
    cx.update_window(chat_window, |_, window, _| window.activate_window())
        .expect("the chat window");
    cx.run_until_parked();
    let ran_in = app.update(cx, |app, cx| {
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
            app.open_notification_settings(cx);
            app.settings.open()
        })
    });
    assert_eq!(ran_in, Some(false), "nothing opens in the chat window");
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        assert!(app.settings.open());
        assert_eq!(app.settings.page(), Some(Page::Notifications));
    });
    let main_active = cx
        .update_window(main, |_, window, _| window.is_window_active())
        .expect("the main window");
    assert!(main_active, "the main window came forward");
}

/// The Privacy page and the 2FA box over it each draw the password check
/// card with a field of their own: what is typed in the box's card does
/// not show on the page, and the window then goes idle. One field painted
/// in both places showed the text twice and took its clicks and caret from
/// whichever card painted last (`lock-field-per-window.md`).
#[gpui_kit::test]
fn the_password_check_on_the_page_and_in_the_2fa_box_has_a_field_each(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let mut vcx = VisualTestContext::from_window(main, cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        app.demo_settings(Page::Account, cx);
        app.show_settings_page(Page::Privacy, cx);
        app.open_twofa(cx);
        if let Some(session) = app.demo_session.as_mut() {
            session
                .chat_list
                .suggestions
                .add_action(quill::chatlist_suggestions::ACTION_PASSWORD);
            session.auth_state.password_state = quill::state::PasswordCache::Fresh(PasswordState {
                has_password: true,
                password_hint: String::new(),
                has_recovery_email_address: false,
                has_passport_data: false,
                pending_email: None,
                login_email_address_pattern: String::new(),
                pending_reset_date: 0,
            });
        }
        cx.notify();
    });
    frames(vcx);
    let cards = vcx.update(|window, _| window.find_all("password-check-submit").len());
    assert_eq!(cards, 2, "the page and the box each draw the card");
    app.update_in(vcx, |app, window, cx| {
        let field = app.twofa.status_check_password.clone();
        field.update(cx, |input, cx| input.focus(window, cx));
    });
    frames(vcx);
    vcx.simulate_input("secret");
    frames(vcx);
    let (page, the_box) = app.read_with(vcx, |app, cx| {
        (
            app.twofa.check_password.read(cx).value().to_string(),
            app.twofa.status_check_password.read(cx).value().to_string(),
        )
    });
    assert_eq!(the_box, "secret", "typed into the box's card");
    assert_eq!(page, "", "the page's card has its own field");
    let _ = frames_over(vcx, 5);
    let drawn = frames_over(vcx, 60);
    assert!(drawn.is_empty(), "drawn while nothing changes: {drawn:?}");
}

/// "Abort recovery email setup" asks inside the 2FA box: a separate
/// confirm box opened under it and showed only once the 2FA box closed.
#[gpui_kit::test]
fn aborting_the_recovery_email_asks_inside_the_2fa_box(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let mut vcx = VisualTestContext::from_window(main, cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        app.demo_settings(Page::Account, cx);
        app.show_settings_page(Page::Privacy, cx);
        app.open_twofa(cx);
        if let Some(session) = app.demo_session.as_mut() {
            session.auth_state.password_state = quill::state::PasswordCache::Fresh(PasswordState {
                has_password: true,
                password_hint: String::new(),
                has_recovery_email_address: false,
                has_passport_data: false,
                pending_email: Some(quill::telegram::envelope::PendingRecoveryEmail {
                    pattern: "a***@example.com".into(),
                    code_length: 6,
                }),
                login_email_address_pattern: String::new(),
                pending_reset_date: 0,
            });
        }
        cx.notify();
    });
    frames(vcx);
    let trigger = format!(
        "twofa-confirm-open-{}",
        quill::lang::tr(quill::lang::keys::Q_PREFS_ABORT_RECOVERY_EMAIL_SETUP)
    );
    vcx.update(|window, cx| window.click(gpui_kit::SharedString::from(trigger), cx));
    frames(vcx);
    app.read_with(vcx, |app, _| {
        assert_eq!(
            app.twofa.confirm(),
            Some(crate::ui::dialogs::TwofaConfirm::AbortRecoveryEmail)
        );
        assert!(app.admin.group_confirm_dialog.is_none(), "no box under it");
    });
    assert!(
        vcx.update(|window, _| window.find_all("twofa-confirm-yes").len()) == 1,
        "the question shows in the 2FA box"
    );
}

/// A screen replaced under an open 2FA box (account switch, logout) takes the
/// session's half-finished recovery step with it.
#[gpui_kit::test]
fn replacing_the_screen_forgets_a_half_finished_recovery_step(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let mut vcx = VisualTestContext::from_window(main, cx);
    let vcx = &mut vcx;
    app.update_in(vcx, |app, window, cx| {
        app.demo_settings(Page::Account, cx);
        app.open_twofa(cx);
        if let Some(session) = app.demo_session.as_mut() {
            session.auth_state.twofa_flow =
                quill::state::TwofaFlow::RecoveryCode("a***@example.com".into());
        }
        app.replace_screen(window, cx);
    });
    app.read_with(vcx, |app, _| {
        assert!(!app.twofa.is_open());
        let waiting = app
            .demo_session
            .as_ref()
            .and_then(|session| session.auth_state.twofa_flow.recovery());
        assert_eq!(waiting, None);
    });
}

/// A password typed into the Privacy page's check card, not sent, does not
/// wait there for the next visit.
#[gpui_kit::test]
fn a_typed_password_check_is_emptied_when_the_page_is_left(cx: &mut TestAppContext) {
    let (app, main) = new_app(cx);
    let mut vcx = VisualTestContext::from_window(main, cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        app.demo_settings(Page::Account, cx);
        app.show_settings_page(Page::Privacy, cx);
        if let Some(session) = app.demo_session.as_mut() {
            session
                .chat_list
                .suggestions
                .add_action(quill::chatlist_suggestions::ACTION_PASSWORD);
        }
        cx.notify();
    });
    frames(vcx);
    app.update_in(vcx, |app, window, cx| {
        let field = app.twofa.check_password.clone();
        field.update(cx, |input, cx| input.set_value("secret", window, cx));
    });
    frames(vcx);
    let typed = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, cx| {
            app.twofa.check_password.read(cx).value().to_string()
        })
    };
    assert_eq!(typed(&app, vcx), "secret", "kept while the page shows");
    app.update(vcx, |app, cx| app.show_settings_page(Page::Calls, cx));
    frames(vcx);
    assert_eq!(typed(&app, vcx), "", "emptied when the page was left");
}

/// Sweep r4-10 (21-004): text typed in one two-step view never shows in
/// another: Forgot password? then Back, and Login email then Back, leave
/// every form empty.
#[gpui_kit::test]
fn text_typed_in_one_2fa_view_is_gone_in_the_next(cx: &mut TestAppContext) {
    use crate::ui::dialogs::callback_password::TwofaView;
    let (app, main) = new_app(cx);
    let mut vcx = VisualTestContext::from_window(main, cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        app.demo_settings(Page::Account, cx);
        app.show_settings_page(Page::Privacy, cx);
        app.open_twofa(cx);
    });
    let fill = |vcx: &mut VisualTestContext| {
        app.update_in(vcx, |app, window, cx| {
            app.twofa
                .new_password
                .update(cx, |input, cx| input.set_value("typed", window, cx));
            app.twofa
                .email
                .update(cx, |input, cx| input.set_value("a@b.c", window, cx));
            app.twofa
                .code
                .update(cx, |input, cx| input.set_value("12345", window, cx));
        });
    };
    let values = |vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, cx| {
            [
                app.twofa.new_password.read(cx).value().to_string(),
                app.twofa.email.read(cx).value().to_string(),
                app.twofa.code.read(cx).value().to_string(),
            ]
        })
    };
    for (into, back) in [
        (TwofaView::Recover, TwofaView::Status),
        (TwofaView::LoginEmail, TwofaView::Status),
    ] {
        app.update_in(vcx, |app, window, cx| {
            app.goto_twofa_view(into, window, cx);
        });
        fill(vcx);
        app.update_in(vcx, |app, window, cx| {
            app.goto_twofa_view(back, window, cx);
            app.goto_twofa_view(TwofaView::Change, window, cx);
        });
        assert_eq!(values(vcx), ["", "", ""], "{into:?} left text behind");
    }
}
