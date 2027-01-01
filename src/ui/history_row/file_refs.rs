//! Allocation-free, exhaustive file-reference walker for [`HistoryRow`].
//!
//! Every enum match in this module is exhaustive (no `_ =>` wildcards) so any
//! future `MessageContent`, `ServiceAction`, `RichBlock`, `LinkPreviewKind`,
//! `TextEntityKind`, `ReactionType`, `PollOptionMedia`, `DiceState`, or
//! `MessageSender` variant carrying a file, thumbnail, avatar, or custom emoji
//! must be classified at compile time.
#![deny(clippy::indexing_slicing)]

use super::HistoryRow;
use quill::ids::FileId;
use quill::rich::RichBlock;
use quill::state::{HistoryMessage, Session};
use quill::telegram::envelope::{
    DiceState, GeoLocation, LinkPreviewKind, MessageContent, MessageSender, PhotoContent,
    PollOptionMedia, ReactionType, ServiceAction, StickerContent, StickerItem, effective_content,
};
use quill::text::{TextEntity, TextEntityKind};

impl HistoryRow {
    /// Whether any file displayed by this row (media, thumbs, stickers, custom
    /// emoji, map tiles, story preview, reply thumbnail, fact-check entities,
    /// unread reactions, reaction/replier avatars, or sender avatar) matches
    /// `matches`. Runs allocation-free for targeted remeasure checks.
    pub(crate) fn references_file(
        &self,
        session: Option<&Session>,
        matches: &impl Fn(i32) -> bool,
    ) -> bool {
        let chrome = self.chrome();
        if let Some(reply) = chrome.reply_header.as_ref()
            && (reply.thumb.iter().any(|&id| file_matches(id, matches))
                || reply
                    .background_emoji
                    .is_some_and(|id| custom_emoji_matches(id, session, matches))
                || entities_reference_file(&reply.entities, session, matches))
        {
            return true;
        }
        if let Some(sender) = chrome.sender.as_ref()
            && sender
                .status
                .filter(|&id| id != 0)
                .is_some_and(|id| custom_emoji_matches(id, session, matches))
        {
            return true;
        }
        if let Some(sender) = self.first_message().and_then(|m| m.sender)
            && sender_avatar_matches(sender, session, matches)
        {
            return true;
        }
        self.messages()
            .iter()
            .any(|message| message_references_file(message, session, matches))
    }
}

fn file_matches(id: FileId, matches: &impl Fn(i32) -> bool) -> bool {
    id.0 != 0 && matches(id.0)
}

fn sender_avatar_matches(
    sender: MessageSender,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    match sender {
        MessageSender::User { user_id } => session
            .and_then(|s| s.user(user_id))
            .is_some_and(|u| u.photo_small_file_id != 0 && matches(u.photo_small_file_id)),
        MessageSender::Chat { chat_id } => session
            .and_then(|s| s.chats.get(&chat_id))
            .and_then(|c| c.photo_file_id)
            .is_some_and(|id| id != 0 && matches(id)),
    }
}

fn custom_emoji_matches(
    custom_emoji_id: i64,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    if custom_emoji_id == 0 {
        return false;
    }
    let Some(sticker) = session.and_then(|s| {
        s.stickers
            .emoji
            .custom_emoji_stickers
            .lookup(custom_emoji_id)
    }) else {
        return false;
    };
    sticker
        .display_file_id()
        .is_some_and(|id| file_matches(id, matches))
        || file_matches(sticker.file_id, matches)
        || sticker
            .thumb_file_id
            .is_some_and(|id| file_matches(id, matches))
}

