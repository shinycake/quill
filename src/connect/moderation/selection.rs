//! Connect driver: the moderator actions of the delete box, for one sender
//! or for every ticked sender of a selection.
use super::*;
use crate::ids::MessageId;
use crate::lang::{keys, tr};
use crate::moderation::{ModerateChoice, ModerationStep, SelectionSender, plan_moderation};
use crate::state::{ModerationBatch, RefusalShownIn};
use crate::telegram::envelope::MessageSender;
use crate::telegram::requests::{delete_chat_messages_by_sender, report_supergroup_spam};

/// What became of the ban or restriction of one sender.
pub(crate) enum MemberRequest {
    /// The choice asked for none.
    NotAsked,
    Sent(RequestId),
    /// The driver would not send it (no right, or already out).
    Dropped,
    /// It could not be sent, for this reason; the caller says so.
    Failed(String),
}

impl<S: JsonSender> ConnectDriver<S> {
    /// Report, delete and ban or restrict `people` (each with a name), as
    /// ticked. With one person the outcome reads as it does elsewhere; with
    /// several, each is reported by name.
    pub fn moderate_selection(
        &mut self,
        chat_id: ChatId,
        people: &[(SelectionSender, String)],
        choice: ModerateChoice,
    ) -> Result<(), ConnectSendError> {
        if !self.chats_path_active() {
            return Err(ConnectSendError::InvalidRequest);
        }
        let mut went = false;
        let mut batch = ModerationBatch {
            ban: !choice.restrict_instead,
            waiting: Vec::new(),
            done: Vec::new(),
            refused: Vec::new(),
        };
        let mut outcomes = Vec::new();
        for (person, name) in people {
            let sent = self.moderate_sender(
                chat_id,
                &person.message_ids,
                person.sender,
                choice,
                &mut went,
            )?;
            outcomes.push((sent, name));
        }
        if let [(sent, _)] = outcomes.as_slice() {
            match sent {
                MemberRequest::Sent(request) => self
                    .session
                    .show_member_refusal_in(*request, RefusalShownIn::Note),
                MemberRequest::Dropped => self.say_not_updated(),
                MemberRequest::Failed(reason) => self
                    .session
                    .chats_state
                    .chat_action_error
                    .push(reason.clone()),
                MemberRequest::NotAsked => {}
            }
            return Ok(());
        }
        for (sent, name) in outcomes {
            match sent {
                MemberRequest::Sent(request) => batch.waiting.push((request, name.clone())),
                MemberRequest::Dropped => batch.refused.push((
                    name.clone(),
                    tr(keys::Q_PEOPLE_COULD_NOT_UPDATE_MEMBER_STATUS).to_string(),
                )),
                MemberRequest::Failed(reason) => batch.refused.push((name.clone(), reason)),
                MemberRequest::NotAsked => {}
            }
        }
        self.session.watch_moderation_batch(batch);
        Ok(())
    }

    pub(crate) fn say_not_updated(&mut self) {
        self.session
            .chats_state
            .chat_action_error
            .push(tr(keys::Q_PEOPLE_COULD_NOT_UPDATE_MEMBER_STATUS).to_string());
    }

    /// The ticked steps for one sender, in [`plan_moderation`]'s order.
    /// `went` says whether anything of this box already went out: a refusal
    /// to send after that is a note, not a failure of the whole call, since
    /// the report or the delete is already running.
    pub(crate) fn moderate_sender(
        &mut self,
        chat_id: ChatId,
        message_ids: &[MessageId],
        sender: MessageSender,
        choice: ModerateChoice,
        went: &mut bool,
    ) -> Result<MemberRequest, ConnectSendError> {
        let supergroup_id = match self.session.chats.get(&chat_id.0).map(|c| &c.kind) {
            Some(ChatKind::Supergroup { supergroup_id, .. }) => *supergroup_id,
            _ => return Err(ConnectSendError::InvalidRequest),
        };
        let mut member = MemberRequest::NotAsked;
        for step in plan_moderation(choice) {
            let sent = match step {
                ModerationStep::ReportSpam => {
                    let extra = self
                        .session
                        .request(RequestPurpose::ReportSupergroupSpam, Some(chat_id));
                    let json = report_supergroup_spam(extra, supergroup_id, message_ids);
                    self.send_json_request(extra, &json).map(|_| true)
                }
                ModerationStep::DeleteAllFromSender => {
                    let extra = self
                        .session
                        .request(RequestPurpose::DeleteChatMessagesBySender, Some(chat_id));
                    let sender = match sender {
                        MessageSender::User { user_id } => MessageSenderRef::User(user_id),
                        MessageSender::Chat { chat_id } => MessageSenderRef::Chat(chat_id),
                    };
                    let json = delete_chat_messages_by_sender(extra, chat_id, &sender);
                    self.send_json_request(extra, &json).map(|_| true)
                }
                ModerationStep::DeleteReactionsFromSender => match message_ids.first() {
                    Some(message_id) => self
                        .delete_message_reactions_from(chat_id, *message_id, sender)
                        .map(|sent| sent.is_some()),
                    None => Ok(false),
                },
                // Reports and deletes name the sender's messages, so the ban
                // goes last; both are gated on `can_restrict_members`.
                ModerationStep::Ban => match sender {
                    MessageSender::User { user_id } => self.ban_chat_member(chat_id, user_id, 0),
                    MessageSender::Chat { chat_id: banned } => {
                        self.ban_chat_sender(chat_id, banned)
                    }
                }
                .map(|sent| note_member(&mut member, sent)),
                // View-only: the member stays and can read, nothing else. A
                // channel cannot be restricted (TDLib: ban or unban only).
                ModerationStep::Restrict => match sender {
                    MessageSender::User { user_id } => {
                        self.restrict_chat_member(chat_id, user_id, 0, &ChatPermissions::default())
                    }
                    MessageSender::Chat { .. } => Ok(None),
                }
                .map(|sent| note_member(&mut member, sent)),
            };
            match sent {
                Ok(sent) => *went |= sent,
                Err(err) if !*went => return Err(err),
                Err(err) => {
                    let line = err.stage_line();
                    // With a ban or restriction asked, the caller says it for
                    // this sender: this step or an earlier one kept it from
                    // going out.
                    if choice.ban {
                        return Ok(MemberRequest::Failed(line));
                    }
                    self.session.chats_state.chat_action_error.push(line);
                    return Ok(member);
                }
            }
        }
        Ok(member)
    }
}

fn note_member(member: &mut MemberRequest, sent: Option<RequestId>) -> bool {
    *member = sent.map_or(MemberRequest::Dropped, MemberRequest::Sent);
    sent.is_some()
}
