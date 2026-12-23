//! Global search and history fetch.
use super::*;

impl Session {
    /// A request of the open global search: the leg (or the supplement) it
    /// belongs to waits for exactly this request.
    pub fn request_search(&mut self, purpose: RequestPurpose) -> RequestId {
        let id = self.request(purpose, None);
        self.search.search.leg_sent(purpose, id);
        id
    }

    pub fn request_chat_search(&mut self, purpose: RequestPurpose, chat_id: ChatId) -> RequestId {
        // The bar waits for the first page of a query only once it went out
        // (`ChatSearchState::searching`, from the sender's `Ok` arm).
        self.requests
            .register_chat_search(self.account_generation, purpose, chat_id)
    }

    pub fn request_history_around(&mut self, chat_id: ChatId, message_id: MessageId) -> RequestId {
        let id = self.requests.register_around(
            self.account_generation,
            chat_id,
            self.view_generation,
            message_id,
        );
        self.stamp_window_epoch(id, Some(chat_id));
        id
    }

    pub fn open_search(&mut self) {
        self.search.search.open_field();
    }

    pub fn close_search(&mut self) {
        self.search.search.close();
    }

    pub fn open_chat_search(&mut self) -> bool {
        let Some(chat_id) = self.open_chat_id() else {
            return false;
        };
        if !self
            .chats
            .get(&chat_id.0)
            .is_some_and(|chat| chat.supported())
        {
            return false;
        }
        self.search.chat_search.open_for(chat_id);
        true
    }

    pub fn close_chat_search(&mut self) {
        self.search.chat_search.close();
    }

    pub(crate) fn apply_history_around(
        &mut self,
        pending: &PendingRequest,
        messages: &[ParsedMessage],
        seq: u64,
    ) {
        if self.history_page_detached(pending, seq) {
            // The window it was for was replaced (a jump down, an own send,
            // a topic switch) or left: the jump it served ends with it,
            // rather than wait on "Loading message..." for an answer that
            // was just dropped.
            self.abandon_history_around(pending);
            return;
        }
        let Some(chat_id) = pending.chat_id else {
            return;
        };
        // The rows on screen go only for the page of the jump being waited
        // for, and only when it has what the jump looks for.
        let ChatSearchJump::Loading {
            request,
            message_id,
            then,
        } = self.search.chat_search.jump
        else {
            self.record_stale_search_jump(pending, seq);
            return;
        };
        if request != pending.id {
            self.record_stale_search_jump(pending, seq);
            return;
        }
        let held = messages.iter().any(|message| message.id == message_id);
        if held || matches!(then, JumpLanding::Date { .. }) {
            // Rows the page does not meet are replaced, and what was learned
            // about their ends goes with them.
            let ids = messages.iter().map(|message| message.id.0);
            let (low, high) = (ids.clone().min(), ids.max());
            let history = self.history_entry(chat_id);
            let meets = match (low, high, history.oldest_id(), history.newest_id()) {
                (Some(low), Some(high), Some(oldest), Some(newest)) => {
                    low <= newest.0 && oldest.0 <= high
                }
                _ => true,
            };
            if !meets {
                history.window = Default::default();
            }
            // Nothing older in an around page means only that TDLib's run in
            // memory ends there: older pages still ask the server.
            self.store_first_page(chat_id, messages);
        }
        self.finish_history_around(pending, seq);
    }

    /// The around page `pending` asked for was dropped unused: the search
    /// jump and the date jump waiting on that request end.
    fn abandon_history_around(&mut self, pending: &PendingRequest) {
        let search = &mut self.search.chat_search;
        if matches!(
            search.jump,
            ChatSearchJump::Loading { request, .. } if request == pending.id
        ) {
            search.jump = ChatSearchJump::None;
        }
    }

    /// The answer (or error) of the around page `pending` asked for settles
    /// the jump waiting on that request; any other request's answer is stale.
    pub(crate) fn finish_history_around(&mut self, pending: &PendingRequest, seq: u64) {
        let ChatSearchJump::Loading {
            request,
            message_id,
            then,
        } = self.search.chat_search.jump
        else {
            self.record_stale_search_jump(pending, seq);
            return;
        };
        if request != pending.id {
            self.record_stale_search_jump(pending, seq);
            return;
        }
        let Some(chat_id) = pending.chat_id.or(self.search.chat_search.chat_id()) else {
            // Nothing to load into: the jump ends rather than wait on
            // "Loading message..." for good.
            self.search.chat_search.jump = ChatSearchJump::Missing { message_id };
            return;
        };
        let history = self.history_entry(chat_id);
        // Tombstone, 404/error, or around-load without the id: deleted/inaccessible.
        self.search.chat_search.jump = if history.contains(message_id) {
            ChatSearchJump::Ready { message_id }
        } else {
            ChatSearchJump::Missing { message_id }
        };
        if let JumpLanding::Date { chat_id, mode } = then {
            self.resolve_date_jump(chat_id, message_id, mode);
        }
    }

    fn record_stale_search_jump(&mut self, pending: &PendingRequest, seq: u64) {
        self.diagnostics.record(Diagnostic {
            category: "reducer",
            type_name: Some("messages".into()),
            extra: Some(pending.id.0),
            seq: Some(seq),
            note: "stale-chat-search-jump",
        });
    }
}
