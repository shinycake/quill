//! A chat marked as unread while it is on screen is closed and stays marked
//! (Telegram Desktop `HistoryWidget::unreadCountUpdated` →
//! `closeCurrent`). Needs the `demo-capture` feature for gpui-kit's test
//! support.
use super::tests::{Harness, OPEN, OTHER, new_app};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext};
use quill::ids::ChatId;
use quill::telegram::client::copy_and_parse;

/// The server's word that `chat` was marked (or unmarked) on another
/// device, then a frame of `window`.
fn mark(h: &Harness, cx: &mut TestAppContext, window: AnyWindowHandle, chat: ChatId, marked: bool) {
    h.settle(cx);
    h.app.update(cx, |app, cx| {
        let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
        let json = format!(
            r#"{{"@type":"updateChatIsMarkedAsUnread","chat_id":{},"is_marked_as_unread":{marked}}}"#,
            chat.0
        );
        let session = app.demo_session.as_mut().expect("demo");
        app.demo_ui
            .seq
            .store(session.last_seq, std::sync::atomic::Ordering::SeqCst);
        let owned = copy_and_parse(&json, &app.demo_ui.seq, &sink).expect("parses");
        session.apply(owned);
        cx.notify();
    });
    let _ = cx.update_window(window, |_, window, cx| window.render_frame(cx));
    cx.run_until_parked();
}

fn marked(h: &Harness, cx: &mut TestAppContext, chat: ChatId) -> bool {
    h.app.read_with(cx, |app, _| {
        app.session()
            .and_then(|s| s.chats.get(&chat.0))
            .is_some_and(|chat| chat.is_marked_as_unread)
    })
}

#[gpui_kit::test]
fn the_open_chat_closes_when_it_is_marked_unread(cx: &mut TestAppContext) {
    let h = new_app(cx);
    assert_eq!(h.open_chat(cx), Some(OPEN));
    mark(&h, cx, h.main, OPEN, true);
    assert_eq!(h.open_chat(cx), None);
    assert!(marked(&h, cx, OPEN), "the mark stays");
}

#[gpui_kit::test]
fn the_open_chat_stays_for_another_chats_mark_and_for_a_removed_one(cx: &mut TestAppContext) {
    let h = new_app(cx);
    mark(&h, cx, h.main, OTHER, true);
    mark(&h, cx, h.main, OPEN, false);
    assert!(marked(&h, cx, OTHER), "the update landed");
    assert_eq!(h.open_chat(cx), Some(OPEN));
}

#[gpui_kit::test]
fn a_chat_window_closes_when_its_chat_is_marked_unread(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let window = h.open_in_new_window(OTHER, cx);
    mark(&h, cx, window, OTHER, true);
    assert!(
        cx.windows()
            .iter()
            .all(|open| open.window_id() != window.window_id()),
        "the window closed"
    );
    assert!(marked(&h, cx, OTHER));
}
