//! Applies TDLib updates and answers for users, contacts, profiles and secret chats.
use crate::state::*;
use crate::telegram::envelope::UsersPayload;

impl Session {
    /// Applies one users payload; called by
    /// [`Session::apply_payload`].
    pub(crate) fn apply_users_payload(
        &mut self,
        payload: UsersPayload,
        pending: Option<&PendingRequest>,
        extra: Option<RequestId>,
        seq: u64,
    ) {
        match payload {
            UsersPayload::UpdateUser { user_id, mut user } => {
                // Phase 6: keep the full user object for the contacts list
                // and info panels.
                if let Some(file) = user.photo_small.take() {
                    self.remember_files(std::slice::from_ref(&file));
                }
                let is_bot = user.is_bot;
                if self.users.get(&user_id.0).map(|known| known.photo_id) != Some(user.photo_id) {
                    self.forget_user_photos(user_id.0);
                }
                self.users.insert(user_id.0, user);
                self.name_deleted_account(user_id.0);
                if is_bot {
                    self.bots.bot_user_ids.insert(user_id.0);
                } else {
                    // No longer a bot: drop any cached bot info so the panel
                    // cannot show stale description/commands (Phase 3.1).
                    self.bots.bot_user_ids.remove(&user_id.0);
                    self.bots.bot_info.remove(&user_id.0);
                }
            }
            UsersPayload::UpdateUserStatus {
                user_id,
                status,
                hidden_by_me,
            } => {
                // Phase 6: live online / last-seen for the contacts list.
                if let Some(user) = self.users.get_mut(&user_id.0) {
                    user.status = status;
                    user.status_hidden_by_me = hidden_by_me;
                }
            }
            UsersPayload::Users { user_ids } => {
                // Phase 6: `getContacts` answer — only answers to our own
                // fetch are accepted (matched by `@extra`); the user
                // objects themselves arrive via `updateUser`.
                if self.apply_earn_recipient_bots(&user_ids, pending) {
                    // Affiliate recipients: `getOwnedBots`.
                } else if self.apply_community_owned_bots(&user_ids, pending) {
                    // "Add a Chat to Community": `getOwnedBots`.
                } else if self.apply_web_app_users(&user_ids, pending) {
                    // Apps tab: `getGrossingWebAppBots`.
                } else if pending.map(|p| p.purpose) == Some(RequestPurpose::GetContacts) {
                    // Only the fetch that waits for it takes the list: an
                    // older one, answered after a change dropped the list,
                    // would bring back what the change removed.
                    self.users_state
                        .contacts
                        .answered(pending.map(|p| p.id), user_ids);
                } else if pending.map(|p| p.purpose) == Some(RequestPurpose::GetCloseFriends) {
                    // B14: `getCloseFriends` answer.
                    self.stories
                        .close_friends
                        .answered(pending.map(|p| p.id), user_ids);
                } else if pending.map(|p| p.purpose) == Some(RequestPurpose::GetRecentInlineBots) {
                    self.bots
                        .reply_keyboards
                        .recent_inline_bots
                        .answered(pending.map(|p| p.id), user_ids);
                } else if pending.map(|p| p.purpose) == Some(RequestPurpose::GetBotSimilarBots)
                    && let Some(pending) = pending
                    && let Some(bot_user_id) = pending.user_id()
                {
                    // Slice B2: `getBotSimilarBots` answer — the user
                    // objects arrive via `updateUser`; ids alone drive the
                    // list (Telegram X `SharedChatsController` similarly
                    // resolves users from its cache).
                    if let Some(fetch) = self.bots.similar_bots.get_mut(&bot_user_id) {
                        fetch.answered(Some(pending.id), user_ids);
                    }
                }
            }
            // Phase B1: secret chat lifecycle (schema 1.8.67, lines
            // 10741 / 2816). `updateSecretChat` may arrive before any
            // `updateNewChat`; `secretChat` is the `getSecretChat` answer.
            // Both funnel into `accept_secret_chat`.
            UsersPayload::UpdateSecretChat { secret_chat } => {
                self.accept_secret_chat(&secret_chat);
            }
            UsersPayload::SecretChat { secret_chat } => {
                self.accept_secret_chat(&secret_chat);
            }
            UsersPayload::Me { user_id, user } => {
                if matches!(
                    pending.map(|p| p.purpose),
                    Some(
                        RequestPurpose::Payments(PaymentsPurpose::Grams(
                            crate::premium_hub::ton::GramsPurpose::PeerUser,
                        )) | RequestPurpose::Bots(BotsPurpose::GroupBotUser)
                    )
                ) {
                    // Settings → My Grams asked for a user its history
                    // names; store it unless an update already did.
                    if let Some(pending) = pending
                        && pending.purpose == RequestPurpose::Bots(BotsPurpose::GroupBotUser)
                        && let Some(bot) = pending.user_id()
                        && self
                            .bots
                            .bot_users
                            .get(&bot)
                            .is_some_and(|fetch| fetch.waits_for(pending.id))
                    {
                        self.bots.bot_users.remove(&bot);
                    }
                    if let Some(user) = user
                        && !self.users.contains_key(&user_id)
                    {
                        let update = UsersPayload::UpdateUser {
                            user_id: crate::ids::UserId(user_id),
                            user: *user,
                        };
                        self.apply_users_payload(update, None, extra, seq);
                    }
                } else if let Some(RequestPurpose::Messages(MessagesPurpose::GetMessageAuthor {
                    chat_id,
                    message_id,
                })) = pending.map(|p| p.purpose)
                {
                    // The post's real author: keep the user, then tell the
                    // open menu's "Sent by" row.
                    if let Some(user) = user
                        && !self.users.contains_key(&user_id)
                    {
                        let update = UsersPayload::UpdateUser {
                            user_id: crate::ids::UserId(user_id),
                            user: *user,
                        };
                        self.apply_users_payload(update, None, extra, seq);
                    }
                    if let Some(request) = pending.map(|p| p.id) {
                        self.accept_message_author(request, chat_id, message_id, user_id);
                    }
                } else if pending.map(|p| p.purpose) == Some(RequestPurpose::GetMe) {
                    self.my_user_id = Some(user_id);
                    self.users_state.my_id_probe.answered(extra, ());
                } else if matches!(
                    pending.map(|p| p.purpose),
                    Some(RequestPurpose::Bots(BotsPurpose::CreateBot))
                ) {
                    self.apply_created_bot(user_id, pending);
                } else if pending.map(|p| p.purpose) == Some(RequestPurpose::GetSupportUser) {
                    // The driver opens the support chat from the answer
                    // itself (`ConnectDriver::ingest`).
                    self.settings.support_user.answered(extra, ());
                } else if pending.map(|p| p.purpose)
                    == Some(RequestPurpose::GetChatOwnerAfterLeaving)
                    && let Some(chat_id) = pending.and_then(|p| p.chat_id)
                {
                    self.accept_owner_after_leaving(chat_id.0, pending.map(|p| p.id), user_id);
                } else if let Some(request) = pending
                    .filter(|p| p.purpose == RequestPurpose::Chats(ChatsPurpose::DeepLinkResolve))
                    .map(|p| p.id)
                    && let Some(DeepLinkState::ResolvingChat {
                        action,
                        request: slot,
                    }) = self.chats_state.deep_link_stage().cloned()
                    && slot == request
                    && let Some((draft, unpaid_token)) = match action {
                        DeepLinkAction::UserPhone {
                            draft,
                            unpaid_token,
                            ..
                        } => Some((draft, unpaid_token)),
                        DeepLinkAction::UserToken { unpaid_token, .. } => {
                            Some((String::new(), unpaid_token))
                        }
                        _ => None,
                    }
                {
                    // `searchUserByPhoneNumber` / `searchUserByToken`
                    // answer: open the private chat.
                    self.chats_state.enter_deep_link_stage(DeepLinkState::Info {
                        text: String::new(),
                        need_update: false,
                        action: Some(DeepLinkAction::OpenUserDraft {
                            user_id,
                            draft,
                            unpaid_token,
                        }),
                        request,
                    });
                }
            }
            UsersPayload::UserFullInfo {
                extras,
                bot_info,
                bio,
                photo,
                photo_id,
                blocked,
                share_theme,
                ratings,
                voice_notes_restricted,
            } => {
                if let Some(request) = pending.map(|p| p.id) {
                    self.userpic_full_info_answered(request);
                }
                // The answer names no user: the request does (as in
                // `apply_user_full_info`).
                let user_id = pending
                    .filter(|p| p.purpose == RequestPurpose::GetUserFullInfo)
                    .and_then(|p| {
                        p.user_id().or_else(|| {
                            p.chat_id
                                .and_then(|chat_id| self.private_chat_user_id(chat_id))
                        })
                    });
                if let Some(user_id) = user_id {
                    self.keep_share_theme(
                        crate::peer_qr::theme::ThemeOwner::User(user_id),
                        share_theme,
                    );
                }
                self.apply_user_full_info(
                    bot_info, bio, photo, photo_id, blocked, extras, pending, extra, seq,
                );
                if let Some(info) =
                    user_id.and_then(|id| self.users_state.user_full_infos.get_mut(&id))
                {
                    info.ratings = ratings;
                    info.voice_notes_restricted = voice_notes_restricted;
                }
            }
            UsersPayload::UpdateUserFullInfo {
                user_id,
                extras,
                bot_info,
                bio,
                photo,
                photo_id,
                blocked,
                share_theme,
                ratings,
                voice_notes_restricted,
            } => {
                self.keep_share_theme(
                    crate::peer_qr::theme::ThemeOwner::User(user_id.0),
                    share_theme,
                );
                let bot_info = self.received_bot_info(bot_info);
                self.bots.bot_info.insert(user_id.0, bot_info);
                self.cache_profile_photo_files(&extras);
                let photo_file_id = photo.map(|file| {
                    let id = file.id.0;
                    self.upsert_file(file, false);
                    id
                });
                if self
                    .users_state
                    .user_full_infos
                    .get(&user_id.0)
                    .is_some_and(|known| known.photo_id != photo_id)
                {
                    self.forget_user_photos(user_id.0);
                }
                let protected = self
                    .users_state
                    .user_full_infos
                    .needs_eviction_for(&user_id.0)
                    .then(|| self.protected_users());
                self.users_state.user_full_infos.insert_protecting_with(
                    user_id.0,
                    UserFullInfoData {
                        bio,
                        photo_file_id,
                        photo_id,
                        blocked,
                        extras,
                        ratings,
                        voice_notes_restricted,
                    },
                    || move |id: &i64| protected.as_ref().is_some_and(|set| set.contains(id)),
                );
            }
            // A5: `checkChatUsername` answer — the driver stashes the
            // verdict in `Session::username_check` before `apply` takes
            // the pending request; nothing to reduce here.
            UsersPayload::CheckChatUsernameResult(result) => {
                // `checkBotUsername` answers with the same type.
                self.apply_bot_username_check(result, pending);
                self.apply_group_username_check(result, pending);
            }
            // Slice A6: `importedContacts` (schema 1.8.67, line 14517) —
            // the `importContacts` answer. Same invalidate + notice as
            // the `ok` of the other contact mutations; the user ids are
            // not merged into the cache (the tab refetches the
            // authoritative list).
            UsersPayload::ImportedContacts { user_ids } => {
                if pending.map(|p| p.purpose) == Some(RequestPurpose::AddContactByPhone) {
                    // tdesktop `AddContactBox::save`: a user id means the
                    // phone is on Telegram (open the chat), 0 means not.
                    self.users_state.contacts.outdate();
                    // A box closed before its answer opens nothing.
                    let Some(id) = pending.map(|p| p.id) else {
                        return;
                    };
                    if self.users_state.new_contact.sending() != Some(id) {
                        return;
                    }
                    let user_id = user_ids.first().copied().unwrap_or_default();
                    // A joined phone waits for the driver to open the chat;
                    // the box is told once that is done.
                    self.users_state.new_contact = if user_id != 0 {
                        NewContact::Opening(id, user_id)
                    } else {
                        NewContact::Done(id, NewContactOutcome::NotJoined)
                    };
                } else if pending.map(|p| p.purpose) == Some(RequestPurpose::ImportContacts) {
                    self.users_state.contacts.outdate();
                    self.users_state.contacts_notice = Some("Contacts imported.".to_string());
                }
            }
            UsersPayload::ProfileShareThemeBackdrops(backdrops) => {
                if let Some(pending) = pending
                    && pending.purpose == RequestPurpose::GetProfileShareThemeBackdrops
                {
                    self.users_state
                        .peer_qr
                        .backdrops
                        .accept(pending.id, backdrops);
                }
            }
            UsersPayload::UserLink(answer) => {
                if let Some(RequestPurpose::Users(UsersPurpose::GetUserLink { free })) =
                    pending.map(|p| p.purpose)
                {
                    let now = i64::try_from(crate::state::unix_ms_now() / 1000).unwrap_or(0);
                    if let Some(id) = pending.map(|p| p.id) {
                        self.users_state.peer_qr.accept_link(free, id, answer, now);
                    }
                }
            }
        }
    }
}
