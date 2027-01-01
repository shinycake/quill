//! Exhaustive custom-emoji skip classification for incoming TDLib envelopes.
//!
//! Every [`EnvelopePayload`] variant and every nested domain payload enum is
//! matched exhaustively with zero `_ =>` wildcards, and message content
//! inspection delegates to [`crate::emoji::content_has_custom_emoji`] (which
//! is also exhaustive over [`crate::telegram::envelope::MessageContent`]).
//! Adding any new TDLib payload or message content variant fails to compile
//! until it is explicitly classified here.
use crate::emoji::content_has_custom_emoji;
use crate::telegram::envelope::{
    AiComposePayload, AuthPayload, BotsPayload, CallsPayload, ChatListPayload, ChatsPayload,
    CommonPayload, CommunitiesPayload, EnvelopePayload, GroupsPayload, LastMessageUpdate,
    MediaPayload, MessageInteractionInfo, MessagesPayload, NewsfeedPayload, ParsedMessage,
    PaymentsPayload, SearchPayload, SettingsPayload, StickersPayload, StoriesPayload,
    ThreadsPayload, UsersPayload,
};

fn interaction_has_reactions(info: Option<&MessageInteractionInfo>) -> bool {
    info.and_then(|info| info.reactions.as_ref())
        .is_some_and(|reactions| !reactions.reactions.is_empty())
}

fn message_has_custom_emoji(message: &ParsedMessage) -> bool {
    content_has_custom_emoji(&message.content)
        || message
            .ephemeral
            .as_ref()
            .is_some_and(|ephemeral| content_has_custom_emoji(&ephemeral.content))
}

/// Payloads that cannot bring a custom-emoji id (or shown-message reaction
/// sticker) into view, so the open chat's custom emoji need no second look.
/// Context-sensitive exceptions (such as a waiting emoji file stopping, or an
/// `ok` settling `SetDefaultReactionType`/`SetEmojiStatus`, or a shown
/// message whose sender wears an unresolved status) are checked first by
/// [`super::ConnectDriver::needs_custom_emoji_pass`].
pub(crate) fn adds_no_custom_emoji(payload: &EnvelopePayload) -> bool {
    match payload {
        EnvelopePayload::Ok | EnvelopePayload::Error(_) | EnvelopePayload::Unknown(_) => true,
        EnvelopePayload::Auth(inner) => auth_adds_no_custom_emoji(inner),
        EnvelopePayload::Bots(inner) => bots_adds_no_custom_emoji(inner),
        EnvelopePayload::Calls(inner) => calls_adds_no_custom_emoji(inner),
        EnvelopePayload::ChatList(inner) => chat_list_adds_no_custom_emoji(inner),
        EnvelopePayload::Chats(inner) => chats_adds_no_custom_emoji(inner),
        EnvelopePayload::Common(inner) => common_adds_no_custom_emoji(inner),
        EnvelopePayload::Communities(inner) => communities_adds_no_custom_emoji(inner),
        EnvelopePayload::Groups(inner) => groups_adds_no_custom_emoji(inner),
        EnvelopePayload::Media(inner) => media_adds_no_custom_emoji(inner),
        EnvelopePayload::Messages(inner) => messages_adds_no_custom_emoji(inner),
        EnvelopePayload::Newsfeed(inner) => newsfeed_adds_no_custom_emoji(inner),
        EnvelopePayload::Payments(inner) => payments_adds_no_custom_emoji(inner),
        EnvelopePayload::Search(inner) => search_adds_no_custom_emoji(inner),
        EnvelopePayload::Settings(inner) => settings_adds_no_custom_emoji(inner),
        EnvelopePayload::Stickers(inner) => stickers_adds_no_custom_emoji(inner),
        EnvelopePayload::Stories(inner) => stories_adds_no_custom_emoji(inner),
        EnvelopePayload::Threads(inner) => threads_adds_no_custom_emoji(inner),
        EnvelopePayload::Users(inner) => users_adds_no_custom_emoji(inner),
    }
}

