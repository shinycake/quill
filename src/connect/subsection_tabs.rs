//! Connect driver: subsection tabs (bots with topics, forums with tabs) —
//! the tab layout toggle and the tab context menu's topic actions.
use super::*;
use crate::ids::{ChatId, MessageId, RequestId};
use crate::state::ThreadsPurpose;
use crate::state::{RequestPurpose, RequestRollback, TopicChange};
use crate::subsection_tabs::SubsectionTabsMode;
use crate::telegram::envelope::{
    ChatListPayload, ChatsPayload, GroupsPayload, MessagesPayload, ThreadsPayload, UsersPayload,
};
use crate::telegram::envelope::{ChatNotificationSettings, EnvelopePayload, MUTE_FOREVER};
use crate::telegram::requests::{
    get_forum_topic, set_forum_topic_notification_settings, view_messages,
};

impl<S: JsonSender> ConnectDriver<S> {
    /// The tabs' toggle button: Top → Bottom → Left → Top, saved per chat
    /// with the account's media prefs (`subsectionTabsMode(peerId)` +
    /// `saveSettingsDelayed` in Telegram Desktop).
    pub fn cycle_subsection_tabs_mode(&mut self, chat_id: ChatId) -> SubsectionTabsMode {
        let mode = self.session.cycle_subsection_tabs_mode(chat_id);
        self.save_media_prefs();
        mode
    }

    /// A bot that just turned out to have topics (`updateUser`) or a new
    /// chat (`updateNewChat`): the chat to check after `apply`.
    pub(crate) fn possible_topic_chat(payload: &EnvelopePayload) -> Option<ChatId> {
        match payload {
            EnvelopePayload::Users(UsersPayload::UpdateUser { user_id, user })
                if user.has_topics =>
            {
                Some(ChatId(user_id.0))
            }
            EnvelopePayload::Chats(ChatsPayload::UpdateNewChat { chat_id, .. }) => Some(*chat_id),
            // A chat entering a list (tdesktop preloads the topics of every
            // forum in a chat list).
            EnvelopePayload::ChatList(ChatListPayload::UpdateChatPosition(position)) => {
                Some(position.chat_id)
            }
            // TDLib may send these instead of `updateChatPosition` (schema
            // `updateChatPosition`).
            EnvelopePayload::ChatList(ChatListPayload::UpdateChatLastMessage {
                chat_id, ..
            })
            | EnvelopePayload::Messages(MessagesPayload::UpdateChatDraftMessage {
                chat_id, ..
            }) => Some(*chat_id),
            _ => None,
        }
    }

    /// A supergroup that just turned out to be a forum (`updateSupergroup`,
    /// `getSupergroup`):
    /// the chats backed by it are checked after `apply`.
    pub(crate) fn possible_forum_supergroup(payload: &EnvelopePayload) -> Option<i64> {
        match payload {
            EnvelopePayload::Groups(GroupsPayload::UpdateSupergroup {
                supergroup_id,
                is_forum: true,
                ..
            })
            // The `getSupergroup` answer for a chat whose flag was unknown.
            | EnvelopePayload::Groups(GroupsPayload::Supergroup {
                supergroup_id,
                is_forum: true,
                ..
            }) => Some(*supergroup_id),
            EnvelopePayload::Groups(GroupsPayload::UpdateSupergroup {
                supergroup_id,
                direct_messages: Some(crate::suggested_posts::DirectMessagesRole::Admin),
                ..
            }) => Some(*supergroup_id),
            _ => None,
        }
    }

    /// Load the topic list of a forum (or a bot with topics) as soon as it
    /// is known, so its chat row can list the titles before the chat is
    /// opened (tdesktop `Forum::preloadTopics`). The private chat id of a
    /// bot equals the bot's user id. Off-screen preloads are bounded by
    /// [`MAX_IN_FLIGHT_FORUM_PRELOADS`], and a background account's by
    /// [`MAX_IN_FLIGHT_BACKGROUND_FORUM_PRELOADS`]: its badge counts them.
    pub(crate) fn maybe_preload_topics(&mut self, chat: Option<ChatId>, supergroup: Option<i64>) {
        // A supergroup's chat id is derived from its id (the bot API id).
        let from_supergroup = supergroup.map(ChatId::from_supergroup);
        let mut enqueued = false;
        for chat_id in chat.into_iter().chain(from_supergroup) {
            if !self.is_background() {
                self.maybe_preload_direct_topics(chat_id);
            }
            if self.wants_forum_preload(chat_id) {
                self.queued_forum_preloads.entry(chat_id).or_insert(0);
                enqueued = true;
            }
        }
        if enqueued {
            self.drain_forum_preloads();
        }
    }

