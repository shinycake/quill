//! Two accounts share chat ids and message ids, so an act that reaches the
//! wrong account's client lands on something that looks right (issue 1838).
//! What a window does reaches its own account's client and no other; with no
//! window in place nothing is sent at all.
#![cfg(feature = "demo-capture")]

use super::two_accounts_rig_tests::{Two, frames};
use crate::ui::app::QuillApp;
use crate::ui::chat_window::{InPlace, WindowKey};
use crate::ui::composer_sends::SendOnce;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::base::actions::Confirm;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Context, Modifiers, TestAppContext, VisualTestContext, Window};
use quill::composer::{DraftContent, DraftTopic};
use quill::ids::{AccountId, ChatId, MessageId};
use quill::state::ReactionChoice;
use serde_json::{Value, json};

const CHAT: ChatId = ChatId(100);
const MESSAGE: MessageId = MessageId(1_048_576);

fn message() -> Value {
    json!({"@type": "message", "id": MESSAGE.0, "chat_id": CHAT.0,
        "is_outgoing": false, "date": 1_790_000_000,
        "sender_id": {"@type": "messageSenderUser", "user_id": CHAT.0},
        "content": {"@type": "messageText", "text":
            {"@type": "formattedText", "text": "hello", "entities": []}}})
}

/// Both accounts have the same private chat with the same unread message.
fn same_chat(_: usize) -> Vec<Value> {
    vec![
        json!({"@type": "updateAuthorizationState",
            "authorization_state": {"@type": "authorizationStateReady"}}),
        json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": CHAT.0,
            "title": "The same chat", "unread_count": 1,
            "last_message": message(),
            "available_reactions": {"@type": "chatAvailableReactionsAll",
                "max_reaction_count": 11},
            "permissions": {"@type": "chatPermissions", "can_send_basic_messages": true},
            "type": {"@type": "chatTypePrivate", "user_id": CHAT.0},
            "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
                "order": "9", "is_pinned": false}]}}),
    ]
}

/// What a window can do to a chat, each with the request it becomes.
#[derive(Clone, Copy, Debug)]
enum Act {
    Draft,
    MarkRead,
    React,
    Delete,
    Send,
}

const ACTS: [(Act, &str); 5] = [
    (Act::Draft, "setChatDraftMessage"),
    (Act::MarkRead, "viewMessages"),
    (Act::React, "addMessageReaction"),
    (Act::Delete, "deleteMessages"),
    (Act::Send, "sendMessage"),
];

fn run(app: &mut QuillApp, act: Act, window: &mut Window, cx: &mut Context<QuillApp>) {
    match act {
        Act::Draft => {
            let words = DraftContent::Text("half a thought".into());
            app.save_chat_draft(CHAT, DraftTopic::default(), words, None, false, cx);
        }
        Act::MarkRead => app.toggle_chat_marked_as_unread(CHAT, cx),
        Act::React => {
            let heart = ReactionChoice::Emoji("\u{1f44d}".into());
            app.toggle_reaction(CHAT, MESSAGE, heart, cx);
        }
        Act::Delete => {
            app.delete_messages(CHAT, &[MESSAGE], true);
        }
        Act::Send => app.submit_composer("hi".into(), SendOnce::default(), window, cx),
    }
}

impl Two {
    fn main_account(&self) -> AccountId {
        self.app
            .peek(&self.vcx, |app, _| app.windows.main().account)
    }

    /// Every request `account`'s client sent so far.
    fn sent(&mut self, account: AccountId) -> Vec<String> {
        self.app.act(&mut self.vcx, |app, _| {
            app.account_client_mut(account)
                .expect("a client")
                .stub_sent()
        })
    }

    /// The requests `account` sent after the first `before`, by type.
    fn types_since(&mut self, account: AccountId, before: usize) -> Vec<String> {
        self.sent(account)
            .iter()
            .skip(before)
            .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
            .filter_map(|ask| Some(ask["@type"].as_str()?.to_string()))
            .collect()
    }