fn auth_adds_no_custom_emoji(payload: &AuthPayload) -> bool {
    match payload {
        AuthPayload::UpdateAuthorizationState(_) => false,
        AuthPayload::UpdateTermsOfService { .. }
        | AuthPayload::EmailCodeInfo { .. }
        | AuthPayload::AuthenticationCodeInfo { .. }
        | AuthPayload::Countries { .. }
        | AuthPayload::UpdateNewOauthRequest(_)
        | AuthPayload::OauthLinkInfo(_) => true,
    }
}

fn bots_adds_no_custom_emoji(payload: &BotsPayload) -> bool {
    match payload {
        BotsPayload::InlineQueryResults(_)
        | BotsPayload::UpdateChatReplyMarkup { .. }
        | BotsPayload::BotCommands { .. }
        | BotsPayload::CallbackQueryAnswer(_)
        | BotsPayload::GameHighScores(_)
        | BotsPayload::LoginUrlInfo(_)
        | BotsPayload::WebAppInfo { .. }
        | BotsPayload::WebAppUrl { .. }
        | BotsPayload::MainWebApp { .. }
        | BotsPayload::FoundWebApp(_)
        | BotsPayload::AttachmentMenuBot(_)
        | BotsPayload::UpdateAttachmentMenuBots(_)
        | BotsPayload::UpdateWebAppMessageSent { .. }
        | BotsPayload::CustomRequestResult { .. }
        | BotsPayload::WidgetQueryAnswer { .. }
        | BotsPayload::WidgetPublicData { .. } => true,
    }
}

fn calls_adds_no_custom_emoji(payload: &CallsPayload) -> bool {
    match payload {
        CallsPayload::UpdateNewGroupCallMessage { .. } | CallsPayload::LiveStory(_) => false,
        CallsPayload::UpdateCall { .. }
        | CallsPayload::UpdateNewCallSignalingData { .. }
        | CallsPayload::CallId { .. }
        | CallsPayload::GroupCallId { .. }
        | CallsPayload::GroupCallInfo { .. }
        | CallsPayload::UpdateGroupCall { .. }
        | CallsPayload::UpdateGroupCallParticipant { .. }
        | CallsPayload::UpdateGroupCallParticipants { .. }
        | CallsPayload::UpdateGroupCallVerificationState { .. }
        | CallsPayload::UpdateChatVideoChat { .. }
        | CallsPayload::UpdateGroupCallMessageSendFailed { .. }
        | CallsPayload::UpdateGroupCallMessagesDeleted { .. }
        | CallsPayload::RtmpUrl { .. }
        | CallsPayload::InviteGroupCallParticipantResult(_)
        | CallsPayload::GroupCallStreams { .. }
        | CallsPayload::Data { .. }
        | CallsPayload::CallPacketRecoveryModel { .. } => true,
    }
}

fn chat_list_adds_no_custom_emoji(payload: &ChatListPayload) -> bool {
    match payload {
        ChatListPayload::UpdateChatLastMessage { last_message, .. } => match last_message {
            LastMessageUpdate::Cleared | LastMessageUpdate::Unreadable => true,
            LastMessageUpdate::Message(message) => !message_has_custom_emoji(message),
        },
        ChatListPayload::UpdateChatFolders { .. }
        | ChatListPayload::ChatFolderInfo(_)
        | ChatListPayload::ChatFolder { .. }
        | ChatListPayload::RecommendedChatFolders(_) => false,
        ChatListPayload::UpdateChatPosition(_)
        | ChatListPayload::UpdateChatAddedToList { .. }
        | ChatListPayload::UpdateChatRemovedFromList { .. }
        | ChatListPayload::UpdateUnreadMessageCount { .. }
        | ChatListPayload::UpdateUnreadChatCount { .. }
        | ChatListPayload::UpdateChatIsMarkedAsUnread { .. }
        | ChatListPayload::UpdateChatIsMarkedAsSpam { .. }
        | ChatListPayload::Chats { .. }
        | ChatListPayload::ArchiveChatListSettings { .. }
        | ChatListPayload::ChatFolderInviteLink(_)
        | ChatListPayload::ChatFolderInviteLinks(_)
        | ChatListPayload::PremiumLimit { .. }
        | ChatListPayload::ChatFolderInviteLinkInfo(_)
        | ChatListPayload::ChatLists { .. } => true,
    }
}

