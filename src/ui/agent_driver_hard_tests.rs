//! The hard surfaces stay closed to an agent's input, whatever the route:
//! a chord bound to Settings or the lock, a menu item or a main-menu entry
//! reaches a handler that refuses while the driver injects, so nothing is
//! left open for the user to close, and the step's reply says why.
use super::tests::{
    click, drive, grant, message_box, new_app, node_named, read_tree, settle, turn_on,
};
use crate::ui::agent_state::TEST_LOCK;
use crate::ui::app::QuillApp;
use crate::ui::keybindings::apply_custom_bindings;
use crate::ui::navigation::NavigationAction;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use quill::agent::activity;
use quill::agent::grants::Scope;
use quill::agent::ui_driver::bridge::{Target, UiCommand, UiReply};
use quill::agent::ui_driver::guard;
use quill::agent::ui_driver::keys::parse_sequence;

/// Press `keys` as an agent and return the step's refusals.
fn press(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, keys: &str) -> Vec<String> {
    let chords = parse_sequence(keys).unwrap_or_default();
    match drive(app, vcx, UiCommand::PressKeys { chords }) {
        Ok(UiReply::Done { refusals, .. }) => refusals,
        other => panic!("expected Done for {keys}, got {other:?}"),
    }
}

/// The open chat's message box has the focus, so chords reach the app's
/// handlers through it as the user's keys do.
fn focus_message_box(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    let tree = read_tree(app, vcx);
    let reply = drive(app, vcx, click(Target::Node(message_box(&tree))));
    assert!(matches!(reply, Ok(UiReply::Done { .. })), "{reply:?}");
}

#[gpui_kit::test]
fn the_settings_and_lock_chords_open_nothing_for_an_agent(cx: &mut TestAppContext) {
    let _guard = quill::locks::lock_or_recover(&TEST_LOCK);
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    // The keymap a signed-in Quill runs with: the defaults plus the fixed
    // window and app chords (Cmd/Ctrl+, among them).
    vcx.update(|_, cx| apply_custom_bindings(cx, &[]));
    turn_on();
    grant(11, Scope::ReadWrite);
    let _presence = activity::connect("Test agent");
    settle(vcx);
    focus_message_box(&app, vcx);

    // Cmd on macOS, Ctrl elsewhere: one chord per platform.
    let primary = |key: &str| {
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        format!("{modifier}-{key}")
    };

    // Cmd/Ctrl+,: Settings stays closed and the reply carries the refusal.
    let refusals = press(&app, vcx, &primary(","));
    assert!(
        refusals.iter().any(|r| r.contains("open Settings")),
        "{refusals:?}"
    );
    assert!(!vcx.update(|_, cx| app.read(cx).settings.open()));

    // Cmd/Ctrl+L with a passcode set: Quill stays unlocked.
    app.act(vcx, |app, _| {
        app.account.passcode.enabled = true;
        app.account.passcode.demo = true;
    });
    let refusals = press(&app, vcx, &primary("l"));
    assert!(
        refusals.iter().any(|r| r.contains("lock Quill")),
        "{refusals:?}"
    );
    assert!(!vcx.update(|_, cx| app.read(cx).account.passcode.is_locked()));

    // Minimise: the chord list refuses Cmd+M before the step runs, and off
    // macOS the handler refuses Ctrl+M, which the list does not name.
    let chords = parse_sequence(&primary("m")).unwrap_or_default();
    let refusal = match drive(&app, vcx, UiCommand::PressKeys { chords }) {
        Ok(UiReply::Refused(reason)) => reason,
        Ok(UiReply::Done { refusals, .. }) => refusals.join(" "),
        other => panic!("expected a refusal, got {other:?}"),
    };
    assert!(refusal.contains("minimise"), "{refusal}");

    // The user's own Cmd/Ctrl+, still opens Settings.
    vcx.simulate_keystrokes(&primary(","));
    settle(vcx);
    assert!(vcx.update(|_, cx| app.read(cx).settings.open()));
}

