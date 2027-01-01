//! Methods moved out of `message_menu_ui.rs` to keep files under 1000 lines.

use super::*;
use crate::ui::status_note::StatusNote;
use quill::lang::{keys, tr};

impl QuillApp {
    /// "Delete" on a row of the who-reacted list: the admin removes that
    /// member's reaction (`deleteMessageReactionsFromSender`), then the
    /// list is fetched again.
    pub(in crate::ui) fn delete_member_reaction(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        sender: MessageSender,
        cx: &mut Context<Self>,
    ) {
        self.screen.connection.set_note_for(
            &self.screen.windows,
            match self.clients.of_window_mut(self.screen.windows.in_place) {
                Some(live) => match live
                    .driver
                    .delete_message_reactions_from(chat_id, message_id, sender)
                {
                    Ok(Some(_)) => StatusNote::silent(tr(keys::Q_CHAT_DELETING_REACTION)),
                    _ => StatusNote::error(tr(keys::Q_CHAT_COULD_NOT_DELETE_THE_REACTION)),
                },
                None => StatusNote::info(tr(keys::Q_CHAT_REACTION_DELETION_NEEDS_A_LIVE)),
            },
        );
        cx.notify();
    }

    /// What the sender of a message is, from the admin list or else a
    /// current member list, with whether the viewer may edit them; a plain
    /// member when neither holds them (a ban TDLib refuses then shows its
    /// reason).
    pub(in crate::ui) fn sender_standing(
        &self,
        chat_id: ChatId,
        user_id: i64,
    ) -> (ChannelMemberStatus, bool) {
        let Some(session) = self.window_session() else {
            return (ChannelMemberStatus::Member, false);
        };
        let held = session
            .groups
            .held_member(chat_id.0, user_id)
            .map_or((ChannelMemberStatus::Member, false), |member| {
                (member.status(), member.can_be_edited())
            });
        match session.groups.admin_lists.get(&chat_id.0) {
            Some(quill::state::AdminListFetch::Loaded(list)) => list
                .iter()
                .find(|entry| entry.user_id == user_id)
                .map_or(held, |entry| {
                    if entry.is_owner {
                        (ChannelMemberStatus::Creator, false)
                    } else {
                        (ChannelMemberStatus::Administrator, entry.can_be_edited)
                    }
                }),
            _ => held,
        }
    }

    /// The admin checkboxes the delete box adds for `message_id`
    /// (`boxes/moderate_messages_box.cpp`): Report Spam, Delete all from
    /// the user, Ban the user. `None` when nothing applies.
    pub(in crate::ui) fn moderation_offer(
        &self,
        chat_id: ChatId,
        message: &quill::state::HistoryMessage,
        actions: Option<MessageActions>,
    ) -> Option<ModerationOffer> {
        use quill::moderation::{GroupFlavor, ModerateInput, moderate_options};
        let session = self.window_session()?;
        let flavor = self.group_flavor(chat_id)?;
        let MessageSender::User { user_id } = message.sender? else {
            return None;
        };
        let actions = actions?;
        let (sender_status, sender_can_be_edited) = self.sender_standing(chat_id, user_id);
        let options = moderate_options(&ModerateInput {
            flavor,
            sender_is_user: true,
            sender_is_self: message.is_outgoing || session.my_user_id == Some(user_id),
            can_report_spam: actions.can_report_supergroup_spam,
            can_delete_for_all: actions.can_be_deleted_for_all_users,
            // Reactions are removed from the who-reacted list, not here.
            can_delete_reactions: false,
            viewer_can_restrict: session.chat_can_restrict_members(chat_id),
            sender_status,
            sender_can_be_edited,
        });
        options.any().then(|| ModerationOffer {
            chat_id,
            user_id,
            user_name: session
                .user(user_id)
                .map(|u| u.display_name())
                .unwrap_or_else(|| tr(keys::Q_CHAT_THIS_USER).into()),
            options,
            can_restrict_instead: flavor == GroupFlavor::Supergroup && options.ban_or_restrict,
        })
    }
}
