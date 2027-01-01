//! After an account switch the keyboard is where the window's shortcuts
//! reach (issue 1765). The real window over two signed-in accounts whose
//! `tdjson` only records, with real keys.

use crate::ui::keyboard_home::reaches_actions;
use crate::ui::test_act::ActAsMain as _;
use crate::ui::two_accounts_rig_tests::{Two, frames};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Focusable as _, TestAppContext, VisualTestContext};
use quill::ids::AccountKey;
use serde_json::{Value, json};

/// The chord for the `n`th account as this platform binds it by default
/// (`account_action!` in the keybindings).
fn account_chord(n: u8) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "ctrl"
    } else {
        "alt"
    };
    format!("{modifier}-{n}")
}

/// `account_chord` from a keyboard that types `n` if the key is passed on.
fn typing_chord(n: u8) -> String {
    format!("{}->{n}", account_chord(n))
}

impl Two {
    /// What has the keyboard.
    fn focus(&mut self) -> &'static str {
        let app = self.app.clone();
        self.vcx.update(|window, cx| {
            let Some(focused) = window.focused(cx) else {
                return "nothing";
            };
            let app = app.read(cx);
            if focused == app.composer.read(cx).focus_handle(cx) {
                "the composer"
            } else if focused == app.chat_list.focus_chat_list {
                "the chat list"
            } else if focused == app.focus_sidebar {
                "the sidebar"
            } else if focused == app.search_ui.input.read(cx).focus_handle(cx) {
                "the search field"
            } else if focused == app.message_ui.history_focus {
                "the history"
            } else {
                "something else"
            }
        })
    }

    fn keys(&mut self, keys: &str) {
        self.vcx.simulate_keystrokes(keys);
        frames(&mut self.vcx);
    }

    /// Open `chat` of the account on screen, with a message in it so its
    /// history is drawn.
    fn open_chat(&mut self, chat: i64) {
        self.app.act_in(&mut self.vcx, |app, window, cx| {
            app.select_listed_chat(quill::ids::ChatId(chat), window, cx);
        });
        frames(&mut self.vcx);
        let asked = self.app.peek(&self.vcx, |app, _| {
            let live = app.main_client().expect("live");
            live.stub_sent()
                .iter()
                .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
                .rfind(|ask| ask["@type"] == "getChatHistory" && ask["chat_id"] == chat)
        });
        // Asked once: a chat opened again keeps what it loaded.
        if let Some(ask) = asked {
            let answer = json!({"@type": "messages", "@extra": ask["@extra"], "total_count": 1,
                "messages": [{"@type": "message", "id": 1_048_576, "chat_id": chat,
                    "is_outgoing": false, "date": 1_790_000_000,
                    "sender_id": {"@type": "messageSenderUser", "user_id": chat},
                    "content": {"@type": "messageText", "text":
                        {"@type": "formattedText", "text": "hello", "entities": []}}}]});
            self.tell(answer);
        }
        frames(&mut self.vcx);
    }

    fn focus_composer(&mut self) {
        self.app.act_in(&mut self.vcx, |app, window, cx| {
            app.composer.update(cx, |input, cx| input.focus(window, cx));
        });
        frames(&mut self.vcx);
        assert_eq!(self.focus(), "the composer");
    }
}

fn signed_in(account: usize) -> Vec<Value> {
    let chat = 100 + account as i64;
    vec![
        json!({"@type": "updateAuthorizationState",
            "authorization_state": {"@type": "authorizationStateReady"}}),
        json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": chat,
            "title": format!("Chat {account}"), "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": chat},
            "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
                "order": "9", "is_pinned": false}]}}),
    ]
}

