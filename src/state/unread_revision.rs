//! The badge memos recount when `ChatListState::unread_revision` moves.
//! Every [`EnvelopePayload`] and nested domain payload variant is classified
//! exhaustively (no wildcard `_` arms), so any future TDLib payload must be
//! explicitly placed here before it compiles.
use super::*;
use crate::telegram::envelope::{
    AuthPayload, BotsPayload, CallsPayload, ChatListPayload, ChatsPayload, CommonPayload,
    CommunitiesPayload, GroupsPayload, MediaPayload, MessagesPayload, NewsfeedPayload,
    PaymentsPayload, SearchPayload, SettingsPayload, StickersPayload, StoriesPayload,
    ThreadsPayload, UsersPayload,
};

impl Session {
    pub(crate) fn note_unread_inputs(&mut self, payload: &EnvelopePayload) {
        if feeds_unread(payload) {
            self.chat_list.unread_revision = self.chat_list.unread_revision.wrapping_add(1);
        }
    }

    /// A local change to what the unread badges count (read or marked
    /// unread before TDLib confirms it).
    pub fn touch_unread(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.chat_list.unread_revision = self.chat_list.unread_revision.wrapping_add(1);
    }
}

/// True only for payloads that can change what an unread badge reads:
/// TDLib unread totals, chat unread counts/marks/positions, mute settings,
/// community/group membership, forum topics, own user id, auth transitions,
/// and request confirmations/rollbacks.
fn feeds_unread(payload: &EnvelopePayload) -> bool {
    match payload {
        EnvelopePayload::Auth(inner) => feeds_unread_auth(inner),
        EnvelopePayload::Bots(inner) => feeds_unread_bots(inner),
        EnvelopePayload::Calls(inner) => feeds_unread_calls(inner),
        EnvelopePayload::ChatList(inner) => feeds_unread_chat_list(inner),
        EnvelopePayload::Chats(inner) => feeds_unread_chats(inner),
        EnvelopePayload::Common(inner) => feeds_unread_common(inner),
        EnvelopePayload::Communities(inner) => feeds_unread_communities(inner),
        EnvelopePayload::Groups(inner) => feeds_unread_groups(inner),
        EnvelopePayload::Media(inner) => feeds_unread_media(inner),
        EnvelopePayload::Messages(inner) => feeds_unread_messages(inner),
        EnvelopePayload::Newsfeed(inner) => feeds_unread_newsfeed(inner),
        EnvelopePayload::Payments(inner) => feeds_unread_payments(inner),
        EnvelopePayload::Search(inner) => feeds_unread_search(inner),
        EnvelopePayload::Settings(inner) => feeds_unread_settings(inner),
        EnvelopePayload::Stickers(inner) => feeds_unread_stickers(inner),
        EnvelopePayload::Stories(inner) => feeds_unread_stories(inner),
        EnvelopePayload::Threads(inner) => feeds_unread_threads(inner),
        EnvelopePayload::Users(inner) => feeds_unread_users(inner),
        EnvelopePayload::Ok | EnvelopePayload::Error(_) => true,
        EnvelopePayload::Unknown(_) => false,
    }
}

fn feeds_unread_auth(payload: &AuthPayload) -> bool {
    match payload {
        AuthPayload::UpdateAuthorizationState(..) => true,
        AuthPayload::UpdateTermsOfService { .. }
        | AuthPayload::EmailCodeInfo { .. }
        | AuthPayload::AuthenticationCodeInfo { .. }
        | AuthPayload::Countries { .. }
        | AuthPayload::UpdateNewOauthRequest(..)
        | AuthPayload::OauthLinkInfo(..) => false,
    }
}

fn feeds_unread_bots(payload: &BotsPayload) -> bool {
    match payload {
        BotsPayload::InlineQueryResults(..)
        | BotsPayload::UpdateChatReplyMarkup { .. }
        | BotsPayload::BotCommands { .. }
        | BotsPayload::CallbackQueryAnswer(..)
        | BotsPayload::GameHighScores(..)
        | BotsPayload::LoginUrlInfo(..)
        | BotsPayload::WebAppInfo { .. }
        | BotsPayload::WebAppUrl { .. }
        | BotsPayload::MainWebApp { .. }
        | BotsPayload::FoundWebApp(..)
        | BotsPayload::AttachmentMenuBot(..)
        | BotsPayload::UpdateAttachmentMenuBots(..)
        | BotsPayload::UpdateWebAppMessageSent { .. }
        | BotsPayload::CustomRequestResult { .. }
        | BotsPayload::WidgetQueryAnswer { .. }
        | BotsPayload::WidgetPublicData { .. } => false,
    }
}