#[gpui_kit::test]
fn menu_routes_to_hard_surfaces_refuse_while_injecting(cx: &mut TestAppContext) {
    let _guard = quill::locks::lock_or_recover(&TEST_LOCK);
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    settle(vcx);
    let _ = guard::take_refusals();

    // What a click on a main-menu entry or a menu bar item runs, under the
    // flag a step sets.
    guard::set_injecting(true);
    app.act_in(vcx, |app, window, cx| {
        for action in [
            NavigationAction::Settings,
            NavigationAction::Privacy,
            NavigationAction::Sessions,
            NavigationAction::Passcode,
            NavigationAction::TwoFa,
            NavigationAction::Account,
            NavigationAction::Accounts,
            NavigationAction::Stars,
            NavigationAction::Premium,
        ] {
            app.navigate(action, window, cx);
        }
        app.open_settings(Some(quill::settings_catalog::Page::Shortcuts), cx);
        app.open_account_lifecycle(cx);
        app.open_accounts(cx);
        app.open_passcode(cx);
        app.lock_by_passcode(cx);
    });
    guard::set_injecting(false);
    let refusals = guard::take_refusals();
    for part in [
        "open Settings",
        "log out or switch accounts",
        "open the passcode settings",
        "open the security settings",
        "open payments",
        "lock Quill",
    ] {
        assert!(
            refusals.iter().any(|r| r.contains(part)),
            "{part}: {refusals:?}"
        );
    }
    vcx.update(|_, cx| {
        let app = app.read(cx);
        assert!(!app.settings.open(), "Settings");
        assert!(!app.account_boxes.lifecycle.is_open(), "log out");
        assert!(!app.account.accounts.dialog.is_open(), "accounts");
        assert!(!app.account.passcode.is_open(), "passcode");
        assert!(!app.twofa.is_open(), "two-step verification");
        assert!(!app.account.passcode.is_locked(), "lock");
    });

    // Not injecting, the same entry opens.
    app.act_in(vcx, |app, window, cx| {
        app.navigate(NavigationAction::Settings, window, cx);
    });
    assert!(vcx.update(|_, cx| app.read(cx).settings.open()));
    assert!(guard::take_refusals().is_empty());
}

/// "All other chats" on: the driver reaches most of the window.
fn grant_everything() {
    let _ = quill::agent::grants::update(&quill::ids::AccountKey::primary(), |g| {
        g.all_chats = Some(Scope::Read);
    });
}