/// The reporter's six steps, then the window's Settings chord.
#[gpui_kit::test]
fn switching_back_and_forth_keeps_the_keyboard(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., signed_in);
    let (first, second) = (AccountKey::primary(), two.second.clone());
    two.open_chat(100);
    two.focus_composer();
    for (step, n, account) in [
        (2, 2, &second),
        (3, 1, &first),
        (4, 2, &second),
        (5, 1, &first),
    ] {
        let chord = account_chord(n);
        two.keys(&chord);
        let focus = two.focus();
        assert_eq!(&two.on_screen(), account, "step {step}: {chord}");
        assert_ne!(focus, "nothing", "step {step}: {chord}");
    }
    two.keys("secondary-,");
    assert!(
        two.app.peek(&two.vcx, |app, _| app.settings.open()),
        "the Settings chord"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum From {
    Composer,
    ChatList,
    SearchField,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Keys,
    AccountMenu,
    /// A click on the account's row at the top of the main menu.
    MainMenu,
    /// The arrows and Enter on that row.
    MainMenuKeys,
}

impl Two {
    /// Put the keyboard at `from`, on the account on screen.
    fn stand_at(&mut self, from: From, chat_open: bool) {
        let chat = if self.on_screen() == AccountKey::primary() {
            100
        } else {
            101
        };
        if chat_open {
            self.open_chat(chat);
        }
        self.app
            .act_in(&mut self.vcx, |app, window, cx| match from {
                From::Composer => app.composer.update(cx, |input, cx| input.focus(window, cx)),
                From::ChatList => window.focus(&app.chat_list.focus_chat_list.clone(), cx),
                From::SearchField => app.open_search_ui(window, cx),
                From::History => window.focus(&app.message_ui.history_focus.clone(), cx),
            });
        frames(&mut self.vcx);
        assert_eq!(
            self.focus(),
            match from {
                From::Composer => "the composer",
                From::ChatList => "the chat list",
                From::SearchField => "the search field",
                From::History => "the history",
            }
        );
    }

    fn switch(&mut self, route: Route) {
        let (to, n) = if self.on_screen() == AccountKey::primary() {
            (self.second.clone(), 2)
        } else {
            (AccountKey::primary(), 1)
        };
        match route {
            Route::Keys => self.keys(&account_chord(n)),
            Route::MainMenu | Route::MainMenuKeys => {
                self.app.update_in(&mut self.vcx, |app, window, cx| {
                    app.set_main_menu_open(true, window, cx);
                });
                frames(&mut self.vcx);
                if route == Route::MainMenu {
                    // `debug_bounds` takes a `'static` name.
                    let row: &'static str = match n {
                        1 => "main-menu-account-primary",
                        _ => "main-menu-account-account-1",
                    };
                    let at = self.vcx.debug_bounds(row).expect("the row").center();
                    self.vcx.simulate_click(at, Default::default());
                    frames(&mut self.vcx);
                } else {
                    let down = "down ".repeat(usize::from(n));
                    self.keys(&format!("{down}enter"));
                }
                assert!(
                    !self
                        .app
                        .read_with(&self.vcx, |app, _| app.main_menu_grid_open()),
                    "{route:?} closes the menu"
                );
            }
            Route::AccountMenu => {
                self.app.act_in(&mut self.vcx, |app, window, cx| {
                    let _ = window;
                    app.open_accounts(cx)
                });
                frames(&mut self.vcx);
                let button = format!("accounts-switch-{to}");
                self.vcx.update(|window, cx| window.click(button, cx));
                frames(&mut self.vcx);
            }
        }
        assert_eq!(self.on_screen(), to, "{route:?}");
    }

    /// The keyboard is somewhere the window's shortcuts reach, with no
    /// click: Settings opens on its chord, and closes again.
    fn assert_shortcuts_work(&mut self, case: &str) {
        let focus = self.focus();
        assert_ne!(focus, "nothing", "{case}");
        self.keys("secondary-,");
        let open = |two: &Self| two.app.peek(&two.vcx, |app, _| app.settings.open());
        assert!(
            open(self),
            "{case}: the Settings chord, keyboard on {focus}"
        );
        self.keys("escape");
        assert!(!open(self), "{case}: Escape closes Settings");
        assert_ne!(self.focus(), "nothing", "{case}: after Settings");
    }
}

/// Switch there and back twice from `from`.
fn there_and_back(two: &mut Two, from: From, route: Route, chat_open: bool, look: &str) {
    for round in 1..=4 {
        // With one column an open chat hides the list, and no chat hides
        // the composer and history: stand only where something is drawn.
        two.stand_at(from, chat_open);
        two.switch(route);
        two.assert_shortcuts_work(&format!(
            "{look} {from:?} {route:?} chat_open={chat_open} switch {round}"
        ));
    }
}

fn from_everywhere(cx: &mut TestAppContext, route: Route) {
    let _prefs = crate::ui::appearance::own_appearance_prefs(&format!("quill-focus-{route:?}"));
    for (from, chat_open) in [
        (From::Composer, true),
        (From::ChatList, true),
        (From::ChatList, false),
        (From::SearchField, true),
        (From::SearchField, false),
        (From::History, true),
    ] {
        let mut two = Two::new(cx, 1100., signed_in);
        there_and_back(&mut two, from, route, chat_open, "default");
    }
}