fn feeds_unread_calls(payload: &CallsPayload) -> bool {
    match payload {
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
        | CallsPayload::UpdateNewGroupCallMessage { .. }
        | CallsPayload::UpdateGroupCallMessageSendFailed { .. }
        | CallsPayload::UpdateGroupCallMessagesDeleted { .. }
        | CallsPayload::RtmpUrl { .. }
        | CallsPayload::InviteGroupCallParticipantResult(..)
        | CallsPayload::GroupCallStreams { .. }
        | CallsPayload::Data { .. }
        | CallsPayload::LiveStory(..)
        | CallsPayload::CallPacketRecoveryModel { .. } => false,
    }
}

fn feeds_unread_chat_list(payload: &ChatListPayload) -> bool {
    match payload {
        ChatListPayload::UpdateChatPosition(..)
        | ChatListPayload::UpdateChatLastMessage { .. }
        | ChatListPayload::UpdateChatAddedToList { .. }
        | ChatListPayload::UpdateChatRemovedFromList { .. }
        | ChatListPayload::UpdateUnreadMessageCount { .. }
        | ChatListPayload::UpdateUnreadChatCount { .. }
        | ChatListPayload::UpdateChatIsMarkedAsUnread { .. } => true,
        ChatListPayload::UpdateChatIsMarkedAsSpam { .. }
        | ChatListPayload::Chats { .. }
        | ChatListPayload::ArchiveChatListSettings { .. }
        | ChatListPayload::UpdateChatFolders { .. }
        | ChatListPayload::ChatFolderInfo(..)
        | ChatListPayload::ChatFolder { .. }
        | ChatListPayload::ChatFolderInviteLink(..)
        | ChatListPayload::ChatFolderInviteLinks(..)
        | ChatListPayload::PremiumLimit { .. }
        | ChatListPayload::RecommendedChatFolders(..)
        | ChatListPayload::ChatFolderInviteLinkInfo(..)
        | ChatListPayload::ChatLists { .. } => false,
    }
}

fn feeds_unread_chats(payload: &ChatsPayload) -> bool {
    match payload {
        ChatsPayload::UpdateNewChat { .. }
        | ChatsPayload::UpdateChatReadInbox { .. }
        | ChatsPayload::UpdateChatNotificationSettings { .. } => true,
        ChatsPayload::UpdateChatTitle { .. }
        | ChatsPayload::UpdateChatReadOutbox { .. }
        | ChatsPayload::UpdateChatUnreadMentionCount { .. }
        | ChatsPayload::UpdateChatUnreadReactionCount { .. }
        | ChatsPayload::UpdateChatUnreadPollVoteCount { .. }
        | ChatsPayload::UpdateChatBlockList { .. }
        | ChatsPayload::UpdateChatActionBar { .. }
        | ChatsPayload::UpdateChatBusinessBotManageBar { .. }
        | ChatsPayload::ReportChatResult(..)
        | ChatsPayload::UpdateChatPermissions { .. }
        | ChatsPayload::UpdateChatMessageAutoDeleteTime { .. }
        | ChatsPayload::UpdateProfileAccentColors { .. }
        | ChatsPayload::UpdateAccentColors { .. }
        | ChatsPayload::UpdateChatDefaultDisableNotification { .. }
        | ChatsPayload::UpdateChatPhoto { .. }
        | ChatsPayload::UpdateChatAction { .. }
        | ChatsPayload::ChatPhotos { .. }
        | ChatsPayload::UpdateChatOnlineMemberCount { .. }
        | ChatsPayload::UpdateChatHasProtectedContent { .. }
        | ChatsPayload::UpdateChatAvailableReactions { .. }
        | ChatsPayload::UpdateChatAccentColors { .. }
        | ChatsPayload::UpdateChatEmojiStatus { .. }
        | ChatsPayload::DeepLinkInfo { .. }
        | ChatsPayload::InternalLinkType(..)
        | ChatsPayload::MessageLinkInfo { .. }
        | ChatsPayload::ChatBoostLinkInfo { .. }
        | ChatsPayload::Backgrounds(..)
        | ChatsPayload::Background(..)
        | ChatsPayload::UpdateDefaultBackground { .. }
        | ChatsPayload::UpdateChatBackground { .. }
        | ChatsPayload::UpdateChatTheme { .. }
        | ChatsPayload::UpdateEmojiChatThemes(..) => false,
    }
}

