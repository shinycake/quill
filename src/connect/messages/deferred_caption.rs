//! Connect driver: a caption chosen for a media message that is still being
//! sent (`crate::composer::deferred_caption`).
use super::*;
use crate::composer::{
    CaptionStage, DeferredCaption, FormattedText, has_editable_caption, set_caption,
};
use crate::telegram::client::OwnedEnvelope;
use crate::telegram::envelope::{
    EnvelopePayload, MessageSendState, MessagesPayload, ParsedMessage,
};

/// What an inbound envelope means for the held captions.
pub(crate) enum CaptionEvent {
    /// `updateMessageSendSucceeded`: the temporary id became a real one.
    Sent {
        chat_id: ChatId,
        old: MessageId,
        new: MessageId,
        /// The caption the message was sent with, when it can be edited.
        caption: Option<FormattedText>,
    },
    /// `updateMessageSendFailed`.
    SendFailed {
        chat_id: ChatId,
        old: MessageId,
        new: MessageId,
    },
    /// Messages really left the chat (a delete or a cancelled send).
    Deleted {
        chat_id: ChatId,
        message_ids: Vec<MessageId>,
    },
    /// A request was answered with messages; `first` is the first of them
    /// and whether its send already failed.
    Answered {
        request: RequestId,
        first: Option<(MessageId, bool)>,
    },
    /// A request was refused.
    Refused {
        request: RequestId,
        not_modified: bool,
    },
    /// Anything else: rows may have been loaded anew.
    Other,
}

fn answered_with(message: &ParsedMessage) -> (MessageId, bool) {
    let failed = matches!(message.send_state, MessageSendState::Failed { .. });
    (message.id, failed)
}

fn caption_of(message: &ParsedMessage) -> Option<FormattedText> {
    if !has_editable_caption(&message.content) {
        return None;
    }
    ComposerEdit::editable_text(&message.content).map(|(_, text)| text)
}

impl<S: JsonSender> ConnectDriver<S> {
    /// Read what `owned` means for the held captions, before the reducer
    /// takes it. `None` while no caption is held.
    pub(crate) fn caption_event(&self, owned: &OwnedEnvelope) -> Option<CaptionEvent> {
        if self.session.messages.deferred_captions.is_empty() {
            return None;
        }
        let request = owned.envelope.extra;
        let event = match (&owned.envelope.payload, request) {
            (
                EnvelopePayload::Messages(MessagesPayload::UpdateMessageSendSucceeded {
                    message,
                    old_message_id,
                }),
                _,
            ) => CaptionEvent::Sent {
                chat_id: message.chat_id,
                old: *old_message_id,
                new: message.id,
                caption: caption_of(message),
            },
            (
                EnvelopePayload::Messages(MessagesPayload::UpdateMessageSendFailed {
                    message,
                    old_message_id,
                    ..
                }),
                _,
            ) => CaptionEvent::SendFailed {
                chat_id: message.chat_id,
                old: *old_message_id,
                new: message.id,
            },
            (
                EnvelopePayload::Messages(MessagesPayload::UpdateDeleteMessages {
                    chat_id,
                    message_ids,
                    is_permanent,
                    from_cache,
                }),
                _,
            ) if *is_permanent || !*from_cache => CaptionEvent::Deleted {
                chat_id: *chat_id,
                message_ids: message_ids.clone(),
            },
            (
                EnvelopePayload::Messages(MessagesPayload::Messages { messages, .. }),
                Some(request),
            ) => CaptionEvent::Answered {
                request,
                first: messages.first().map(answered_with),
            },
            (EnvelopePayload::Messages(MessagesPayload::Message(message)), Some(request)) => {
                CaptionEvent::Answered {
                    request,
                    first: Some(answered_with(message)),
                }
            }
            (EnvelopePayload::Error(error), Some(request)) => CaptionEvent::Refused {
                request,
                not_modified: error.server_type.as_deref() == Some("MESSAGE_NOT_MODIFIED"),
            },
            _ => CaptionEvent::Other,
        };
        Some(event)
    }

