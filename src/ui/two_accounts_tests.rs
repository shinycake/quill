//! Two accounts share chat ids and message ids, so an act that reaches the
//! wrong account's client lands on something that looks right (issue 1838).
#![cfg(feature = "demo-capture")]

use super::two_accounts_rig_tests::Two;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::TestAppContext;
use quill::ids::{AccountId, ChatId, MessageId};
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

impl Two {
    fn main_account(&self) -> AccountId {
        self.app
            .peek(&self.vcx, |app, _| app.windows.main().account)
    }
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