fn entities_reference_file(
    entities: &[TextEntity],
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    entities.iter().any(|entity| match entity.kind {
        TextEntityKind::CustomEmoji { custom_emoji_id } => {
            custom_emoji_matches(custom_emoji_id, session, matches)
        }
        TextEntityKind::Url
        | TextEntityKind::TextUrl { .. }
        | TextEntityKind::Bold
        | TextEntityKind::Italic
        | TextEntityKind::Underline
        | TextEntityKind::Strikethrough
        | TextEntityKind::Spoiler
        | TextEntityKind::Code
        | TextEntityKind::Pre
        | TextEntityKind::PreCode { .. }
        | TextEntityKind::BlockQuote
        | TextEntityKind::ExpandableBlockQuote
        | TextEntityKind::Mention
        | TextEntityKind::MentionName { .. }
        | TextEntityKind::Hashtag
        | TextEntityKind::Cashtag
        | TextEntityKind::BotCommand
        | TextEntityKind::EmailAddress
        | TextEntityKind::PhoneNumber
        | TextEntityKind::BankCardNumber
        | TextEntityKind::TonAddress
        | TextEntityKind::MediaTimestamp { .. }
        | TextEntityKind::DateTime { .. } => false,
    })
}

fn reaction_type_references_file(
    reaction: &ReactionType,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    match reaction {
        ReactionType::CustomEmoji { custom_emoji_id } => {
            custom_emoji_matches(*custom_emoji_id, session, matches)
        }
        ReactionType::Emoji { .. } | ReactionType::Paid | ReactionType::Unknown => false,
    }
}

fn photo_references_file(photo: &PhotoContent, matches: &impl Fn(i32) -> bool) -> bool {
    photo
        .sizes
        .iter()
        .any(|size| file_matches(size.file_id, matches))
}

fn sticker_references_file(sticker: &StickerContent, matches: &impl Fn(i32) -> bool) -> bool {
    file_matches(sticker.file_id, matches)
        || sticker
            .thumb_file_id
            .is_some_and(|id| file_matches(id, matches))
        || sticker
            .premium_animation()
            .is_some_and(|id| file_matches(id, matches))
}

fn sticker_item_references_file(sticker: &StickerItem, matches: &impl Fn(i32) -> bool) -> bool {
    file_matches(sticker.file_id, matches)
        || sticker
            .thumb_file_id
            .is_some_and(|id| file_matches(id, matches))
        || sticker
            .premium_animation()
            .is_some_and(|id| file_matches(id, matches))
}

fn map_thumb_matches(
    location: &GeoLocation,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    session
        .and_then(|s| s.media.map_thumbs.file_id(location))
        .is_some_and(|id| id != 0 && matches(id))
}

fn rich_block_references_file(
    block: &RichBlock,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    match block {
        RichBlock::Paragraph { entities, .. } | RichBlock::Heading { entities, .. } => {
            entities_reference_file(entities, session, matches)
        }
        RichBlock::Collapsible {
            header_entities,
            body_entities,
            ..
        } => {
            entities_reference_file(header_entities, session, matches)
                || entities_reference_file(body_entities, session, matches)
        }
        RichBlock::List { items, .. } => items
            .iter()
            .any(|item| entities_reference_file(&item.entities, session, matches)),
        RichBlock::WithMedia(block) => {
            rich_block_references_file(block.text.text_block(), session, matches)
                || block.placed.iter().any(|placed| {
                    entities_reference_file(&placed.media.caption_entities, session, matches)
                        || placed
                            .media
                            .items()
                            .iter()
                            .any(|item| content_references_file(&item.content, session, matches))
                })
        }
        RichBlock::Document { .. }
        | RichBlock::Photo { .. }
        | RichBlock::Video { .. }
        | RichBlock::Table { .. }
        | RichBlock::ButtonRow { .. }
        | RichBlock::Divider
        | RichBlock::Empty
        | RichBlock::Unsupported { .. } => false,
    }
}