    /// Keep `text` as the caption of the pending media message `edit`
    /// points at, and show it on the row at once. The edit goes out when
    /// the message has its real id ([`Self::run_deferred_caption`]).
    pub fn edit_pending_caption(
        &mut self,
        edit: &ComposerEdit,
        text: impl Into<FormattedText>,
    ) -> Result<(), ConnectSendError> {
        if !self.chats_path_active() {
            return Err(ConnectSendError::InvalidRequest);
        }
        let pending_media = self
            .session
            .loaded_message(edit.chat_id, edit.message_id)
            .is_some_and(|m| {
                m.is_outgoing && m.pending() && !m.failed() && has_editable_caption(&m.content)
            });
        if !pending_media {
            return Err(ConnectSendError::InvalidRequest);
        }
        let caption = text.into().trimmed();
        self.check_caption_length(&caption.text)?;
        let deferred = &mut self.session.messages.deferred_captions;
        deferred.retain(|d| d.chat_id != edit.chat_id || d.message_id != edit.message_id);
        deferred.push(DeferredCaption {
            chat_id: edit.chat_id,
            message_id: edit.message_id,
            text: caption,
            caption_above: edit.caption_above,
            stage: CaptionStage::Held,
        });
        self.show_held_captions();
        Ok(())
    }

    /// `resendMessages` went out for a failed message: its held caption
    /// waits for the answer to name the new message.
    pub(crate) fn note_caption_resend(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        request: RequestId,
    ) {
        for held in &mut self.session.messages.deferred_captions {
            if held.chat_id == chat_id
                && held.message_id == message_id
                && held.stage == CaptionStage::Failed
            {
                held.stage = CaptionStage::Retry { request };
            }
        }
    }

    /// After the reducer handled an envelope: move each held caption on,
    /// send the ones whose message was sent, and show the waiting ones on
    /// whatever rows are loaded now.
    pub(crate) fn run_deferred_caption(&mut self, event: Option<CaptionEvent>) {
        match event {
            None => return,
            Some(CaptionEvent::Sent {
                chat_id,
                old,
                new,
                caption,
            }) => self.send_held_caption(chat_id, old, new, caption),
            Some(CaptionEvent::SendFailed { chat_id, old, new }) => {
                for held in &mut self.session.messages.deferred_captions {
                    if held.chat_id == chat_id && held.message_id == old {
                        held.message_id = new;
                        held.stage = CaptionStage::Failed;
                    }
                }
            }
            Some(CaptionEvent::Deleted {
                chat_id,
                message_ids,
            }) => self.session.messages.deferred_captions.retain_mut(|held| {
                if held.chat_id != chat_id || !message_ids.contains(&held.message_id) {
                    return true;
                }
                match held.stage {
                    CaptionStage::Retry { request } => {
                        held.stage = CaptionStage::RetryRemoved { request };
                        true
                    }
                    CaptionStage::RetryRemoved { .. } => true,
                    CaptionStage::Held | CaptionStage::Failed | CaptionStage::Edit { .. } => false,
                }
            }),
            Some(CaptionEvent::Answered { request, first }) => {
                self.finish_caption_request(request, first);
            }
            Some(CaptionEvent::Refused {
                request,
                not_modified,
            }) => self.refuse_caption_request(request, not_modified),
            Some(CaptionEvent::Other) => {}
        }
        self.show_held_captions();
    }

    fn finish_caption_request(&mut self, request: RequestId, first: Option<(MessageId, bool)>) {
        let held = &mut self.session.messages.deferred_captions;
        let Some(at) = held.iter().position(|d| {
            matches!(&d.stage,
                CaptionStage::Retry { request: r }
                | CaptionStage::RetryRemoved { request: r }
                | CaptionStage::Edit { request: r, .. } if *r == request)
        }) else {
            return;
        };
        let mut entry = held.remove(at);
        if matches!(entry.stage, CaptionStage::Edit { .. }) {
            return;
        }
        match first {
            Some((new, failed)) => {
                entry.message_id = new;
                entry.stage = if failed {
                    CaptionStage::Failed
                } else {
                    CaptionStage::Held
                };
                // A caption chosen on the new row before this answer is newer.
                if held
                    .iter()
                    .all(|d| d.chat_id != entry.chat_id || d.message_id != new)
                {
                    held.push(entry);
                }
            }
            // TDLib could not resend the message and left it as it was.
            None if matches!(entry.stage, CaptionStage::Retry { .. }) => {
                entry.stage = CaptionStage::Failed;
                held.push(entry);
            }
            None => {}
        }
    }

