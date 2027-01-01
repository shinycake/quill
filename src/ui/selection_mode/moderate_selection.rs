//! The moderator checkboxes of a selection's delete box (Telegram Desktop's
//! `CreateModerateMessagesBox` over several messages): Report spam, Delete
//! all, Ban, restrict instead, and who they act on.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::*;
use gpui_kit::*;
use quill::ids::{ChatId, MessageId};
use quill::lang::{keys, tr, tr_with};
use quill::moderation::{
    ModerateChoice, SelectedMessage, SelectionModeration, SelectionSender, SelectionViewer,
    selection_moderation,
};
use quill::telegram::envelope::{ChannelMemberStatus, ChatKind, MessageSender};
use std::cell::Cell;
use std::rc::Rc;

/// What one selection box offers, with each sender's name.
#[derive(Clone)]
pub(in crate::ui) struct SelectionOffer {
    moderation: SelectionModeration,
    names: Vec<String>,
}

/// What the admin ticked, and whom they unticked.
#[derive(Clone, Default)]
pub(in crate::ui) struct SelectionTicks {
    choice: Rc<Cell<ModerateChoice>>,
    unticked: Rc<Cell<Vec<MessageSender>>>,
}

impl SelectionTicks {
    fn unticked(&self) -> Vec<MessageSender> {
        let unticked = self.unticked.take();
        self.unticked.set(unticked.clone());
        unticked
    }

    fn tick(&self, sender: MessageSender, ticked: bool) {
        let mut unticked = self.unticked.take();
        unticked.retain(|known| *known != sender);
        if !ticked {
            unticked.push(sender);
        }
        self.unticked.set(unticked);
    }

    /// The choice bounded by `offer`, and the ticked senders with names;
    /// `None` when nothing is to be done.
    pub(in crate::ui) fn picked(
        &self,
        offer: &SelectionOffer,
    ) -> Option<(ModerateChoice, Vec<(SelectionSender, String)>)> {
        let mut choice = self.choice.get().clamp(offer.moderation.options);
        choice.restrict_instead &= offer.moderation.can_restrict_instead;
        let unticked = self.unticked();
        let people: Vec<_> = offer
            .moderation
            .senders
            .iter()
            .zip(&offer.names)
            .filter(|(person, _)| !unticked.contains(&person.sender))
            .map(|(person, name)| (person.clone(), name.clone()))
            .collect();
        (choice.any() && !people.is_empty()).then_some((choice, people))
    }
}