fn chats_adds_no_custom_emoji(payload: &ChatsPayload) -> bool {
    match payload {
        ChatsPayload::UpdateNewChat { .. }
        | ChatsPayload::UpdateChatAvailableReactions { .. }
        | ChatsPayload::UpdateChatAccentColors { .. }
        | ChatsPayload::UpdateChatEmojiStatus { .. } => false,
        ChatsPayload::UpdateChatTitle { .. }
        | ChatsPayload::UpdateChatReadInbox { .. }
        | ChatsPayload::UpdateChatReadOutbox { .. }
        | ChatsPayload::UpdateChatUnreadMentionCount { .. }
        | ChatsPayload::UpdateChatUnreadReactionCount { .. }
        | ChatsPayload::UpdateChatUnreadPollVoteCount { .. }
        | ChatsPayload::UpdateChatBlockList { .. }
        | ChatsPayload::UpdateChatActionBar { .. }
        | ChatsPayload::UpdateChatBusinessBotManageBar { .. }
        | ChatsPayload::ReportChatResult(_)
        | ChatsPayload::UpdateChatPermissions { .. }
        | ChatsPayload::UpdateChatMessageAutoDeleteTime { .. }
        | ChatsPayload::UpdateProfileAccentColors { .. }
        | ChatsPayload::UpdateAccentColors { .. }
        | ChatsPayload::UpdateChatNotificationSettings { .. }
        | ChatsPayload::UpdateChatDefaultDisableNotification { .. }
        | ChatsPayload::UpdateChatPhoto { .. }
        | ChatsPayload::UpdateChatAction { .. }
        | ChatsPayload::ChatPhotos { .. }
        | ChatsPayload::UpdateChatOnlineMemberCount { .. }
        | ChatsPayload::UpdateChatHasProtectedContent { .. }
        | ChatsPayload::DeepLinkInfo { .. }
        | ChatsPayload::InternalLinkType(_)
        | ChatsPayload::MessageLinkInfo { .. }
        | ChatsPayload::ChatBoostLinkInfo { .. }
        | ChatsPayload::Backgrounds(_)
        | ChatsPayload::Background(_)
        | ChatsPayload::UpdateDefaultBackground { .. }
        | ChatsPayload::UpdateChatBackground { .. }
        | ChatsPayload::UpdateChatTheme { .. }
        | ChatsPayload::UpdateEmojiChatThemes(_) => true,
    }
}

fn common_adds_no_custom_emoji(payload: &CommonPayload) -> bool {
    match payload {
        CommonPayload::UpdateOption { .. }
        | CommonPayload::UpdateConnectionState(_)
        | CommonPayload::FormattedText { .. } => false,
        CommonPayload::AccountExport(_)
        | CommonPayload::UpdateDiceEmojis { .. }
        | CommonPayload::UpdateFreezeState(_)
        | CommonPayload::UpdateSimBindingState(_)
        | CommonPayload::UpdateSpeechRecognitionTrial(_)
        | CommonPayload::UpdateAgeVerificationParameters { .. }
        | CommonPayload::Text { .. }
        | CommonPayload::HttpUrl { .. }
        | CommonPayload::Counts { .. }
        | CommonPayload::UpdateServiceNotification { .. }
        | CommonPayload::Seconds { .. } => true,
    }
}

fn communities_adds_no_custom_emoji(payload: &CommunitiesPayload) -> bool {
    match payload {
        CommunitiesPayload::Communities { .. }
        | CommunitiesPayload::AddChatRequests(_)
        | CommunitiesPayload::MemberChats(_)
        | CommunitiesPayload::Administrators(_)
        | CommunitiesPayload::BannedMembers(_) => true,
    }
}

