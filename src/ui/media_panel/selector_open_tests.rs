//! Where the selector opens from a message, with real clicks: a right click
//! on the bubble, then the strip's button to all reactions.

use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable as _, Modifiers, MouseButton, Pixels, Point,
    TestAppContext, VisualTestContext, point, px, size,
};
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::ids::{ChatId, ChatMessage, MessageId};
use quill::telegram::client::copy_and_parse;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const CHAT: ChatId = ChatId(11);
/// Ids past the demo's own, so they are the newest messages.
const SENT: i64 = 9_001;

fn open(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    quill::power_saving::isolate_for_tests();
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1300.), px(900.)), move |window, cx| {
        let view = cx.new(|cx| {
            let demo = ScreenshotDemo::named("ready-reactions");
            QuillApp::new_with_demo(window, cx, None, Some(demo))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let focus = view.focus_handle(cx);
        window.focus(&focus, cx);
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut vcx);
    (app, vcx)
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// `text` arrives in the open chat, sent or received.
fn arrive(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, outgoing: bool, text: &str) {
    app.act(vcx, |app, cx| {
        let session = app.clients.main_demo_mut().expect("demo session");
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let seq = AtomicU64::new(session.last_seq + 1);
        let update = serde_json::json!({"@type": "updateNewMessage", "message": {
            "id": SENT, "chat_id": CHAT.0, "is_outgoing": outgoing, "date": 1_790_000_000,
            "sender_id": {"@type": "messageSenderUser", "user_id": 11},
            "content": {"@type": "messageText",
                "text": {"@type": "formattedText", "text": text, "entities": []}}}});
        session.apply(copy_and_parse(&update.to_string(), &seq, &sink).expect("parses"));
        cx.notify();
    });
    frames(vcx);
}

fn bubble(vcx: &mut VisualTestContext) -> Bounds<Pixels> {
    vcx.update(|_, _| {
        crate::ui::vanish::painted(ChatMessage::new(CHAT, MessageId(SENT)))
            .and_then(|painted| painted.1)
    })
    .expect("the bubble was painted")
}

/// Right click at `at`, then the strip's "all reactions" button.
fn all_reactions_at(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    at: Point<Pixels>,
) -> Bounds<Pixels> {
    vcx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    vcx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    frames(vcx);
    app.act(vcx, |app, cx| {
        let session = app.clients.main_demo_mut().expect("demo session");
        let id = MessageId(SENT);
        crate::ui::demos::reaction_fixtures::seed_reaction_options(session, CHAT, id);
        // The strip expands into the panel only with custom emoji allowed.
        let options = &mut session.stickers.message_reaction_options;
        if let Some(options) = options.ready_mut(CHAT, id) {
            options.allow_custom_emoji = true;
        }
        cx.notify();
    });
    frames(vcx);
    let expand = vcx
        .debug_bounds("reaction-strip-expand")
        .expect("the strip's button to all reactions");
    vcx.simulate_click(expand.center(), Modifiers::default());
    frames(vcx);
    vcx.update(|window, _| window.try_find("media-panel").map(|panel| panel.bounds()))
        .expect("the selector")
}

fn visible(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Bounds<Pixels> {
    app.peek(vcx, |app, _| {
        app.history.viewport.get().expect("painted").readable
    })
}

#[gpui_kit::test]
fn a_short_message_stays_wholly_visible(cx: &mut TestAppContext) {
    for outgoing in [false, true] {
        let (app, mut vcx) = open(cx);
        arrive(&app, &mut vcx, outgoing, "See you at the station at nine.");
        let message = bubble(&mut vcx);
        let panel = all_reactions_at(&app, &mut vcx, message.center());
        assert!(
            !panel.intersects(&message),
            "outgoing {outgoing}: {panel:?} over {message:?}"
        );
        assert_eq!(panel.size.height, px(452.), "its normal height");
        assert!(panel.left() >= px(8.) && panel.right() <= px(1292.));
        assert!(panel.top() >= px(8.) && panel.bottom() <= px(892.));
        // It stays put when more arrives: the place was chosen once.
        app.act(&mut vcx, |_, cx| cx.notify());
        frames(&mut vcx);
        let again = vcx.update(|window, _| window.find("media-panel").bounds());
        assert_eq!(again, panel);
    }
}

#[gpui_kit::test]
fn a_very_tall_message_keeps_the_clicked_part_visible(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let tall = "A long line of a long message, one of very many.\n".repeat(120);
    arrive(&app, &mut vcx, false, &tall);
    let seen = bubble(&mut vcx).intersect(&visible(&app, &mut vcx));
    assert!(seen.size.height > px(500.), "{seen:?}");
    let click = point(seen.left() + px(40.), seen.center().y);
    let panel = all_reactions_at(&app, &mut vcx, click);
    assert!(!panel.contains(&click), "{click:?} under {panel:?}");
    assert!(panel.left() >= px(8.) && panel.right() <= px(1292.));
    assert!(panel.top() >= px(8.) && panel.bottom() <= px(892.));
}

/// From the menu, in every look, the panel leaves the message in sight.
#[gpui_kit::test]
fn it_opens_clear_of_the_message_in_every_look(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-selector-looks");
    let (app, mut vcx) = open(cx);
    arrive(&app, &mut vcx, false, "See you at the station at nine.");
    // The demo has a menu of its own open.
    app.act(&mut vcx, |app, _| app.close_message_menu());
    crate::ui::every_look_tests::in_every_look(&app, &mut vcx, 800., |vcx, look| {
        let message = bubble(vcx);
        let panel = all_reactions_at(&app, vcx, message.center());
        assert!(
            !panel.intersects(&message),
            "{look:?}: {panel:?} {message:?}"
        );
        app.act(vcx, |app, cx| app.close_media_panel(cx));
        frames(vcx);
    });
}