fn feeds_unread_common(payload: &CommonPayload) -> bool {
    match payload {
        CommonPayload::UpdateOption { name, .. } => name == "my_id",
        CommonPayload::AccountExport(..)
        | CommonPayload::UpdateConnectionState(..)
        | CommonPayload::UpdateDiceEmojis { .. }
        | CommonPayload::UpdateFreezeState(..)
        | CommonPayload::UpdateSimBindingState(..)
        | CommonPayload::UpdateSpeechRecognitionTrial(..)
        | CommonPayload::UpdateAgeVerificationParameters { .. }
        | CommonPayload::Text { .. }
        | CommonPayload::HttpUrl { .. }
        | CommonPayload::FormattedText { .. }
        | CommonPayload::Counts { .. }
        | CommonPayload::UpdateServiceNotification { .. }
        | CommonPayload::Seconds { .. } => false,
    }
}

fn feeds_unread_communities(payload: &CommunitiesPayload) -> bool {
    match payload {
        CommunitiesPayload::Communities { .. }
        | CommunitiesPayload::AddChatRequests(..)
        | CommunitiesPayload::MemberChats(..)
        | CommunitiesPayload::Administrators(..)
        | CommunitiesPayload::BannedMembers(..) => false,
    }
}

fn feeds_unread_groups(payload: &GroupsPayload) -> bool {
    match payload {
        GroupsPayload::UpdateBasicGroup { .. }
        | GroupsPayload::UpdateSupergroup { .. }
        | GroupsPayload::Supergroup { .. }
        | GroupsPayload::ChatMember { .. }
        | GroupsPayload::UpdateChatMember { .. }
        | GroupsPayload::UpdateCommunity { .. }
        | GroupsPayload::UpdateCommunityFullInfo { .. }
        | GroupsPayload::CommunityFullInfo { .. } => true,
        GroupsPayload::SupergroupFullInfo { .. }
        | GroupsPayload::CommunityId { .. }
        | GroupsPayload::UpdateChatWelcomeMessages { .. }
        | GroupsPayload::UpdateChatHasWelcomeMessages { .. }
        | GroupsPayload::ChatBoostStatus(..)
        | GroupsPayload::ChatBoostFeatures(..)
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
        | GroupsPayload::UpdateSupergroupFullInfo { .. }
        | GroupsPayload::UpdateBasicGroupFullInfo { .. }
        | GroupsPayload::JoinChatResult(..)
        | GroupsPayload::CanTransferOwnershipResult { .. } => false,
    }
}

fn feeds_unread_media(payload: &MediaPayload) -> bool {
    match payload {
        MediaPayload::UpdateFileDownloads { .. }
        | MediaPayload::UpdateFileAddedToDownloads(..)
        | MediaPayload::FoundFileDownloads(..)
        | MediaPayload::SpeechModels(..)
        | MediaPayload::UpdateFileRemovedFromDownloads { .. }
        | MediaPayload::UpdateFile(..)
        | MediaPayload::File(..)
        | MediaPayload::UpdateFileGenerationStart { .. }
        | MediaPayload::UpdateFileDownload { .. }
        | MediaPayload::ProfileAudios(..) => false,
    }
}

fn feeds_unread_messages(payload: &MessagesPayload) -> bool {
    match payload {
        MessagesPayload::UpdateChatDraftMessage { .. } => true,
        MessagesPayload::UpdatePendingMessage { .. }
        | MessagesPayload::UpdateStopMessageDraft { .. }
        | MessagesPayload::UpdateNewMessage(..)
        | MessagesPayload::UpdateMessageSendSucceeded { .. }
        | MessagesPayload::UpdateMessageSendFailed { .. }
        | MessagesPayload::UpdateMessageSendAcknowledged { .. }
        | MessagesPayload::UpdateDeleteMessages { .. }
        | MessagesPayload::UpdateMessageContent { .. }
        | MessagesPayload::UpdateMessageEphemeralContent { .. }
        | MessagesPayload::UpdateMessageContentOpened { .. }
        | MessagesPayload::UpdateMessageEdited { .. }
        | MessagesPayload::UpdatePoll { .. }
        | MessagesPayload::PollVoteStatistics { .. }
        | MessagesPayload::MessageAutoDeleteTime { .. }
        | MessagesPayload::UpdateMessageUnreadReactions { .. }
        | MessagesPayload::UpdateActiveLiveLocationMessages { .. }
        | MessagesPayload::UpdateMessageLiveLocationViewed { .. }
        | MessagesPayload::Messages { .. }
        | MessagesPayload::Message(..)
        | MessagesPayload::MessageLink { .. }
        | MessagesPayload::RichMessage { .. }
        | MessagesPayload::WebPageInstantView { .. }
        | MessagesPayload::LinkPreview { .. }
        | MessagesPayload::MessageProperties(..)
        | MessagesPayload::PollOptionProperties(..)
        | MessagesPayload::MessageViewers(..)
        | MessagesPayload::MessageReadDate(..)
        | MessagesPayload::AddedReactions(..)
        | MessagesPayload::PollVoters { .. }
        | MessagesPayload::SponsoredMessages { .. }
        | MessagesPayload::ReportSponsoredResult(..)
        | MessagesPayload::UpdateMessageFactCheck { .. }
        | MessagesPayload::UpdateMessageInteractionInfo { .. }
        | MessagesPayload::UpdateMessageIsPinned { .. }
        | MessagesPayload::UpdateChatHasScheduledMessages { .. }
        | MessagesPayload::UpdateChatMessageSender { .. }
        | MessagesPayload::ChatMessageSenders { .. }
        | MessagesPayload::UpdateChatIsTranslatable { .. }
        | MessagesPayload::AiCompose(..) => false,
    }
}