fn groups_adds_no_custom_emoji(payload: &GroupsPayload) -> bool {
    match payload {
        GroupsPayload::UpdateSupergroup { verification, .. } => verification.bot_icon == 0,
        GroupsPayload::SupergroupFullInfo { .. }
        | GroupsPayload::UpdateSupergroupFullInfo { .. }
        | GroupsPayload::UpdateChatWelcomeMessages { .. } => false,
        GroupsPayload::UpdateBasicGroup { .. }
        | GroupsPayload::Supergroup { .. }
        | GroupsPayload::ChatMember { .. }
        | GroupsPayload::UpdateChatMember { .. }
        | GroupsPayload::UpdateCommunity { .. }
        | GroupsPayload::UpdateCommunityFullInfo { .. }
        | GroupsPayload::CommunityFullInfo { .. }
        | GroupsPayload::CommunityId { .. }
        | GroupsPayload::UpdateChatHasWelcomeMessages { .. }
        | GroupsPayload::ChatBoostStatus(_)
        | GroupsPayload::ChatBoostFeatures(_)
        | GroupsPayload::ApplicationConfig { .. }
        | GroupsPayload::ChatBoostSlots { .. }
        | GroupsPayload::ChatStatistics { .. }
        | GroupsPayload::MessageStatistics { .. }
        | GroupsPayload::StatisticalGraph { .. }
        | GroupsPayload::ChatInviteLink { .. }
        | GroupsPayload::ChatInviteLinkInfo { .. }
        | GroupsPayload::ChatInviteLinks { .. }
        | GroupsPayload::ChatJoinRequests { .. }
        | GroupsPayload::FoundChatBoosts { .. }
        | GroupsPayload::ChatBoostLink { .. }
        | GroupsPayload::ChatInviteLinkCounts { .. }
        | GroupsPayload::ChatInviteLinkMembers { .. }
        | GroupsPayload::ChatAdministrators { .. }
        | GroupsPayload::CreatedBasicGroupChat { .. }
        | GroupsPayload::FailedToAddMembers { .. }
        | GroupsPayload::BasicGroupFullInfo { .. }
        | GroupsPayload::ChatEvents { .. }
        | GroupsPayload::SupergroupMembers { .. }
        | GroupsPayload::UpdateNewChatJoinRequest { .. }
        | GroupsPayload::UpdateChatPendingJoinRequests { .. }
        | GroupsPayload::UpdateBasicGroupFullInfo { .. }
        | GroupsPayload::JoinChatResult(_)
        | GroupsPayload::CanTransferOwnershipResult { .. } => true,
    }
}

fn media_adds_no_custom_emoji(payload: &MediaPayload) -> bool {
    match payload {
        MediaPayload::UpdateFileDownloads { .. }
        | MediaPayload::UpdateFileAddedToDownloads(_)
        | MediaPayload::FoundFileDownloads(_)
        | MediaPayload::SpeechModels(_)
        | MediaPayload::UpdateFileRemovedFromDownloads { .. }
        | MediaPayload::UpdateFile(_)
        | MediaPayload::File(_)
        | MediaPayload::UpdateFileGenerationStart { .. }
        | MediaPayload::UpdateFileDownload { .. }
        | MediaPayload::ProfileAudios(_) => true,
    }
}