#[gpui_kit::test]
fn a_switch_by_key_keeps_the_keyboard(cx: &mut TestAppContext) {
    from_everywhere(cx, Route::Keys);
}

#[gpui_kit::test]
fn a_switch_from_the_accounts_box_keeps_the_keyboard(cx: &mut TestAppContext) {
    from_everywhere(cx, Route::AccountMenu);
}

#[gpui_kit::test]
fn a_switch_from_the_main_menu_keeps_the_keyboard(cx: &mut TestAppContext) {
    from_everywhere(cx, Route::MainMenu);
}

#[gpui_kit::test]
fn a_switch_by_arrows_in_the_main_menu_keeps_the_keyboard(cx: &mut TestAppContext) {
    from_everywhere(cx, Route::MainMenuKeys);
}

#[gpui_kit::test]
fn every_layout_keeps_the_keyboard(cx: &mut TestAppContext) {
    use quill::density::Density;
    use quill::folder_icons::FolderTabsView;
    use quill::layout_style::LayoutStyle;
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-focus-layouts");
    for layout in [LayoutStyle::Classic, LayoutStyle::Floating] {
        for (width, folders, density) in [
            (1100., FolderTabsView::Top, Density::Standard),
            (1100., FolderTabsView::Left, Density::Compact),
            (380., FolderTabsView::Top, Density::Compact),
            (380., FolderTabsView::Left, Density::Standard),
        ] {
            for (from, chat_open) in [(From::Composer, true), (From::ChatList, false)] {
                let mut two = Two::new(cx, width, signed_in);
                two.app.act(&mut two.vcx, |app, cx| {
                    app.set_appearance(cx, |a| {
                        a.layout = layout;
                        a.density = density;
                        a.folder_tabs_view = folders;
                    });
                });
                frames(&mut two.vcx);
                let look = format!("{layout:?} {width} {folders:?} {density:?}");
                there_and_back(&mut two, from, Route::Keys, chat_open, &look);
            }
        }
    }
}

impl Two {
    /// The keyboard is on something inside the window's actions.
    fn assert_reaches(&mut self, case: &str) {
        let reaches = self.vcx.update(|window, cx| {
            window
                .focused(cx)
                .is_some_and(|focused| reaches_actions(&focused, window, cx))
        });
        assert!(reaches, "{case}: keyboard on {}", self.focus());
    }

    /// The account on screen hears `states` from its TDLib.
    fn authorization(&mut self, account: usize, states: &[&str]) {
        for state in states {
            let update = json!({"@type": "updateAuthorizationState",
                "authorization_state": {"@type": state}});
            self.tell_account(account, update);
        }
    }
}

/// Every other way the screen that held the keyboard is replaced.
#[gpui_kit::test]
fn every_replaced_screen_keeps_the_keyboard(cx: &mut TestAppContext) {
    for (from, chat_open) in [(From::Composer, true), (From::ChatList, false)] {
        // The account logs out, here or from another device.
        let mut two = Two::new(cx, 1100., signed_in);
        two.stand_at(from, chat_open);
        two.authorization(
            0,
            &[
                "authorizationStateLoggingOut",
                "authorizationStateClosing",
                "authorizationStateClosed",
            ],
        );
        two.assert_reaches(&format!("{from:?}: logged out"));

        // The client is closed under the screen (a full disk, a new
        // connection).
        let mut two = Two::new(cx, 1100., signed_in);
        two.stand_at(from, chat_open);
        two.app
            .act(&mut two.vcx, |app, cx| app.close_screen_client(cx));
        frames(&mut two.vcx);
        two.assert_reaches(&format!("{from:?}: the client closed"));

        // An account is added, then its sign-in left again.
        let mut two = Two::new(cx, 1100., signed_in);
        two.stand_at(from, chat_open);
        two.app.act_in(&mut two.vcx, |app, window, cx| {
            app.account
                .accounts
                .add_name
                .update(cx, |input, cx| input.set_value("Third", window, cx));
            app.add_account_named(window, cx);
        });
        frames(&mut two.vcx);
        two.assert_reaches(&format!("{from:?}: adding an account"));
        two.app.act_in(&mut two.vcx, |app, window, cx| {
            let back = app.sign_in_escape().expect("a way back");
            app.leave_sign_in(&back, window, cx);
        });
        frames(&mut two.vcx);
        assert_eq!(two.on_screen(), AccountKey::primary());
        two.assert_reaches(&format!("{from:?}: the added account cancelled"));
        two.assert_shortcuts_work(&format!("{from:?}: after cancelling"));

        // Lock and unlock.
        let mut two = Two::new(cx, 1100., signed_in);
        two.stand_at(from, chat_open);
        two.app.act(&mut two.vcx, |app, cx| {
            app.account.passcode.enabled = true;
            app.lock_by_passcode(cx);
        });
        frames(&mut two.vcx);
        // Under the lock the keyboard is the passcode field's.
        assert_ne!(two.focus(), "nothing", "{from:?}: locked");
        two.app
            .act(&mut two.vcx, |app, cx| app.set_locked(false, cx));
        frames(&mut two.vcx);
        two.assert_shortcuts_work(&format!("{from:?}: unlocked"));
    }
}

