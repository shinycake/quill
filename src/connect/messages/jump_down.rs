//! The jump-down button's step: the first unread message under the "Unread
//! messages" bar (tdesktop `CornerButtons::downClick` →
//! `ShowAtUnreadMsgId`), else the latest.
use super::*;
use crate::state::{FirstUnread, JumpView, ThreadsPurpose};
use crate::telegram::requests::get_forum_topic_history;

impl<S: JsonSender> ConnectDriver<S> {
    /// The button's press on the open view: towards its first unread
    /// message, or to the latest when nothing is unread.
    pub fn jump_down(&mut self) -> Result<Option<RequestId>, ConnectSendError> {
        let Some(chat_id) = self.session.open_chat_id() else {
            return Err(ConnectSendError::InvalidRequest);
        };
        match self.session.first_unread(chat_id, MessageId(0)) {
            FirstUnread::Nothing => match self.session.current_jump_view(chat_id) {
                JumpView::Topic(_) => self.topic_jump_to_latest(),
                JumpView::Thread(_) => self.thread_jump_to_latest(),
                _ => self.jump_to_latest(),
            },
            found => self.step_to_first_unread(found),
        }
    }

    /// One step towards `found`, the first unread message of the open view:
    /// show the bar above it, or ask for the page that brings it in. The
    /// request returned is the one to wait for before looking again; `None`
    /// when there is nothing to wait for.
    pub fn step_to_first_unread(
        &mut self,
        found: FirstUnread,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        let Some(chat_id) = self.session.open_chat_id() else {
            return Err(ConnectSendError::InvalidRequest);
        };
        // An earlier jump's highlight would place the view instead.
        self.session.cancel_jump();
        match found {
            FirstUnread::Nothing => Ok(None),
            FirstUnread::Loaded { read, .. } => {
                self.session.show_unread_bar(chat_id, read);
                Ok(None)
            }
            FirstUnread::Before { read } => self.load_around_unread(chat_id, read),
            FirstUnread::After { .. } => self.load_newer_for_unread(chat_id),
        }
    }

    /// Replace the window with the page around the read position.
    fn load_around_unread(
        &mut self,
        chat_id: ChatId,
        read: MessageId,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        match self.session.current_jump_view(chat_id) {
            JumpView::History => {
                self.session.reset_history_window(chat_id);
                self.session.show_unread_bar(chat_id, read);
                self.fetch_history()
            }
            JumpView::Thread(_) => {
                self.session.reset_thread_window();
                self.session.show_unread_bar(chat_id, read);
                self.fetch_thread_history()
            }
            JumpView::Topic(topic) => {
                self.session.reset_topic_window(chat_id, topic);
                self.session.show_unread_bar(chat_id, read);
                let extra = self.session.request_for_topic(
                    RequestPurpose::Threads(ThreadsPurpose::GetViewAround),
                    Some(chat_id),
                    topic,
                );
                if let Err(err) = self.sender.send_json(&get_forum_topic_history(
                    extra,
                    chat_id,
                    topic,
                    read,
                    crate::state::JUMP_OFFSET,
                    crate::state::JUMP_PAGE,
                )) {
                    self.session.requests.take(extra);
                    return Err(err);
                }
                Ok(Some(extra))
            }
            JumpView::Sublist(_) | JumpView::Tagged => Ok(None),
        }
    }

    /// Ask for the view's next newer page, or name the one already out.
    fn load_newer_for_unread(
        &mut self,
        chat_id: ChatId,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        let view = self.session.current_jump_view(chat_id);
        let sent = match view {
            JumpView::History => self.fetch_history_newer()?,
            JumpView::Topic(_) => self.fetch_topic_history_newer()?,
            JumpView::Thread(_) => self.fetch_thread_history_newer()?,
            JumpView::Sublist(_) | JumpView::Tagged => None,
        };
        if sent.is_some() {
            return Ok(sent);
        }
        let (purpose, asked_in) = match view {
            JumpView::History => (RequestPurpose::GetHistoryNewer, chat_id),
            JumpView::Topic(_) => (
                RequestPurpose::Threads(ThreadsPurpose::GetTopicHistoryNewer),
                chat_id,
            ),
            JumpView::Thread(_) => match self.session.threads.thread.as_ref() {
                Some(thread) => (
                    RequestPurpose::Threads(ThreadsPurpose::GetMessageThreadHistoryNewer {
                        message_id: thread.origin_message_id.0,
                    }),
                    thread.origin_chat_id,
                ),
                None => return Ok(None),
            },
            JumpView::Sublist(_) | JumpView::Tagged => return Ok(None),
        };
        let topic = match view {
            JumpView::Topic(topic) => Some(topic),
            _ => None,
        };
        Ok(self
            .session
            .requests
            .ids_for_chat(&[purpose], asked_in)
            .into_iter()
            .find(|id| {
                let held = self.session.requests.get(*id);
                topic.is_none() || held.and_then(|p| p.forum_topic_id()) == topic
            }))
    }
}