impl QuillApp {
    /// The moderator checkboxes for deleting `ids` of `chat_id`; `None` when
    /// none applies, or a message's sender is not known.
    pub(in crate::ui) fn selection_offer(
        &self,
        chat_id: ChatId,
        ids: &[MessageId],
    ) -> Option<SelectionOffer> {
        let session = self.window_session()?;
        let supergroup_id = match session.chats.get(&chat_id.0)?.kind {
            ChatKind::Supergroup { supergroup_id, .. } => supergroup_id,
            _ => return None,
        };
        let shown = self.shown_history(chat_id)?;
        let messages = ids
            .iter()
            .map(|id| {
                shown.get(&id.0).map(|message| SelectedMessage {
                    id: *id,
                    sender: message.sender,
                    outgoing: message.is_outgoing,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let creator =
            session.supergroup_own_status(supergroup_id) == Some(ChannelMemberStatus::Creator);
        let viewer = SelectionViewer {
            flavor: self.group_flavor(chat_id)?,
            chat_id: chat_id.0,
            linked_chat_id: session
                .groups
                .supergroup_full_infos
                .get(&supergroup_id)
                .map(|info| info.linked_chat_id)
                .filter(|linked| *linked != 0),
            me: session.my_user_id,
            can_delete_messages: creator
                || session
                    .groups
                    .supergroup_own_rights
                    .get(&supergroup_id)
                    .is_some_and(|rights| rights.can_delete_messages),
            can_restrict: session.chat_can_restrict_members(chat_id),
        };
        let moderation = selection_moderation(&viewer, &messages, |user_id| {
            matches!(
                self.sender_standing(chat_id, user_id),
                (ChannelMemberStatus::Creator, _) | (ChannelMemberStatus::Administrator, false)
            )
        })?;
        let names = moderation
            .senders
            .iter()
            .map(|person| {
                session
                    .sender_name_and_accent(Some(person.sender))
                    .0
                    .unwrap_or_else(|| tr(keys::Q_CHAT_THIS_USER).into())
            })
            .collect();
        Some(SelectionOffer { moderation, names })
    }
}

/// The checkboxes, added to the delete box's content.
pub(in crate::ui) fn selection_checkboxes(
    offer: &SelectionOffer,
    ticks: &SelectionTicks,
    cx: &App,
) -> AnyElement {
    let options = offer.moderation.options;
    let single = match offer.names.as_slice() {
        [name] => Some(name.clone()),
        _ => None,
    };
    type Get = fn(ModerateChoice) -> bool;
    type Set = fn(&mut ModerateChoice, bool);
    let rows: [(&'static str, String, bool, Get, Set); 3] = [
        (
            "delete-moderate-spam",
            tr(keys::Q_CHAT_REPORT_SPAM_2).to_string(),
            options.report_spam,
            |c| c.report_spam,
            |c, v| c.report_spam = v,
        ),
        (
            "delete-moderate-all",
            match &single {
                Some(name) => tr_with(keys::DELETE_ALL_FROM_USER, &[("user", name)]),
                None => tr(keys::Q_PEOPLE_DELETE_ALL_FROM_SENDERS).to_string(),
            },
            options.delete_all,
            |c| c.delete_all,
            |c, v| c.delete_all = v,
        ),
        (
            "delete-moderate-ban",
            match &single {
                Some(name) => tr_with(keys::Q_CHAT_BAN, &[("name", name)]),
                None => tr(keys::Q_PEOPLE_BAN_SENDERS).to_string(),
            },
            options.ban_or_restrict,
            |c| c.ban,
            |c, v| c.ban = v,
        ),
    ];
    let mut content = div().flex().flex_col().gap_2();
    for (id, text, available, get, set) in rows {
        if !available {
            continue;
        }
        let state = ticks.choice.clone();
        content = content.child(
            Checkbox::new(id)
                .label(text)
                .checked(get(state.get()))
                .on_click(move |checked, window, _| {
                    let mut now = state.get();
                    set(&mut now, *checked);
                    state.set(now);
                    window.refresh();
                }),
        );
    }
    if offer.moderation.can_restrict_instead && ticks.choice.get().ban {
        let state = ticks.choice.clone();
        content = content.child(
            Checkbox::new("delete-moderate-restrict")
                .label(tr(keys::Q_CHAT_ONLY_RESTRICT_THEY_STAY_AND))
                .checked(state.get().restrict_instead)
                .on_click(move |checked, window, _| {
                    let mut now = state.get();
                    now.restrict_instead = *checked;
                    state.set(now);
                    window.refresh();
                }),
        );
    }
    if single.is_none() {
        let unticked = ticks.unticked();
        let count = offer.names.len().to_string();
        let mut people = div().flex().flex_col().gap_2();
        for (index, (person, name)) in offer
            .moderation
            .senders
            .iter()
            .zip(&offer.names)
            .enumerate()
        {
            let (ticks, sender) = (ticks.clone(), person.sender);
            people = people.child(
                Checkbox::new(("delete-moderate-person", index))
                    .label(name.clone())
                    .checked(!unticked.contains(&sender))
                    .on_click(move |checked, window, _| {
                        ticks.tick(sender, *checked);
                        window.refresh();
                    }),
            );
        }
        content = content
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr_with(keys::Q_PEOPLE_SENDERS, &[("count", &count)])),
            )
            .child(
                div()
                    .id("delete-moderate-people")
                    .max_h(px(200.))
                    .overflow_y_scroll()
                    .child(people),
            );
    }
    content.into_any_element()
}
