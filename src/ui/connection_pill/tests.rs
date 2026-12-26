//! Issue #1746: the connection state floats over the window, moves
//! nothing, and says nothing about a short interruption.

use super::{BADGE_CLEAR, DELAY, START_QUIET};
use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point,
    px, size,
};
use quill::layout_style::LayoutStyle;
use quill::telegram::envelope::ConnectionState;
use std::time::Duration;

fn open(
    cx: &mut TestAppContext,
    demo: &'static str,
    width: f32,
    height: f32,
) -> (Entity<QuillApp>, VisualTestContext) {
    quill::power_saving::isolate_for_tests();
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(width), px(height)), move |window, cx| {
        window.set_test_snapshots_supported(true);
        let view = cx
            .new(|cx| QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named(demo))));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the window built the app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    app.update(&mut vcx, |app, _| app.frame.window_active.set(true));
    frames(&mut vcx);
    (app, vcx)
}

fn frames(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

fn wait(vcx: &mut VisualTestContext, time: Duration) {
    vcx.executor().advance_clock(time);
    frames(vcx);
}

fn connect(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, state: ConnectionState) {
    app.update(vcx, |app, cx| {
        app.demo_session.as_mut().expect("demo session").connection = state;
        cx.notify();
    });
    frames(vcx);
}

fn pill(vcx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    vcx.update(|window, _| window.try_find("connection-pill").map(|pill| pill.bounds()))
}

/// The composer: Floating's card, or Classic's row.
fn composer_bounds(vcx: &mut VisualTestContext) -> Bounds<Pixels> {
    vcx.debug_bounds("conversation-composer")
        .or_else(|| vcx.debug_bounds("conversation-composer-row"))
        .expect("composer")
}

/// The chat list, the conversation's header and its composer.
fn layout(vcx: &mut VisualTestContext) -> [Bounds<Pixels>; 3] {
    let list = vcx.debug_bounds("chat-list-rows").expect("chat list");
    let header = vcx.debug_bounds("conversation-identity").expect("chat");
    let composer = composer_bounds(vcx);
    [list, header, composer]
}

/// A signed-in window past its quiet start.
fn running(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    let (app, mut vcx) = open(cx, "ready-chats", 1180., 800.);
    wait(&mut vcx, START_QUIET);
    (app, vcx)
}

#[gpui_kit::test]
fn a_drop_shorter_than_the_delay_draws_nothing(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-short");
    let (app, mut vcx) = running(cx);
    let before = layout(&mut vcx);

    connect(&app, &mut vcx, ConnectionState::Connecting);
    assert_eq!(pill(&mut vcx), None);
    assert_eq!(layout(&mut vcx), before);
    wait(&mut vcx, Duration::from_millis(990));
    assert_eq!(pill(&mut vcx), None);
    connect(&app, &mut vcx, ConnectionState::Ready);
    wait(&mut vcx, DELAY);
    assert_eq!(pill(&mut vcx), None);
    assert_eq!(layout(&mut vcx), before);

    // The next drop waits its own full delay.
    connect(&app, &mut vcx, ConnectionState::Connecting);
    wait(&mut vcx, Duration::from_millis(990));
    assert_eq!(pill(&mut vcx), None);
}

#[gpui_kit::test]
fn a_longer_drop_shows_a_pill_that_moves_nothing_and_goes(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-long");
    let (app, mut vcx) = running(cx);
    let before = layout(&mut vcx);

    connect(&app, &mut vcx, ConnectionState::Connecting);
    wait(&mut vcx, DELAY);
    let shown = pill(&mut vcx).expect("the connection pill");
    assert_eq!(layout(&mut vcx), before);
    let [list, _, composer] = before;
    // Lower left, over the chat list, clear of the unread badges and of
    // the composer.
    assert!(
        shown.bottom() <= px(800.) && shown.bottom() > px(760.),
        "{shown:?}"
    );
    assert!(shown.left() < list.left() + px(20.), "{shown:?} {list:?}");
    assert!(
        shown.right() <= list.right() - px(BADGE_CLEAR),
        "{shown:?} {list:?}"
    );
    assert!(shown.right() < composer.left());

    // Another lost state keeps it up, without a second wait.
    connect(&app, &mut vcx, ConnectionState::Updating);
    assert!(pill(&mut vcx).is_some());

    connect(&app, &mut vcx, ConnectionState::Ready);
    assert_eq!(pill(&mut vcx), None);
    assert_eq!(layout(&mut vcx), before);
}

/// The timer alone brings an idle window back to draw the pill.
#[gpui_kit::test]
fn the_delay_wakes_an_idle_window(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-wake");
    let (app, mut vcx) = running(cx);
    connect(&app, &mut vcx, ConnectionState::Connecting);
    vcx.executor().advance_clock(DELAY);
    vcx.run_until_parked();
    app.read_with(&vcx, |app, cx| {
        let presence = app.frame.surfaces.connection_pill.borrow();
        assert!(presence.peek().is_some(), "no frame was asked for");
        assert!(!presence.moving(crate::ui::surface_reveal::now_in(cx)));
    });
}

#[gpui_kit::test]
fn the_first_seconds_after_start_are_quiet(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-start");
    let (app, mut vcx) = open(cx, "ready-chats", 1180., 800.);
    connect(&app, &mut vcx, ConnectionState::Connecting);
    wait(&mut vcx, Duration::from_millis(2_900));
    assert_eq!(pill(&mut vcx), None);
    wait(&mut vcx, Duration::from_millis(100));
    assert!(pill(&mut vcx).is_some());
}

#[gpui_kit::test]
fn offline_uses_the_same_pill(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-offline");
    let (app, mut vcx) = running(cx);
    let before = layout(&mut vcx);
    connect(&app, &mut vcx, ConnectionState::WaitingForNetwork);
    assert_eq!(pill(&mut vcx), None);
    wait(&mut vcx, DELAY);
    assert!(pill(&mut vcx).is_some());
    assert_eq!(layout(&mut vcx), before);
    assert!(
        vcx.update(|window, _| window.try_find("proxy-strip-settings").is_none()),
        "no proxy link while there is no network"
    );
}

#[gpui_kit::test]
fn the_proxy_link_in_the_pill_opens_the_proxy_settings(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-proxy");
    let (app, mut vcx) = running(cx);
    connect(&app, &mut vcx, ConnectionState::ConnectingToProxy);
    wait(&mut vcx, DELAY);
    let shown = pill(&mut vcx).expect("the connection pill");
    let link = vcx.update(|window, _| window.find("proxy-strip-settings").bounds());
    assert!(shown.contains(&link.center()), "{shown:?} {link:?}");
    vcx.update(|window, cx| window.click("proxy-strip-settings", cx));
    frames(&mut vcx);
    app.read_with(&vcx, |app, _| {
        assert!(app.settings.open(), "the proxy list is a Settings page");
    });
}

#[gpui_kit::test]
fn a_click_beside_the_pill_reaches_the_chat_list(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-beside");
    // Short enough that the rows reach the bottom of the window.
    let (app, mut vcx) = open(cx, "ready-chats", 1180., 420.);
    wait(&mut vcx, START_QUIET);
    connect(&app, &mut vcx, ConnectionState::Connecting);
    wait(&mut vcx, DELAY);
    let shown = pill(&mut vcx).expect("the connection pill");
    let before = app.read_with(&vcx, |app, _| app.open_chat_id());
    vcx.simulate_click(
        point(shown.right() + px(12.), shown.center().y),
        Modifiers::none(),
    );
    frames(&mut vcx);
    let after = app.read_with(&vcx, |app, _| app.open_chat_id());
    assert_ne!(after, before, "the row beside the pill took the click");
}

#[gpui_kit::test]
fn one_column_puts_the_pill_above_the_composer(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-narrow");
    for style in [LayoutStyle::Classic, LayoutStyle::Floating] {
        let (app, mut vcx) = open(cx, "ready-chats", 560., 800.);
        app.update(&mut vcx, |app, cx| {
            app.appearance.layout = style;
            cx.notify();
        });
        wait(&mut vcx, START_QUIET);
        assert!(app.read_with(&vcx, |app, _| app.shell_layout().one_column));
        let composer = composer_bounds(&mut vcx);

        connect(&app, &mut vcx, ConnectionState::ConnectingToProxy);
        wait(&mut vcx, DELAY);
        let shown = pill(&mut vcx).expect("the connection pill");
        assert!(
            shown.bottom() <= composer.top(),
            "{style:?}: {shown:?} {composer:?}"
        );
        assert!(shown.bottom() > composer.top() - px(48.), "{style:?}");
        assert_eq!(composer_bounds(&mut vcx), composer);
    }
}

/// Behind another app the frame clock stands still, so the pill must not
/// wait for it to slide in: it would stay at its first, invisible frame.
#[gpui_kit::test]
fn a_window_behind_another_app_shows_the_pill_at_once(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-behind");
    let _motion = crate::ui::surface_reveal::enable_test_motion();
    let (app, mut vcx) = running(cx);
    app.update(&mut vcx, |app, _| app.frame.window_active.set(false));
    vcx.update(|_, cx| cx.set_reduce_motion(false));
    app.update(&mut vcx, |app, cx| {
        app.demo_session.as_mut().expect("demo session").connection =
            ConnectionState::WaitingForNetwork;
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.executor().advance_clock(DELAY);
    vcx.run_until_parked();
    app.read_with(&vcx, |app, cx| {
        let presence = app.frame.surfaces.connection_pill.borrow();
        assert!(!app.frame.window_active.get(), "the premise");
        assert!(presence.peek().is_some());
        assert!(!presence.moving(crate::ui::surface_reveal::now_in(cx)));
    });
}

#[gpui_kit::test]
fn a_hidden_chat_list_puts_the_pill_above_the_composer(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pill-hidden-list");
    let (app, mut vcx) = running(cx);
    // Set, not toggled: a toggle is saved to the window state, which the
    // tests of this process share.
    app.update(&mut vcx, |app, cx| {
        app.frame.sidebar =
            crate::ui::sidebar_reveal::SidebarReveal::new(true, quill::clock::Instant::now());
        cx.notify();
    });
    frames(&mut vcx);
    let composer = composer_bounds(&mut vcx);
    assert!(
        composer.left() < px(20.),
        "the list is hidden: {composer:?}"
    );

    connect(&app, &mut vcx, ConnectionState::Connecting);
    wait(&mut vcx, DELAY);
    let shown = pill(&mut vcx).expect("the connection pill");
    assert!(shown.bottom() <= composer.top(), "{shown:?} {composer:?}");
}
