//! Bounded sweep for `Session::users`: reclaims unreferenced user records once
//! the directory exceeds [`USERS_SWEEP_THRESHOLD`] at safe settle/prune
//! boundaries (never mid-`updateUser` batch), while retaining every live UI,
//! moderation, call, story, and message reference.
#![deny(clippy::indexing_slicing)]

use super::history_prune::all_shared_media;
use super::*;
use crate::telegram::envelope::ServiceAction;

/// User-directory size above which [`Session::sweep_users`] drops unreferenced
/// user records from `Session::users`.
pub const USERS_SWEEP_THRESHOLD: usize = 8192;
/// Extra headroom above the post-sweep count when the active working set itself
/// exceeds [`USERS_SWEEP_THRESHOLD`], avoiding a full sweep on every prune pass.
const USERS_SWEEP_HYSTERESIS: usize = 1024;

impl Session {
    /// Sweep `Session::users` once it crosses [`USERS_SWEEP_THRESHOLD`] (or the
    /// hysteresis floor set after the previous sweep).
    pub(crate) fn maybe_sweep_users(&mut self) {
        let trigger = USERS_SWEEP_THRESHOLD.max(self.history_pruning.users_sweep_floor);
        if self.users.len() > trigger {
            self.sweep_users();
        }
    }

    /// Reclaim unreferenced entries from `Session::users` when the directory
    /// exceeds [`USERS_SWEEP_THRESHOLD`], keeping `me`, contacts, recently
    /// arrived `updateUser`s, blocked senders, chat-list DM peers, group and
    /// community member/admin/banned lists, cached `user_full_infos`, poll
    /// voters, active/recent/group calls, story viewers/close friends, open
    /// profile/playlist, and users referenced by loaded histories, topics,
    /// threads, reply targets, and composer reply fetches.
    pub fn sweep_users(&mut self) -> usize {
        if self.users.len() <= USERS_SWEEP_THRESHOLD {
            self.history_pruning.users_sweep_floor = 0;
            return 0;
        }
        let mut keep: HashSet<i64> = HashSet::new();
        if let Some(me) = self.my_user_id {
            keep.insert(me);
        }
        if let Some(contacts) = self.users_state.contacts.data() {
            keep.extend(contacts.iter().copied());
        }
        keep.extend(self.users_state.recent_users());
        keep.extend(self.users_state.user_full_infos.keys().copied());
        if let Some(blocked) = self.settings.blocked_senders.data() {
            keep.extend(blocked.iter().copied());
        }
        if let Some(InfoPanelTarget::User(user_id)) = self.users_state.open_info_panel {
            keep.insert(user_id);
        }
        match &self.users_state.new_contact {
            NewContact::Opening(_, user_id)
            | NewContact::Done(_, NewContactOutcome::Joined(user_id)) => {
                keep.insert(*user_id);
            }
            _ => {}
        }
        for gallery in all_shared_media(&self.media, &self.window_chats) {
            if let Some(user_id) = gallery.playlist_user() {
                keep.insert(user_id);
            }
        }
        for chat in self.chats.values() {
            match chat.kind {
                ChatKind::Private { user_id } | ChatKind::Secret { user_id, .. } => {
                    keep.insert(user_id.0);
                }
                _ => {}
            }
            if let Some(last) = chat.last.as_ref() {
                keep_sender(&mut keep, last.message.sender);
            }
            for action in &chat.sender_actions {
                keep_sender(&mut keep, Some(action.sender));
            }
        }
        for history in self.histories.values() {
            for message in history.messages.values() {
                keep_message_users(&mut keep, message);
            }
        }
        for topic in self.threads.topic_histories.values() {
            for message in topic.messages.values() {
                keep_message_users(&mut keep, message);
            }
        }
        for view in self.views_shown() {
            if let Some(thread) = view.thread {
                for message in thread.history.messages.values() {
                    keep_message_users(&mut keep, message);
                }
            }
            if let Some(sublist) = view.saved_sublist {
                for message in sublist.history.messages.values() {
                    keep_message_users(&mut keep, message);
                }
            }
            if let Some(search) = view.saved_tag_search {
                for message in search.history.messages.values() {
                    keep_message_users(&mut keep, message);
                }
            }
        }
        if let Some(call) = self.calls.active_call.as_ref() {
            keep.insert(call.user_id);
        }
        if let Some(summary) = self.calls.summary.as_ref() {
            keep.insert(summary.user_id);
        }
        for &(_, user_id, _) in &self.calls.busy_decline_queue {
            keep.insert(user_id);
        }
        for &(user_id, _) in &self.calls.busy_declined {
            keep.insert(user_id);
        }
        for message in self.calls.recent_calls.rows() {
            keep_sender(&mut keep, message.sender);
        }
        for group_call in [
            self.calls.active_group_call.as_ref(),
            self.calls.story_stream.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            for participant in group_call.participants.iter() {
                keep_sender(&mut keep, Some(participant.participant_id));
            }
        }
        if let Some(ids) = self.stories.close_friends.ids() {
            keep.extend(ids.iter().copied());
        }
        if let Some(viewers) = self.stories.viewers.as_ref() {
            for row in &viewers.rows {
                keep_sender(&mut keep, Some(row.actor));
            }
        }
        for target in self.messages.reply_targets.values() {
            if let ReplyTarget::Loaded(message) = target {
                keep_message_users(&mut keep, message);
            }
        }
        for message in self.messages.composer_reply_fetch.loaded_messages() {
            keep_message_users(&mut keep, message);
        }
        for fetch in self.messages.poll_voters.values() {
            if let PollVotersFetch::Loaded { voters, .. } = fetch {
                for &voter in voters {
                    keep_sender(&mut keep, Some(voter));
                }
            }
        }
        for fetch in self.groups.admin_lists.values() {
            if let AdminListFetch::Loaded(admins) = fetch {
                for admin in admins {
                    keep.insert(admin.user_id);
                }
            }
        }
        for list in self.groups.supergroup_members.values() {
            keep_member_fetch_users(&mut keep, &list.fetch);
        }
        for fetch in self.groups.basic_group_members.values() {
            keep_member_fetch_users(&mut keep, fetch);
        }
        if let Some(bots) = self.communities.owned_bots.data() {
            keep.extend(bots.iter().copied());
        }
        for &(_, member) in self.communities.member_chats.keys() {
            if let CommunityMember::User(user_id) = member {
                keep.insert(user_id);
            }
        }
        for fetch in self.communities.administrators.values() {
            if let Some(admins) = fetch.data() {
                for admin in admins {
                    keep.insert(admin.user_id);
                }
            }
        }
        for state in self.communities.banned_members.values() {
            if let Some(list) = state.list.data() {
                for entry in &list.members {
                    keep_sender(&mut keep, Some(entry.member));
                    keep_positive(&mut keep, entry.banned_by_user_id);
                }
            }
        }
        let before = self.users.len();
        self.users.retain(|id, _| keep.contains(id));
        let after = self.users.len();
        self.history_pruning.users_sweep_floor = if after >= USERS_SWEEP_THRESHOLD {
            after.saturating_add(USERS_SWEEP_HYSTERESIS)
        } else {
            0
        };
        before.saturating_sub(after)
    }
}

