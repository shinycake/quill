//! A link that lets the account message its owner for free
//! (`t.me/<user>?free=<token>`): the token goes to the server once the
//! user's chat is known, and the chat opens after the answer either way
//! (tdesktop `ApplyNoPaidToken`).
#![deny(clippy::indexing_slicing)]

use super::*;
use crate::lang::{keys, tr, tr_with};
use crate::telegram::envelope::TdError;

/// A token to apply before the link's chat opens.
pub(crate) struct UnpaidTokenAsk {
    pub(crate) user_id: i64,
    pub(crate) token: String,
}

impl Session {
    /// The link resolved to a chat and carries a token: takes the token, so
    /// it is applied once. `None` when there is nothing to apply: no token,
    /// not a private chat with another person (tdesktop skips yourself and
    /// bots), or a flow an agent's step started, which changes nothing of
    /// the user's.
    pub(crate) fn take_unpaid_token(&mut self) -> Option<UnpaidTokenAsk> {
        let flow = self.chats_state.deep_link.as_mut()?;
        let DeepLinkState::ChatReady {
            chat_id, action, ..
        } = &mut flow.stage
        else {
            return None;
        };
        let token = action.take_unpaid_token()?;
        let (chat_id, from_agent) = (*chat_id, flow.from_agent);
        let user_id = self.private_chat_user_id(chat_id)?;
        let other_person = Some(user_id) != self.my_user_id && !self.is_bot_user(user_id);
        (other_person && !from_agent).then_some(UnpaidTokenAsk { user_id, token })
    }

    /// `applyUnpaidMessagesToken` for `user_id` went out as `request`: the
    /// chat waits for its answer.
    pub(crate) fn unpaid_token_sent(&mut self, user_id: i64, request: RequestId) {
        if let Some(DeepLinkState::ChatReady {
            chat_id, action, ..
        }) = self.chats_state.deep_link_stage().cloned()
        {
            self.chats_state
                .enter_deep_link_stage(DeepLinkState::ApplyingUnpaidToken {
                    chat_id,
                    user_id,
                    action,
                    request,
                });
        }
    }

    /// The token was taken: the price known for the user is old, and the
    /// person is told unless writing was free already.
    pub(crate) fn apply_unpaid_token_ok(&mut self, pending: Option<&PendingRequest>) {
        let Some(user_id) = pending
            .filter(|p| p.purpose == RequestPurpose::Chats(ChatsPurpose::ApplyUnpaidMessagesToken))
            .and_then(PendingRequest::user_id)
        else {
            return;
        };
        let was_free = self
            .payments
            .paid_messages
            .gate_answer(user_id, self.my_is_premium())
            == Some(crate::paid_messages::CanSend::Ok);
        self.payments.paid_messages.price_changed(user_id);
        if !was_free {
            let user = self.sender_first_name(MessageSender::User { user_id });
            self.messages
                .message_action_note
                .push(tr_with(keys::NO_PAID_TOKEN_APPLIED, &[("user", &user)]));
        }
        self.open_after_unpaid_token(pending.map(|p| p.id));
    }

    /// The token was refused: the person is told why and the chat opens
    /// with its price.
    pub(crate) fn unpaid_token_failed(&mut self, request: Option<RequestId>, err: &TdError) {
        let line = match err.server_type.as_deref() {
            Some("NO_PAID_MESSAGES_TOKEN_INVALID") => tr(keys::NO_PAID_TOKEN_INVALID).to_string(),
            Some("USER_ID_INVALID") => tr(keys::NO_PAID_TOKEN_USER_INVALID).to_string(),
            _ => error_reason(err),
        };
        self.chats_state.chat_action_error.push(line);
        self.open_after_unpaid_token(request);
    }

    /// The answer or error of `request`: the link's chat opens now, unless
    /// another link took the flow over.
    fn open_after_unpaid_token(&mut self, answered: Option<RequestId>) {
        if let Some(DeepLinkState::ApplyingUnpaidToken {
            chat_id,
            action,
            request,
            ..
        }) = self.chats_state.deep_link_stage().cloned()
            && Some(request) == answered
        {
            self.chats_state
                .enter_deep_link_stage(DeepLinkState::ChatReady {
                    chat_id,
                    action,
                    request,
                });
        }
    }
}
