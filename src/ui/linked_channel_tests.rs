//! Issue 1772: a channel's discussion group leads back to the channel, from
//! the header's menu and the profile's More menu, over demos.

use crate::ui::app::QuillApp;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, px,
    size,
};
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::ids::ChatId;
use quill::lang::{keys, tr};
use quill::layout_style::LayoutStyle;
use quill::telegram::client::copy_and_parse;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

/// The demo's discussion group and its channel.
const GROUP: i64 = 82;
const CHANNEL: i64 = 83;
const LINKED: &str = "ready-profile-group-linked";

fn open(cx: &mut TestAppContext, demo: &'static str) -> (Entity<QuillApp>, VisualTestContext) {
    quill::power_saving::isolate_for_tests();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1500.), px(900.)), move |window, cx| {
        let view = cx
            .new(|cx| QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named(demo))));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the window built the app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut vcx);
    (app, vcx)
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

fn open_chat(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<ChatId> {
    app.act(vcx, |app, _| {
        app.set_window_scope(app.window_at(None));
        app.main_session().and_then(|s| s.open_chat_id())
    })
}

/// The group's full info, as TDLib sends it: `linked` is its channel.
fn link(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, linked: i64) {
    app.act(vcx, |app, cx| {
        let session = app.clients.main_demo_mut().expect("demo session");
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let seq = AtomicU64::new(session.last_seq + 1);
        let update = format!(
            r#"{{"@type":"updateSupergroupFullInfo","supergroup_id":{GROUP},"supergroup_full_info":{{"description":"","member_count":3,"linked_chat_id":{linked}}}}}"#
        );
        session.apply(copy_and_parse(&update, &seq, &sink).expect("parses"));
        cx.notify();
    });
    frames(vcx);
}

fn click(vcx: &mut VisualTestContext, id: &'static str) {
    vcx.update(|window, cx| window.click(id, cx));
    frames(vcx);
}

fn offered(vcx: &mut VisualTestContext, label: &str) -> bool {
    vcx.update(|window, _| !window.find_all_by_label(label).is_empty())
}

fn pick(vcx: &mut VisualTestContext, label: &str) {
    let item = vcx.update(|window, _| window.find_by_label(label).bounds());
    vcx.simulate_click(item.center(), Modifiers::default());
    frames(vcx);
}

fn open_channel() -> &'static str {
    tr(keys::Q_NEWSFEED_OPEN_CHANNEL)
}

/// Both menus, in both looks. The viewer has not joined the channel.
#[gpui_kit::test]
fn both_menus_open_the_groups_channel(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-linked-channel");
    for style in [LayoutStyle::Classic, LayoutStyle::Floating] {
        for menu in ["chat-more-menu", "info-panel-more"] {
            let (app, mut vcx) = open(cx, LINKED);
            app.act(&mut vcx, |app, cx| {
                app.appearance.layout = style;
                cx.notify();
            });
            frames(&mut vcx);
            assert_eq!(open_chat(&app, &mut vcx), Some(ChatId(GROUP)));
            click(&mut vcx, menu);
            pick(&mut vcx, open_channel());
            assert_eq!(
                open_chat(&app, &mut vcx),
                Some(ChatId(CHANNEL)),
                "{style:?} {menu}"
            );
        }
    }
}

/// Before the full info names a channel there is no entry; it comes with
/// the link and goes with it, and an entry already on screen then does
/// nothing.
#[gpui_kit::test]
fn the_entry_follows_the_link(cx: &mut TestAppContext) {
    for menu in ["chat-more-menu", "info-panel-more"] {
        let (_app, mut vcx) = open(cx, "ready-profile-group");
        click(&mut vcx, menu);
        if menu == "chat-more-menu" {
            let mute = tr(keys::Q_CHAT_MUTE_NOTIFICATIONS);
            assert!(offered(&mut vcx, mute), "the menu is open");
        }
        assert!(!offered(&mut vcx, open_channel()), "{menu}: not linked");

        let (app, mut vcx) = open(cx, LINKED);
        click(&mut vcx, menu);
        assert!(offered(&mut vcx, open_channel()), "{menu}: linked");
        link(&app, &mut vcx, 0);
        if offered(&mut vcx, open_channel()) {
            pick(&mut vcx, open_channel());
        }
        assert_eq!(
            open_chat(&app, &mut vcx),
            Some(ChatId(GROUP)),
            "{menu}: the link is gone"
        );
        vcx.simulate_keystrokes("escape");
        frames(&mut vcx);
        click(&mut vcx, menu);
        assert!(!offered(&mut vcx, open_channel()), "{menu}: removed");
    }
}

#[gpui_kit::test]
fn a_channel_offers_no_way_back(cx: &mut TestAppContext) {
    for menu in ["chat-more-menu", "info-panel-more"] {
        let (_app, mut vcx) = open(cx, "ready-profile-channel");
        click(&mut vcx, menu);
        assert!(!offered(&mut vcx, open_channel()), "{menu}");
    }
}

/// From the group's own window the channel opens in the main window.
#[gpui_kit::test]
fn a_chat_windows_menu_opens_the_channel(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, LINKED);
    let main: AnyWindowHandle = vcx.update(|window, _| window.window_handle());
    app.act_in(&mut vcx, |app, window, cx| {
        app.open_chat_in_new_window(ChatId(GROUP), window, cx);
    });
    frames(&mut vcx);
    let other = vcx
        .windows()
        .into_iter()
        .find(|handle| handle.window_id() != main.window_id())
        .expect("the group's window");
    let mut window = VisualTestContext::from_window(other, &vcx);
    frames(&mut window);
    click(&mut window, "chat-more-menu");
    pick(&mut window, open_channel());
    frames(&mut vcx);
    assert_eq!(open_chat(&app, &mut vcx), Some(ChatId(CHANNEL)));
}
