//! A chat window's message menu takes that window's keyboard and gives it
//! back (round 12, area B, finding 2): the focus hand-off and the item
//! list are the window's own, not the main window's.

use super::tests::{Harness, OTHER, OTHER_LAST, new_app};
use crate::ui::app::QuillApp;
use crate::ui::menu_states::MessageMenuState;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Context, FocusHandle, Focusable, TestAppContext, point, px,
};

fn scoped<R>(
    h: &Harness,
    cx: &mut TestAppContext,
    f: impl FnOnce(&mut QuillApp, &mut Context<QuillApp>) -> R,
) -> R {
    h.app
        .update(cx, |app, cx| {
            app.in_window_scope(app.window_at(Some(OTHER)), cx, f)
        })
        .expect("the chat window's state")
}

fn render(handle: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .expect("the window");
    cx.run_until_parked();
}

fn focus_state(
    handle: AnyWindowHandle,
    menu: &FocusHandle,
    composer: &FocusHandle,
    cx: &mut TestAppContext,
) -> (bool, bool, bool) {
    cx.update_window(handle, |_, window, cx| {
        (
            menu.contains_focused(window, cx),
            menu.is_focused(window),
            composer.is_focused(window),
        )
    })
    .expect("the window")
}

#[gpui_kit::test]
fn a_chat_windows_message_menu_takes_and_gives_back_its_focus(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    h.settle(cx);
    let (menu, composer) = scoped(&h, cx, |app, cx| {
        (
            app.frame.menu.focus.clone(),
            app.composer.read(cx).focus_handle(cx),
        )
    });
    cx.update_window(chat_window, |_, window, cx| window.focus(&composer, cx))
        .expect("the chat window");
    render(chat_window, cx);
    scoped(&h, cx, |app, cx| {
        app.message_ui.menu.open_at(MessageMenuState {
            chat_id: OTHER,
            message_id: OTHER_LAST,
            position: point(px(200.), px(200.)),
        });
        cx.notify();
    });
    render(chat_window, cx);
    let (inside, _, on_composer) = focus_state(chat_window, &menu, &composer, cx);
    assert!(inside, "the menu takes the window's focus");
    assert!(!on_composer, "so Enter no longer reaches the composer");

    // The main window draws in between; the chat window's rows stay its own.
    render(h.main, cx);
    render(chat_window, cx);
    cx.simulate_keystrokes(chat_window, "down");
    render(chat_window, cx);
    let (inside, on_frame, _) = focus_state(chat_window, &menu, &composer, cx);
    assert!(
        inside && !on_frame,
        "Down lands on one of the window's rows"
    );
    let rows = scoped(&h, cx, |app, _| app.frame.menu.items.enabled_count());
    assert!(rows > 0, "the window's own rows were claimed");
    render(chat_window, cx);
    let again = scoped(&h, cx, |app, _| app.frame.menu.items.enabled_count());
    assert_eq!(again, rows, "a frame claims each row once");

    scoped(&h, cx, |app, cx| {
        app.message_ui.menu.close_message();
        cx.notify();
    });
    render(chat_window, cx);
    let (inside, _, on_composer) = focus_state(chat_window, &menu, &composer, cx);
    assert!(!inside);
    assert!(
        on_composer,
        "closing the menu gives the composer its focus back"
    );
}

#[gpui_kit::test]
fn a_menu_opened_in_one_window_closes_the_others(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.settle(cx);
    h.app.update(cx, |app, _| {
        app.message_ui.menu.open_at(MessageMenuState {
            chat_id: OTHER,
            message_id: OTHER_LAST,
            position: point(px(100.), px(100.)),
        });
    });
    scoped(&h, cx, |app, cx| {
        app.message_ui.menu.open_at(MessageMenuState {
            chat_id: OTHER,
            message_id: OTHER_LAST,
            position: point(px(200.), px(200.)),
        });
        app.close_message_menus_of_other_windows(cx);
        assert!(app.message_ui.menu.is_open(), "this window's menu stays");
    });
    let main_open = h.app.update(cx, |app, _| app.message_ui.menu.is_open());
    assert!(!main_open, "the main window's menu closed");
}

fn book_state(
    h: &Harness,
    cx: &mut TestAppContext,
    message_id: quill::ids::MessageId,
) -> Option<quill::state::MessageReactionsState> {
    h.app.update(cx, |app, _| {
        app.demo_session.as_ref().and_then(|session| {
            session
                .stickers
                .message_reaction_options
                .state(OTHER, message_id)
                .cloned()
        })
    })
}

fn menu_with_options(app: &mut QuillApp, message_id: quill::ids::MessageId) {
    app.message_ui.menu.open_at(MessageMenuState {
        chat_id: OTHER,
        message_id,
        position: point(px(100.), px(100.)),
    });
    if let Some(session) = app.demo_session.as_mut() {
        session.stickers.message_reaction_options.set(
            OTHER,
            message_id,
            quill::state::MessageReactionsState::Unavailable,
        );
    }
}

#[gpui_kit::test]
fn a_menu_closed_by_another_window_or_by_its_window_forgets_its_options(cx: &mut TestAppContext) {
    use quill::ids::MessageId;
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.settle(cx);
    let main_message = OTHER_LAST;
    let window_message = MessageId(OTHER_LAST.0 + 1);
    h.app
        .update(cx, |app, _| menu_with_options(app, main_message));
    scoped(&h, cx, |app, cx| {
        menu_with_options(app, window_message);
        app.close_message_menus_of_other_windows(cx);
    });
    assert_eq!(
        book_state(&h, cx, main_message),
        None,
        "the menu another window closed forgot its options"
    );
    assert!(book_state(&h, cx, window_message).is_some());
    h.app.update(cx, |app, cx| {
        app.chat_window_closed(app.window_at(OTHER), None, cx);
    });
    assert_eq!(
        book_state(&h, cx, window_message),
        None,
        "a window closed with its menu open forgot its options"
    );
}

#[gpui_kit::test]
fn a_closed_reaction_selector_forgets_the_options_it_kept(cx: &mut TestAppContext) {
    use crate::ui::media_panel::ReactionTarget;
    let h = new_app(cx);
    h.settle(cx);
    let message_id = OTHER_LAST;
    h.app.update(cx, |app, cx| {
        menu_with_options(app, message_id);
        // What opening the selector does: the menu closes, the options stay.
        app.message_ui.menu.close_menu();
        app.enter_selector_mode(crate::ui::media_panel::PanelMode::Reaction(
            ReactionTarget {
                chat_id: OTHER,
                message_id,
                position: point(px(100.), px(100.)),
                fitted: None,
            },
            Default::default(),
        ));
        cx.notify();
    });
    assert!(
        book_state(&h, cx, message_id).is_some(),
        "the open selector keeps the options"
    );
    h.app.update(cx, |app, cx| {
        app.close_media_panel(cx);
    });
    assert_eq!(
        book_state(&h, cx, message_id),
        None,
        "closing the selector forgot the options"
    );
}