fn feeds_unread_newsfeed(payload: &NewsfeedPayload) -> bool {
    match payload {
        NewsfeedPayload::UpdateReadPosition(..)
        | NewsfeedPayload::UpdateSettings(..)
        | NewsfeedPayload::Recommendations(..)
        | NewsfeedPayload::InterestCategories(..)
        | NewsfeedPayload::SponsoredMessages(..)
        | NewsfeedPayload::HiddenChats(..)
        | NewsfeedPayload::TranslatedTexts(..) => false,
    }
}

fn feeds_unread_payments(payload: &PaymentsPayload) -> bool {
    match payload {
        PaymentsPayload::PaymentForm(..)
        | PaymentsPayload::MarketplaceGift(..)
        | PaymentsPayload::GiftTextLimit(..)
        | PaymentsPayload::GiftPurchaseResult(..)
        | PaymentsPayload::ValidatedOrderInfo(..)
        | PaymentsPayload::PaymentResult(..)
        | PaymentsPayload::PaymentReceipt(..)
        | PaymentsPayload::StarSubscriptions(..)
        | PaymentsPayload::StarTransactions(..)
        | PaymentsPayload::ReceivedGifts(..)
        | PaymentsPayload::PremiumFeatures(..)
        | PaymentsPayload::PremiumState(..)
        | PaymentsPayload::BusinessFeatures(..)
        | PaymentsPayload::BankCardInfo(..)
        | PaymentsPayload::CollectibleInfo(..)
        | PaymentsPayload::GiftCodeInfo(..)
        | PaymentsPayload::GiveawayInfo(..)
        | PaymentsPayload::PremiumGiveawayOptions(..)
        | PaymentsPayload::StarGiveawayOptions(..)
        | PaymentsPayload::StarPackOptions(..)
        | PaymentsPayload::UpdateOwnedStarCount(..)
        | PaymentsPayload::GiftManage(..)
        | PaymentsPayload::TonWallet(..)
        | PaymentsPayload::Grams(..)
        | PaymentsPayload::GiftValue(..)
        | PaymentsPayload::Earn(..)
        | PaymentsPayload::SuggestedPost(..)
        | PaymentsPayload::GiftMarket(..) => false,
    }
}

fn feeds_unread_search(payload: &SearchPayload) -> bool {
    match payload {
        SearchPayload::FoundMessages { .. }
        | SearchPayload::FoundPublicPosts { .. }
        | SearchPayload::PublicPostLimits { .. }
        | SearchPayload::FoundChatMessages { .. }
        | SearchPayload::MessageCalendar { .. } => false,
    }
}

fn feeds_unread_settings(payload: &SettingsPayload) -> bool {
    match payload {
        SettingsPayload::ScopeNotificationSettings { .. }
        | SettingsPayload::UpdateScopeNotificationSettings { .. } => true,
        SettingsPayload::UpdateNotificationGroup { .. }
        | SettingsPayload::Passkeys(..)
        | SettingsPayload::LanguagePackInfo(..)
        | SettingsPayload::Language(..)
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
        | SettingsPayload::ResetPasswordResult(..)
        | SettingsPayload::PasswordState { .. }
        | SettingsPayload::DeviceLoginResult { .. }
        | SettingsPayload::Sessions { .. }
        | SettingsPayload::NewChatPrivacySettings(..)
        | SettingsPayload::CanSendMessageToUser(..)
        | SettingsPayload::StarCount(..)
        | SettingsPayload::NetworkStatistics(..)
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
        | SettingsPayload::UpdateReactionNotificationSettings { .. }
        | SettingsPayload::QuickReplies(..)
        | SettingsPayload::TimeZones(..)
        | SettingsPayload::BusinessChatLinks(..)
        | SettingsPayload::BusinessChatLink(..)
        | SettingsPayload::BusinessConnectedBot(..) => false,
    }
}