/// Nothing to switch to, and the chord is still the shortcut's: it types
/// nothing, in the message field or in a box's field.
fn types_nothing(cx: &mut TestAppContext, chords: [&str; 2]) {
    let mut two = Two::new(cx, 1100., signed_in);
    let [own, missing] = chords;
    if own != typing_chord(1) {
        two.vcx.update(|_, cx| {
            crate::ui::keybindings::apply_custom_bindings(
                cx,
                &[
                    custom("show-account-1", own),
                    custom("show-account-5", missing),
                ],
            );
        });
    }
    two.open_chat(100);
    two.focus_composer();
    // The account on screen, then a place with no account.
    two.keys(own);
    two.keys(missing);
    two.app.peek(&two.vcx, |app, cx| {
        assert_eq!(app.composer_markup(cx), "", "{chords:?}: the message field");
    });
    assert_eq!(two.on_screen(), AccountKey::primary());
    // A box over the window holds the switch back, and the key with it.
    two.app.act(&mut two.vcx, |app, cx| app.open_accounts(cx));
    frames(&mut two.vcx);
    let field = two.app.clone();
    two.vcx.update(|window, cx| {
        let input = field.read(cx).account.accounts.add_name.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    frames(&mut two.vcx);
    two.keys(own);
    two.keys(missing);
    two.app.peek(&two.vcx, |app, cx| {
        let typed = app.account.accounts.add_name.read(cx).value().to_string();
        assert_eq!(typed, "", "{chords:?}: a box's field");
    });
}

fn custom(id: &str, chord: &str) -> quill::settings::CustomKeybinding {
    quill::settings::CustomKeybinding {
        id: id.into(),
        keystroke: chord.split("->").next().unwrap_or(chord).into(),
    }
}

#[gpui_kit::test]
fn the_account_chord_never_types(cx: &mut TestAppContext) {
    types_nothing(cx, [&typing_chord(1), &typing_chord(5)]);
}

#[gpui_kit::test]
fn a_changed_account_chord_never_types(cx: &mut TestAppContext) {
    types_nothing(cx, ["ctrl-shift-y->Y", "ctrl-shift-u->U"]);
}

/// A chat window has no account switch of its own, and types nothing either.
#[gpui_kit::test]
fn the_account_chord_types_nothing_in_a_chat_window(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., signed_in);
    let main = two.vcx.update(|window, _| window.window_handle());
    two.app.act_in(&mut two.vcx, |app, window, cx| {
        app.open_chat_in_new_window(quill::ids::ChatId(100), window, cx);
    });
    two.vcx.run_until_parked();
    let other = two
        .vcx
        .windows()
        .into_iter()
        .find(|window| window.window_id() != main.window_id())
        .expect("the chat window");
    let mut chat = VisualTestContext::from_window(other, &two.vcx);
    chat.update(|window, _| window.activate_window());
    frames(&mut chat);
    let app = two.app.clone();
    chat.update(|window, cx| {
        app.act(cx, |app, cx| {
            app.in_window_scope(
                app.window_at(Some(quill::ids::ChatId(100))),
                cx,
                |app, cx| {
                    app.composer.update(cx, |input, cx| input.focus(window, cx));
                },
            );
        });
    });
    frames(&mut chat);
    chat.simulate_keystrokes(&format!("{} {}", typing_chord(1), typing_chord(2)));
    frames(&mut chat);
    let typed = two.app.act(&mut chat, |app, cx| {
        app.in_window_scope(
            app.window_at(Some(quill::ids::ChatId(100))),
            cx,
            |app, cx| app.composer_markup(cx),
        )
    });
    assert_eq!(typed.as_deref(), Some(""));
    assert_eq!(two.on_screen(), AccountKey::primary(), "nothing switched");
}