fn service_action_references_file(
    action: &ServiceAction,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    match action {
        ServiceAction::ChatPhoto {
            photo, animation, ..
        } => {
            photo
                .as_ref()
                .is_some_and(|p| photo_references_file(p, matches))
                || animation.is_some_and(|a| {
                    file_matches(a.file_id, matches)
                        || a.small_file_id.is_some_and(|id| file_matches(id, matches))
                })
        }
        ServiceAction::SuggestProfilePhoto { photo, .. } => photo
            .as_ref()
            .is_some_and(|p| photo_references_file(p, matches)),
        ServiceAction::TopicEdited {
            icon_custom_emoji_id,
            ..
        } => custom_emoji_matches(*icon_custom_emoji_id, session, matches),
        ServiceAction::PaidMedia { unlocked, .. } => unlocked
            .iter()
            .any(|item| content_references_file(item, session, matches)),
        ServiceAction::WithCard { action, card } => {
            service_action_references_file(action, session, matches)
                || card
                    .sticker
                    .as_ref()
                    .is_some_and(|s| sticker_references_file(s, matches))
        }
        ServiceAction::Story {
            poster_chat_id,
            story_id,
            ..
        } => session
            .and_then(|s| s.story_preview(*poster_chat_id, *story_id))
            .is_some_and(|preview| {
                preview
                    .picture_ids
                    .iter()
                    .any(|&id| file_matches(id, matches))
            }),
        ServiceAction::ChatCreate { .. }
        | ServiceAction::ChatTitle { .. }
        | ServiceAction::ChatPhotoDeleted
        | ServiceAction::OwnerLeft { .. }
        | ServiceAction::OwnerChanged { .. }
        | ServiceAction::ProtectedToggled { .. }
        | ServiceAction::ProtectedDisableRequested { .. }
        | ServiceAction::AddMembers { .. }
        | ServiceAction::DeleteMember { .. }
        | ServiceAction::JoinByLink
        | ServiceAction::JoinByRequest
        | ServiceAction::YouJoinedChannel
        | ServiceAction::NewBotThread
        | ServiceAction::ThreadDivider { .. }
        | ServiceAction::UpgradedTo
        | ServiceAction::UpgradedFrom { .. }
        | ServiceAction::Pin { .. }
        | ServiceAction::Background { .. }
        | ServiceAction::Theme { .. }
        | ServiceAction::Boost { .. }
        | ServiceAction::TopicCreated { .. }
        | ServiceAction::TopicClosed { .. }
        | ServiceAction::TopicHidden { .. }
        | ServiceAction::SuggestBirthdate { .. }
        | ServiceAction::Custom { .. }
        | ServiceAction::GameScore { .. }
        | ServiceAction::ManagedBotCreated { .. }
        | ServiceAction::PaymentRefunded { .. }
        | ServiceAction::GiftedPremium { .. }
        | ServiceAction::PremiumGiftCode { .. }
        | ServiceAction::GiveawayCreated { .. }
        | ServiceAction::Giveaway { .. }
        | ServiceAction::GiveawayCompleted { .. }
        | ServiceAction::GiveawayWinners { .. }
        | ServiceAction::GiftedStars { .. }
        | ServiceAction::GiftedGrams { .. }
        | ServiceAction::GiveawayPrizeStars { .. }
        | ServiceAction::Gift { .. }
        | ServiceAction::UpgradedGift { .. }
        | ServiceAction::RefundedUpgradedGift { .. }
        | ServiceAction::GiftOffer { .. }
        | ServiceAction::GiftOnChainOffer { .. }
        | ServiceAction::BotInvite { .. }
        | ServiceAction::GiftOfferRejected { .. }
        | ServiceAction::PaidMessagesRefunded { .. }
        | ServiceAction::PaidMessagePriceChanged { .. }
        | ServiceAction::DirectMessagePriceChanged { .. }
        | ServiceAction::UnpaidMessagesAllowedByLink
        | ServiceAction::ChecklistDone { .. }
        | ServiceAction::ChecklistAdded { .. }
        | ServiceAction::PollOptionAdded { .. }
        | ServiceAction::PollOptionDeleted { .. }
        | ServiceAction::SuggestedPostApprovalFailed
        | ServiceAction::SuggestedPostApproved
        | ServiceAction::SuggestedPostDeclined
        | ServiceAction::SuggestedPostPaid { .. }
        | ServiceAction::SuggestedPostRefunded { .. }
        | ServiceAction::ContactRegistered
        | ServiceAction::UsersShared { .. }
        | ServiceAction::ChatShared { .. }
        | ServiceAction::BotWriteAccess { .. }
        | ServiceAction::WebAppDataSent { .. }
        | ServiceAction::WebAppDataReceived { .. }
        | ServiceAction::PassportSent { .. }
        | ServiceAction::PassportReceived
        | ServiceAction::Proximity { .. }
        | ServiceAction::VideoChatScheduled { .. }
        | ServiceAction::VideoChatStarted
        | ServiceAction::VideoChatEnded { .. }
        | ServiceAction::VideoChatInvite { .. }
        | ServiceAction::Expired(_)
        | ServiceAction::StakeDice { .. }
        | ServiceAction::TonWalletTransfer(_)
        | ServiceAction::TonConnectRequest(_) => false,
    }
}

