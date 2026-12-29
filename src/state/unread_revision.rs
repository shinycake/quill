//! The badge memos recount when `ChatListState::unread_revision` moves.
//! Only payloads that can alter unread counts, marks, list placement,
//! mutes, member status, forum topics, or auth move it; everything else
//! leaves the cached badge counts alone.
use super::*;
use crate::telegram::envelope::{
    AuthPayload, ChatListPayload, ChatsPayload, CommonPayload, GroupsPayload, MessagesPayload,
    SettingsPayload, ThreadsPayload, UsersPayload,
};

impl Session {
    pub(crate) fn note_unread_inputs(&mut self, payload: &EnvelopePayload) {
        if feeds_unread(payload) {
            self.chat_list.unread_revision = self.chat_list.unread_revision.wrapping_add(1);
        }
    }

    /// A local change to what the unread badges count (read or marked
    /// unread before TDLib confirms it).
    pub fn touch_unread(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.chat_list.unread_revision = self.chat_list.unread_revision.wrapping_add(1);
    }
}

/// True only for payloads that can change what an unread badge reads:
/// TDLib unread totals, chat unread counts/marks/positions, mute settings,
/// community/group membership, forum topics, own user id, auth transitions,
/// and request confirmations/rollbacks.
fn feeds_unread(payload: &EnvelopePayload) -> bool {
    use EnvelopePayload as P;
    matches!(
        payload,
        P::ChatList(
            ChatListPayload::UpdateUnreadMessageCount { .. }
                | ChatListPayload::UpdateUnreadChatCount { .. }
                | ChatListPayload::UpdateChatPosition(_)
                | ChatListPayload::UpdateChatLastMessage { .. }
                | ChatListPayload::UpdateChatIsMarkedAsUnread { .. }
                | ChatListPayload::UpdateChatAddedToList { .. }
                | ChatListPayload::UpdateChatRemovedFromList { .. }
        ) | P::Chats(
            ChatsPayload::UpdateNewChat { .. }
                | ChatsPayload::UpdateChatReadInbox { .. }
                | ChatsPayload::UpdateChatNotificationSettings { .. }
        ) | P::Messages(MessagesPayload::UpdateChatDraftMessage { .. })
            | P::Settings(
                SettingsPayload::ScopeNotificationSettings { .. }
                    | SettingsPayload::UpdateScopeNotificationSettings { .. }
            )
            | P::Threads(
                ThreadsPayload::ForumTopics { .. }
                    | ThreadsPayload::ForumTopic { .. }
                    | ThreadsPayload::UpdateForumTopic(_)
                    | ThreadsPayload::UpdateForumTopicInfo(_)
                    | ThreadsPayload::ForumTopicAnswer(_)
            )
            | P::Groups(
                GroupsPayload::UpdateBasicGroup { .. }
                    | GroupsPayload::UpdateSupergroup { .. }
                    | GroupsPayload::Supergroup { .. }
                    | GroupsPayload::ChatMember { .. }
                    | GroupsPayload::UpdateChatMember { .. }
                    | GroupsPayload::UpdateCommunity { .. }
                    | GroupsPayload::UpdateCommunityFullInfo { .. }
                    | GroupsPayload::CommunityFullInfo { .. }
            )
            | P::Users(UsersPayload::UpdateUser { .. } | UsersPayload::Me { .. })
            | P::Auth(AuthPayload::UpdateAuthorizationState(_))
            | P::Ok
            | P::Error(_)
    ) || matches!(
        payload,
        P::Common(CommonPayload::UpdateOption { name, .. }) if name == "my_id"
    )
}