    /// Every forum already known, once the account is ready: updates that
    /// came before are queued and drained in priority order (shown forums,
    /// then main-list forums, then folders, then archived forums).
    pub(crate) fn preload_known_forums(&mut self) {
        let ids: Vec<ChatId> = self.session.chats.keys().map(|id| ChatId(*id)).collect();
        for chat_id in ids {
            if !self.is_background() {
                self.maybe_preload_direct_topics(chat_id);
            }
            if self.wants_forum_preload(chat_id) {
                self.queued_forum_preloads.entry(chat_id).or_insert(0);
            }
        }
        self.drain_forum_preloads();
    }

    /// Forums whose ask the sweep dropped join the queue again, behind
    /// every forum already waiting.
    pub(crate) fn requeue_lost_forum_preloads(&mut self) {
        let lost = self.session.threads.forum_topics.take_lost();
        let turn = self
            .queued_forum_preloads
            .values()
            .max()
            .map_or(1, |turn| turn.saturating_add(1));
        for chat_id in lost.into_iter().map(ChatId) {
            if self.wants_forum_preload(chat_id) {
                self.queued_forum_preloads.insert(chat_id, turn);
            }
        }
    }

    fn wants_forum_preload(&self, chat_id: ChatId) -> bool {
        if !self.chats_path_active() || self.session.threads.forum_row_asked(chat_id.0) {
            return false;
        }
        let shown = self.session.chat_is_shown(chat_id);
        self.session.chats.get(&chat_id.0).is_some_and(|chat| {
            (chat.is_forum_chat() || self.session.bot_topics(chat_id).is_some())
                && (shown
                    || chat.in_main_list()
                    || chat.in_archive()
                    || !chat.folder_positions.is_empty())
        })
    }

    /// Launch queued forum preloads up to the driver mode's in-flight cap,
    /// prioritizing shown chats and main-list forums ahead of archived forums.
    /// Shown forums always fetch immediately without waiting behind off-screen
    /// preloads.
    pub(crate) fn drain_forum_preloads(&mut self) {
        self.active_forum_preloads.retain(|chat_id| {
            self.session
                .requests
                .has_purpose_for_chat(RequestPurpose::GetForumTopics, *chat_id)
        });
        if !self.chats_path_active() || self.queued_forum_preloads.is_empty() {
            return;
        }
        let cap = if self.is_background() {
            MAX_IN_FLIGHT_BACKGROUND_FORUM_PRELOADS
        } else {
            MAX_IN_FLIGHT_FORUM_PRELOADS
        };
        if self.active_forum_preloads.len() >= cap {
            // At capacity for off-screen preloads: only shown forums bypass
            // the cap, so avoid building `main_rank` or sorting off-screen
            // candidates until a slot opens.
            let mut shown_candidates = Vec::new();
            for &chat_id in self.queued_forum_preloads.keys() {
                if self.session.chat_is_shown(chat_id) {
                    shown_candidates.push(chat_id);
                }
            }
            for chat_id in shown_candidates {
                self.queued_forum_preloads.remove(&chat_id);
                if self.wants_forum_preload(chat_id) {
                    self.launch_forum_preload(chat_id);
                }
            }
            return;
        }
        let mut candidates: Vec<ChatId> = Vec::with_capacity(self.queued_forum_preloads.len());
        let mut drop_ids: Vec<ChatId> = Vec::new();
        for &chat_id in self.queued_forum_preloads.keys() {
            if self.wants_forum_preload(chat_id) {
                candidates.push(chat_id);
            } else {
                drop_ids.push(chat_id);
            }
        }
        for chat_id in drop_ids {
            self.queued_forum_preloads.remove(&chat_id);
        }
        if candidates.is_empty() {
            return;
        }
        use std::cmp::Reverse;
        let main_rank: std::collections::HashMap<ChatId, usize> = self
            .session
            .main_order
            .iter()
            .enumerate()
            .map(|(pos, chat_id)| (*chat_id, pos))
            .collect();
        candidates.sort_by_key(|chat_id| {
            let shown = self.session.chat_is_shown(*chat_id);
            let turn = self.queued_forum_preloads.get(chat_id).copied();
            let Some(chat) = self.session.chats.get(&chat_id.0) else {
                return (!shown, turn, 4u8, usize::MAX, Reverse(0i64), chat_id.0);
            };
            let tier = if shown {
                0
            } else if chat.in_main_list() {
                1
            } else if !chat.folder_positions.is_empty() {
                2
            } else {
                3
            };
            let pos = main_rank.get(chat_id).copied().unwrap_or(usize::MAX);
            let order = if chat.in_main_list() {
                chat.order()
            } else {
                chat.archive_order()
            };
            (!shown, turn, tier, pos, Reverse(order), chat_id.0)
        });
        for chat_id in candidates {
            let shown = self.session.chat_is_shown(chat_id);
            if !shown && self.active_forum_preloads.len() >= cap {
                break;
            }
            self.queued_forum_preloads.remove(&chat_id);
            self.launch_forum_preload(chat_id);
        }
    }