    fn refuse_caption_request(&mut self, request: RequestId, not_modified: bool) {
        let held = &mut self.session.messages.deferred_captions;
        let Some(at) = held.iter().position(|d| {
            matches!(&d.stage,
                CaptionStage::Retry { request: r }
                | CaptionStage::RetryRemoved { request: r }
                | CaptionStage::Edit { request: r, .. } if *r == request)
        }) else {
            return;
        };
        let mut entry = held.remove(at);
        match entry.stage {
            CaptionStage::Retry { .. } => {
                entry.stage = CaptionStage::Failed;
                held.push(entry);
            }
            CaptionStage::Edit { real, .. } if !not_modified => {
                self.restore_caption(entry.chat_id, entry.message_id, &entry.text, &real);
            }
            // The message was deleted, or already has the caption.
            _ => {}
        }
    }

    /// Show each caption that still waits for its message on every loaded
    /// copy of the row, so a reloaded row does not show the old one.
    fn show_held_captions(&mut self) {
        let waiting: Vec<_> = self
            .session
            .messages
            .deferred_captions
            .iter()
            .filter(|held| !matches!(held.stage, CaptionStage::Edit { .. }))
            .map(|held| (held.chat_id, held.message_id, held.text.clone()))
            .collect();
        for (chat_id, message_id, text) in waiting {
            self.session
                .edit_loaded_message(chat_id, message_id, |message| {
                    set_caption(&mut message.content, &text);
                });
        }
    }

    /// Put `real` back on the rows that still show the refused `text`.
    fn restore_caption(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        text: &FormattedText,
        real: &FormattedText,
    ) {
        self.session
            .edit_loaded_message(chat_id, message_id, |message| {
                let shown = ComposerEdit::editable_text(&message.content).map(|(_, t)| t);
                if shown.is_some_and(|shown| shown.canonical() == text.canonical()) {
                    set_caption(&mut message.content, real);
                }
            });
    }

    fn send_held_caption(
        &mut self,
        chat_id: ChatId,
        old: MessageId,
        new: MessageId,
        caption: Option<FormattedText>,
    ) {
        let held = &mut self.session.messages.deferred_captions;
        let Some(at) = held
            .iter()
            .position(|d| d.chat_id == chat_id && d.message_id == old)
        else {
            return;
        };
        let mut entry = held.remove(at);
        let Some(real) = caption else {
            return;
        };
        // The row shows the new caption while the edit is on its way.
        self.session.edit_loaded_message(chat_id, new, |message| {
            set_caption(&mut message.content, &entry.text);
        });
        if real.canonical() == entry.text.canonical() {
            return;
        }
        match self.send_caption_edit(chat_id, new, &entry) {
            Ok(request) => {
                entry.message_id = new;
                entry.stage = CaptionStage::Edit { request, real };
                self.session.messages.deferred_captions.push(entry);
            }
            // The server never got the caption: the row shows the one it
            // has, and the user is told.
            Err(_) => {
                self.restore_caption(chat_id, new, &entry.text, &real);
                self.session.messages.message_action_note.push(
                    crate::lang::tr(crate::lang::keys::Q_MEDIA_COULD_NOT_CHANGE_THE_CAPTION).into(),
                );
            }
        }
    }

    /// `editMessageCaption` for a held caption. Unlike
    /// [`Self::edit_snapshot`] it needs no loaded row.
    fn send_caption_edit(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        held: &DeferredCaption,
    ) -> Result<RequestId, ConnectSendError> {
        let chat = self.session.chats.get(&chat_id.0);
        if !self.chats_path_active() || !chat.is_some_and(|chat| chat.supported()) {
            return Err(ConnectSendError::InvalidRequest);
        }
        // Secret chats take neither block quotes nor captions above.
        let secret = chat.is_some_and(|chat| matches!(chat.kind, ChatKind::Secret { .. }));
        let extra = self
            .session
            .request(RequestPurpose::EditMessage, Some(chat_id));
        let json = edit_message_caption(
            extra,
            chat_id,
            message_id,
            &held.text,
            held.caption_above && !secret,
            secret,
        );
        match self.sender.send_json(&json) {
            Ok(()) => Ok(extra),
            Err(err) => {
                self.session.requests.take(extra);
                Err(err)
            }
        }
    }
}
