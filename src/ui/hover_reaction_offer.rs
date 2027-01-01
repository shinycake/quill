//! Which row gets the hover button, and what it offers there.
#![deny(clippy::indexing_slicing)]

use super::Item;
use crate::ui::app::QuillApp;
use quill::ids::{ChatMessage, MessageId};
use quill::state::ReactionChoice;
use quill::telegram::envelope::ChatAvailableReactions;

impl QuillApp {
    /// The message a button on the row `first` reacts to, and the id its
    /// bubble is painted under. `None`: that row gets no button.
    pub(super) fn hover_reaction_message(
        &self,
        first: MessageId,
    ) -> Option<(ChatMessage, ChatMessage)> {
        // The row's own chat: a thread's messages need not be of the chat
        // viewed.
        let chat = self.hover_reaction_chat(first)?;
        let session = self.window_session()?;
        if !session.settings.media_prefs.corner_reaction
            || self.selecting_in(chat)
            || self.message_ui.selection_drag.is_some()
            || self.message_ui.menu.is_open()
        {
            return None;
        }
        // A chat that allows no reactions has no button, not even while
        // the message's options are unknown.
        if session
            .chat_available_reactions(chat)
            .is_some_and(ChatAvailableReactions::is_none)
        {
            return None;
        }
        let message = session.loaded_message(chat, first)?;
        let album = self.album_of(chat, first);
        let target = album
            .iter()
            .filter_map(|id| session.loaded_message(chat, *id))
            .find(|m| !m.reaction_chips().is_empty())
            .unwrap_or(message);
        if target.pending() || target.id.0 <= 0 || !session.can_react_to(target) {
            return None;
        }
        let bubble = match message.media_album_id {
            0 => first,
            id if album.len() > 1 => MessageId(id),
            _ => first,
        };
        Some((
            ChatMessage::new(chat, target.id),
            ChatMessage::new(chat, bubble),
        ))
    }

    /// What the button offers, the quick reaction first
    /// (`LookupPossibleReactions`): tags keep their order.
    pub(super) fn hover_reaction_items(&self, at: ChatMessage) -> Vec<Item> {
        let Some(session) = self.window_session() else {
            return Vec::new();
        };
        let known = &session.stickers.message_reaction_options;
        let Some(options) = known.ready_for(at.chat, at.message) else {
            // Not answered yet: the quick reaction stands for them, so the
            // button does not wait. Saved Messages' tags are Premium's.
            let offers_none = known.is_unavailable_for(at.chat, at.message)
                || (session.is_saved_messages(at.chat) && !session.my_is_premium());
            if offers_none {
                return Vec::new();
            }
            let quick = session.stickers.default_reaction.clone();
            let quick = quick.unwrap_or_else(|| ReactionChoice::Emoji("❤".to_string()));
            // A chat that lists what it allows: one of those.
            let quick = match session.chat_available_reactions(at.chat) {
                Some(ChatAvailableReactions::Some { reactions, .. })
                    if !session.is_saved_messages(at.chat) =>
                {
                    let allowed: Vec<_> = reactions
                        .iter()
                        .filter_map(ReactionChoice::from_type)
                        .collect();
                    if allowed.contains(&quick) {
                        Some(quick)
                    } else {
                        allowed.into_iter().next()
                    }
                }
                _ => Some(quick),
            };
            return quick.map(Item::Reaction).into_iter().collect();
        };
        let premium = session.my_is_premium();
        let mut items: Vec<Item> = options
            .all()
            .into_iter()
            .filter(|choice| {
                premium
                    || !matches!(choice, ReactionChoice::CustomEmoji(_))
                    || !options.premium_locked.contains(choice)
            })
            .map(Item::Reaction)
            .collect();
        if options.paid_offered {
            items.insert(0, Item::Paid);
        }
        if !session.is_saved_messages(at.chat)
            && let Some(quick) = session.stickers.default_reaction.clone()
        {
            let listed = items
                .iter()
                .position(|item| *item == Item::Reaction(quick.clone()));
            // A custom favourite is offered where custom emoji may be.
            let custom = matches!(quick, ReactionChoice::CustomEmoji(_))
                && options.allow_custom_emoji
                && premium;
            if let Some(ix) = listed {
                let quick = items.remove(ix);
                items.insert(0, quick);
            } else if custom {
                items.insert(0, Item::Reaction(quick));
            }
        }
        items
    }
}