    fn launch_forum_preload(&mut self, chat_id: ChatId) {
        let _ = self.maybe_fetch_forum_topics(chat_id);
        if self
            .session
            .requests
            .has_purpose_for_chat(RequestPurpose::GetForumTopics, chat_id)
        {
            self.active_forum_preloads.insert(chat_id);
        }
    }

    /// The topics an update leaves stale, checked before `apply` (deleted
    /// messages are still held then): a new or deleted message in one, a
    /// read position past the held one (`updateForumTopic`), or a topic the
    /// loaded list does not hold yet. Every other field the topic updates
    /// carry is applied as it is, and neither carries an unread count. TDLib sends both topic updates from inside every
    /// `getForumTopic`, so an update that changes nothing must not ask.
    pub(crate) fn possible_topic_refresh(
        &self,
        payload: &EnvelopePayload,
    ) -> Vec<(ChatId, i32, TopicChange)> {
        if let EnvelopePayload::Messages(MessagesPayload::UpdateDeleteMessages {
            chat_id,
            message_ids,
            is_permanent,
            from_cache,
        }) = payload
        {
            // TDLib only dropping its copy deletes nothing.
            if *from_cache && !*is_permanent {
                return Vec::new();
            }
            return self.topics_losing(*chat_id, message_ids);
        }
        let held = |chat_id: i64, forum_topic_id: i32| {
            self.session
                .threads
                .forum_topics
                .topic(chat_id, forum_topic_id)
        };
        let one = match payload {
            EnvelopePayload::Threads(ThreadsPayload::UpdateForumTopic(update)) => {
                let read = update.last_read_inbox_message_id;
                held(update.chat_id, update.forum_topic_id)
                    .is_none_or(|topic| read > topic.last_read_inbox_message_id)
                    .then_some((
                        ChatId(update.chat_id),
                        update.forum_topic_id,
                        TopicChange::ReadUpTo(read),
                    ))
            }
            EnvelopePayload::Threads(ThreadsPayload::UpdateForumTopicInfo(info)) => {
                held(info.chat_id, info.forum_topic_id)
                    .is_none()
                    .then_some((
                        ChatId(info.chat_id),
                        info.forum_topic_id,
                        TopicChange::Unlisted,
                    ))
            }
            EnvelopePayload::Messages(MessagesPayload::UpdateNewMessage(message)) => message
                .topic_id()
                .map(|topic| (message.chat_id, topic, TopicChange::Message)),
            _ => None,
        };
        one.into_iter().collect()
    }

    /// The listed topics whose unread count or last message a deletion
    /// changes. TDLib sends no `updateForumTopic` for one
    /// (`MessagesManager::on_message_deleted`), and the deletion names no
    /// topic: a message held here names its own. One held nowhere counts for
    /// a topic it was the last message of, and for an open topic whose
    /// unread range covers it; closed topics are not guessed at.
    fn topics_losing(
        &self,
        chat_id: ChatId,
        message_ids: &[MessageId],
    ) -> Vec<(ChatId, i32, TopicChange)> {
        let threads = &self.session.threads;
        let Some(topics) = threads.forum_topics.get(&chat_id.0) else {
            return Vec::new();
        };
        let topic_of = |id: i64| {
            threads
                .topic_histories
                .iter()
                .find(|((chat, _), history)| {
                    *chat == chat_id.0 && history.messages.contains_key(&id)
                })
                .map(|((_, topic), _)| *topic)
                .or_else(|| {
                    let history = self.session.histories.get(&chat_id.0)?;
                    history.messages.get(&id)?.extras.forum_topic_id()
                })
        };
        let known: Vec<(i64, Option<i32>)> = message_ids
            .iter()
            .map(|id| (id.0, topic_of(id.0)))
            .collect();
        topics
            .iter()
            .filter(|topic| {
                let id_of_topic = topic.forum_topic_id;
                let open = self.session.views_shown().any(|view| {
                    view.open_chat == Some(chat_id) && view.open_topic == Some(id_of_topic)
                });
                known.iter().any(|(id, holder)| {
                    let unread = *id > topic.last_read_inbox_message_id;
                    let last = *id == topic.last_message_id;
                    match holder {
                        Some(holder) => *holder == id_of_topic && (unread || last),
                        None => {
                            last || (open
                                && unread
                                && topic.unread_count > 0
                                && *id <= topic.last_message_id)
                        }
                    }
                })
            })
            .map(|topic| (chat_id, topic.forum_topic_id, TopicChange::Message))
            .collect()
    }

