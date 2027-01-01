//! Edit contact opened before the full user info arrives: Save never sends
//! the empty field as the note, and the note goes in once it lands (needs
//! the `demo-capture` feature for gpui-kit's test support).
use crate::ui::app::QuillApp;
use crate::ui::dialogs::{ContactNote, ProfileDialog};
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::state::UserFullInfoData;

const USER: i64 = 81;

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(800.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(
                window,
                cx,
                None,
                Some(ScreenshotDemo::named("ready-profile-user")),
            )
        });
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let Some(app) = slot.borrow().clone() else {
        panic!("the window opened");
    };
    let vcx = VisualTestContext::from_window(handle.into(), cx);
    (app, vcx)
}

fn frame(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(|window, cx| window.render_frame(cx));
}

fn note_state(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
) -> Option<(ContactNote, String)> {
    app.peek(vcx, |app, cx| match &app.dialogs.profile_dialog {
        Some(ProfileDialog::EditContact(dialog)) => {
            Some((dialog.note, dialog.note_input.read(cx).value().to_string()))
        }
        _ => None,
    })
}

#[gpui_kit::test]
fn edit_contact_waits_for_the_note_before_saving(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    app.act_in(vcx, |app, window, cx| {
        if let Some(session) = app.main_session_mut() {
            assert!(session.user(USER).is_some(), "the demo has user {USER}");
            session.users_state.user_full_infos.remove(&USER);
        }
        app.open_edit_contact_dialog(USER, window, cx);
    });
    frame(vcx);
    assert_eq!(
        note_state(&app, vcx),
        Some((ContactNote::Unseeded, String::new()))
    );
    // Round 17 C finding 24: Save before the note is known goes through
    // (the note is sent as "keep", null), so a full-info fetch that never
    // answers does not hold the rename up for good.
    let saved = app.act_in(vcx, |app, _, cx| app.submit_edit_contact(cx));
    assert!(saved);

    app.act_in(vcx, |app, _, _| {
        let mut info = UserFullInfoData::default();
        info.extras.note = "Met at the conference".into();
        if let Some(session) = app.main_session_mut() {
            session.users_state.user_full_infos.insert(USER, info);
        }
    });
    frame(vcx);
    assert_eq!(
        note_state(&app, vcx),
        Some((ContactNote::Seeded, "Met at the conference".to_string()))
    );
}

#[gpui_kit::test]
fn a_note_typed_while_waiting_is_kept(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    app.act_in(vcx, |app, window, cx| {
        if let Some(session) = app.main_session_mut() {
            session.users_state.user_full_infos.remove(&USER);
        }
        app.open_edit_contact_dialog(USER, window, cx);
        if let Some(ProfileDialog::EditContact(dialog)) = &app.dialogs.profile_dialog {
            dialog
                .note_input
                .update(cx, |input, cx| input.set_value("typed", window, cx));
        }
        let mut info = UserFullInfoData::default();
        info.extras.note = "old".into();
        if let Some(session) = app.main_session_mut() {
            session.users_state.user_full_infos.insert(USER, info);
        }
    });
    frame(vcx);
    assert_eq!(
        note_state(&app, vcx),
        Some((ContactNote::Seeded, "typed".to_string()))
    );
}

#[gpui_kit::test]
fn a_failed_full_info_ends_the_loading_wait(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    app.act_in(vcx, |app, window, cx| {
        if let Some(session) = app.main_session_mut() {
            session.users_state.user_full_infos.remove(&USER);
        }
        app.open_edit_contact_dialog(USER, window, cx);
    });
    frame(vcx);
    assert_eq!(
        note_state(&app, vcx).map(|(note, _)| note),
        Some(ContactNote::Unseeded)
    );
    app.act_in(vcx, |app, _, _| {
        if let Some(session) = app.main_session_mut() {
            session
                .users_state
                .user_full_infos
                .fail_unsent(USER, "unreachable".into());
        }
    });
    frame(vcx);
    assert_eq!(
        note_state(&app, vcx).map(|(note, _)| note),
        Some(ContactNote::Unavailable),
        "the field stops saying Loading"
    );
    // The box can still save: the stored note is kept, not cleared.
    let saved = app.act_in(vcx, |app, _, cx| app.submit_edit_contact(cx));
    assert!(saved);
}

#[gpui_kit::test]
fn a_birthday_refusal_goes_when_a_field_is_corrected(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    app.act_in(vcx, |app, window, cx| {
        app.show_birthday_dialog(None, window, cx);
        let Some(ProfileDialog::Birthday(dialog)) = &app.dialogs.profile_dialog else {
            panic!("the birthday form is open");
        };
        dialog
            .day_input
            .update(cx, |input, cx| input.set_value("99", window, cx));
        dialog
            .month_input
            .update(cx, |input, cx| input.set_value("1", window, cx));
        assert!(
            !app.submit_birthday(false, cx),
            "an impossible day is refused"
        );
        let Some(ProfileDialog::Birthday(dialog)) = &app.dialogs.profile_dialog else {
            panic!("still open");
        };
        assert!(dialog.shown_error(cx).is_some(), "the reason shows");
        dialog
            .day_input
            .update(cx, |input, cx| input.set_value("9", window, cx));
        assert!(dialog.shown_error(cx).is_none(), "corrected: it goes");
    });
}

/// A box replaced while its save is out no longer waits for the request,
/// and the box that replaced it is the one on screen.
#[gpui_kit::test]
fn replacing_a_saving_edit_contact_box_drops_its_wait(cx: &mut TestAppContext) {
    use crate::ui::dialogs::ContactSave;
    use quill::ids::RequestId;
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    app.act_in(vcx, |app, window, cx| {
        app.open_edit_contact_dialog(USER, window, cx);
        if let Some(ProfileDialog::EditContact(dialog)) = &mut app.dialogs.profile_dialog {
            dialog.save = ContactSave::Saving(RequestId(77));
        }
        app.open_birthday_privacy(cx);
        assert!(
            app.dialogs.profile_dialog.is_none(),
            "the birthday privacy link closes the box it was in"
        );
        app.open_edit_contact_dialog(USER, window, cx);
        app.open_profile_dialog(ProfileDialog::ChangePhone);
        assert!(matches!(
            app.dialogs.profile_dialog,
            Some(ProfileDialog::ChangePhone)
        ));
    });
}

#[test]
fn a_box_is_found_again_by_its_kind_and_person() {
    use quill::profile_forms::PersonalPhotoMode;
    let photo = |user_id| ProfileDialog::PersonalPhoto {
        user_id,
        mode: PersonalPhotoMode::Set,
        path: None,
    };
    assert_eq!(photo(1).owner(), photo(1).owner());
    assert_ne!(photo(1).owner(), photo(2).owner(), "another person's box");
    assert_ne!(photo(1).owner(), ProfileDialog::ChangePhone.owner());
}