fn content_references_file(
    content: &MessageContent,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    match content {
        MessageContent::Photo(photo) => {
            photo_references_file(photo, matches)
                || entities_reference_file(&photo.caption_entities, session, matches)
        }
        MessageContent::Document(doc) => {
            file_matches(doc.file_id, matches)
                || doc
                    .thumbnail
                    .as_ref()
                    .is_some_and(|thumb| file_matches(thumb.file_id, matches))
                || entities_reference_file(&doc.caption_entities, session, matches)
        }
        MessageContent::Sticker(sticker) => sticker_references_file(sticker, matches),
        MessageContent::Animation(anim) => {
            file_matches(anim.file_id, matches)
                || anim
                    .thumb_file_id()
                    .is_some_and(|id| file_matches(id, matches))
                || entities_reference_file(&anim.caption_entities, session, matches)
        }
        MessageContent::Video(video) => {
            file_matches(video.file_id, matches)
                || video
                    .thumb_file_id()
                    .is_some_and(|id| file_matches(id, matches))
                || video
                    .alternatives
                    .iter()
                    .any(|alt| file_matches(alt.file_id, matches))
                || entities_reference_file(&video.caption_entities, session, matches)
        }
        MessageContent::VideoNote(note) => {
            file_matches(note.file_id, matches)
                || note
                    .thumb_file_id()
                    .is_some_and(|id| file_matches(id, matches))
        }
        MessageContent::VoiceNote(note) => {
            file_matches(note.file_id, matches)
                || entities_reference_file(&note.caption_entities, session, matches)
        }
        MessageContent::Audio(audio) => {
            file_matches(audio.file_id, matches)
                || audio
                    .album_cover_thumbnail
                    .as_ref()
                    .is_some_and(|thumb| file_matches(thumb.file_id, matches))
                || audio
                    .external_album_covers
                    .iter()
                    .any(|thumb| file_matches(thumb.file_id, matches))
                || entities_reference_file(&audio.caption_entities, session, matches)
        }
        MessageContent::Text(text) => {
            entities_reference_file(&text.entities, session, matches)
                || text.animated.as_ref().is_some_and(|anim| {
                    sticker_item_references_file(&anim.sticker, matches)
                        || anim.sound.is_some_and(|id| file_matches(id, matches))
                })
                || text.link_preview.as_ref().is_some_and(|preview| {
                    preview
                        .photo
                        .as_ref()
                        .is_some_and(|photo| photo_references_file(photo, matches))
                        || match &preview.kind {
                            LinkPreviewKind::Album { thumbnails } => thumbnails
                                .iter()
                                .any(|photo| photo_references_file(photo, matches)),
                            LinkPreviewKind::Background(_) | LinkPreviewKind::Theme(_) => preview
                                .kind
                                .picture_files()
                                .iter()
                                .any(|&id| file_matches(id, matches)),
                            LinkPreviewKind::TextCompositionStyle { custom_emoji_id } => {
                                custom_emoji_matches(*custom_emoji_id, session, matches)
                            }
                            LinkPreviewKind::Plain
                            | LinkPreviewKind::EmbeddedPlayer { .. }
                            | LinkPreviewKind::GiftAuction { .. } => false,
                        }
                })
        }
        MessageContent::Poll(poll) => poll.poll.options.iter().any(|opt| {
            entities_reference_file(&opt.entities, session, matches)
                || opt.media.as_ref().is_some_and(|media| match media {
                    PollOptionMedia::Photo(photo) => photo_references_file(photo, matches),
                    PollOptionMedia::Video(video) => {
                        file_matches(video.file_id, matches)
                            || video
                                .thumb_file_id
                                .is_some_and(|id| file_matches(id, matches))
                    }
                    PollOptionMedia::Animation(anim) => {
                        file_matches(anim.file_id, matches)
                            || anim
                                .thumb_file_id()
                                .is_some_and(|id| file_matches(id, matches))
                    }
                    PollOptionMedia::Sticker(sticker) => {
                        sticker_item_references_file(sticker, matches)
                    }
                    PollOptionMedia::Link { photo, .. } => photo
                        .as_ref()
                        .is_some_and(|photo| photo_references_file(photo, matches)),
                    PollOptionMedia::Location(loc)
                    | PollOptionMedia::Venue { location: loc, .. } => {
                        map_thumb_matches(loc, session, matches)
                    }
                })
        }),
        MessageContent::Location(loc) => map_thumb_matches(&loc.location, session, matches),
        MessageContent::Venue(venue) => map_thumb_matches(&venue.location, session, matches),
        MessageContent::Dice(dice) => match &dice.state {
            DiceState::Rolling { initial } => initial.as_ref().is_some_and(|stickers| {
                stickers
                    .layers()
                    .iter()
                    .any(|layer| sticker_references_file(layer, matches))
            }),
            DiceState::Landed {
                initial, landing, ..
            } => {
                initial.as_ref().is_some_and(|stickers| {
                    stickers
                        .layers()
                        .iter()
                        .any(|layer| sticker_references_file(layer, matches))
                }) || landing.as_ref().is_some_and(|stickers| {
                    stickers
                        .layers()
                        .iter()
                        .any(|layer| sticker_references_file(layer, matches))
                })
            }
        },
        MessageContent::RichMessage(rich) => rich
            .blocks
            .iter()
            .any(|block| rich_block_references_file(block, session, matches)),
        MessageContent::Game(game) => {
            photo_references_file(&game.photo, matches)
                || entities_reference_file(&game.text.entities, session, matches)
        }
        MessageContent::Widget(widget) => {
            entities_reference_file(&widget.caption_entities, session, matches)
        }
        MessageContent::Action(action) => service_action_references_file(action, session, matches),
        MessageContent::Checklist(_)
        | MessageContent::Contact(_)
        | MessageContent::ChatTtlChanged { .. }
        | MessageContent::GroupCallInvitation { .. }
        | MessageContent::Call { .. }
        | MessageContent::ScreenshotTaken
        | MessageContent::ChatAddedToCommunity { .. }
        | MessageContent::ChatRemovedFromCommunity
        | MessageContent::ChatJoinFromCommunity { .. }
        | MessageContent::Invoice(_)
        | MessageContent::PaymentSuccessful(_)
        | MessageContent::PaymentReceived(_)
        | MessageContent::Unsupported { .. } => false,
    }
}

