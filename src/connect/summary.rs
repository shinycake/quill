//! Connect driver: AI summaries of posts (`summarizeMessage`).
use super::*;
use crate::ids::{ChatId, MessageId};
use crate::state::SummaryPress;
use crate::telegram::envelope::ChatKind;
use crate::telegram::requests::summarize_message;

impl<S: JsonSender> ConnectDriver<S> {
    /// The summary button of a message (tdesktop
    /// `Transcribes::toggleSummary`): the first press asks TDLib for the
    /// summary, in the language the chat is shown translated into; later
    /// presses flip between the summary and the original. Secret chats
    /// and messages without a `summary_language_code` are refused.
    pub fn press_message_summary(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
    ) -> Result<SummaryPress, ConnectSendError> {
        if !self.chats_path_active() || message_id.0 <= 0 || !crate::ai_compose::prefs::tools_on() {
            return Err(ConnectSendError::InvalidRequest);
        }
        if self
            .session
            .chats
            .get(&chat_id.0)
            .is_some_and(|chat| matches!(chat.kind, ChatKind::Secret { .. }))
        {
            return Err(ConnectSendError::InvalidRequest);
        }
        let language = self.session.chat_translated_to(chat_id).map(str::to_string);
        if let Some(press) = self
            .session
            .press_summary(chat_id, message_id, language.as_deref())
        {
            return Ok(press);
        }
        self.ask_summary(chat_id, message_id, language)
    }

    /// The open chat's translation changed: its shown summaries are asked
    /// again in the new language (tdesktop `checkSummaryToTranslate`).
    pub fn follow_summary_language(&mut self, chat_id: ChatId) {
        let language = self.session.chat_translated_to(chat_id).map(str::to_string);
        for message_id in self
            .session
            .summaries_to_translate(chat_id, language.as_deref())
        {
            let _ = self.ask_summary(chat_id, message_id, language.clone());
        }
    }

    fn ask_summary(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        language: Option<String>,
    ) -> Result<SummaryPress, ConnectSendError> {
        if !crate::ai_compose::prefs::tools_on() {
            return Err(ConnectSendError::InvalidRequest);
        }
        let request = self
            .session
            .begin_summary(chat_id, message_id, language.as_deref());
        let json = summarize_message(
            request,
            chat_id,
            message_id,
            language.as_deref().unwrap_or(""),
        );
        if let Err(err) = self.sender.send_json(&json) {
            self.session.requests.take(request);
            self.session.fail_summary(request, false);
            return Err(err);
        }
        Ok(SummaryPress::Asked(request))
    }
}