/// A Star reaction on the open chat's last message; returns its id.
fn add_star_reaction(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> i64 {
    use quill::telegram::envelope::{
        MessageInteractionInfo, MessageReaction, MessageReactions, ReactionType,
    };
    let id = app.act(vcx, |app, cx| {
        let history = app
            .clients
            .main_demo_mut()
            .and_then(|session| session.histories.get_mut(&11));
        let Some(history) = history else {
            panic!("chat 11's history");
        };
        let Some(id) = history.messages.keys().next_back().copied() else {
            panic!("a message in chat 11");
        };
        if let Some(message) = history.messages.get_mut(&id) {
            message.interaction_info = Some(MessageInteractionInfo {
                reactions: Some(MessageReactions {
                    reactions: vec![MessageReaction {
                        reaction_type: ReactionType::Paid,
                        total_count: 5,
                        is_chosen: false,
                        recent_senders: Vec::new(),
                    }],
                    ..MessageReactions::default()
                }),
                ..MessageInteractionInfo::default()
            });
        }
        cx.notify();
        id
    });
    settle(vcx);
    id
}

fn paid_box_open(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> bool {
    vcx.update(|_, cx| app.read(cx).paid_reaction.boxed.is_some())
}

fn dialog_shown(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<&'static str> {
    app.peek(vcx, |app, _| {
        crate::ui::shell::QuillShell::open_dialog_name(app)
    })
}

#[gpui_kit::test]
fn an_opener_without_a_guard_leaves_no_hard_dialog_for_an_agent(cx: &mut TestAppContext) {
    let _guard = quill::locks::lock_or_recover(&TEST_LOCK);
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    turn_on();
    grant(11, Scope::ReadWrite);
    grant_everything();
    let _presence = activity::connect("Test agent");
    settle(vcx);
    let message_id = add_star_reaction(&app, vcx);

    // The Star chip's right-click opens the amount box (`open_paid_box`,
    // no guard of its own). For an agent, the box never shows and the
    // reply says why.
    let tree = read_tree(&app, vcx);
    let Some(chip) = node_named(&tree, "Star reaction") else {
        panic!("the Star chip is in the tree");
    };
    let reply = drive(
        &app,
        vcx,
        UiCommand::OpenMenu {
            target: Target::Node(chip.id.clone()),
        },
    );
    let Ok(UiReply::Done { refusals, .. }) = reply else {
        panic!("expected Done, got {reply:?}");
    };
    assert!(
        refusals.iter().any(|r| r.contains("Quill closed a dialog")),
        "{refusals:?}"
    );
    settle(vcx);
    assert!(!paid_box_open(&app, vcx), "the amount box stayed open");
    assert_eq!(dialog_shown(&app, vcx), None);

    // A deferred half of a step (a link resolved later) gets the same.
    app.act_in(vcx, |app, _, cx| {
        app.agent_step(true, |app| {
            app.open_paid_box(
                quill::ids::ChatId(11),
                quill::ids::MessageId(message_id),
                cx,
            );
        });
    });
    settle(vcx);
    assert!(
        !paid_box_open(&app, vcx),
        "a deferred half left the box open"
    );

    // The user's own right-click opens it.
    app.act(vcx, |app, cx| {
        app.open_paid_box(
            quill::ids::ChatId(11),
            quill::ids::MessageId(message_id),
            cx,
        );
    });
    settle(vcx);
    assert!(paid_box_open(&app, vcx));
    assert_eq!(dialog_shown(&app, vcx), Some("PaidReaction"));
}

/// What an agent's step opened is closed by the shell of the window the
/// step ran in, not by another window's shell.
#[gpui_kit::test]
fn a_blocked_dialog_waits_for_the_shell_of_its_window(cx: &mut TestAppContext) {
    let _guard = quill::locks::lock_or_recover(&TEST_LOCK);
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    turn_on();
    grant(11, Scope::ReadWrite);
    grant_everything();
    let _presence = activity::connect("Test agent");
    settle(vcx);
    let message_id = add_star_reaction(&app, vcx);
    // No frame draws in between, so the shell has not yet closed it.
    vcx.update(|window, cx| {
        app.act(cx, |app, cx| {
            app.open_paid_box(
                quill::ids::ChatId(11),
                quill::ids::MessageId(message_id),
                cx,
            );
            crate::ui::agent_driver_surface::block_opened_by_agent(app, &[]);
        });
        // Another window's shell finds nothing of its own.
        let other = app.read(cx).window_at(quill::ids::ChatId(99));
        let main = app.read(cx).window_at(None);
        let taken =
            crate::ui::agent_driver_surface::take_blocked_closing_layers(&app, other, window, cx);
        assert!(taken.is_empty(), "{taken:?}");
        // The window the step ran in (the main one) takes it.
        let taken =
            crate::ui::agent_driver_surface::take_blocked_closing_layers(&app, main, window, cx);
        assert_eq!(taken, vec!["PaidReaction"]);
    });
    app.act(vcx, |app, cx| {
        app.paid_reaction.boxed = None;
        cx.notify();
    });
}

#[gpui_kit::test]
fn a_blocked_entry_ends_with_its_window(cx: &mut TestAppContext) {
    let _guard = quill::locks::lock_or_recover(&TEST_LOCK);
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    turn_on();
    grant(11, Scope::ReadWrite);
    grant_everything();
    let _presence = activity::connect("Test agent");
    settle(vcx);
    let message_id = add_star_reaction(&app, vcx);
    let chat = quill::ids::ChatId(11);
    vcx.update(|window, cx| {
        app.act(cx, |app, cx| {
            app.windows.in_place = app.window_at(Some(chat)).into();
            app.open_paid_box(chat, quill::ids::MessageId(message_id), cx);
            crate::ui::agent_driver_surface::block_opened_by_agent(app, &[]);
            app.windows.in_place = app.window_at(None).into();
            // The window closes before its next frame.
            crate::ui::agent_driver_surface::window_closed(app.window_at(chat));
        });
        // A new window for the same chat finds nothing queued.
        let again = app.read(cx).window_at(chat);
        let taken =
            crate::ui::agent_driver_surface::take_blocked_closing_layers(&app, again, window, cx);
        assert!(taken.is_empty(), "{taken:?}");
    });
    app.act(vcx, |app, cx| {
        app.paid_reaction.boxed = None;
        cx.notify();
    });
}

#[gpui_kit::test]
fn an_agent_neither_switches_accounts_nor_answers_a_call(cx: &mut TestAppContext) {
    let _guard = quill::locks::lock_or_recover(&TEST_LOCK);
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    settle(vcx);
    let _ = guard::take_refusals();
    guard::set_injecting(true);
    app.act_in(vcx, |app, window, cx| {
        app.answer_background_call(window, cx);
        app.switch_account(&quill::ids::AccountKey("other".into()), "", window, cx);
    });
    guard::set_injecting(false);
    let refusals = guard::take_refusals();
    for part in ["answer calls", "log out or switch accounts"] {
        assert!(
            refusals.iter().any(|r| r.contains(part)),
            "{part}: {refusals:?}"
        );
    }
    assert_eq!(
        crate::ui::agent_state::active_account(),
        quill::ids::AccountKey::primary()
    );
}

#[gpui_kit::test]
fn full_screen_and_zoom_refuse_while_injecting(cx: &mut TestAppContext) {
    let _guard = quill::locks::lock_or_recover(&TEST_LOCK);
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    turn_on();
    grant(11, Scope::ReadWrite);
    let _presence = activity::connect("Test agent");
    settle(vcx);
    focus_message_box(&app, vcx);

    // Cmd+Ctrl+F on macOS, F11 elsewhere: the window stays as it is.
    let chord = if cfg!(target_os = "macos") {
        "cmd-ctrl-f"
    } else {
        "f11"
    };
    let refusals = press(&app, vcx, chord);
    assert!(
        refusals.iter().any(|r| r.contains("full-screen")),
        "{chord}: {refusals:?}"
    );
    assert!(!vcx.update(|window, _| window.is_fullscreen()), "{chord}");

    // Window > Zoom, under the flag a step sets.
    let _ = guard::take_refusals();
    guard::set_injecting(true);
    vcx.dispatch_action(crate::ui::actions::ZoomWindow);
    guard::set_injecting(false);
    let refusals = guard::take_refusals();
    assert!(
        refusals.iter().any(|r| r.contains("maximise")),
        "{refusals:?}"
    );
}
