//! What a member status change and its lookups came to: where a refusal is
//! shown (each reason in one place), the confirmation of a change TDLib
//! accepted, and the Restrict box's `getChatMember`.

use crate::ids::{ChatId, RequestId};
use crate::lang::{keys, tr};
use crate::state::{MemberStatusChange, RequestPurpose, Session, SupergroupMembersFetch};
use crate::telegram::envelope::{ChatPermissions, MessageSender, ParsedChatMember};

use super::GroupsPurpose;
use super::state::GroupsState;

/// Where the refusal of one member action is shown. The member list and the
/// Administrators page show a line unless the asker says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalShownIn {
    /// A status note: where it was asked from is closed, or has no line of
    /// its own.
    Note,
    /// The box that asked is still up and reads the reason from the request
    /// registry.
    Asker,
}

/// The `getChatMember` of the open Restrict box.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BoxLookup {
    #[default]
    Idle,
    Asking(RequestId),
    Answered(RequestId, Result<Box<ParsedChatMember>, String>),
}

impl BoxLookup {
    /// `request` answered: taken only while the box waits for it.
    pub(crate) fn answer(
        &mut self,
        request: RequestId,
        answer: Result<Box<ParsedChatMember>, String>,
    ) {
        if *self == Self::Asking(request) {
            *self = Self::Answered(request, answer);
        }
    }
}

impl GroupsState {
    /// The entry of `user_id` that the current (loaded) member lists of
    /// `chat_id` agree on. `None` when no current list holds the person, or
    /// two of them differ: ask TDLib then.
    pub fn held_member(&self, chat_id: i64, user_id: i64) -> Option<&ParsedChatMember> {
        let mut lists = self
            .supergroup_members
            .iter()
            .filter(|((chat, _), _)| *chat == chat_id)
            .map(|(_, list)| &list.fetch)
            .chain(self.basic_group_members.get(&chat_id));
        let mut held: Option<&ParsedChatMember> = None;
        lists.try_for_each(|fetch| {
            let SupergroupMembersFetch::Loaded { members, .. } = fetch else {
                return Some(());
            };
            let Some(member) = members
                .iter()
                .find(|m| m.member_id == MessageSender::User { user_id })
            else {
                return Some(());
            };
            if held.is_some_and(|h| {
                (h.status(), h.restriction()) != (member.status(), member.restriction())
            }) {
                return None;
            }
            held = Some(member);
            Some(())
        })?;
        held
    }
}

impl Session {
    /// The refusal of `request`, when one comes, is shown in `place`. A
    /// request that already answered is left alone.
    pub fn show_member_refusal_in(&mut self, request: RequestId, place: RefusalShownIn) {
        if self.requests.get(request).is_some() {
            self.groups.refusal_places.insert(request, place);
        }
    }

    /// TDLib refused the member action `request` of `chat_id`.
    pub(crate) fn refuse_member_status(&mut self, chat_id: i64, request: RequestId, line: String) {
        match self.groups.refusal_places.remove(&request) {
            None => self.groups.member_action_failed(chat_id, request, line),
            Some(place) => {
                self.groups.member_action_confirmed(request);
                if place == RefusalShownIn::Note {
                    self.chats_state.chat_action_error.push(line);
                }
            }
        }
    }

    /// TDLib accepted a `setChatMemberStatus` / `banChatMember`. It sends
    /// `updateChatMember` to bots only, so the change is ours to apply: the
    /// cached admin list and the member's rights are dropped and the lists
    /// go `Stale`, which the poll turns into a refetch of what is on screen.
    pub(crate) fn confirm_member_status(
        &mut self,
        chat_id: ChatId,
        request: RequestId,
        user_id: i64,
        kind: MemberStatusChange,
    ) {
        self.groups.refusal_places.remove(&request);
        self.groups.admin_rights.remove(&(chat_id.0, user_id));
        self.groups.members_changed(chat_id.0);
        let confirmation = match kind {
            MemberStatusChange::Ban => keys::Q_PEOPLE_MEMBER_BANNED,
            MemberStatusChange::Restrict => keys::Q_PEOPLE_MEMBER_RESTRICTED,
            MemberStatusChange::Unban => keys::Q_PEOPLE_MEMBER_UNBANNED,
            MemberStatusChange::Promote
            | MemberStatusChange::EditRights
            | MemberStatusChange::Demote
            | MemberStatusChange::Remove => return,
        };
        self.messages
            .message_action_note
            .push(tr(confirmation).to_string());
    }

    /// The lookup before a restriction could not tell whether the person is
    /// a member: the restriction is not sent, and fails with `reason`.
    pub(crate) fn fail_unsent_restriction(
        &mut self,
        chat_id: ChatId,
        status_request: RequestId,
        reason: String,
        line: String,
    ) {
        if self.requests.take(status_request).is_some() {
            self.requests.record_failure(status_request, reason);
            self.refuse_member_status(chat_id.0, status_request, line);
        }
    }

    /// The `setChatMemberStatus` of a restriction of `user_id`, registered
    /// before the `getChatMember` it waits for, so that one request id
    /// stands for the whole change. `None` while the same change is out.
    pub(crate) fn register_restriction(
        &mut self,
        chat_id: ChatId,
        user_id: i64,
        permissions: &ChatPermissions,
    ) -> Option<RequestId> {
        // Everything allowed is how TDLib takes a restriction away.
        let kind = if *permissions == ChatPermissions::all() {
            MemberStatusChange::Unban
        } else {
            MemberStatusChange::Restrict
        };
        let purpose = RequestPurpose::Groups(GroupsPurpose::SetChatMemberStatus { user_id, kind });
        (!self.requests.has_purpose_for_chat(purpose, chat_id))
            .then(|| self.request(purpose, Some(chat_id)))
    }
}
