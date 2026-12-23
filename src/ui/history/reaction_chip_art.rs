//! What a reaction chip draws (Telegram Desktop `history_view_reactions.cpp`
//! and `reaction_fly_animation.cpp`): a standard reaction is the first frame
//! of its `center_animation`, played once when added; a custom emoji loops.
#![deny(clippy::indexing_slicing)]

use super::reaction_flight::{ReactionFlight, landing_spot};
use super::*;
use crate::ui::sticker_player::{HeadId, Part, StickerView, ViewAsk};
use quill::ids::{ChatId, FileId, MessageId};
use quill::power_saving;
use quill::reaction_art::PlayMark;
use quill::state::ReactionChoice;
use quill::sticker_playback::player::{PlayMode, Rest};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// The glyph's place in the chip (`reactionInlineSize`).
pub(super) const GLYPH_BOX: f32 = 18.;
/// `reactionInlineImage`: the center animation is drawn larger than its
/// place, since the sticker has a wide transparent margin.
const CENTER_SIDE: f32 = 32.;
/// Half of it for the `select_animation` stand-in (`fromSelectAnimation`).
const SELECT_SIDE: f32 = 16.;
const FIRST_FRAME: PlayMode = PlayMode::At(Duration::ZERO);
/// The around animation, twice the center one (`ReactionFlyAnimation`
/// resolves it at `size * 2`).
const AROUND_SIDE: f32 = CENTER_SIDE * 2.;
/// `AdjustCustomEmojiSize(emojiSize)`.
pub(super) const CUSTOM_SIDE: f32 = 20.;

/// What one chip draws, and the side it is drawn at.
pub(in crate::ui) struct ChipArt {
    pub(super) draw: ChipDraw,
    pub(super) side: f32,
    /// The effect bursting around the chip while an add plays.
    pub(super) around: Option<StickerView>,
}

pub(super) enum ChipDraw {
    /// The animation layer draws it, ticking while it moves. `mark` is told
    /// when a one-time play is painted.
    Moving {
        view: StickerView,
        mark: Option<PlayMark>,
    },
    /// The picked emoji is on its way: nothing yet.
    Awaiting {
        flight: ReactionFlight,
        picture: Option<Arc<RenderImage>>,
    },
    /// Its first frame, a picture like any other: at rest it costs nothing.
    Still(Arc<RenderImage>),
}

/// The chips of one message that have art ready, by choice. The others draw
/// the emoji.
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

/// The play head of the effect around a chip, one for each add.
pub(super) fn around_head(
    chat_id: ChatId,
    message_id: MessageId,
    emoji: &str,
    generation: u32,
) -> HeadId {
    HeadId::of(
        Part::Chat,
        (
            "reaction-around",
            chat_id.0,
            message_id.0,
            emoji,
            generation,
        ),
    )
}

