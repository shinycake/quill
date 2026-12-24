//! What a press of the down button ends, and what ends a press.
use super::down_unread_server::*;
use super::*;
use crate::ui::conversation::unread_jump::UnreadSeek;
use crate::ui::history_state::{ScrollAim, ScrollGoal};
use crate::ui::shortcut_pack::HistoryKey;
use gpui_kit::{Modifiers, point};

/// A reply tapped, or another control of the open view, pointing at
/// `target`.
fn tap(run: &mut Run, target: i64) {
    run.in_view(|app, _, cx| {
        let live = app.live.as_mut().expect("live");
        live.driver
            .jump_to_chat_search_message(MessageId(target))
            .expect("asked");
        cx.notify();
    });
    run.pump();
}

/// Nothing unread, a window around a message near the end that stops short
/// of the latest one: the press goes to the end, not back to that message.
fn end_after_a_jump(cx: &mut TestAppContext, view: View) {
    let mut case = Case::new(view).unread(&[]);
    case.read = 300;
    let mut run = Run::open(cx, case);
    let newest = run.with(|server| server.newest());
    // The pages that would carry the window on to the end are still out.
    run.with(|server| server.hold = Hold::Newer);
    for target in [FIRST + 20, newest - 30] {
        tap(&mut run, target);
    }
    let before = run.shown();
    assert!(!before.on_screen.contains(&newest), "{before:?}");
    run.press();
    let end = run.shown();
    assert!(end.on_screen.contains(&newest), "{end:?}");
}

#[gpui_kit::test]
fn down_after_a_jump_goes_to_the_end_of_a_chat(cx: &mut TestAppContext) {
    end_after_a_jump(cx, View::Private);
}

#[gpui_kit::test]
fn down_after_a_jump_goes_to_the_end_of_a_topic(cx: &mut TestAppContext) {
    end_after_a_jump(cx, View::Topic);
}

#[gpui_kit::test]
fn down_after_a_jump_goes_to_the_end_of_a_thread(cx: &mut TestAppContext) {
    end_after_a_jump(cx, View::Thread);
}

#[gpui_kit::test]
fn down_after_a_jump_goes_to_the_end_of_direct_messages(cx: &mut TestAppContext) {
    end_after_a_jump(cx, View::Direct);
}

/// The window already ends at the latest message, so the press only
/// scrolls: the jump's target goes all the same.
#[gpui_kit::test]
fn down_that_only_scrolls_ends_the_jump(cx: &mut TestAppContext) {
    let case = Case::new(View::Private).unread(&[]);
    let mut run = Run::open(cx, case);
    tap(&mut run, FIRST + 20);
    run.press();
    let jump = run.in_view(|app, _, _| {
        app.session()
            .map(|session| session.search.chat_search.jump.message_id())
    });
    assert_eq!(jump, Some(None));
}

/// "@" or a date picked, then down before the lookup answers: the late
/// answer moves nothing.
fn late_lookup(cx: &mut TestAppContext, view: View, date: bool) {
    let case = Case::new(view).unread(&[]);
    let mut run = Run::open(cx, case);
    run.with(|server| server.hold = Hold::Lookup);
    for _ in 0..3 {
        run.wheel(1_500.);
    }
    run.in_view(|app, _, cx| {
        if date {
            let live = app.live.as_mut().expect("live");
            live.driver.open_history_calendar().expect("open");
            live.driver.jump_to_date(1_790_000_005).expect("asked");
            cx.notify();
        } else {
            app.jump_to_unread_marker(quill::state::UnreadJumpKind::Mention, cx);
        }
    });
    run.pump();
    assert!(
        !run.with(|server| server.held.is_empty()),
        "the lookup is out"
    );
    run.press();
    let end = run.shown();
    let newest = run.with(|server| server.newest());
    assert!(end.on_screen.contains(&newest), "{end:?}");
    run.release();
    let after = run.shown();
    assert_eq!(after.top, end.top, "the late answer");
}

#[gpui_kit::test]
fn down_ends_a_mention_lookup_in_a_chat(cx: &mut TestAppContext) {
    late_lookup(cx, View::Group, false);
}

#[gpui_kit::test]
fn down_ends_a_mention_lookup_in_a_topic(cx: &mut TestAppContext) {
    late_lookup(cx, View::Topic, false);
}

#[gpui_kit::test]
fn down_ends_a_date_lookup(cx: &mut TestAppContext) {
    late_lookup(cx, View::Group, true);
}

/// A message of the reader's own still sending, or failed.
fn local_send(run: &mut Run, id: i64, state: Value) {
    let mut message = run.with(|server| {
        server.json(Msg {
            id,
            own: true,
            body: Body::Short,
        })
    });
    message["sending_state"] = state;
    run.forum
        .take(json!({"@type": "updateNewMessage", "message": message}));
    run.pump();
}

