//! What a reaction chip under a message draws and when it plays.
//!
//! Telegram Desktop draws a standard reaction from the server's
//! `emojiReaction` stickers, not from the emoji font: the chip is the first
//! frame of `center_animation`, and that animation runs once when the
//! reaction is added (`history_view_reactions.cpp`,
//! `reaction_fly_animation.cpp`).
#![deny(clippy::indexing_slicing)]

use crate::ids::{ChatId, MessageId, RequestId};
use crate::state::{ReactionChoice, Session};
use crate::telegram::envelope::{ReactionType, StickerItem};
use std::cell::Cell;
use std::collections::HashMap;

/// The stickers of one `emojiReaction` a chip uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReactionStickers {
    pub center: Option<StickerItem>,
    /// Drawn at half size where there is no `center` (tdesktop
    /// `fromSelectAnimation`).
    pub select: Option<StickerItem>,
}

/// Where one emoji's `getEmojiReaction` stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Lookup {
    Asked(RequestId),
    Known(Box<ReactionStickers>),
    Failed,
}

/// Plays remembered at most; past it the record starts over.
const MAX_PLAYS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayStage {
    /// Added, and its chip has not drawn it yet.
    Due,
    /// The player holds its head; it rests once that is gone.
    Started,
}

#[derive(Debug)]
struct Play {
    /// Tells one add of a reaction from the next, so each plays from the
    /// start.
    generation: u32,
    /// Set while the chip is drawn, which only borrows the session.
    stage: Cell<PlayStage>,
}

/// One account's reaction stickers and the chips due to play.
#[derive(Debug, Default)]
pub struct ReactionArt {
    lookups: HashMap<String, Lookup>,
    plays: HashMap<(ChatId, MessageId, ReactionChoice), Play>,
    last_generation: u32,
}

impl ReactionArt {
    /// Whether `emoji` has to be asked for. An ask whose request is gone
    /// (`live` says so) is asked again.
    pub fn needs(&self, emoji: &str, live: impl Fn(RequestId) -> bool) -> bool {
        match self.lookups.get(emoji) {
            None => true,
            Some(Lookup::Asked(request)) => !live(*request),
            Some(Lookup::Known(_) | Lookup::Failed) => false,
        }
    }

    pub fn asked(&mut self, emoji: &str, request: RequestId) {
        self.lookups
            .insert(emoji.to_string(), Lookup::Asked(request));
    }

    pub fn answered(&mut self, request: Option<RequestId>, stickers: ReactionStickers) {
        self.finish(request, Lookup::Known(Box::new(stickers)));
    }

    pub fn failed(&mut self, request: Option<RequestId>) {
        self.finish(request, Lookup::Failed);
    }

    fn finish(&mut self, request: Option<RequestId>, outcome: Lookup) {
        let asked = self
            .lookups
            .values_mut()
            .find(|lookup| matches!(lookup, Lookup::Asked(id) if Some(*id) == request));
        if let Some(lookup) = asked {
            *lookup = outcome;
        }
    }

    pub fn stickers(&self, emoji: &str) -> Option<&ReactionStickers> {
        match self.lookups.get(emoji) {
            Some(Lookup::Known(stickers)) => Some(stickers),
            _ => None,
        }
    }

    /// `choice` was just added to the message: its chip plays once, when it
    /// is next drawn.
    pub fn added(&mut self, chat_id: ChatId, message_id: MessageId, choice: ReactionChoice) {
        if self.plays.len() >= MAX_PLAYS {
            self.plays.clear();
        }
        self.last_generation = self.last_generation.wrapping_add(1);
        self.plays.insert(
            (chat_id, message_id, choice),
            Play {
                generation: self.last_generation,
                stage: Cell::new(PlayStage::Due),
            },
        );
    }

    /// The play the chip is on, `None` when it rests. `head_known` says
    /// whether the player still holds the head of a generation.
    pub fn play(
        &self,
        chat_id: ChatId,
        message_id: MessageId,
        choice: &ReactionChoice,
        head_known: impl Fn(u32) -> bool,
    ) -> Option<u32> {
        let play = self.plays.get(&(chat_id, message_id, choice.clone()))?;
        let known = head_known(play.generation);
        if known {
            play.stage.set(PlayStage::Started);
        }
        (known || play.stage.get() == PlayStage::Due).then_some(play.generation)
    }
}

impl Session {
    /// The standard reactions under the shown messages whose stickers have
    /// to be asked for, each once.
    pub fn reaction_emoji_to_fetch(&self) -> Vec<String> {
        let mut wanted: Vec<&str> = self
            .shown_messages()
            .filter_map(|message| message.interaction_info.as_ref()?.reactions.as_ref())
            .flat_map(|reactions| &reactions.reactions)
            .filter_map(|reaction| match &reaction.reaction_type {
                ReactionType::Emoji { emoji } => Some(emoji.as_str()),
                _ => None,
            })
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        wanted
            .into_iter()
            .filter(|emoji| {
                self.stickers
                    .reaction_art
                    .needs(emoji, |request| self.requests.get(request).is_some())
            })
            .map(str::to_string)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: ChatId = ChatId(1);
    const MESSAGE: MessageId = MessageId(2);

    fn thumb() -> ReactionChoice {
        ReactionChoice::Emoji("👍".into())
    }

    #[test]
    fn an_added_reaction_plays_until_its_head_is_gone() {
        let mut art = ReactionArt::default();
        assert_eq!(art.play(CHAT, MESSAGE, &thumb(), |_| false), None);
        art.added(CHAT, MESSAGE, thumb());
        // Not drawn yet (off screen): still due.
        let first = art.play(CHAT, MESSAGE, &thumb(), |_| false);
        assert!(first.is_some());
        assert_eq!(art.play(CHAT, MESSAGE, &thumb(), |_| false), first);
        // The player has it; once it forgets the head the chip rests.
        assert_eq!(art.play(CHAT, MESSAGE, &thumb(), |_| true), first);
        assert_eq!(art.play(CHAT, MESSAGE, &thumb(), |_| false), None);
        // Adding it again plays it again, from a new head.
        art.added(CHAT, MESSAGE, thumb());
        let second = art.play(CHAT, MESSAGE, &thumb(), |_| false);
        assert!(second.is_some() && second != first);
    }

    #[test]
    fn lookups_match_their_request_and_a_lost_one_is_asked_again() {
        let mut art = ReactionArt::default();
        assert!(art.needs("👍", |_| true));
        art.asked("👍", RequestId(7));
        assert!(!art.needs("👍", |_| true));
        assert!(art.needs("👍", |_| false));
        art.answered(Some(RequestId(8)), ReactionStickers::default());
        assert!(art.stickers("👍").is_none());
        art.answered(Some(RequestId(7)), ReactionStickers::default());
        assert!(art.stickers("👍").is_some());
        art.asked("❤", RequestId(9));
        art.failed(Some(RequestId(9)));
        assert!(!art.needs("❤", |_| false));
    }
}
