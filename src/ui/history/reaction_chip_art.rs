//! What a reaction chip draws (Telegram Desktop `history_view_reactions.cpp`
//! and `reaction_fly_animation.cpp`): a standard reaction is the first frame
//! of its `center_animation`, played once when added; a custom emoji loops.
#![deny(clippy::indexing_slicing)]

use super::*;
use crate::ui::sticker_player::{HeadId, Part, StickerView, ViewAsk};
use quill::ids::{ChatId, MessageId};
use quill::power_saving;
use quill::state::ReactionChoice;
use quill::sticker_playback::player::{PlayMode, Rest};
use std::collections::HashMap;
use std::time::Duration;

/// The glyph's place in the chip (`reactionInlineSize`).
pub(super) const GLYPH_BOX: f32 = 18.;
/// `reactionInlineImage`: the center animation is drawn larger than its
/// place, since the sticker has a wide transparent margin.
const CENTER_SIDE: f32 = 32.;
/// Half of it for the `select_animation` stand-in (`fromSelectAnimation`).
const SELECT_SIDE: f32 = 16.;
/// `AdjustCustomEmojiSize(emojiSize)`.
pub(super) const CUSTOM_SIDE: f32 = 20.;

/// One chip's animation and the side it is drawn at.
pub(in crate::ui) struct ChipArt {
    pub(super) view: StickerView,
    pub(super) side: f32,
}

/// The chips of one message that have their animation ready, by choice.
/// The others draw a still or the emoji.
pub(in crate::ui) type ReactionChipArt = HashMap<ReactionChoice, ChipArt>;

/// The play head of a standard reaction's chip: a new one for each add
/// (`generation`), and 0 for the chip at rest.
pub(super) fn reaction_head(
    chat_id: ChatId,
    message_id: MessageId,
    emoji: &str,
    generation: u32,
) -> HeadId {
    HeadId::of(
        Part::Chat,
        ("reaction", chat_id.0, message_id.0, emoji, generation),
    )
}

impl QuillApp {
    pub(in crate::ui) fn reaction_chip_art(
        &self,
        message: &HistoryMessage,
        cx: &mut Context<QuillApp>,
    ) -> ReactionChipArt {
        let mut out = ReactionChipArt::new();
        let Some(session) = self.session() else {
            return out;
        };
        // Still chips: reduced motion, and "Animated emoji" in chats off.
        let still = cx.reduce_motion() || power_saving::on(power_saving::Flag::EmojiChat);
        for chip in message.reaction_chips() {
            let Some(choice) = ReactionChoice::from_type(&chip.reaction_type) else {
                continue;
            };
            let art = match &choice {
                ReactionChoice::Emoji(emoji) => {
                    let art = &session.stickers.reaction_art;
                    let Some(stickers) = art.stickers(emoji) else {
                        continue;
                    };
                    let Some((item, side)) = stickers
                        .center
                        .as_ref()
                        .map(|item| (item, CENTER_SIDE))
                        .or_else(|| stickers.select.as_ref().map(|item| (item, SELECT_SIDE)))
                    else {
                        continue;
                    };
                    let file = item.file_id;
                    let head =
                        |generation| reaction_head(message.chat_id, message.id, emoji, generation);
                    let play = (!still)
                        .then(|| {
                            art.play(message.chat_id, message.id, &choice, |generation| {
                                self.players.stickers.head_known(head(generation), file.0)
                                    == Some(true)
                            })
                        })
                        .flatten();
                    let (head, mode) = match play {
                        Some(generation) => (head(generation), PlayMode::Once(Rest::First)),
                        None => (head(0), PlayMode::At(Duration::ZERO)),
                    };
                    let ask = ViewAsk::sticker(file, item.format, head, mode, side);
                    self.sticker_view(ask, cx)
                        .map(|view| ChipArt { view, side })
                }
                ReactionChoice::CustomEmoji(id) => {
                    let Some(item) = session.stickers.emoji.custom_emoji_stickers.lookup(*id)
                    else {
                        continue;
                    };
                    let head = HeadId::of(Part::Chat, ("reaction-emoji", *id));
                    let mode = if still {
                        PlayMode::At(Duration::ZERO)
                    } else {
                        self.sticker_mode()
                    };
                    let ask = ViewAsk::emoji(item.file_id, item.format, head, mode, CUSTOM_SIDE);
                    self.sticker_view(ask, cx).map(|view| ChipArt {
                        view,
                        side: CUSTOM_SIDE,
                    })
                }
            };
            if let Some(art) = art {
                out.insert(choice, art);
            }
        }
        out
    }
}

/// A chip's glyph in its [`GLYPH_BOX`]: the animation when ready, else
/// `fallback`.
pub(super) fn chip_glyph(
    name: String,
    art: Option<&ChipArt>,
    fallback: impl FnOnce() -> AnyElement,
) -> Div {
    let cell = div()
        .flex_none()
        .relative()
        .size(px(GLYPH_BOX))
        .flex()
        .items_center()
        .justify_center();
    let Some(art) = art else {
        return cell.child(fallback());
    };
    let inset = px((GLYPH_BOX - art.side) / 2.);
    cell.child(
        div()
            .debug_selector(move || name)
            .absolute()
            .top(inset)
            .left(inset)
            .size(px(art.side))
            .child(crate::ui::anim_layer::frames(art.view.clone()).size_full()),
    )
}

impl QuillApp {
    /// [`Self::reaction_chip_art`] for the album item whose reactions show
    /// under the album.
    pub(in crate::ui) fn album_reaction_chip_art(
        &self,
        messages: &[&HistoryMessage],
        cx: &mut Context<QuillApp>,
    ) -> ReactionChipArt {
        super::reaction_chip_row::album_reactions_owner(messages)
            .map(|owner| self.reaction_chip_art(owner, cx))
            .unwrap_or_default()
    }
}
