//! AI summaries of long posts (`summarizeMessage`), as Telegram Desktop
//! shows them (`Api::Transcribes::toggleSummary`, `HistoryView::SummaryHeader`):
//! the summary button beside a message with a `summary_language_code` asks
//! once, the summary then stands in the bubble in place of the text under an
//! "AI summary" header, and the button or the header flips between the
//! summary and the original.
use super::*;
use crate::ids::ChatMessage;
use crate::text::TextEntity;

/// The summary text TDLib returned, with the language it was asked in
/// (the chat's translation language then, `None` for the original).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryText {
    pub text: String,
    pub entities: Vec<TextEntity>,
    pub language: Option<String>,
}

/// Where one message's summary stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageSummary {
    /// `summarizeMessage` is out; its answer (matched by `request`) shows
    /// the summary, its error ends here too.
    Asking {
        request: RequestId,
        language: Option<String>,
    },
    /// The summary stands in the bubble in place of the text.
    Shown(SummaryText),
    /// The summary is kept, the original text is shown.
    Hidden(SummaryText),
    /// The request failed; the button asks again.
    Failed,
    /// `SUMMARY_FLOOD_PREMIUM`: the free summaries are used up, and the
    /// button opens Telegram Premium (tdesktop `premiumRequired`).
    PremiumRequired,
}

/// What a press of the summary button did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryPress {
    /// `summarizeMessage` went out.
    Asked(RequestId),
    /// The kept summary was shown or hidden.
    Flipped,
    /// A request is already out; nothing changed.
    StillAsking,
    /// Telegram Premium is needed for more summaries.
    NeedsPremium,
}

/// Maximum cached AI message summaries kept in memory.
pub const SUMMARIES_CAP: usize = 128;

#[derive(Debug)]
pub struct SummaryState {
    pub entries: LruMap<ChatMessage, MessageSummary>,
    /// Bumped on every change a rendered row could depend on.
    pub revision: u64,
}

impl Default for SummaryState {
    fn default() -> Self {
        Self {
            entries: LruMap::with_evict_guard(SUMMARIES_CAP, |item| {
                !matches!(item, MessageSummary::Asking { .. })
            }),
            revision: 0,
        }
    }
}

impl SummaryState {
    fn set(&mut self, key: ChatMessage, summary: MessageSummary) {
        self.entries.insert(key, summary);
        self.revision += 1;
    }

    /// Evict oldest settled summaries past [`SUMMARIES_CAP`].
    pub(crate) fn prune_to_cap(&mut self) -> usize {
        let removed = self.entries.evict_excess(|_, _| true);
        if removed > 0 {
            self.revision += 1;
        }
        removed
    }

    /// Drop settled summaries for an unloaded chat; in-flight asks stay until
    /// their request answers or fails.
    pub(crate) fn forget_chat(&mut self, chat_id: ChatId) {
        let before = self.entries.len();
        self.entries.retain(|key, summary| {
            key.chat != chat_id || matches!(summary, MessageSummary::Asking { .. })
        });
        if self.entries.len() != before {
            self.revision += 1;
        }
    }
}

impl Session {
    /// The summary of a message, if one was asked for.
    pub fn message_summary(
        &self,
        chat_id: ChatId,
        message_id: MessageId,
    ) -> Option<&MessageSummary> {
        self.messages
            .summaries
            .entries
            .get(&ChatMessage::new(chat_id, message_id))
    }

    /// The summary shown in place of the message's text, if it is.
    pub fn shown_summary(&self, chat_id: ChatId, message_id: MessageId) -> Option<&SummaryText> {
        match self.message_summary(chat_id, message_id) {
            // Without AI tools every post is its original.
            Some(MessageSummary::Shown(summary)) if crate::ai_compose::prefs::tools_on() => {
                Some(summary)
            }
            _ => None,
        }
    }