    /// The chat in a window of its own on the account in the main window,
    /// with its history loaded.
    fn chat_window(&mut self) -> (WindowKey, AnyWindowHandle) {
        let app = self.app.clone();
        app.act_in(&mut self.vcx, |app, window, cx| {
            app.open_chat_in_new_window(CHAT, window, cx);
        });
        frames(&mut self.vcx);
        let (key, handle) = app.peek(&self.vcx, |app, _| {
            app.windows.open_windows().next().expect("a chat window")
        });
        self.answer_history();
        (key, handle)
    }

    fn answer_history(&mut self) {
        let account = self.main_account();
        let ask = self
            .sent(account)
            .iter()
            .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
            .rfind(|ask| ask["@type"] == "getChatHistory" && ask["chat_id"] == CHAT.0)
            .expect("the window asks for its history");
        self.tell(json!({"@type": "messages", "@extra": ask["@extra"],
            "total_count": 1, "messages": [message()]}));
    }
}

/// With no window in place there is no client: a timer or an answer that
/// lost its window sends nothing, whichever account is on screen.
#[gpui_kit::test]
fn with_no_window_in_place_nothing_is_sent(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., same_chat);
    two.chat_window();
    let (account, app) = (two.main_account(), two.app.clone());
    for (act, _) in ACTS {
        let before = two.sent(account).len();
        two.vcx.update(|window, cx| {
            app.update(cx, |app, cx| {
                assert_eq!(app.windows.in_place, InPlace::Rest);
                run(app, act, window, cx);
            });
        });
        assert_eq!(
            two.types_since(account, before),
            Vec::<String>::new(),
            "{act:?}"
        );
    }
}

/// Each account in turn has the chat in a window of its own, the other one
/// waiting in the background with the same chat and message.
#[gpui_kit::test]
fn a_chat_window_acts_only_through_its_own_account(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., same_chat);
    let first = two.main_account();
    two.acts_reach_only(first);
    let second = two.second.clone();
    two.app.act_in(&mut two.vcx, |app, window, cx| {
        app.switch_account(&second, "Second", window, cx)
    });
    frames(&mut two.vcx);
    let on_screen = two.main_account();
    assert_ne!(on_screen, first);
    two.acts_reach_only(on_screen);
}

impl Two {
    /// Every act in a chat window of `account` goes to its client, and none
    /// to the other's.
    fn acts_reach_only(&mut self, account: AccountId) {
        let other = self.other_account(account);
        let (key, handle) = self.chat_window();
        assert_eq!(key.account, account);
        let app = self.app.clone();
        for (act, request) in ACTS {
            let before = (self.sent(account).len(), self.sent(other).len());
            handle
                .update(&mut self.vcx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        app.in_window_scope(key, cx, |app, cx| run(app, act, window, cx))
                            .expect("the window is open");
                    });
                })
                .expect("the window");
            let sent = self.types_since(account, before.0);
            assert!(
                sent.iter().any(|name| name == request),
                "{act:?} sent {sent:?}"
            );
            assert_eq!(
                self.types_since(other, before.1),
                Vec::<String>::new(),
                "{act:?} reached the other account"
            );
        }
    }
}

/// How a person sends what they typed.
#[derive(Clone, Copy, Debug)]
enum By {
    EnterKey,
    SendButton,
}

impl Two {
    /// The chat in the main window, with its history loaded.
    fn chat_in_main(&mut self) {
        self.app.act_in(&mut self.vcx, |app, window, cx| {
            app.select_listed_chat(CHAT, window, cx);
        });
        frames(&mut self.vcx);
        self.answer_history();
    }

    fn other_account(&self, account: AccountId) -> AccountId {
        self.app.peek(&self.vcx, |app, _| {
            app.every_account()
                .map(|session| session.id)
                .find(|id| *id != account)
                .expect("the account in the background")
        })
    }