    /// A topic open in a view but not in its forum's loaded list (which
    /// holds the pages reached) is asked for, so its row and corner counts show.
    pub(crate) fn ask_unlisted_open_topics(&mut self) {
        let unlisted: Vec<(ChatId, i32)> = self
            .session
            .views_shown()
            .filter_map(|view| Some((view.open_chat?, view.open_topic?)))
            .filter(|(chat_id, topic)| {
                self.session
                    .threads
                    .forum_topics
                    .get(&chat_id.0)
                    .is_some_and(|list| list.iter().all(|t| t.forum_topic_id != *topic))
            })
            .collect();
        for (chat_id, topic) in unlisted {
            self.maybe_refresh_forum_topic(Some((chat_id, topic, TopicChange::Unlisted)));
        }
    }

    /// Ask again for the topics that changed while their ask was out, once
    /// its answer is in.
    pub(crate) fn ask_owed_topics(&mut self) {
        for (chat_id, forum_topic_id) in self.session.threads.forum_topics.owed() {
            let purpose = RequestPurpose::Threads(ThreadsPurpose::GetForumTopic { forum_topic_id });
            if self
                .session
                .requests
                .has_purpose_for_chat(purpose, ChatId(chat_id))
            {
                continue;
            }
            self.session
                .threads
                .forum_topics
                .settle_owed(chat_id, forum_topic_id);
            self.maybe_refresh_forum_topic(Some((
                ChatId(chat_id),
                forum_topic_id,
                TopicChange::Unlisted,
            )));
        }
    }

    /// Each of `targets`, as [`Self::maybe_refresh_forum_topic`].
    pub(crate) fn maybe_refresh_forum_topics(&mut self, targets: Vec<(ChatId, i32, TopicChange)>) {
        for target in targets {
            self.maybe_refresh_forum_topic(Some(target));
        }
    }

    /// `getForumTopic` for one topic of a loaded topic list, so its unread
    /// count and read position come from TDLib (deduped while in flight).
    /// Runs in the background too: that account's badge counts its topics.
    pub(crate) fn maybe_refresh_forum_topic(&mut self, target: Option<(ChatId, i32, TopicChange)>) {
        let Some((chat_id, forum_topic_id, change)) = target else {
            return;
        };
        if !self.chats_path_active() {
            return;
        }
        if !self.session.threads.forum_topics.contains_key(&chat_id.0) {
            return;
        }
        let purpose = RequestPurpose::Threads(ThreadsPurpose::GetForumTopic { forum_topic_id });
        if self.session.requests.has_purpose_for_chat(purpose, chat_id) {
            self.session
                .threads
                .forum_topics
                .owe_refresh(chat_id.0, forum_topic_id, change);
            return;
        }
        let extra = self.session.request(purpose, Some(chat_id));
        if self
            .sender
            .send_json(&get_forum_topic(extra, chat_id, forum_topic_id))
            .is_err()
        {
            self.session.requests.take(extra);
        }
    }

    /// Tab menu "Mark as read": `viewMessages` on the topic's last message
    /// with `messageSourceForumTopicHistory` and `force_read`.
    pub fn mark_forum_topic_read(
        &mut self,
        chat_id: ChatId,
        forum_topic_id: i32,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        if !self.chats_path_active() || !self.session.chat_has_topics(chat_id) {
            return Err(ConnectSendError::InvalidRequest);
        }
        let Some(last) = self
            .session
            .threads
            .forum_topics
            .get(&chat_id.0)
            .and_then(|topics| topics.iter().find(|t| t.forum_topic_id == forum_topic_id))
            .map(|topic| topic.last_message_id)
            .filter(|id| *id != 0)
        else {
            return Ok(None);
        };
        let purpose = RequestPurpose::Threads(ThreadsPurpose::ReadForumTopic { forum_topic_id });
        if self.session.requests.has_purpose_for_chat(purpose, chat_id) {
            return Ok(None);
        }
        let extra = self.session.request(purpose, Some(chat_id));
        if let Err(err) = self.sender.send_json(&view_messages(
            extra,
            chat_id,
            &[MessageId(last)],
            "messageSourceForumTopicHistory",
            true,
        )) {
            self.session.requests.take(extra);
            return Err(err);
        }
        self.session
            .mark_forum_topic_read_locally(chat_id, forum_topic_id);
        Ok(Some(extra))
    }