fn keep_positive(keep: &mut HashSet<i64>, user_id: i64) {
    if user_id > 0 {
        keep.insert(user_id);
    }
}

fn keep_sender(keep: &mut HashSet<i64>, sender: Option<MessageSender>) {
    if let Some(MessageSender::User { user_id }) = sender {
        keep.insert(user_id);
    }
}

fn keep_member_fetch_users(keep: &mut HashSet<i64>, fetch: &SupergroupMembersFetch) {
    let members = match fetch {
        SupergroupMembersFetch::Loaded { members, .. } => members.as_slice(),
        SupergroupMembersFetch::Loading {
            last: Some(page), ..
        }
        | SupergroupMembersFetch::Stale { last: Some(page) } => page.members.as_slice(),
        _ => return,
    };
    for member in members {
        keep_sender(keep, Some(member.member_id));
        keep_positive(keep, member.inviter_user_id);
    }
}

fn keep_message_users(keep: &mut HashSet<i64>, message: &HistoryMessage) {
    keep_sender(keep, message.sender);
    if let Some(forward) = message.forward_info.as_ref()
        && let MessageOrigin::User { user_id } = forward.origin
    {
        keep.insert(user_id.0);
    }
    keep_positive(keep, message.extras.via_bot_user_id);
    keep_content_users(keep, &message.content);
}

fn keep_content_users(keep: &mut HashSet<i64>, content: &MessageContent) {
    match content {
        MessageContent::Contact(contact) => keep_positive(keep, contact.user_id),
        MessageContent::GroupCallInvitation {
            other_participants, ..
        } => {
            for &uid in other_participants {
                keep_positive(keep, uid);
            }
        }
        MessageContent::Action(action) => keep_service_action_users(keep, action),
        _ => {}
    }
}

fn keep_service_action_users(keep: &mut HashSet<i64>, action: &ServiceAction) {
    match action {
        ServiceAction::OwnerLeft { new_owner } | ServiceAction::OwnerChanged { new_owner } => {
            keep_positive(keep, *new_owner);
        }
        ServiceAction::AddMembers { users } | ServiceAction::VideoChatInvite { users } => {
            for &uid in users {
                keep_positive(keep, uid);
            }
        }
        ServiceAction::DeleteMember { user } => keep_positive(keep, *user),
        ServiceAction::ManagedBotCreated { bot_user_id } => keep_positive(keep, *bot_user_id),
        ServiceAction::BotInvite { inviter_user_id } => keep_positive(keep, *inviter_user_id),
        ServiceAction::PaymentRefunded { owner, .. } => keep_sender(keep, *owner),
        ServiceAction::PremiumGiftCode { creator, .. } => keep_sender(keep, *creator),
        ServiceAction::GiftedPremium {
            gifter, receiver, ..
        }
        | ServiceAction::GiftedStars {
            gifter, receiver, ..
        }
        | ServiceAction::GiftedGrams {
            gifter, receiver, ..
        } => {
            keep_positive(keep, *gifter);
            keep_positive(keep, *receiver);
        }
        ServiceAction::Gift {
            sender, receiver, ..
        }
        | ServiceAction::UpgradedGift {
            sender, receiver, ..
        } => {
            keep_sender(keep, *sender);
            keep_sender(keep, *receiver);
        }
        ServiceAction::UsersShared { users } => {
            for &(uid, _) in users {
                keep_positive(keep, uid);
            }
        }
        ServiceAction::Proximity {
            traveler, watcher, ..
        } => {
            keep_sender(keep, Some(*traveler));
            keep_sender(keep, Some(*watcher));
        }
        ServiceAction::WithCard { action, .. } => keep_service_action_users(keep, action),
        ServiceAction::PaidMedia { unlocked, .. } => {
            for inner in unlocked {
                keep_content_users(keep, inner);
            }
        }
        _ => {}
    }
}