fn message_references_file(
    message: &HistoryMessage,
    session: Option<&Session>,
    matches: &impl Fn(i32) -> bool,
) -> bool {
    if content_references_file(
        effective_content(&message.content, message.ephemeral.as_ref()),
        session,
        matches,
    ) {
        return true;
    }
    if message
        .extras
        .fact_check
        .as_ref()
        .is_some_and(|fc| entities_reference_file(&fc.entities, session, matches))
    {
        return true;
    }
    if message
        .extras
        .unread_reactions
        .iter()
        .any(|reaction| reaction_type_references_file(reaction, session, matches))
    {
        return true;
    }
    message.interaction_info.as_ref().is_some_and(|info| {
        let reactions_match = info.reactions.as_ref().is_some_and(|reactions| {
            reactions.reactions.iter().any(|reaction| {
                reaction_type_references_file(&reaction.reaction_type, session, matches)
                    || reaction
                        .recent_senders
                        .iter()
                        .any(|&sender| sender_avatar_matches(sender, session, matches))
            }) || reactions
                .paid_reactors
                .iter()
                .filter_map(|reactor| reactor.sender)
                .any(|sender| sender_avatar_matches(sender, session, matches))
        });
        let repliers_match = info.reply_info.as_ref().is_some_and(|reply_info| {
            reply_info
                .recent_repliers
                .iter()
                .any(|&sender| sender_avatar_matches(sender, session, matches))
        });
        reactions_match || repliers_match
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{
        album_row, photo_content, single_row, single_row_from, test_message, text_content,
    };
    use quill::diagnostics::{DiagnosticSink, MemorySink};
    use quill::ids::{AccountKey, FileId};
    use quill::paid_reaction::PaidReactor;
    use quill::rich::{RichBlock, RichListItem};
    use quill::state::Session;
    use quill::telegram::client::copy_and_parse;
    use quill::telegram::envelope::{
        FactCheck, MessageContent, MessageInteractionInfo, MessageReaction, MessageReactions,
        MessageReplyInfo, MessageSender, ReactionType, RichMessageContent, ServiceAction,
        StickerFormat, StickerItem,
    };
    use quill::text::{TextEntity, TextEntityKind};
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    fn test_session_with_emoji_and_users() -> Session {
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let mut session = Session::new(AccountKey::primary(), sink.clone());
        session
            .stickers
            .emoji
            .custom_emoji_stickers
            .push(StickerItem {
                custom_emoji_id: Some(9001),
                id: 1,
                set_id: 1,
                emoji: "⭐".to_string(),
                width: 100,
                height: 100,
                format: StickerFormat::Webp,
                file_id: FileId(501),
                thumb_file_id: None,
                thumb_width: 0,
                thumb_height: 0,
                premium: None,
            });
        let seq = AtomicU64::new(1);
        for (uid, file_id) in [(31, 601), (32, 602), (33, 603)] {
            let json = format!(
                r#"{{"@type":"updateUser","user":{{"id":{uid},"first_name":"U{uid}","last_name":"","usernames":null,"phone_number":"","status":{{"@type":"userStatusEmpty"}},"profile_photo":{{"@type":"profilePhoto","id":1,"small":{{"@type":"file","id":{file_id},"size":0,"expected_size":0,"local":{{"@type":"localFile","path":"","can_be_downloaded":true,"can_delete":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0}},"remote":{{"@type":"remoteFile","id":"","is_uploading_active":false,"is_uploading_completed":false,"uploaded_size":0}}}},"big":{{"@type":"file","id":0,"size":0,"expected_size":0,"local":{{"@type":"localFile","path":"","can_be_downloaded":false,"can_delete":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0}},"remote":{{"@type":"remoteFile","id":"","is_uploading_active":false,"is_uploading_completed":false,"uploaded_size":0}}}},"minithumbnail":null,"has_animation":false,"is_personal":false}},"accent_color_id":0,"background_custom_emoji_id":0,"upgraded_gift_colors":null,"profile_accent_color_id":-1,"profile_background_custom_emoji_id":0,"emoji_status":null,"is_contact":false,"is_mutual_contact":false,"is_close_friend":false,"verification_status":null,"is_premium":false,"is_support":false,"restriction_info":null,"active_story_state":null,"restricts_new_chats":false,"paid_message_star_count":0,"have_access":true,"type":{{"@type":"userTypeRegular"}},"language_code":"","added_to_attachment_menu":false}}}}"#
            );
            if let Some(owned) = copy_and_parse(&json, &seq, &sink) {
                session.apply(owned);
            }
        }
        session
    }

    fn custom_emoji_entity(id: i64) -> TextEntity {
        TextEntity {
            utf8_start: 0,
            utf8_end: 1,
            kind: TextEntityKind::CustomEmoji {
                custom_emoji_id: id,
            },
        }
    }

    #[test]
    fn references_file_matches_media_and_albums() {
        let row = single_row(10, photo_content(777));
        assert!(row.references_file(None, &|fid| fid == 777));
        assert!(!row.references_file(None, &|fid| fid == 888));
        assert!(!row.references_file(None, &|fid| fid == 0));

        let album = album_row(&[11, 12, 13]);
        assert!(album.references_file(None, &|fid| fid == 12));
        assert!(!album.references_file(None, &|fid| fid == 99));
    }

    #[test]
    fn references_file_covers_rich_message_custom_emoji_slots() {
        let session = test_session_with_emoji_and_users();
        let blocks = [
            RichBlock::Paragraph {
                text: "x".to_string(),
                entities: vec![custom_emoji_entity(9001)],
                buttons: Vec::new(),
            },
            RichBlock::Heading {
                level: 1,
                text: "x".to_string(),
                entities: vec![custom_emoji_entity(9001)],
            },
            RichBlock::Collapsible {
                header: "x".to_string(),
                header_entities: vec![custom_emoji_entity(9001)],
                body: String::new(),
                body_entities: Vec::new(),
                open: false,
            },
            RichBlock::Collapsible {
                header: String::new(),
                header_entities: Vec::new(),
                body: "x".to_string(),
                body_entities: vec![custom_emoji_entity(9001)],
                open: true,
            },
            RichBlock::List {
                ordered: false,
                items: vec![RichListItem {
                    label: "•".to_string(),
                    text: "x".to_string(),
                    entities: vec![custom_emoji_entity(9001)],
                    checked: None,
                }],
            },
        ];
        for (ix, block) in blocks.into_iter().enumerate() {
            let row = single_row(
                (ix + 1) as i64,
                MessageContent::RichMessage(RichMessageContent {
                    blocks: vec![block],
                    is_full: true,
                    quote_texts: Arc::from([]),
                }),
            );
            assert!(row.references_file(Some(&session), &|fid| fid == 501));
            assert!(!row.references_file(Some(&session), &|fid| fid == 999));
        }
    }

    #[test]
    fn references_file_covers_topic_edited_icon_custom_emoji() {
        let session = test_session_with_emoji_and_users();
        let row = single_row(
            1,
            MessageContent::Action(Box::new(ServiceAction::TopicEdited {
                name: "General".to_string(),
                icon_edited: true,
                icon_custom_emoji_id: 9001,
            })),
        );
        assert!(row.references_file(Some(&session), &|fid| fid == 501));
        assert!(!row.references_file(Some(&session), &|fid| fid == 999));
    }

    #[test]
    fn references_file_covers_fact_check_and_unread_reactions() {
        let session = test_session_with_emoji_and_users();

        let mut fact_msg = test_message(1, text_content("claim"), false);
        fact_msg.extras.fact_check = Some(FactCheck {
            text: "x".to_string(),
            entities: vec![custom_emoji_entity(9001)],
            country_code: "US".to_string(),
        });
        let fact_row = single_row_from(fact_msg);
        assert!(fact_row.references_file(Some(&session), &|fid| fid == 501));
        assert!(!fact_row.references_file(Some(&session), &|fid| fid == 999));

        let mut unread_msg = test_message(2, text_content("hi"), false);
        unread_msg
            .extras
            .unread_reactions
            .push(ReactionType::CustomEmoji {
                custom_emoji_id: 9001,
            });
        let unread_row = single_row_from(unread_msg);
        assert!(unread_row.references_file(Some(&session), &|fid| fid == 501));
        assert!(!unread_row.references_file(Some(&session), &|fid| fid == 999));
    }

    #[test]
    fn references_file_covers_interaction_info_avatars() {
        let session = test_session_with_emoji_and_users();
        let mut msg = test_message(1, text_content("post"), false);
        msg.interaction_info = Some(MessageInteractionInfo {
            view_count: 10,
            forward_count: 0,
            reply_info: Some(MessageReplyInfo {
                reply_count: 1,
                recent_repliers: vec![MessageSender::User { user_id: 33 }],
                last_read_inbox_message_id: 0,
                last_read_outbox_message_id: 0,
                last_message_id: 0,
            }),
            reactions: Some(MessageReactions {
                reactions: vec![MessageReaction {
                    reaction_type: ReactionType::emoji("👍"),
                    total_count: 1,
                    is_chosen: false,
                    recent_senders: vec![MessageSender::User { user_id: 31 }],
                }],
                are_tags: false,
                can_get_added_reactions: false,
                paid_reactors: vec![PaidReactor {
                    sender: Some(MessageSender::User { user_id: 32 }),
                    star_count: 5,
                    is_top: true,
                    is_me: false,
                    is_anonymous: false,
                }],
            }),
        });
        let row = single_row_from(msg);
        // recent_senders user 31 -> file 601
        assert!(row.references_file(Some(&session), &|fid| fid == 601));
        // paid_reactors user 32 -> file 602
        assert!(row.references_file(Some(&session), &|fid| fid == 602));
        // recent_repliers user 33 -> file 603
        assert!(row.references_file(Some(&session), &|fid| fid == 603));
        assert!(!row.references_file(Some(&session), &|fid| fid == 999));
    }
}
