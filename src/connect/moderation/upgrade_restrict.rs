//! Connect driver: restricting a member of a basic group, which upgrades
//! the group first (`chatMemberStatusRestricted` is for supergroups only).
use super::*;
use crate::state::{AdminFollowup, RefusalShownIn};

impl<S: JsonSender> ConnectDriver<S> {
    /// `upgradeBasicGroupChatToSupergroupChat`, then restrict `user_id` in
    /// the new supergroup. `Ok(false)`: not allowed (only the owner may
    /// upgrade), nothing was sent.
    pub fn upgrade_and_restrict(
        &mut self,
        chat_id: ChatId,
        user_id: i64,
        until_date: i32,
        permissions: &ChatPermissions,
    ) -> Result<bool, ConnectSendError> {
        if !self.chats_path_active() {
            return Err(ConnectSendError::InvalidRequest);
        }
        if !matches!(
            self.session.chats.get(&chat_id.0).map(|chat| &chat.kind),
            Some(ChatKind::BasicGroup { .. })
        ) || !self.session.chat_is_owner(chat_id)
        {
            return Ok(false);
        }
        // One already on its way takes this step too.
        self.upgrade_with(
            chat_id,
            Some(AdminFollowup::RestrictAfterUpgrade {
                old: chat_id,
                user_id,
                until_date,
                permissions: *permissions,
            }),
        )?;
        Ok(true)
    }

    /// The upgrade of `old` succeeded: restrict in the new group. Whatever
    /// keeps that from happening says the group was upgraded all the same.
    pub(crate) fn restrict_after_upgrade(
        &mut self,
        old: ChatId,
        user_id: i64,
        until_date: i32,
        permissions: &ChatPermissions,
    ) {
        let sent = self
            .session
            .upgraded_chat_for(old)
            .map(|new| self.restrict_chat_member(new, user_id, until_date, permissions));
        match sent {
            Some(Ok(Some(request))) => self
                .session
                .show_member_refusal_in(request, RefusalShownIn::AfterUpgrade),
            Some(Err(err)) => self.session.say_refused_after_upgrade(&err.stage_line()),
            Some(Ok(None)) | None => self.session.say_refused_after_upgrade(crate::lang::tr(
                crate::lang::keys::Q_PEOPLE_COULD_NOT_UPDATE_MEMBER_STATUS,
            )),
        }
    }
}
