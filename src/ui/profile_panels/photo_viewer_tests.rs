//! A group's info panel avatar opens the photo viewer on the current
//! photo, with the earlier photos after it.

use crate::ui::app::QuillApp;
use crate::ui::demos::group_photos::PHOTO_GROUP;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::{AppContext, Modifiers, TestAppContext, VisualTestContext, px, size};
use quill::ids::ChatId;
use quill::state::{PhotoDelete, PhotoOwner};

fn frames(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

#[gpui_kit::test]
fn the_group_avatar_opens_its_photos_newest_first(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named("ready-info-group-photos");
    let handle = cx.open_window(size(px(1200.), px(900.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut vcx);
    let Some(app) = slot.borrow().clone() else {
        panic!("the window opened");
    };
    let avatar = vcx.update(|window, _| window.find_by_label("View photos").bounds());
    vcx.simulate_click(avatar.center(), Modifiers::default());
    frames(&mut vcx);

    let opened = app.peek(&vcx, |app, _| {
        (
            app.viewer.state.source().profile_owner(),
            app.viewer.state.current().map(|item| item.message_id.0),
            app.profile_photo_facts()
                .map(|facts| (facts.header, facts.actions)),
        )
    });
    let (owner, photo, facts) = opened;
    assert_eq!(owner, Some(PhotoOwner::Chat(ChatId(PHOTO_GROUP))));
    assert_eq!(photo, Some(9303));
    let Some((header, actions)) = facts else {
        panic!("a gallery photo is on screen");
    };
    assert_eq!(header, "Photo 1 of 3");
    // The creator may delete the current photo; it is already the main one.
    assert_eq!(
        actions.delete,
        Some(PhotoDelete::ChatPhoto {
            chat_id: ChatId(PHOTO_GROUP)
        })
    );
    assert!(!actions.set_main && !actions.report);

    app.act(&mut vcx, |app, cx| app.step_media_viewer(1, cx));
    frames(&mut vcx);
    let next = app.peek(&vcx, |app, _| {
        (
            app.viewer.state.current().map(|item| item.message_id.0),
            app.profile_photo_facts()
                .map(|facts| (facts.header, facts.actions.set_main)),
        )
    });
    assert_eq!(next, (Some(9302), Some(("Photo 2 of 3".to_string(), true))));

    // A gallery still waiting for its photos opens when they land, but
    // not over a viewer opened since.
    let owner = PhotoOwner::Chat(ChatId(PHOTO_GROUP));
    let reopened = app.act(&mut vcx, |app, cx| {
        app.close_media_viewer(cx);
        app.wait_for_profile_gallery(owner);
        app.pump_profile_gallery(cx);
        app.viewer.state.is_open()
    });
    assert!(reopened, "the photos landed: the gallery opens");
    let late = app.act(&mut vcx, |app, cx| {
        // The gallery that just opened gives the photo to open (and close)
        // again meanwhile.
        let photo = app.viewer.state.items().to_vec();
        app.close_media_viewer(cx);
        app.wait_for_profile_gallery(owner);
        app.viewer.state = quill::media_viewer::MediaViewer::open(photo, 0);
        app.viewer.state.close();
        app.pump_profile_gallery(cx);
        (
            app.viewer.state.is_open(),
            app.dialogs.pending_profile_gallery.is_some(),
        )
    });
    assert_eq!(late, (false, false), "dropped, not opened late");

    // A lock in between drops it, even unlocked again before the photos
    // land: the pump first runs after the unlock.
    let after_lock = app.act(&mut vcx, |app, cx| {
        app.wait_for_profile_gallery(owner);
        app.account.passcode.force_locked(true);
        app.account.passcode.force_locked(false);
        app.pump_profile_gallery(cx);
        (
            app.viewer.state.is_open(),
            app.dialogs.pending_profile_gallery.is_some(),
        )
    });
    assert_eq!(after_lock, (false, false), "the lock dropped it");

    // So does closing the info panel that asked, in the same chat.
    let after_close = app.act(&mut vcx, |app, cx| {
        app.wait_for_profile_gallery(owner);
        app.close_info_panel(cx);
        app.pump_profile_gallery(cx);
        (
            app.viewer.state.is_open(),
            app.dialogs.pending_profile_gallery.is_some(),
        )
    });
    assert_eq!(after_close, (false, false), "the closed panel dropped it");

    // A user's photos whose request is gone with no answer end the wait
    // with a note instead of leaving it armed.
    let user = PhotoOwner::User(4242);
    let dropped = app.act(&mut vcx, |app, cx| {
        app.wait_for_profile_gallery(user);
        app.pump_profile_gallery(cx);
        (
            app.dialogs.pending_profile_gallery.is_some(),
            app.viewer.state.is_open(),
        )
    });
    assert_eq!(dropped, (false, false), "no request left: the wait ended");
}