fn messages_adds_no_custom_emoji(payload: &MessagesPayload) -> bool {
    match payload {
        MessagesPayload::UpdatePendingMessage { content, .. }
        | MessagesPayload::UpdateMessageContent { content, .. } => {
            !content_has_custom_emoji(content)
        }
        MessagesPayload::UpdateMessageEphemeralContent { ephemeral, .. } => ephemeral
            .as_ref()
            .is_none_or(|inner| !content_has_custom_emoji(&inner.content)),
        MessagesPayload::UpdateNewMessage(message) => {
            !message_has_custom_emoji(message)
                && !interaction_has_reactions(message.interaction_info.as_ref())
        }
        MessagesPayload::UpdateMessageInteractionInfo {
            interaction_info, ..
        } => !interaction_has_reactions(interaction_info.as_ref()),
        MessagesPayload::UpdateMessageSendSucceeded { .. }
        | MessagesPayload::UpdateMessageSendFailed { .. }
        | MessagesPayload::UpdatePoll { .. }
        | MessagesPayload::UpdateMessageUnreadReactions { .. }
        | MessagesPayload::Messages { .. }
        | MessagesPayload::Message(_)
        | MessagesPayload::RichMessage { .. }
        | MessagesPayload::LinkPreview { .. }
        | MessagesPayload::AddedReactions(_)
        | MessagesPayload::SponsoredMessages { .. }
        | MessagesPayload::UpdateMessageFactCheck { .. } => false,
        MessagesPayload::UpdateStopMessageDraft { .. }
        | MessagesPayload::UpdateMessageSendAcknowledged { .. }
        | MessagesPayload::UpdateDeleteMessages { .. }
        | MessagesPayload::UpdateMessageContentOpened { .. }
        | MessagesPayload::UpdateMessageEdited { .. }
        | MessagesPayload::PollVoteStatistics { .. }
        | MessagesPayload::MessageAutoDeleteTime { .. }
        | MessagesPayload::UpdateChatDraftMessage { .. }
        | MessagesPayload::UpdateActiveLiveLocationMessages { .. }
        | MessagesPayload::UpdateMessageLiveLocationViewed { .. }
        | MessagesPayload::MessageLink { .. }
        | MessagesPayload::WebPageInstantView { .. }
        | MessagesPayload::MessageProperties(_)
        | MessagesPayload::PollOptionProperties(_)
        | MessagesPayload::MessageViewers(_)
        | MessagesPayload::MessageReadDate(_)
        | MessagesPayload::PollVoters { .. }
        | MessagesPayload::ReportSponsoredResult(_)
        | MessagesPayload::UpdateMessageIsPinned { .. }
        | MessagesPayload::UpdateChatHasScheduledMessages { .. }
        | MessagesPayload::UpdateChatMessageSender { .. }
        | MessagesPayload::ChatMessageSenders { .. }
        | MessagesPayload::UpdateChatIsTranslatable { .. } => true,
        MessagesPayload::AiCompose(inner) => ai_compose_adds_no_custom_emoji(inner),
    }
}

fn ai_compose_adds_no_custom_emoji(payload: &AiComposePayload) -> bool {
    match payload {
        AiComposePayload::UpdateStyles { .. }
        | AiComposePayload::Style(_)
        | AiComposePayload::StyleExample(_)
        | AiComposePayload::FixedText { .. } => false,
        AiComposePayload::UpdateChatParameters { .. } => true,
    }
}

fn newsfeed_adds_no_custom_emoji(payload: &NewsfeedPayload) -> bool {
    match payload {
        NewsfeedPayload::Recommendations(_)
        | NewsfeedPayload::InterestCategories(_)
        | NewsfeedPayload::SponsoredMessages(_)
        | NewsfeedPayload::TranslatedTexts(_) => false,
        NewsfeedPayload::UpdateReadPosition(_)
        | NewsfeedPayload::UpdateSettings(_)
        | NewsfeedPayload::HiddenChats(_) => true,
    }
}

fn payments_adds_no_custom_emoji(payload: &PaymentsPayload) -> bool {
    match payload {
        PaymentsPayload::PaymentForm(_)
        | PaymentsPayload::MarketplaceGift(_)
        | PaymentsPayload::GiftTextLimit(_)
        | PaymentsPayload::GiftPurchaseResult(_)
        | PaymentsPayload::ValidatedOrderInfo(_)
        | PaymentsPayload::PaymentResult(_)
        | PaymentsPayload::PaymentReceipt(_)
        | PaymentsPayload::StarSubscriptions(_)
        | PaymentsPayload::StarTransactions(_)
        | PaymentsPayload::ReceivedGifts(_)
        | PaymentsPayload::PremiumFeatures(_)
        | PaymentsPayload::PremiumState(_)
        | PaymentsPayload::BusinessFeatures(_)
        | PaymentsPayload::BankCardInfo(_)
        | PaymentsPayload::CollectibleInfo(_)
        | PaymentsPayload::GiftCodeInfo(_)
        | PaymentsPayload::GiveawayInfo(_)
        | PaymentsPayload::PremiumGiveawayOptions(_)
        | PaymentsPayload::StarGiveawayOptions(_)
        | PaymentsPayload::StarPackOptions(_)
        | PaymentsPayload::UpdateOwnedStarCount(_)
        | PaymentsPayload::GiftManage(_)
        | PaymentsPayload::TonWallet(_)
        | PaymentsPayload::Grams(_)
        | PaymentsPayload::GiftValue(_)
        | PaymentsPayload::Earn(_)
        | PaymentsPayload::SuggestedPost(_)
        | PaymentsPayload::GiftMarket(_) => true,
    }
}