    /// What was sent by pressing keys and clicking in `handle`, checked
    /// against both accounts: one message each time, through `account`.
    fn input_reaches_only(&mut self, handle: AnyWindowHandle, account: AccountId) {
        let other = self.other_account(account);
        let app = self.app.clone();
        for by in [By::EnterKey, By::SendButton] {
            let before = (self.sent(account).len(), self.sent(other).len());
            let mut window = VisualTestContext::from_window(handle, &self.vcx);
            window.update(|window, cx| {
                window.activate_window();
                app.update(cx, |app, cx| {
                    app.in_window_of(window, cx, |app, window, cx| {
                        app.composer.update(cx, |field, cx| field.focus(window, cx));
                    });
                });
            });
            frames(&mut window);
            window.simulate_input("hello");
            frames(&mut window);
            match by {
                By::EnterKey => window.simulate_keystrokes("enter"),
                By::SendButton => {
                    let at =
                        window.update(|window, _| window.find("composer-send").bounds().center());
                    window.simulate_click(at, Modifiers::none());
                }
            }
            frames(&mut window);
            app.read_with(&window, |app, _| {
                assert_eq!(app.windows.in_place, InPlace::Rest, "the input let go");
            });
            let sent = self.types_since(account, before.0);
            let messages = sent.iter().filter(|name| *name == "sendMessage").count();
            assert_eq!(messages, 1, "{by:?} sent {sent:?}");
            assert_eq!(
                self.types_since(other, before.1),
                Vec::<String>::new(),
                "{by:?} reached the other account"
            );
        }
    }
}

/// Real keys and clicks, in the main window and in a chat's own window, for
/// each account in turn.
#[gpui_kit::test]
fn keys_and_clicks_send_only_through_the_windows_account(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., same_chat);
    for turn in 0..2 {
        if turn == 1 {
            let second = two.second.clone();
            two.app.act_in(&mut two.vcx, |app, window, cx| {
                app.switch_account(&second, "Second", window, cx)
            });
            frames(&mut two.vcx);
        }
        let account = two.main_account();
        two.chat_in_main();
        let main = two.vcx.update(|window, _| window.window_handle());
        two.input_reaches_only(main, account);
        let (key, chat_window) = two.chat_window();
        assert_eq!(key.account, account);
        two.input_reaches_only(chat_window, account);
    }
}

/// Enter on a control that does nothing with it confirms its box, and the
/// kit sends that on once the key press is over.
#[gpui_kit::test]
fn a_box_confirmed_after_its_key_press_acts_for_its_window(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., same_chat);
    let account = two.main_account();
    let other = two.other_account(account);
    let (key, handle) = two.chat_window();
    let app = two.app.clone();
    let mut window = VisualTestContext::from_window(handle, &two.vcx);
    window.update(|window, cx| {
        window.activate_window();
        app.update(cx, |app, cx| {
            app.in_window_scope(key, cx, |app, cx| {
                app.confirm_delete_ids(CHAT, vec![MESSAGE], true, window, cx);
            });
        });
    });
    frames(&mut window);
    let before = (two.sent(account).len(), two.sent(other).len());
    window.dispatch_action(Confirm { secondary: false });
    frames(&mut window);
    let sent = two.types_since(account, before.0);
    assert!(sent.iter().any(|name| name == "deleteMessages"), "{sent:?}");
    assert_eq!(two.types_since(other, before.1), Vec::<String>::new());
}

/// A key copied before the client filled the main window still names the
/// account that stood in for nobody: what is in place is the window's own.
#[gpui_kit::test]
fn the_main_windows_key_in_place_names_its_account(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., same_chat);
    let account = two.main_account();
    two.app.update(&mut two.vcx, |app, _| {
        let mut early = app.windows.main();
        early.account = AccountId::next();
        assert!(app.set_window_scope(early));
        assert_eq!(app.windows.here().account, account);
        assert!(app.set_window_scope(early), "again, with it in place");
        assert_eq!(app.windows.here().account, account);
        app.set_window_scope(InPlace::Rest);
    });
}

/// The folder of an account that left is used again by the next one. The
/// id is not: what still holds the old account's finds nothing.
#[gpui_kit::test]
fn a_reused_account_folder_is_another_account(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., same_chat);
    let old = two.main_account();
    let key = two.on_screen();
    let again = two.client(&key);
    two.app.act(&mut two.vcx, |app, _| {
        let left = app.clients.take_main().expect("live");
        assert_eq!(left.driver.session.id, old);
        drop(left);
        app.fill_main(again);
        let now = app.main_session().expect("the new client");
        assert_eq!(now.account, key, "the same folder");
        assert_ne!(now.id, old);
        let new = now.id;
        assert_eq!(app.account(new).map(|session| session.id), Some(new));
        assert!(app.account(old).is_none());
        assert!(app.account_client_mut(old).is_none());
        assert!(app.account_session_mut(old).is_none());
    });
}
