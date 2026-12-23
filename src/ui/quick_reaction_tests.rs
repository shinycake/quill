//! Settings, "Quick reaction": Premium accounts can pick a custom emoji.
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;

use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use quill::settings_catalog::Page;

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// Settings, Chats, with installed custom emoji packs.
fn settings(cx: &mut TestAppContext, premium: bool) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(2400.)), move |window, cx| {
        let demo = ScreenshotDemo::named("ready-chats");
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut vcx);
    app.update(&mut vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("demo session");
        session.payments.premium_option = Some(premium);
        // One installed pack with its sticker, as TDLib brings them.
        let sticker = quill::telegram::envelope::StickerItem {
            custom_emoji_id: Some(10),
            id: 10,
            set_id: 1,
            emoji: "\u{1f600}".into(),
            width: 100,
            height: 100,
            format: quill::telegram::envelope::StickerFormat::Webp,
            file_id: quill::ids::FileId(0),
            thumb_file_id: None,
            thumb_width: 0,
            thumb_height: 0,
            premium: None,
        };
        session.stickers.emoji.lists.installed.succeed(vec![
            quill::telegram::envelope::StickerSetInfo {
                id: 1,
                title: "Faces".into(),
                name: "faces".into(),
                size: 1,
                is_installed: true,
                is_official: false,
                is_owned: false,
                covers: vec![sticker.clone()],
                cover_files: Vec::new(),
                is_viewed: true,
            },
        ]);
        session.media.media_library.insert(1, vec![sticker]);
        app.close_media_panel(cx);
        app.open_settings(Some(Page::Chats), cx);
        cx.notify();
    });
    frames(&mut vcx);
    (app, vcx)
}

#[gpui_kit::test]
fn a_premium_account_picks_a_custom_quick_reaction(cx: &mut TestAppContext) {
    let (app, mut vcx) = settings(cx, true);
    let more = vcx
        .debug_bounds("quick-reaction-more")
        .expect("Show all reactions");
    vcx.simulate_click(more.center(), Modifiers::default());
    frames(&mut vcx);
    let custom = vcx
        .debug_bounds("panel-custom-emoji-10")
        .expect("a custom emoji of the first pack");
    vcx.simulate_click(custom.center(), Modifiers::default());
    frames(&mut vcx);
    app.read_with(&vcx, |app, _| {
        let session = app.session().expect("session");
        assert_eq!(
            session.stickers.default_reaction,
            Some(quill::state::ReactionChoice::CustomEmoji(10))
        );
        assert!(!app.pickers.media_panel.is_open(), "the panel closes");
    });
    assert!(vcx.debug_bounds("quick-reaction-current").is_some());
}

#[gpui_kit::test]
fn an_account_without_premium_is_offered_no_custom_emoji(cx: &mut TestAppContext) {
    let (_app, mut vcx) = settings(cx, false);
    assert!(vcx.debug_bounds("quick-reaction-strip").is_some());
    assert!(vcx.debug_bounds("quick-reaction-more").is_none());
}