/// `view` over the chip, drawn only while it plays (tdesktop paints the
/// effect only while it animates).
fn burst(name: String, view: StickerView) -> Div {
    let inset = px((GLYPH_BOX - AROUND_SIDE) / 2.);
    let fps = view.clone();
    div()
        .debug_selector(move || format!("{name}-around"))
        .absolute()
        .top(inset)
        .left(inset)
        .size(px(AROUND_SIDE))
        .child(
            crate::ui::anim_layer::driven_painter(
                move || fps.fps(),
                move |bounds, window, _| {
                    if view.progress().is_none_or(|(at, total)| at < total) {
                        view.paint(bounds, window);
                    }
                },
            )
            .size_full(),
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
                    // Fetched ahead, so the first add already has it.
                    let effects = !still && !power_saving::on(power_saving::Flag::ChatEffects);
                    let around = stickers.around.as_ref().filter(|_| effects);
                    if let Some(around) = around {
                        self.sticker_path(around.file_id, cx);
                    }
                    let mut burst = None;
                    let head =
                        |generation| reaction_head(message.chat_id, message.id, emoji, generation);
                    // Also kept while it plays, for when it is over.
                    let rest = self.reaction_still(
                        ViewAsk::sticker(file, item.format, head(0), FIRST_FRAME, side),
                        cx,
                    );
                    if still {
                        art.skip(message.chat_id, message.id, &choice);
                    }
                    if let Some(flight) = self.flight_to(message.chat_id, message.id, &choice) {
                        // The play stays due until it lands.
                        let draw = ChipDraw::Awaiting {
                            flight,
                            picture: rest,
                        };
                        out.insert(
                            choice,
                            ChipArt {
                                draw,
                                side,
                                around: None,
                            },
                        );
                        continue;
                    }
                    let playing = art
                        .play(message.chat_id, message.id, &choice, |generation| {
                            self.players
                                .stickers
                                .head_known(head(generation), file.0)
                                .is_some()
                        })
                        .filter(|_| !still)
                        // Both played through: back to the picture.
                        .filter(|(generation, _)| {
                            let over = |head: HeadId, file: FileId| {
                                self.players
                                    .stickers
                                    .head_progress(head, file.0)
                                    .is_some_and(|(at, total)| at >= total)
                            };
                            let around_head =
                                around_head(message.chat_id, message.id, emoji, *generation);
                            !over(head(*generation), file)
                                || around.is_some_and(|around| !over(around_head, around.file_id))
                        })
                        .and_then(|(generation, mark)| {
                            let mode = PlayMode::Once(Rest::First);
                            let ask =
                                ViewAsk::sticker(file, item.format, head(generation), mode, side);
                            let view = self.sticker_view(ask, cx)?;
                            burst = around.and_then(|around| {
                                let head =
                                    around_head(message.chat_id, message.id, emoji, generation);
                                let ask = ViewAsk::sticker(
                                    around.file_id,
                                    around.format,
                                    head,
                                    PlayMode::Once(Rest::Last),
                                    AROUND_SIDE,
                                );
                                self.sticker_view(ask, cx)
                            });
                            Some(ChipDraw::Moving {
                                view,
                                mark: Some(mark),
                            })
                        });
                    playing
                        .or_else(|| rest.map(ChipDraw::Still))
                        .map(|draw| ChipArt {
                            draw,
                            side,
                            around: burst,
                        })
                }
                ReactionChoice::CustomEmoji(id) => {
                    let Some(item) = session.stickers.emoji.custom_emoji_stickers.lookup(*id)
                    else {
                        continue;
                    };
                    let head = HeadId::of(Part::Chat, ("reaction-emoji", *id));
                    let ask = ViewAsk::emoji(
                        item.file_id,
                        item.format,
                        head,
                        self.sticker_mode(),
                        CUSTOM_SIDE,
                    );
                    let rest = self.reaction_still(
                        ViewAsk {
                            head: HeadId::of(Part::Chat, ("reaction-emoji-still", *id)),
                            ..ask
                        },
                        cx,
                    );
                    if let Some(flight) = self.flight_to(message.chat_id, message.id, &choice) {
                        let draw = ChipDraw::Awaiting {
                            flight,
                            picture: rest,
                        };
                        out.insert(
                            choice,
                            ChipArt {
                                draw,
                                side: CUSTOM_SIDE,
                                around: None,
                            },
                        );
                        continue;
                    }
                    let looping = (!still)
                        .then(|| self.sticker_view(ask, cx))
                        .flatten()
                        .map(|view| ChipDraw::Moving { view, mark: None });
                    looping
                        .or_else(|| rest.map(ChipDraw::Still))
                        .map(|draw| ChipArt {
                            draw,
                            side: CUSTOM_SIDE,
                            around: None,
                        })
                }
            };
            if let Some(art) = art {
                out.insert(choice, art);
            }
        }
        out
    }

    /// The first frame of `ask`'s sticker, kept for the session once drawn.
    fn reaction_still(&self, ask: ViewAsk, cx: &mut Context<QuillApp>) -> Option<Arc<RenderImage>> {
        let account = self.session()?.account.clone();
        let window = self.windows.scope;
        let key = (account, ask.file, ask.key(window).edge);
        if let Some(frame) = self
            .players
            .reaction_stills
            .try_borrow_mut()
            .ok()
            .and_then(|mut stills| stills.get(&key))
        {
            return Some(frame);
        }
        let frame = self.sticker_still(ask, cx)?;
        if let Ok(mut stills) = self.players.reaction_stills.try_borrow_mut() {
            stills.keep(key, frame.clone());
        }
        Some(frame)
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
    let around = art.around.clone().map(|view| burst(name.clone(), view));
    let place = div()
        .debug_selector(move || name)
        .absolute()
        .top(inset)
        .left(inset)
        .size(px(art.side));
    cell.child(match &art.draw {
        ChipDraw::Moving { view, mark } => place
            .children(mark.clone().map(|mark| {
                // Painted only when the row is on screen.
                canvas(|_, _, _| {}, move |_, _, _, _| mark.drawn())
                    .absolute()
                    .size_full()
            }))
            .child(crate::ui::anim_layer::frames(view.clone()).size_full()),
        ChipDraw::Awaiting { flight, picture } => {
            place.child(landing_spot(flight.clone(), picture.clone()))
        }
        ChipDraw::Still(frame) => place.child(img(ImageSource::Render(frame.clone())).size_full()),
    })
    // Over the glyph.
    .children(around)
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
