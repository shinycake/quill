//! Reaction notifications: one per message an hour (Telegram Desktop
//! `kReactionNotificationEach`), naming what was reacted to. A notification
//! waits for what it names: the message, when it is not loaded, and a custom
//! emoji's plain character, which Telegram Desktop writes in its place.
use super::*;
use crate::clock::Instant;
use crate::notify::reacted::{ReactedTo, reacted_to, reaction_phrase};
use crate::telegram::envelope::{ReactionType, UnreadReaction, effective_content};
use std::collections::HashMap;
use std::time::Duration;

const ONCE_EACH: Duration = Duration::from_secs(60 * 60);

/// What a waiting reaction notification still needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeStage {
    /// The message is not loaded and was not asked for yet.
    NeedsMessage,
    /// `getMessage` is out.
    FetchingMessage(RequestId),
    /// What was reacted to is known; a custom emoji may still be on its way.
    NeedsEmoji(ReactedTo),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionNotice {
    pub chat_id: ChatId,
    pub message_id: MessageId,
    pub reaction: UnreadReaction,
    pub stage: NoticeStage,
}

#[derive(Debug, Clone, Default)]
pub struct ReactionNotices {
    pub waiting: Vec<ReactionNotice>,
    /// When each message was last notified about.
    told: HashMap<(i64, i64), Instant>,
}

impl ReactionNotices {
    pub(crate) fn clear_chat(&mut self, chat_id: ChatId) {
        self.waiting.retain(|notice| notice.chat_id != chat_id);
    }
}

impl Session {
    /// Who a reaction is from, and whether that is one of our contacts.
    fn reactor(&self, reaction: &UnreadReaction) -> (Option<String>, bool) {
        match reaction.sender {
            Some(MessageSender::User { user_id }) => match self.user(user_id) {
                Some(user) => (Some(user.display_name()), user.is_contact),
                None => (None, false),
            },
            Some(MessageSender::Chat { .. }) | None => (None, false),
        }
    }

    /// The notification of `reaction` as things stand now: `None` when the
    /// settings or what is on screen rule it out.
    fn reaction_notification(
        &self,
        chat_id: ChatId,
        message_id: MessageId,
        reaction: &UnreadReaction,
        phrase: &str,
    ) -> Option<notify::OsNotification> {
        // tdesktop drops reaction toasts that may not name anyone.
        if !self.settings.desktop_notifications || !self.settings.notify_view.shows_name() {
            return None;
        }
        let settings = self.settings.reaction_notification_settings.as_ref()?;
        let chat = self.chats.get(&chat_id.0)?;
        let (sender_name, sender_is_contact) = self.reactor(reaction);
        // In a private chat the title already names who reacted.
        let private = matches!(
            reaction.sender,
            Some(MessageSender::User { user_id }) if user_id == chat_id.0
        );
        notify::decide_reaction_notify(&notify::ReactionNotifyInput {
            chat_id,
            message_id,
            chat_title: &chat.title,
            source: settings.message_reaction_source,
            sender_name: sender_name.as_deref().filter(|_| !private),
            sender_is_contact,
            phrase,
            show_preview: settings.show_preview,
            chat_muted: self.effective_muted(chat),
            app_active: self.app_active,
            // view-in-place: as for messages.
            open_chat: self.open_chat_id(),
            shown_in_active_window: self.active_window_chats.contains(&chat_id),
        })
    }

    /// A new unread reaction on one of our messages at `now`.
    pub(crate) fn queue_reaction_notification(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        reaction: &UnreadReaction,
        now: Instant,
    ) {
        if self
            .reaction_notification(chat_id, message_id, reaction, "")
            .is_none()
        {
            return;
        }
        let told = &mut self.settings.reaction_notices.told;
        told.retain(|_, at| now.saturating_duration_since(*at) < ONCE_EACH);
        if told.insert((chat_id.0, message_id.0), now).is_some() {
            // Keep the first time: the hour runs from the notification.
            return;
        }
        self.settings.reaction_notices.waiting.push(ReactionNotice {
            chat_id,
            message_id,
            reaction: reaction.clone(),
            stage: NoticeStage::NeedsMessage,
        });
        self.settle_reaction_notices();
    }

    /// The text of the loaded message a notice is about.
    fn loaded_reacted_to(&self, chat_id: ChatId, message_id: MessageId) -> Option<ReactedTo> {
        let message = self.loaded_message(chat_id, message_id)?;
        Some(reacted_to(effective_content(
            &message.content,
            message.ephemeral.as_ref(),
        )))
    }

    /// The character to write for `reaction`; `None` while a custom emoji
    /// is still being looked up, `Some("")` when TDLib does not know it.
    fn reaction_character(&self, reaction: &ReactionType) -> Option<String> {
        match reaction {
            ReactionType::CustomEmoji { custom_emoji_id } => {
                let emoji = &self.stickers.emoji;
                if let Some(sticker) = emoji.custom_emoji_stickers.lookup(*custom_emoji_id) {
                    return Some(sticker.emoji.clone());
                }
                let waiting = !emoji.custom_lookups.attempted(*custom_emoji_id)
                    || emoji.custom_emoji_lookup_in_flight();
                (!waiting).then(String::new)
            }
            ReactionType::Paid => Some("\u{2b50}".to_owned()),
            other => Some(other.emoji_text().unwrap_or_default().to_owned()),
        }
    }

    /// Queue every waiting notice that has all it names.
    pub(crate) fn settle_reaction_notices(&mut self) {
        for mut notice in std::mem::take(&mut self.settings.reaction_notices.waiting) {
            if notice.stage == NoticeStage::NeedsMessage
                && let Some(what) = self.loaded_reacted_to(notice.chat_id, notice.message_id)
            {
                notice.stage = NoticeStage::NeedsEmoji(what);
            }
            let NoticeStage::NeedsEmoji(what) = &notice.stage else {
                self.settings.reaction_notices.waiting.push(notice);
                continue;
            };
            let Some(emoji) = self.reaction_character(&notice.reaction.reaction_type) else {
                self.settings.reaction_notices.waiting.push(notice);
                continue;
            };
            let what = if self.settings.notify_view.shows_text() {
                what.clone()
            } else {
                ReactedTo::Message
            };
            let phrase = if emoji.is_empty() {
                String::new()
            } else {
                reaction_phrase(&emoji, &what)
            };
            if let Some(notification) = self.reaction_notification(
                notice.chat_id,
                notice.message_id,
                &notice.reaction,
                &phrase,
            ) {
                // The reaction sound follows `reactionNotificationSettings`:
                // 0 = silent, anything else the default tone.
                let sound = (self.settings.inapp_sounds_enabled
                    && !self.app_active
                    && self
                        .settings
                        .reaction_notification_settings
                        .as_ref()
                        .is_some_and(|settings| settings.sound_id != 0))
                .then_some(notify::NotificationSoundKind::Default);
                self.queue_notification_with_sound(notification, sound, None);
            }
        }
    }

    /// The `getMessage` a notice waited for answered, or failed (`None`:
    /// the notification says "your message").
    pub(crate) fn accept_reacted_message(
        &mut self,
        request: RequestId,
        message: Option<&ParsedMessage>,
    ) {
        let what = message.map_or(ReactedTo::Message, |message| {
            reacted_to(effective_content(
                &message.content,
                message.ephemeral.as_ref(),
            ))
        });
        for notice in &mut self.settings.reaction_notices.waiting {
            if notice.stage == NoticeStage::FetchingMessage(request) {
                notice.stage = NoticeStage::NeedsEmoji(what.clone());
            }
        }
        self.settle_reaction_notices();
    }
}
