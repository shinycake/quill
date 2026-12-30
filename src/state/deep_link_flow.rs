//! The deep-link flow: what a `t.me` / `tg:` link asks for and the stage its
//! requests are in.
use super::*;

/// `parity:platform-deep-links`: the actionable destination parsed out of
/// a `deepLinkInfo` answer. TDLib marks the action with
/// `textEntityTypeTextUrl` entities whose `url` is a `tg://` URL (see
/// `parse_deep_link_action` in `connect::deep_links`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLinkAction {
    /// `tg://resolve?domain=<username>` with optional `start=`,
    /// `post=`, `story=` query params. (`startgroup=` is out of slice
    /// and ignored.)
    OpenUsername {
        domain: String,
        start_param: Option<String>,
        post: Option<i64>,
        story_id: Option<i32>,
    },
    /// `tg://join?invite=<hash>`.
    JoinInvite { hash: String },
    /// `tg://openmessage?user_id=<id>&message_id=<id>`.
    OpenMessage { user_id: i64, message_id: i64 },
    /// `tg://privatepost?channel=<id>&post=<id>` (the `t.me/c/<id>/<msg>`
    /// form for private channels/supergroups). Resolved via `getChat`
    /// with the TDLib channel dialog id `-(10^12) - channel_id`, then
    /// jumps to the post like `post=`.
    OpenChannelPost { channel_id: i64, post: i64 },
    /// `tg://user?id=<id>`.
    OpenUser { user_id: i64 },
    /// `internalLinkTypePublicChat` with a `text=` draft, a `free=` token or
    /// both: apply the token when the chat is a user's, open the chat and
    /// prefill the composer (never sent).
    OpenPublicChatDraft {
        domain: String,
        draft: String,
        unpaid_token: Option<String>,
    },
    /// `internalLinkTypeMessage`: `getMessageLinkInfo(url)` finds the chat,
    /// message, thread and `?t=` timestamp.
    MessageLink { url: String },
    /// Result of [`Self::MessageLink`]: `getChat`, then jump to the message,
    /// open its thread and seek the media timestamp.
    OpenChatById {
        chat_id: i64,
        message_id: i64,
        media_timestamp: Option<i32>,
        thread_id: Option<i64>,
    },
    /// `addstickers` / `addemoji`: `searchStickerSet(name)`, then the set
    /// preview dialog.
    StickerSet { name: String },
    /// `+phone` / `tg://resolve?phone=`: `searchUserByPhoneNumber`.
    UserPhone {
        phone: String,
        draft: String,
        unpaid_token: Option<String>,
    },
    /// `t.me/contact/<token>`: `searchUserByToken`.
    UserToken {
        token: String,
        unpaid_token: Option<String>,
    },
    /// Result of [`Self::UserPhone`] and [`Self::UserToken`]:
    /// `createPrivateChat`, apply `unpaid_token`, prefill `draft`.
    OpenUserDraft {
        user_id: i64,
        draft: String,
        unpaid_token: Option<String>,
    },
    /// `internalLinkTypeChatBoost`: `getChatBoostLinkInfo(url)` finds the
    /// channel.
    BoostLink { url: String },
    /// Result of [`Self::BoostLink`]: `getChat`, then the channel's info
    /// panel with its boost status and the Boost button.
    OpenChannelBoost { chat_id: i64 },
    /// `internalLinkTypeVideoChat`: open the group or channel, then offer
    /// its voice chat, video chat or live stream with the link's invite
    /// hash (`crate::call_link`).
    OpenVideoChat {
        domain: String,
        invite_hash: String,
        live_stream: bool,
    },
    /// Chosen share target: prefill the composer with `text`.
    ShareDraft { text: String },
    /// `internalLinkTypeGame`: resolve the bot, then pick a chat to send the
    /// game to (tdesktop `ShowShareGameBox`).
    ShareGame {
        domain: String,
        game_short_name: String,
    },
    /// `internalLinkTypeBotStartInGroup` / `internalLinkTypeBotAddToChannel`:
    /// resolve the bot, then pick the group or channel to add it to.
    AddBot {
        domain: String,
        invite: crate::bot_invite::Invite,
    },
    /// `internalLinkTypeWebApp`: resolve the bot, `searchWebApp`, the open
    /// box, then `getWebAppLinkUrl`.
    OpenWebAppLink {
        domain: String,
        short_name: String,
        start_parameter: String,
    },
    /// `internalLinkTypeMainWebApp`: resolve the bot, then `getMainWebApp`.
    OpenMainWebApp {
        domain: String,
        start_parameter: String,
    },
    /// `internalLinkTypeAttachmentMenuBot`: resolve the bot, add it to the
    /// attachment menu if needed, then `openWebApp` in the current chat.
    OpenAttachmentBot { domain: String, url: String },
    /// `internalLinkTypeBotInvite` (TDLib 1.8.71): resolve the bot; one the
    /// user owns opens the "Invite to Bot" box, any other its chat
    /// (tdesktop `ShowResolvedBotInvite`).
    InviteToBot { domain: String },
    /// `internalLinkTypeRequestManagedBot`: resolve the manager bot, then
    /// the "Create Bot" dialog with the suggested name and username.
    CreateManagedBot {
        domain: String,
        suggested_username: String,
        suggested_name: String,
    },
}