/// Own sends that never reached the server do not stand for the page around
/// the read position.
fn with_local_sends(cx: &mut TestAppContext, view: View) {
    // More unread than one page: the latest page alone does not hold the
    // first of them.
    let case = Case::new(view)
        .own(&[Body::Short; 200])
        .unread(&[Body::Short; 80]);
    let first = FIRST + 60 + 200 + 1;
    let mut run = Run::open(cx, case);
    local_send(
        &mut run,
        first + 100,
        json!({"@type": "messageSendingStatePending", "sending_id": 0}),
    );
    local_send(
        &mut run,
        first + 101,
        json!({"@type": "messageSendingStateFailed",
            "error": {"@type": "error", "code": 400, "message": "no"},
            "can_retry": true, "need_another_sender": false,
            "need_another_reply_quote": false, "need_drop_reply": false,
            "required_paid_message_star_count": 0, "retry_after": 0.0}),
    );
    run.wheel(600.);
    run.receive();
    assert!(run.with(|server| server.unread()) > 0, "the case");
    run.press();
    let shown = run.shown();
    assert!(shown.on_screen.contains(&first), "{shown:?}");
}

#[gpui_kit::test]
fn unsent_messages_in_a_topic(cx: &mut TestAppContext) {
    with_local_sends(cx, View::Topic);
}

#[gpui_kit::test]
fn unsent_messages_in_a_chat(cx: &mut TestAppContext) {
    with_local_sends(cx, View::Private);
}

/// A press waiting for a newer page, in a view of `view`.
fn waiting(cx: &mut TestAppContext, view: View) -> Run {
    let case = Case::new(view).own(&[Body::Short; 70]);
    let mut run = Run::open_unread(cx, case, Hold::Newer);
    run.wheel(600.);
    run.press();
    assert!(waits(&mut run), "the press waits");
    run
}

fn waits(run: &mut Run) -> bool {
    run.in_view(|app, _, _| !matches!(app.chat_ui.unread_seek, UnreadSeek::Idle))
}

/// `take_over` ends the press, so its page moves nothing.
fn ends_the_press(run: &mut Run, take_over: impl FnOnce(&mut Run)) {
    take_over(run);
    assert!(!waits(run), "the press is over");
}

/// And the page that lands later leaves the reader where they are.
fn and_stays(run: &mut Run) {
    let reader = run.shown();
    run.release();
    assert_eq!(run.shown().top, reader.top, "the reader keeps the view");
}

#[gpui_kit::test]
fn page_up_ends_the_press(cx: &mut TestAppContext) {
    let mut run = waiting(cx, View::Private);
    ends_the_press(&mut run, |run| {
        run.in_view(|app, window, cx| {
            app.scroll_history_by_key(HistoryKey::PageUp, window, cx);
        });
        run.pump();
    });
    and_stays(&mut run);
}

#[gpui_kit::test]
fn a_click_in_the_history_ends_the_press(cx: &mut TestAppContext) {
    let mut run = waiting(cx, View::Private);
    ends_the_press(&mut run, |run| {
        let size = run.vcx.update(|window, _| window.viewport_size());
        run.vcx.simulate_click(
            point(size.width / 2., size.height / 2.),
            Modifiers::default(),
        );
        run.pump();
    });
    and_stays(&mut run);
}

#[gpui_kit::test]
fn moving_to_a_row_by_keyboard_ends_the_press(cx: &mut TestAppContext) {
    let mut run = waiting(cx, View::Private);
    ends_the_press(&mut run, |run| {
        run.in_view(|app, _, cx| app.scroll_row_to_view_top(1, cx));
        run.pump();
    });
    and_stays(&mut run);
}

#[gpui_kit::test]
fn a_thread_jump_to_root_ends_the_press(cx: &mut TestAppContext) {
    let mut run = waiting(cx, View::Thread);
    ends_the_press(&mut run, |run| {
        run.in_view(|app, _, cx| {
            app.history.aim = ScrollAim::Goal(ScrollGoal::ThreadRoot { thread_id: ROOT });
            cx.notify();
        });
        run.pump();
    });
}

/// An own message sent from the end of the view takes it there.
#[gpui_kit::test]
fn sending_ends_the_press(cx: &mut TestAppContext) {
    let case = Case::new(View::Group).unread(&[Body::Tall; 3]);
    let mut run = Run::open(cx, case);
    run.wheel(120.);
    run.receive();
    run.press();
    assert!(waits(&mut run), "the press is remembered");
    let next = run.with(|server| server.newest()) + 1;
    ends_the_press(&mut run, |run| {
        local_send(
            run,
            next,
            json!({"@type": "messageSendingStatePending", "sending_id": 0}),
        );
    });
}

/// TDLib does not promise that a page asked from message 1 starts the chat:
/// the older messages stay loadable.
#[gpui_kit::test]
fn a_never_read_chat_still_loads_older_messages(cx: &mut TestAppContext) {
    let mut case = Case::new(View::Private).own(&[Body::Short; 120]);
    case.read = 0;
    case.unread_first = true;
    let mut run = Run::open(cx, case);
    run.with(|server| server.short_start = true);
    for _ in 0..40 {
        run.wheel(-600.);
    }
    run.wheel(600.);
    run.press();
    for _ in 0..60 {
        run.wheel(2_000.);
    }
    let top = run.shown();
    assert!(top.on_screen.contains(&(FIRST + 1)), "{top:?}");
}
