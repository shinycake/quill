//! The Edit box's Invite links page in the demo supergroup: the
//! revoked-links disclosure row toggles on click.
use crate::ui::app::QuillApp;
use crate::ui::dialogs::GroupSettingsView;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::ids::ChatId;

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(1000.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(
                window,
                cx,
                None,
                Some(ScreenshotDemo::named("ready-group-info-edit")),
            )
        });
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the app view");
    let vcx = VisualTestContext::from_window(handle.into(), cx);
    (app, vcx)
}

#[gpui_kit::test]
fn the_revoked_links_row_is_a_disclosure_that_toggles(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    vcx.run_until_parked();
    vcx.update(|_, cx| {
        app.act(cx, |app, cx| {
            app.open_group_settings_view(ChatId(61), GroupSettingsView::InviteLinks, cx);
        })
    });
    vcx.run_until_parked();
    let open = |vcx: &VisualTestContext| app.peek(vcx, |app, _| app.revoked_links_open(ChatId(61)));
    assert!(!open(&vcx));
    vcx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("revoked-links-toggle").is_some());
        window.click("revoked-links-toggle", cx);
    });
    // The box's own: a box for another chat starts collapsed.
    assert!(open(&vcx));
    vcx.update(|window, cx| window.click("revoked-links-toggle", cx));
    assert!(!open(&vcx));
}