fn search_adds_no_custom_emoji(payload: &SearchPayload) -> bool {
    match payload {
        SearchPayload::FoundMessages { .. }
        | SearchPayload::FoundPublicPosts { .. }
        | SearchPayload::FoundChatMessages { .. } => false,
        SearchPayload::PublicPostLimits { .. } | SearchPayload::MessageCalendar { .. } => true,
    }
}

fn settings_adds_no_custom_emoji(payload: &SettingsPayload) -> bool {
    match payload {
        SettingsPayload::QuickReplies(_) => false,
        SettingsPayload::UpdateNotificationGroup { .. }
        | SettingsPayload::Passkeys(_)
        | SettingsPayload::LanguagePackInfo(_)
        | SettingsPayload::Language(_)
        | SettingsPayload::UpdateActiveNotifications { .. }
        | SettingsPayload::UserPrivacySettingRules { .. }
        | SettingsPayload::UpdateUserPrivacySettingRules { .. }
        | SettingsPayload::ReadDatePrivacySettings { .. }
        | SettingsPayload::BlockedMessageSenders { .. }
        | SettingsPayload::NotificationSounds { .. }
        | SettingsPayload::StorageStatistics { .. }
        | SettingsPayload::StorageStatisticsFast { .. }
        | SettingsPayload::AutoDownloadSettingsPresets { .. }
        | SettingsPayload::UpdateUnconfirmedSession { .. }
        | SettingsPayload::ResetPasswordResult(_)
        | SettingsPayload::PasswordState { .. }
        | SettingsPayload::DeviceLoginResult { .. }
        | SettingsPayload::Sessions { .. }
        | SettingsPayload::NewChatPrivacySettings(_)
        | SettingsPayload::CanSendMessageToUser(_)
        | SettingsPayload::StarCount(_)
        | SettingsPayload::NetworkStatistics(_)
        | SettingsPayload::RecoveryEmailAddress
        | SettingsPayload::UpdateSuggestedActions { .. }
        | SettingsPayload::UpdateContactCloseBirthdays { .. }
        | SettingsPayload::AddedProxies { .. }
        | SettingsPayload::AddedProxy { .. }
        | SettingsPayload::WebProxyCarrierOpened { .. }
        | SettingsPayload::WebProxyCarrierData { .. }
        | SettingsPayload::WebProxyCarrierClosed { .. }
        | SettingsPayload::AccountTtl { .. }
        | SettingsPayload::ConnectedWebsites { .. }
        | SettingsPayload::UpdateSavedNotificationSounds { .. }
        | SettingsPayload::ScopeNotificationSettings { .. }
        | SettingsPayload::UpdateScopeNotificationSettings { .. }
        | SettingsPayload::UpdateReactionNotificationSettings { .. }
        | SettingsPayload::TimeZones(_)
        | SettingsPayload::BusinessChatLinks(_)
        | SettingsPayload::BusinessChatLink(_)
        | SettingsPayload::BusinessConnectedBot(_) => true,
    }
}

