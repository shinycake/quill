//! Connect driver: the `getChatMember` asked before a restriction is sent
//! and for the Restrict box.
use super::*;
use crate::state::{BoxLookup, send_failed_line};
use crate::telegram::envelope::{
    ChannelMemberStatus, Envelope, EnvelopePayload, GroupsPayload, MessageSender, ParsedChatMember,
};

/// A `chatMember` that answers one of the two lookups, read before the
/// reducer takes the pending request.
pub(crate) struct MemberAnswer {
    request: RequestId,
    chat_id: ChatId,
    purpose: GroupsPurpose,
    member: ParsedChatMember,
}

impl<S: JsonSender> ConnectDriver<S> {
    /// Ask what `user_id` is in `chat_id` now, for the Restrict box. The
    /// answer lands in `GroupsState::box_lookup`.
    pub fn look_up_member_for_restriction(
        &mut self,
        chat_id: ChatId,
        user_id: i64,
    ) -> Result<RequestId, ConnectSendError> {
        if !self.chats_path_active() {
            return Err(ConnectSendError::InvalidRequest);
        }
        let purpose = RequestPurpose::Groups(GroupsPurpose::MemberForRestrictBox { user_id });
        let extra = self.session.request(purpose, Some(chat_id));
        self.send_json_request(extra, &get_chat_member(extra, chat_id, user_id))?;
        self.session.groups.box_lookup = BoxLookup::Asking(extra);
        Ok(extra)
    }

    pub(crate) fn member_answer(&self, envelope: &Envelope) -> Option<MemberAnswer> {
        let EnvelopePayload::Groups(GroupsPayload::ChatMember { member }) = &envelope.payload
        else {
            return None;
        };
        let pending = self.session.requests.get(envelope.extra?)?;
        let RequestPurpose::Groups(
            purpose @ (GroupsPurpose::MemberBeforeRestrict { .. }
            | GroupsPurpose::MemberForRestrictBox { .. }),
        ) = pending.purpose
        else {
            return None;
        };
        Some(MemberAnswer {
            request: pending.id,
            chat_id: pending.chat_id?,
            purpose,
            member: member.clone(),
        })
    }

    pub(crate) fn finish_member_lookup(&mut self, answer: MemberAnswer) {
        let MemberAnswer {
            request,
            chat_id,
            purpose,
            member,
        } = answer;
        match purpose {
            GroupsPurpose::MemberForRestrictBox { user_id } => {
                let found = if member.member_id == (MessageSender::User { user_id }) {
                    Ok(Box::new(member))
                } else {
                    Err(send_failed_line("Could not load the member"))
                };
                self.session.groups.box_lookup.answer(request, found);
            }
            GroupsPurpose::MemberBeforeRestrict {
                user_id,
                until_date,
                permissions,
                status_request,
            } => {
                let is_member = match member.status() {
                    _ if member.member_id != (MessageSender::User { user_id }) => None,
                    ChannelMemberStatus::Creator
                    | ChannelMemberStatus::Administrator
                    | ChannelMemberStatus::Member => Some(true),
                    ChannelMemberStatus::Restricted => member.restriction().map(|r| r.is_member),
                    ChannelMemberStatus::Left | ChannelMemberStatus::Banned => Some(false),
                    ChannelMemberStatus::Unknown => None,
                };
                let sent = is_member.map(|is_member| {
                    let status = chat_member_status_restricted_json(
                        is_member,
                        until_date,
                        &permissions.to_json(),
                    );
                    let member_id = MessageSenderRef::User(user_id).to_value();
                    let json =
                        set_chat_member_status(status_request, chat_id.0, &member_id, &status);
                    self.sender.send_json(&json)
                });
                if !matches!(sent, Some(Ok(()))) {
                    let line = send_failed_line("Could not update member status");
                    self.session.fail_unsent_restriction(
                        chat_id,
                        status_request,
                        line.clone(),
                        line,
                    );
                }
            }
            _ => {}
        }
    }
}