    /// What a press of the summary button does now (tdesktop
    /// `Transcribes::toggleSummary`): `None` when it asks TDLib, which the
    /// caller then does with [`Self::begin_summary`].
    pub fn press_summary(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        language: Option<&str>,
    ) -> Option<SummaryPress> {
        let key = ChatMessage::new(chat_id, message_id);
        let flipped = match self.messages.summaries.entries.get(&key) {
            None | Some(MessageSummary::Failed) => return None,
            Some(MessageSummary::Asking { .. }) => return Some(SummaryPress::StillAsking),
            Some(MessageSummary::PremiumRequired) => return Some(SummaryPress::NeedsPremium),
            Some(MessageSummary::Shown(summary)) => MessageSummary::Hidden(summary.clone()),
            // A summary asked in another language than the chat shows now
            // is asked again (tdesktop `checkSummaryToTranslate`).
            Some(MessageSummary::Hidden(summary)) if summary.language.as_deref() != language => {
                return None;
            }
            Some(MessageSummary::Hidden(summary)) => MessageSummary::Shown(summary.clone()),
        };
        self.messages.summaries.set(key, flipped);
        Some(SummaryPress::Flipped)
    }

    /// Register the `summarizeMessage` request that asks for the summary.
    pub fn begin_summary(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        language: Option<&str>,
    ) -> RequestId {
        let request = self.request(
            RequestPurpose::Messages(MessagesPurpose::SummarizeMessage),
            Some(chat_id),
        );
        self.messages.summaries.set(
            ChatMessage::new(chat_id, message_id),
            MessageSummary::Asking {
                request,
                language: language.map(str::to_string),
            },
        );
        request
    }

    /// The answer to `request`: the summary shows in the bubble. An entry
    /// another request has replaced (or one that went) ignores it.
    pub fn finish_summary(&mut self, request: RequestId, text: String, entities: Vec<TextEntity>) {
        self.settle_summary(request, |language| {
            MessageSummary::Shown(SummaryText {
                text,
                entities,
                language,
            })
        });
    }

    /// AI tools were switched off: a summary on its way is not waited for,
    /// and the posts that showed one are drawn anew.
    pub fn forget_asked_summaries(&mut self) {
        let asked: Vec<ChatMessage> = self
            .messages
            .summaries
            .entries
            .iter()
            .filter(|(_, summary)| matches!(summary, MessageSummary::Asking { .. }))
            .map(|(message, _)| *message)
            .collect();
        for message in asked {
            self.messages.summaries.entries.remove(&message);
        }
        let revision = &mut self.messages.summaries.revision;
        *revision = revision.wrapping_add(1);
    }

    /// `request` failed: the button asks again, or opens Premium when the
    /// free summaries are used up.
    pub(crate) fn fail_summary(&mut self, request: RequestId, premium_required: bool) {
        self.settle_summary(request, |_| {
            if premium_required {
                MessageSummary::PremiumRequired
            } else {
                MessageSummary::Failed
            }
        });
    }

    fn settle_summary(
        &mut self,
        request: RequestId,
        settled: impl FnOnce(Option<String>) -> MessageSummary,
    ) {
        let summaries = &mut self.messages.summaries;
        let asked = summaries
            .entries
            .iter()
            .find_map(|(key, summary)| match summary {
                MessageSummary::Asking {
                    request: asked,
                    language,
                } if *asked == request => Some((*key, language.clone())),
                _ => None,
            });
        if let Some((key, language)) = asked {
            summaries.set(key, settled(language));
        }
    }

    /// A request whose answer can no longer come (a dropped continuation,
    /// a restarted client) fails, so its button asks again.
    pub fn fail_orphaned_summaries(&mut self) {
        let orphans: Vec<RequestId> = self
            .messages
            .summaries
            .entries
            .values()
            .filter_map(|summary| match summary {
                MessageSummary::Asking { request, .. } => Some(*request),
                _ => None,
            })
            .filter(|request| self.requests.get(*request).is_none())
            .collect();
        for request in orphans {
            self.fail_summary(request, false);
        }
    }

    /// The message's text changed: its summary goes with the old text
    /// (an answer still to come finds nothing).
    pub(crate) fn forget_message_summary(&mut self, chat_id: ChatId, message_id: MessageId) {
        let summaries = &mut self.messages.summaries;
        let key = ChatMessage::new(chat_id, message_id);
        if summaries.entries.remove(&key).is_some() {
            summaries.revision += 1;
        }
    }

    /// Shown summaries of `chat_id` asked in another language than `to`
    /// (the chat's translation changed): tdesktop asks them again.
    pub fn summaries_to_translate(&self, chat_id: ChatId, to: Option<&str>) -> Vec<MessageId> {
        self.messages
            .summaries
            .entries
            .iter()
            .filter(|(key, summary)| {
                key.chat == chat_id
                    && matches!(summary, MessageSummary::Shown(text) if text.language.as_deref() != to)
            })
            .map(|(key, _)| key.message)
            .collect()
    }
}
