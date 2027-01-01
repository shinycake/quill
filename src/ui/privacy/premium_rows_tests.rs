//! The privacy editor's Premium upsells over the `ready-privacy` demo: the
//! Subscribe rows of Last seen and Voice messages, the locked voice choice
//! and the one-time last seen warning.
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::privacy::PrivacyEditorTarget;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::{DialogKind, QuillShell};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::privacy::prefs::{last_seen_warning_seen, set_privacy_hints_persistence};
use quill::privacy::{PrivacyKeyState, PrivacyRuleDetail};
use quill::telegram::requests::PrivacyWho;
use quill::telegram::requests_privacy::PrivacySettingKey;

fn new_app(
    cx: &mut TestAppContext,
    premium: bool,
) -> (Entity<QuillApp>, Entity<QuillShell>, VisualTestContext) {
    set_privacy_hints_persistence(false);
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(900.)), move |window, cx| {
        let demo = ScreenshotDemo::named("ready-privacy");
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some((view, shell.clone()));
        Root::new(shell, window, cx)
    });
    let (app, shell) = slot.borrow().clone().expect("the app view");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    app.act(&mut vcx, |app, cx| {
        if let Some(session) = app.clients.main_demo_mut() {
            session.payments.premium_option = Some(premium);
        }
        cx.notify();
    });
    frames(&mut vcx);
    (app, shell, vcx)
}