    /// Tab menu Mute / Unmute: `setForumTopicNotificationSettings` with the
    /// topic's current settings and only `mute_for` changed.
    pub fn set_forum_topic_muted(
        &mut self,
        chat_id: ChatId,
        forum_topic_id: i32,
        muted: bool,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        self.set_forum_topic_mute_for(
            chat_id,
            forum_topic_id,
            if muted { MUTE_FOREVER } else { 0 },
        )
    }

    /// Set a forum topic's mute duration (`setForumTopicNotificationSettings`),
    /// preserving sound and preview settings.
    pub fn set_forum_topic_mute_for(
        &mut self,
        chat_id: ChatId,
        forum_topic_id: i32,
        mute_for: i32,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        self.update_forum_topic_notifications(chat_id, forum_topic_id, |settings| {
            *settings = settings.clone().with_mute_for(mute_for);
        })
    }

    /// Set a forum topic's notification sound (`setForumTopicNotificationSettings`).
    pub fn set_forum_topic_sound(
        &mut self,
        chat_id: ChatId,
        forum_topic_id: i32,
        use_default_sound: bool,
        sound_id: i64,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        self.update_forum_topic_notifications(chat_id, forum_topic_id, |settings| {
            settings.use_default_sound = use_default_sound;
            settings.sound_id = sound_id;
        })
    }

    /// Set a forum topic's message-preview exception (`setForumTopicNotificationSettings`).
    pub fn set_forum_topic_show_preview(
        &mut self,
        chat_id: ChatId,
        forum_topic_id: i32,
        show_preview: bool,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        self.update_forum_topic_notifications(chat_id, forum_topic_id, |settings| {
            settings.use_default_show_preview = false;
            settings.show_preview = show_preview;
        })
    }

    /// Reset a forum topic's notification settings to the chat defaults
    /// (`setForumTopicNotificationSettings` with every `use_default_*` flag).
    pub fn reset_forum_topic_notification_settings(
        &mut self,
        chat_id: ChatId,
        forum_topic_id: i32,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        self.update_forum_topic_notifications(chat_id, forum_topic_id, |settings| {
            *settings = ChatNotificationSettings::default();
        })
    }

    fn update_forum_topic_notifications(
        &mut self,
        chat_id: ChatId,
        forum_topic_id: i32,
        mutate: impl FnOnce(&mut ChatNotificationSettings),
    ) -> Result<Option<RequestId>, ConnectSendError> {
        if !self.chats_path_active() || !self.session.chat_has_topics(chat_id) {
            return Err(ConnectSendError::InvalidRequest);
        }
        let Some((settings, previous)) =
            self.session
                .threads
                .forum_topics
                .update_topic(chat_id.0, forum_topic_id, |topic| {
                    let previous = topic.notification_settings.clone();
                    mutate(&mut topic.notification_settings);
                    (topic.notification_settings.clone(), previous)
                })
        else {
            return Ok(None);
        };
        let purpose = RequestPurpose::Threads(ThreadsPurpose::SetForumTopicNotificationSettings {
            forum_topic_id,
        });
        let extra = self.session.request(purpose, Some(chat_id));
        if let Err(err) = self
            .sender
            .send_json(&set_forum_topic_notification_settings(
                extra,
                chat_id,
                forum_topic_id,
                &settings,
            ))
        {
            self.session.requests.take(extra);
            self.session
                .threads
                .forum_topics
                .update_topic(chat_id.0, forum_topic_id, |topic| {
                    topic.notification_settings = previous;
                });
            return Err(err);
        }
        // A refusal restores the topic's settings (`restore_optimistic`).
        if let Some(pending) = self.session.requests.pending_mut(extra) {
            pending.rollback = Some(RequestRollback::ForumTopicMute {
                chat_id: chat_id.0,
                forum_topic_id,
                previous,
                shown: settings,
            });
        }
        Ok(Some(extra))
    }
}
