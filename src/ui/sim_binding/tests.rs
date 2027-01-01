use crate::ui::shell::QuillShell;
use crate::ui::task_rig_tests::*;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt;
use quill::ids::ChatId;
use serde_json::{Value, json};

const GROUP: ChatId = ChatId(-1_000_017);

fn state(restricted: bool) -> Value {
    json!({"@type": "updateSimBindingState", "state": {"@type": "simBindingState",
        "is_required": true, "is_bound": true, "is_current_session_primary": false,
        "is_weak": false, "expiration_date": 1_800_000_000, "is_restricted": restricted}})
}

fn shown(rig: &mut Live, selector: &'static str) -> bool {
    rig.vcx.debug_bounds(selector).is_some()
}

#[gpui_kit::test]
fn the_page_stands_in_for_the_chats_until_the_restriction_is_lifted(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(GROUP);
    assert!(shown(&mut rig, "sidebar-card"));

    rig.take(state(true));
    assert!(shown(&mut rig, "sim-binding-page"));
    assert!(!shown(&mut rig, "sidebar-card"));
    assert!(!shown(&mut rig, "conversation-slot"));
    // The keys of the chats behind it do nothing.
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        assert!(app.shortcut_blocked(window, cx));
        app.open_search_ui(window, cx);
        assert!(!app.search_is_open());
    });

    // Another account and the settings stay in reach.
    rig.vcx
        .update(|window, cx| window.click("sim-binding-settings", cx));
    frames(&mut rig.vcx);
    assert!(!shown(&mut rig, "sim-binding-page"));
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        assert!(app.settings.open());
        app.close_settings();
        window.refresh();
        cx.notify();
    });
    frames(&mut rig.vcx);
    assert!(shown(&mut rig, "sim-binding-page"));
    rig.vcx
        .update(|window, cx| window.click("sim-binding-accounts", cx));
    rig.app.peek(&rig.vcx, |app, _| {
        assert_eq!(QuillShell::open_dialog_name(app), Some("Accounts"));
    });
    rig.app.act_in(&mut rig.vcx, |app, window, cx| {
        app.close_accounts(window, cx)
    });

    // Lifted: the same chat is back, with nothing pressed.
    rig.take(state(false));
    assert!(!shown(&mut rig, "sim-binding-page"));
    assert!(shown(&mut rig, "conversation-slot"));
    rig.app.peek(&rig.vcx, |app, _| {
        assert_eq!(app.open_chat_id(), Some(GROUP))
    });
}

#[gpui_kit::test]
fn the_page_goes_with_its_account(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.take(state(true));
    assert!(shown(&mut rig, "sim-binding-page"));
    // Logging out: the sign-in pages take over, and the next sign-in in
    // this client starts without the restriction.
    let auth = |kind: &str| {
        json!({"@type": "updateAuthorizationState",
            "authorization_state": {"@type": format!("authorizationState{kind}")}})
    };
    rig.take(auth("LoggingOut"));
    assert!(!shown(&mut rig, "sim-binding-page"));
    rig.take(auth("Ready"));
    assert!(!shown(&mut rig, "sim-binding-page"));

    // The state is the session's: without this one the page is gone.
    rig.take(state(true));
    assert!(shown(&mut rig, "sim-binding-page"));
    let live = rig.app.act(&mut rig.vcx, |app, cx| {
        cx.notify();
        app.clients.take_main()
    });
    frames(&mut rig.vcx);
    assert!(!shown(&mut rig, "sim-binding-page"));
    // And back with it.
    rig.app.act(&mut rig.vcx, |app, cx| {
        if let Some(live) = live {
            app.fill_main(live);
        }
        cx.notify();
    });
    frames(&mut rig.vcx);
    assert!(shown(&mut rig, "sim-binding-page"));
}