fn stickers_adds_no_custom_emoji(payload: &StickersPayload) -> bool {
    match payload {
        StickersPayload::UpdateStickerSet { .. }
        | StickersPayload::StickerSet { .. }
        | StickersPayload::Stickers { .. }
        | StickersPayload::EmojiStatuses { .. }
        | StickersPayload::EmojiStatusCustomEmojis { .. }
        | StickersPayload::AnimatedEmoji { .. }
        | StickersPayload::EmojiReaction { .. }
        | StickersPayload::UpdateDefaultReactionType { .. }
        | StickersPayload::UpdateActiveEmojiReactions { .. }
        | StickersPayload::EmojiEffectSticker { .. }
        | StickersPayload::AnimatedEmojiMessageClicked { .. }
        | StickersPayload::MessageEffect { .. }
        | StickersPayload::AvailableMessageEffects { .. } => false,
        StickersPayload::StickerSets { .. }
        | StickersPayload::TrendingStickerSets { .. }
        | StickersPayload::Emojis { .. }
        | StickersPayload::EmojiKeywords { .. }
        | StickersPayload::EmojiCategories { .. }
        | StickersPayload::Animations { .. }
        | StickersPayload::UpdateSavedAnimations { .. }
        | StickersPayload::UpdateAnimationSearchParameters { .. }
        | StickersPayload::UpdateInstalledStickerSets { .. }
        | StickersPayload::UpdateRecentStickers { .. }
        | StickersPayload::UpdateFavoriteStickers
        | StickersPayload::UpdateTrendingStickerSets { .. } => true,
    }
}

fn stories_adds_no_custom_emoji(payload: &StoriesPayload) -> bool {
    match payload {
        StoriesPayload::Story { .. }
        | StoriesPayload::Stories { .. }
        | StoriesPayload::UpdateStoryPostSucceeded { .. }
        | StoriesPayload::StoryAvailableReactions { .. } => false,
        StoriesPayload::ReportStoryResult(_)
        | StoriesPayload::StoryInteractions { .. }
        | StoriesPayload::StoryStatistics { .. }
        | StoriesPayload::PublicForwards { .. }
        | StoriesPayload::FoundStories { .. }
        | StoriesPayload::UpdateStoryStealthMode { .. }
        | StoriesPayload::UpdateChatActiveStories { .. }
        | StoriesPayload::ChatActiveStories { .. }
        | StoriesPayload::StoryAlbums { .. }
        | StoriesPayload::StoryAlbum { .. }
        | StoriesPayload::UpdateStoryDeleted { .. }
        | StoriesPayload::UpdateStoryPostFailed { .. }
        | StoriesPayload::CanPostStoryResult { .. } => true,
    }
}

fn threads_adds_no_custom_emoji(payload: &ThreadsPayload) -> bool {
    match payload {
        ThreadsPayload::UpdateSavedMessagesTopic(_)
        | ThreadsPayload::UpdateSavedMessagesTags { .. }
        | ThreadsPayload::SavedMessagesTags { .. }
        | ThreadsPayload::MessageThreadInfo(_)
        | ThreadsPayload::ForumTopics { .. }
        | ThreadsPayload::ForumTopic { .. }
        | ThreadsPayload::UpdateForumTopicInfo(_)
        | ThreadsPayload::UpdateForumTopic(_)
        | ThreadsPayload::ForumTopicAnswer(_)
        | ThreadsPayload::UpdateDirectMessagesChatTopic(_)
        | ThreadsPayload::DirectMessagesChatTopic(_) => false,
        ThreadsPayload::UpdateChatViewAsTopics { .. }
        | ThreadsPayload::UpdateSavedMessagesTopicCount { .. } => true,
    }
}

fn users_adds_no_custom_emoji(payload: &UsersPayload) -> bool {
    match payload {
        UsersPayload::UpdateUser { user, .. } => {
            user.emoji_status_id == 0
                && user.background_custom_emoji_id == 0
                && user.verification.bot_icon == 0
        }
        UsersPayload::Me { user, .. } => user.as_ref().is_none_or(|user| {
            user.emoji_status_id == 0
                && user.background_custom_emoji_id == 0
                && user.verification.bot_icon == 0
        }),
        UsersPayload::UpdateUserStatus { .. }
        | UsersPayload::Users { .. }
        | UsersPayload::UpdateSecretChat { .. }
        | UsersPayload::SecretChat { .. }
        | UsersPayload::ImportedContacts { .. }
        | UsersPayload::CheckChatUsernameResult(_)
        | UsersPayload::UserFullInfo { .. }
        | UsersPayload::UpdateUserFullInfo { .. }
        | UsersPayload::ProfileShareThemeBackdrops(_)
        | UsersPayload::UserLink(_) => true,
    }
}
