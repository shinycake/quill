//! The order of a message's reaction chips (Telegram Desktop
//! `InlineList::layoutButtons`).
#![deny(clippy::indexing_slicing)]

use crate::telegram::envelope::{MessageReaction, ReactionType};
use std::cmp::Reverse;

/// Most reacted first, not counting your own so that a click moves no chip;
/// equal ones in the order of the account's reactions, `known`.
pub fn sort_chips(chips: &mut [&MessageReaction], known: &[String]) {
    chips.sort_by_key(|chip| {
        let others = i64::from(chip.total_count) - i64::from(chip.is_chosen);
        let place = match &chip.reaction_type {
            ReactionType::Emoji { emoji } => known.iter().position(|k| k == emoji),
            _ => None,
        };
        (Reverse(others), place.unwrap_or(known.len()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chip(emoji: &str, count: i32, chosen: bool) -> MessageReaction {
        MessageReaction {
            reaction_type: ReactionType::Emoji {
                emoji: emoji.into(),
            },
            total_count: count,
            is_chosen: chosen,
            recent_senders: Vec::new(),
        }
    }

    fn order(chips: &[MessageReaction]) -> Vec<String> {
        let mut chips: Vec<&MessageReaction> = chips.iter().collect();
        sort_chips(&mut chips, &["👍".into(), "❤".into(), "🔥".into()]);
        chips
            .iter()
            .filter_map(|c| c.reaction_type.emoji_text().map(str::to_string))
            .collect()
    }

    #[test]
    fn your_own_reaction_moves_no_chip() {
        let before = [chip("👍", 2, false), chip("❤", 2, false)];
        let after = [chip("❤", 3, true), chip("👍", 2, false)];
        assert_eq!(order(&before), ["👍", "❤"]);
        assert_eq!(order(&after), ["👍", "❤"]);
        let more = [chip("👍", 1, false), chip("🔥", 4, false)];
        assert_eq!(order(&more), ["🔥", "👍"]);
    }
}