fn frames(vcx: &mut VisualTestContext) {
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

fn has(vcx: &mut VisualTestContext, id: &'static str) -> bool {
    vcx.update(|window, _| window.try_find(id).is_some())
}

fn show_last_seen_to_everybody(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.act(vcx, |app, cx| {
        if let Some(session) = app.clients.main_demo_mut() {
            session.settings.privacy.insert(
                PrivacySettingKey::ShowStatus,
                PrivacyKeyState::Ready(PrivacyRuleDetail {
                    who: Some(PrivacyWho::Everybody),
                    ..Default::default()
                }),
            );
        }
        cx.notify();
    });
    frames(vcx);
}

fn click(vcx: &mut VisualTestContext, id: &'static str) {
    vcx.update(|window, cx| window.click(id, cx));
    frames(vcx);
}

fn open_editor(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, key: PrivacySettingKey) {
    app.act(vcx, |app, cx| {
        app.privacy
            .layer
            .open_editor(PrivacyEditorTarget::Rule(key));
        cx.notify();
    });
    frames(vcx);
}

fn rule_who(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    key: PrivacySettingKey,
) -> Option<PrivacyWho> {
    app.peek(vcx, |app, _| {
        match app.main_session()?.settings.privacy.get(&key)? {
            PrivacyKeyState::Ready(detail) => detail.who,
            _ => None,
        }
    })
}

fn premium_page(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<(bool, String)> {
    app.peek(vcx, |app, _| {
        app.main_session().map(|session| {
            (
                session.payments.hub.premium_open(),
                session.payments.hub.premium_ref().to_string(),
            )
        })
    })
}

fn dialog(shell: &Entity<QuillShell>, vcx: &mut VisualTestContext) -> Option<DialogKind> {
    shell.read_with(vcx, |shell, _| shell.open_dialog.kind())
}

fn choose(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    key: PrivacySettingKey,
    who: PrivacyWho,
) {
    app.act_in(vcx, |app, window, cx| {
        app.set_privacy_target_who(PrivacyEditorTarget::Rule(key), who, window, cx);
    });
    frames(vcx);
}

#[gpui_kit::test]
fn a_free_account_can_subscribe_from_last_seen(cx: &mut TestAppContext) {
    let (app, _shell, mut vcx) = new_app(cx, false);
    let vcx = &mut vcx;
    open_editor(&app, vcx, PrivacySettingKey::ShowStatus);
    assert!(has(vcx, "privacy-lastseen-subscribe"));
    click(vcx, "privacy-lastseen-subscribe");
    assert_eq!(
        premium_page(&app, vcx),
        Some((true, "lastseen".to_string()))
    );
}

#[gpui_kit::test]
fn premium_and_everybody_hide_the_last_seen_subscribe_row(cx: &mut TestAppContext) {
    let (app, _shell, mut vcx) = new_app(cx, true);
    let vcx = &mut vcx;
    open_editor(&app, vcx, PrivacySettingKey::ShowStatus);
    assert!(!has(vcx, "privacy-lastseen-subscribe"));
    show_last_seen_to_everybody(&app, vcx);
    app.act(vcx, |app, cx| {
        if let Some(session) = app.clients.main_demo_mut() {
            session.payments.premium_option = Some(false);
        }
        cx.notify();
    });
    frames(vcx);
    assert!(!has(vcx, "privacy-lastseen-subscribe"), "nothing is hidden");
}

#[gpui_kit::test]
fn a_free_account_confirms_hiding_last_seen_once(cx: &mut TestAppContext) {
    let (app, shell, mut vcx) = new_app(cx, false);
    let vcx = &mut vcx;
    let key = PrivacySettingKey::ShowStatus;
    open_editor(&app, vcx, key);
    show_last_seen_to_everybody(&app, vcx);
    assert!(!has(vcx, "privacy-lastseen-subscribe"));

    choose(&app, vcx, key, PrivacyWho::Nobody);
    assert_eq!(dialog(&shell, vcx), Some(DialogKind::LastSeenWarning));
    click(vcx, "lastseen-warning-cancel");
    assert_eq!(rule_who(&app, vcx, key), Some(PrivacyWho::Everybody));
    assert!(!last_seen_warning_seen());

    choose(&app, vcx, key, PrivacyWho::Nobody);
    click(vcx, "lastseen-warning-continue");
    assert_eq!(rule_who(&app, vcx, key), Some(PrivacyWho::Nobody));
    assert!(last_seen_warning_seen());
    assert_ne!(dialog(&shell, vcx), Some(DialogKind::LastSeenWarning));

    choose(&app, vcx, key, PrivacyWho::Contacts);
    assert_eq!(
        rule_who(&app, vcx, key),
        Some(PrivacyWho::Contacts),
        "asked only once"
    );
    assert_ne!(dialog(&shell, vcx), Some(DialogKind::LastSeenWarning));
}

/// Leaving Settings (a notification click, a link) while the warning is up
/// closes it, so it does not float over the chat and save the rule there.
#[gpui_kit::test]
fn leaving_settings_closes_the_last_seen_warning(cx: &mut TestAppContext) {
    let (app, shell, mut vcx) = new_app(cx, false);
    let vcx = &mut vcx;
    let key = PrivacySettingKey::ShowStatus;
    open_editor(&app, vcx, key);
    show_last_seen_to_everybody(&app, vcx);
    choose(&app, vcx, key, PrivacyWho::Nobody);
    assert_eq!(dialog(&shell, vcx), Some(DialogKind::LastSeenWarning));
    app.act(vcx, |app, cx| {
        app.settings.nav =
            crate::ui::settings_window::SettingsNav::Page(quill::settings_catalog::Page::Privacy);
        app.close_settings();
        cx.notify();
    });
    frames(vcx);
    assert!(app.peek(vcx, |app, _| {
        app.privacy.layer.last_seen_warning().is_none()
    }));
    assert_ne!(dialog(&shell, vcx), Some(DialogKind::LastSeenWarning));
    assert_eq!(rule_who(&app, vcx, key), Some(PrivacyWho::Everybody));
}

#[gpui_kit::test]
fn voice_messages_offer_premium_to_a_free_account(cx: &mut TestAppContext) {
    let (app, _shell, mut vcx) = new_app(cx, false);
    let vcx = &mut vcx;
    let key = PrivacySettingKey::AllowVoiceMessages;
    open_editor(&app, vcx, key);
    choose(&app, vcx, key, PrivacyWho::Nobody);
    assert_eq!(
        rule_who(&app, vcx, key),
        Some(PrivacyWho::Everybody),
        "locked"
    );
    assert!(has(vcx, "privacy-voices-subscribe"));
    click(vcx, "privacy-voices-subscribe");
    assert_eq!(
        premium_page(&app, vcx),
        Some((true, "voice_restrictions_require_premium".to_string()))
    );
}

#[gpui_kit::test]
fn premium_unlocks_voice_message_choices(cx: &mut TestAppContext) {
    let (app, _shell, mut vcx) = new_app(cx, true);
    let vcx = &mut vcx;
    let key = PrivacySettingKey::AllowVoiceMessages;
    open_editor(&app, vcx, key);
    assert!(!has(vcx, "privacy-voices-subscribe"));
    choose(&app, vcx, key, PrivacyWho::Nobody);
    assert_eq!(rule_who(&app, vcx, key), Some(PrivacyWho::Nobody));
}

/// Adding to an exception list while the rule is not loaded sends nothing,
/// so the picker stays open instead of closing on an edit that was ignored.
#[gpui_kit::test]
fn the_exception_picker_closes_only_when_the_edit_went_out(cx: &mut TestAppContext) {
    use crate::ui::privacy::PrivacyExceptionKind;
    use crate::ui::privacy_layer::ExceptionPicker;
    let (app, _shell, mut vcx) = new_app(cx, true);
    let vcx = &mut vcx;
    let key = PrivacySettingKey::ShowStatus;
    let target = PrivacyEditorTarget::Rule(key);
    let add = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.act(vcx, |app, cx| {
            app.privacy
                .layer
                .open_exceptions(target, PrivacyExceptionKind::Always);
            app.privacy
                .layer
                .open_exception_picker(ExceptionPicker::Contacts);
            app.edit_exception(target, PrivacyExceptionKind::Always, 7, true, cx);
        });
        app.peek(vcx, |app, _| {
            app.privacy.layer.exception_picker() != ExceptionPicker::Closed
        })
    };
    app.act(vcx, |app, _| {
        if let Some(session) = app.clients.main_demo_mut() {
            session
                .settings
                .privacy
                .insert(key, PrivacyKeyState::Failed { stale: None });
        }
    });
    assert!(add(&app, vcx), "a failed rule ignores the edit");
    app.act(vcx, |app, _| {
        if let Some(session) = app.clients.main_demo_mut() {
            session
                .settings
                .privacy
                .insert(key, PrivacyKeyState::Ready(PrivacyRuleDetail::default()));
        }
    });
    assert!(
        !add(&app, vcx),
        "a ready rule takes it and the picker closes"
    );
}