/// `parity:platform-deep-links`: the single active deep-link flow. One
/// slot, not a map — the app processes at most one launch link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLinkState {
    /// Checked invite awaiting explicit user confirmation; never auto-joins.
    InvitePreview {
        hash: String,
        title: String,
        member_count: i32,
        creates_join_request: bool,
        is_channel: bool,
        /// The `checkChatInviteLink` request that answered; the box is up
        /// for it.
        request: RequestId,
    },
    /// `getDeepLinkInfo` / `getInternalLinkType` in flight as `request`;
    /// only its answer or error moves the flow. `original` is the link text
    /// a `getInternalLinkType` lookup resolves (the proxy hand-off and the
    /// web fallback need it back); empty for a `getDeepLinkInfo` lookup.
    ResolvingInfo {
        request: RequestId,
        original: String,
    },
    /// `deepLinkInfo` answer parsed. The UI consumes this once: with an
    /// action it fires the follow-up request, otherwise (or when
    /// `need_update`) it shows `text` in a dialog.
    Info {
        text: String,
        need_update: bool,
        action: Option<DeepLinkAction>,
        /// The lookup request that answered.
        request: RequestId,
    },
    /// Follow-up request (`searchPublicChat` / `createPrivateChat` /
    /// `checkChatInviteLink` / confirmed `joinChatByInviteLink` / `getChat`) in flight.
    /// Only the answer or error of `request` leaves this stage.
    ResolvingChat {
        action: DeepLinkAction,
        request: RequestId,
    },
    /// `applyUnpaidMessagesToken` for `user_id`, whose private chat the
    /// link resolved to, in flight as `request`. Its answer and its error
    /// both open the chat (tdesktop `ApplyNoPaidToken`).
    ApplyingUnpaidToken {
        chat_id: ChatId,
        user_id: i64,
        /// Without its token: it is applied once.
        action: DeepLinkAction,
        request: RequestId,
    },
    /// Follow-up resolved to a chat; the UI consumes this once to open
    /// the chat (and jump / prefill / open the story per `action`).
    ChatReady {
        chat_id: ChatId,
        action: DeepLinkAction,
        /// The follow-up request that answered: what the open carries, so
        /// work queued by one flow (the Premium `/start`) is never done for
        /// another flow's chat.
        request: RequestId,
    },
    /// Info or error text for the UI to show in a dialog, consumed once.
    ShowText(String),
    /// A link that needs no follow-up request; the UI acts on it once.
    Ui(crate::deep_link_types::DeepLinkUi),
    /// TDLib calls the link unknown: the UI asks `getDeepLinkInfo` for it.
    Unknown { link: String },
}

/// The deep-link flow in progress: its stage and who started it, one value
/// (set when the flow starts, kept while it continues, gone with it).
/// `from_agent`: the flow was started by a step the agent UI driver
/// injected; the UI re-checks what an agent's flow opens
/// (`guard::with_injecting`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepLinkFlow {
    pub stage: DeepLinkState,
    pub from_agent: bool,
    /// True when the link entered from the OS / launch args rather than
    /// inside an in-app chat (`internalLinkTypeOauth` requires this).
    pub from_outside: bool,
    /// The chat window the link was clicked in, whose boxes and chat open
    /// it takes (`None`: the main window). It lives and dies with the flow:
    /// every terminal state consumes the flow with it.
    pub window: Option<crate::ids::ChatId>,
}

impl DeepLinkState {
    /// The request a stage belongs to; answers of an older flow's requests
    /// are dropped by comparing it.
    pub fn request(&self) -> Option<RequestId> {
        match self {
            Self::InvitePreview { request, .. }
            | Self::ResolvingInfo { request, .. }
            | Self::Info { request, .. }
            | Self::ResolvingChat { request, .. }
            | Self::ApplyingUnpaidToken { request, .. } => Some(*request),
            Self::ChatReady { .. } | Self::ShowText(_) | Self::Ui(_) | Self::Unknown { .. } => None,
        }
    }
}

impl DeepLinkAction {
    /// Takes the token that lets the account write to the link's user for
    /// free (`unpaid_messages_token`).
    pub(crate) fn take_unpaid_token(&mut self) -> Option<String> {
        match self {
            Self::OpenPublicChatDraft { unpaid_token, .. }
            | Self::UserPhone { unpaid_token, .. }
            | Self::UserToken { unpaid_token, .. }
            | Self::OpenUserDraft { unpaid_token, .. } => unpaid_token.take(),
            _ => None,
        }
    }
}