fn feeds_unread_stickers(payload: &StickersPayload) -> bool {
    match payload {
        StickersPayload::UpdateStickerSet { .. }
        | StickersPayload::StickerSets { .. }
        | StickersPayload::StickerSet { .. }
        | StickersPayload::TrendingStickerSets { .. }
        | StickersPayload::Stickers { .. }
        | StickersPayload::EmojiStatuses { .. }
        | StickersPayload::EmojiStatusCustomEmojis { .. }
        | StickersPayload::AnimatedEmoji { .. }
        | StickersPayload::EmojiReaction { .. }
        | StickersPayload::Emojis { .. }
        | StickersPayload::EmojiKeywords { .. }
        | StickersPayload::EmojiCategories { .. }
        | StickersPayload::Animations { .. }
        | StickersPayload::UpdateSavedAnimations { .. }
        | StickersPayload::UpdateAnimationSearchParameters { .. }
        | StickersPayload::UpdateInstalledStickerSets { .. }
        | StickersPayload::UpdateRecentStickers { .. }
        | StickersPayload::UpdateFavoriteStickers
        | StickersPayload::UpdateTrendingStickerSets { .. }
        | StickersPayload::UpdateDefaultReactionType { .. }
        | StickersPayload::UpdateActiveEmojiReactions { .. }
        | StickersPayload::EmojiEffectSticker { .. }
        | StickersPayload::AnimatedEmojiMessageClicked { .. }
        | StickersPayload::MessageEffect { .. }
        | StickersPayload::AvailableMessageEffects { .. } => false,
    }
}

fn feeds_unread_stories(payload: &StoriesPayload) -> bool {
    match payload {
        StoriesPayload::ReportStoryResult(..)
        | StoriesPayload::StoryInteractions { .. }
        | StoriesPayload::StoryStatistics { .. }
        | StoriesPayload::PublicForwards { .. }
        | StoriesPayload::FoundStories { .. }
        | StoriesPayload::UpdateStoryStealthMode { .. }
        | StoriesPayload::UpdateChatActiveStories { .. }
        | StoriesPayload::ChatActiveStories { .. }
        | StoriesPayload::Story { .. }
        | StoriesPayload::StoryAlbums { .. }
        | StoriesPayload::StoryAlbum { .. }
        | StoriesPayload::Stories { .. }
        | StoriesPayload::UpdateStoryDeleted { .. }
        | StoriesPayload::UpdateStoryPostSucceeded { .. }
        | StoriesPayload::UpdateStoryPostFailed { .. }
        | StoriesPayload::StoryAvailableReactions { .. }
        | StoriesPayload::CanPostStoryResult { .. } => false,
    }
}

fn feeds_unread_threads(payload: &ThreadsPayload) -> bool {
    match payload {
        ThreadsPayload::ForumTopics { .. }
        | ThreadsPayload::ForumTopic { .. }
        | ThreadsPayload::UpdateForumTopicInfo(..)
        | ThreadsPayload::UpdateForumTopic(..)
        | ThreadsPayload::ForumTopicAnswer(..) => true,
        ThreadsPayload::UpdateChatViewAsTopics { .. }
        | ThreadsPayload::UpdateSavedMessagesTopic(..)
        | ThreadsPayload::UpdateSavedMessagesTopicCount { .. }
        | ThreadsPayload::UpdateSavedMessagesTags { .. }
        | ThreadsPayload::SavedMessagesTags { .. }
        | ThreadsPayload::MessageThreadInfo(..)
        | ThreadsPayload::UpdateDirectMessagesChatTopic(..)
        | ThreadsPayload::DirectMessagesChatTopic(..) => false,
    }
}

fn feeds_unread_users(payload: &UsersPayload) -> bool {
    match payload {
        UsersPayload::UpdateUser { .. } | UsersPayload::Me { .. } => true,
        UsersPayload::UpdateUserStatus { .. }
        | UsersPayload::Users { .. }
        | UsersPayload::UpdateSecretChat { .. }
        | UsersPayload::SecretChat { .. }
        | UsersPayload::ImportedContacts { .. }
        | UsersPayload::CheckChatUsernameResult(..)
        | UsersPayload::UserFullInfo { .. }
        | UsersPayload::UpdateUserFullInfo { .. }
        | UsersPayload::ProfileShareThemeBackdrops(..)
        | UsersPayload::UserLink(..) => false,
    }
}
