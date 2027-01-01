//! UI tests for "Add People" over the 1:1 call demo (injected, nothing
//! reaches Telegram): the box lists every contact, typing filters them,
//! the server's people follow, and picks survive the search.
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::ids::{ChatId, RequestId};

/// Maya, the call's other side (`call-add-person-4502`).
const PEER: i64 = 4502;

fn frames(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    for _ in 0..2 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// The demo's app and the call window with the box open.
fn open_box(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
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
                Some(ScreenshotDemo::named("ready-call-add-people")),
            )
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("the app");
    let mut main = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut main);
    app.act(&mut main, |app, cx| app.sync_call_window(cx));
    frames(&mut main);
    let window = app
        .peek(&main, |app, _| app.calls.window.handle())
        .expect("the call window opens");
    let mut call = VisualTestContext::from_window(window, cx);
    frames(&mut call);
    (app, call)
}

fn shown(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> (Vec<i64>, Vec<i64>) {
    app.peek(vcx, |app, cx| {
        let view = app.call_add_people_view(cx).expect("the box is open");
        let ids = |rows: &[quill::state::AddPeopleRow]| rows.iter().map(|r| r.user_id).collect();
        (ids(&view.rows), ids(&view.global))
    })
}

#[gpui_kit::test]
fn every_contact_is_listed_with_the_other_side_already_in(cx: &mut TestAppContext) {
    let (app, mut call) = open_box(cx);
    let call = &mut call;
    assert!(call.debug_bounds("call-add-people").is_some());
    assert!(call.debug_bounds("call-add-people-link").is_some());
    let (rows, global) = shown(&app, call);
    assert_eq!(rows.len(), 8, "Maya and the seven contacts");
    assert!(global.is_empty());
    assert!(call.debug_bounds("call-add-person-4502").is_some());
    app.peek(call, |app, cx| {
        let view = app.call_add_people_view(cx).expect("the box");
        let peer = view.rows.iter().find(|row| row.user_id == PEER);
        assert!(peer.is_some_and(|row| row.already_in && row.checked));
    });
}

#[gpui_kit::test]
fn typing_filters_the_contacts_and_the_server_people_follow(cx: &mut TestAppContext) {
    let (app, mut call) = open_box(cx);
    let call = &mut call;
    // The field has the focus: type into it.
    call.simulate_input("da");
    frames(call);
    let (rows, global) = shown(&app, call);
    // By last seen, then by name: Daniel Katz (online), Omer Ben David
    // and Yael Dagan (recently), Dana Levi (last week).
    assert_eq!(rows, [4510, 4512, 4511, 4513]);
    assert!(global.is_empty());
    assert!(
        call.debug_bounds("call-add-people-link").is_none(),
        "Create Call Link hides while searching"
    );
    // The server answers for "da".
    app.act(call, |app, cx| {
        if let Some(session) = app.clients.main_demo_mut() {
            let search = &mut session.calls.add_people_search;
            search.begin("da", RequestId(1), RequestId(2));
            search.accept(RequestId(1), &[]);
            search.accept(RequestId(2), &[ChatId(4520), ChatId(4521)]);
        }
        cx.notify();
    });
    frames(call);
    assert_eq!(shown(&app, call).1, [4520, 4521]);
    assert!(call.debug_bounds("call-add-person-4520").is_some());
    // Enter picks the first match; a server person picked stays on top
    // once the field is cleared.
    app.act(call, |app, cx| {
        app.toggle_first_call_add_person(cx);
        app.toggle_call_add_person(4520, true, cx);
    });
    call.simulate_input("zzz");
    frames(call);
    assert!(call.debug_bounds("call-add-people-empty").is_some());
    call.simulate_keystrokes("backspace backspace backspace backspace backspace");
    frames(call);
    let (rows, _) = shown(&app, call);
    assert_eq!(rows.first(), Some(&4520));
    let picked = app.peek(call, |app, _| {
        app.call_boxes
            .add_people
            .as_ref()
            .map(|open| open.picked.clone())
    });
    assert_eq!(picked, Some(vec![4510, 4520]));
}

#[gpui_kit::test]
fn the_box_goes_with_its_call(cx: &mut TestAppContext) {
    let (app, mut call) = open_box(cx);
    let call = &mut call;
    call.simulate_input("da");
    app.act(call, |app, cx| app.toggle_first_call_add_person(cx));
    frames(call);
    // The call ends: the box, its field and its picks are gone.
    app.act(call, |app, cx| {
        if let Some(session) = app.clients.main_demo_mut() {
            session.calls.active_call = None;
        }
        app.sync_call_window(cx);
    });
    let open = app.peek(call, |app, _| app.call_boxes.add_people.is_some());
    assert!(!open);
    // A new call's box starts empty.
    app.act(call, |app, cx| {
        if let Some(session) = app.clients.main_demo_mut() {
            let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> =
                app.demo_ui.sink.clone();
            crate::ui::calls::call_video_demo::seed_video_call(
                session,
                false,
                &sink,
                &app.demo_ui.seq,
            );
        }
        app.open_call_add_people(cx);
    });
    let fresh = app.peek(call, |app, cx| {
        let open = app.call_boxes.add_people.as_ref().expect("the box");
        (open.picked.is_empty(), app.call_add_people_query(cx))
    });
    assert_eq!(fresh, (true, String::new()));
}

/// The call window is reused when another call starts while it is open:
/// closing it then keeps it shut for the call it shows, so the next sync
/// does not open it again.
#[gpui_kit::test]
fn closing_a_reused_call_window_keeps_it_shut_for_the_new_call(cx: &mut TestAppContext) {
    let (app, mut call) = open_box(cx);
    let call = &mut call;
    let first = app.peek(call, |app, _| {
        app.main_session()
            .and_then(|s| s.calls.active_call.as_ref())
            .map(|c| c.id)
            .expect("the demo call")
    });
    let second = first + 1;
    app.act(call, |app, cx| {
        if let Some(active) = app
            .main_session_mut()
            .and_then(|s| s.calls.active_call.as_mut())
        {
            active.id = second;
        }
        app.sync_call_window(cx);
    });
    assert!(app.peek(call, |app, _| app.calls.window.handle().is_some()));
    assert!(call.simulate_close(), "the window closes");
    call.run_until_parked();
    app.act(call, |app, cx| app.sync_call_window(cx));
    app.peek(call, |app, _| {
        assert_eq!(
            app.call_screen.wanted,
            crate::ui::calls_state::WindowWanted::ClosedByUser(second)
        );
        assert!(app.calls.window.handle().is_none(), "it stays shut");
    });
}

fn ended_summary(call_id: i32, busy: bool) -> quill::state::CallSummary {
    quill::state::CallSummary {
        call_id,
        user_id: PEER,
        is_outgoing: true,
        is_video: false,
        duration_secs: 30,
        had_audio: true,
        end_line: String::new(),
        end: if busy {
            quill::state::CallEnd::Declined
        } else {
            quill::state::CallEnd::Ended
        },
        rating: quill::state::CallRating::NotNeeded,
        debug_information: quill::state::CallUpload::NotNeeded,
        log: quill::state::CallUpload::NotNeeded,
        final_transport: None,
        reconnect_attempts: 0,
        muted: false,
    }
}

/// An ended call's window lingers on "call ended" under the stage's own
/// timer (the manual clock drives it), then closes; a busy line stays.
#[gpui_kit::test]
fn an_ended_calls_window_lingers_then_closes_on_its_timer(cx: &mut TestAppContext) {
    use crate::ui::calls_state::CallEnd;
    let (app, mut call) = open_box(cx);
    let call = &mut call;
    app.act(call, |app, cx| {
        if let Some(session) = app.main_session_mut() {
            session.calls.active_call = None;
            session.calls.summary = Some(ended_summary(5, false));
        }
        app.sync_call_window(cx);
    });
    app.peek(call, |app, _| {
        assert!(matches!(
            app.call_screen.end,
            CallEnd::Lingering { call_id: 5, .. }
        ));
        assert!(app.calls.window.handle().is_some(), "it lingers");
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(1600));
    call.run_until_parked();
    app.peek(call, |app, _| {
        assert!(matches!(app.call_screen.end, CallEnd::Over { call_id: 5 }));
        assert!(app.calls.window.handle().is_none(), "the linger is over");
    });
}

#[gpui_kit::test]
fn a_busy_lines_window_stays_until_it_is_dismissed(cx: &mut TestAppContext) {
    use crate::ui::calls_state::CallEnd;
    let (app, mut call) = open_box(cx);
    let call = &mut call;
    app.act(call, |app, cx| {
        if let Some(session) = app.main_session_mut() {
            session.calls.active_call = None;
            session.calls.summary = Some(ended_summary(6, true));
        }
        app.sync_call_window(cx);
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(1600) * 3);
    call.run_until_parked();
    app.peek(call, |app, _| {
        assert!(matches!(app.call_screen.end, CallEnd::NotEnded));
        assert!(app.calls.window.handle().is_some(), "no timer closes it");
    });
    app.act(call, |app, cx| {
        app.dismiss_call_summary(cx);
        app.sync_call_window(cx);
    });
    app.peek(call, |app, _| {
        assert!(matches!(app.call_screen.end, CallEnd::NotEnded));
        assert!(app.calls.window.handle().is_none());
    });
}

/// A summary the session already holds when a screen is built (a switch
/// back to the account) is not a new ending: no window opens for it, a
/// busy line's included.
#[gpui_kit::test]
fn a_summary_seen_first_by_a_new_screen_opens_no_window(cx: &mut TestAppContext) {
    use crate::ui::calls_state::CallEnd;
    for busy in [false, true] {
        let (app, mut call) = open_box(cx);
        let call = &mut call;
        app.act(call, |app, cx| {
            if let Some(session) = app.main_session_mut() {
                session.calls.active_call = None;
                session.calls.summary = Some(ended_summary(5, busy));
            }
            // What `replace_screen` builds.
            app.call_screen.end = CallEnd::Unobserved;
            app.sync_call_window(cx);
        });
        app.peek(call, |app, _| {
            assert!(matches!(app.call_screen.end, CallEnd::Over { call_id: 5 }));
            assert!(app.calls.window.handle().is_none(), "busy: {busy}");
        });
    }
}

/// TDLib numbers calls per account: the call a device menu was opened for
/// is named with its account, so another account's call of the same id
/// (the window is reused across a switch) is not the same call.
#[gpui_kit::test]
fn the_shown_call_is_named_with_its_account(cx: &mut TestAppContext) {
    let (app, mut call) = open_box(cx);
    let call = &mut call;
    app.act(call, |app, _| {
        let first = app.shown_call().expect("a call shows");
        let (account, id) = first.clone();
        assert_eq!(Some(&account), app.main_session().map(|s| &s.account));
        if let Some(session) = app.main_session_mut() {
            session.account = quill::ids::AccountKey("other".to_string());
        }
        let second = app.shown_call().expect("a call shows");
        assert_eq!(second.1, id, "the same call id");
        assert_ne!(second, first, "another account's call is another call");
    });
}
