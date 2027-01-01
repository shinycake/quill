//! Standalone boxes: profiles, contacts, chat look, export, tags and call rating.
#![deny(clippy::indexing_slicing)]

use super::*;
use gpui_kit::component::input::TextareaState;
use gpui_kit::*;
use quill::lang::{keys, tr};

pub(crate) struct DialogUi {
    /// The statistics page's "Export to File…" (`ui/statistics_export.rs`).
    pub(super) statistics_export: super::statistics_export::StatsExport,
    /// Profile layer opened from a sender avatar (tdesktop's
    /// `Info::LayerWidget`); presents `session.users_state.open_info_panel`.
    pub(super) profile_modal: Option<super::profile_modal::ProfileModal>,
    /// B10: edit-contact / birthday / personal-channel / share-contact
    /// dialog behind the profile panels.
    pub(super) profile_dialog: Option<ProfileDialog>,
    /// "Verify accounts" for the owner of a verifying bot.
    pub(super) bot_verify_dialog: Option<super::bot_verify_dialog::BotVerifyDialog>,
    /// Edit screen of a bot the viewer owns.
    pub(super) bot_edit_dialog: Option<super::bot_edit_dialog::BotEditDialog>,
    /// "Create Bot" from a managed-bot link.
    pub(super) bot_create_dialog: Option<super::bot_create_dialog::BotCreateDialog>,
    /// Settings -> Quick Replies (Telegram Business shortcuts).
    pub(super) quick_replies_dialog: Option<super::quick_replies::QuickRepliesDialog>,
    /// Settings -> Telegram Business.
    pub(super) business_dialog: Option<super::business::BusinessDialog>,
    /// A5: edit-profile dialog (name / bio / username / photo) opened
    /// from the user's own info panel.
    pub(super) edit_profile_dialog: Option<EditProfileDialog>,
    /// "Your color": name color, reply icon, profile color and icon.
    pub(super) peer_color_dialog: Option<super::peer_color_dialog::PeerColorDialog>,
    /// "Appearance" of a channel or group: colors and emoji status.
    pub(super) chat_appearance_dialog: Option<super::chat_appearance_dialog::ChatAppearanceDialog>,
    /// B10: a profile photo gallery whose list was requested; the viewer
    /// opens when it lands (checked by the poll loop), if nothing else
    /// happened in its window since.
    pub(super) pending_profile_gallery: Option<super::profile_panels::PendingGallery>,
    /// "Do you want to delete this photo?" for a photo deleted from the
    /// profile photo viewer, with whether an earlier photo's message goes
    /// for everyone.
    pub(super) photo_delete: Option<(quill::state::PhotoDelete, bool)>,
    /// Phase 6: add-contact dialog (phone + first/last name) opened from
    /// the user info panel.
    pub(super) add_contact_dialog: Option<AddContactDialog>,
    /// Slice A6: vCard import dialog opened from the Contacts tab
    /// settings section.
    pub(super) import_contacts_dialog: Option<ImportContactsDialog>,
    /// Batch 8: "Block {name}" box opened from the chat action bar.
    pub(super) block_bar_dialog: Option<super::chat_bars::BlockBarDialog>,
    /// "Invite to Bot" for a bot the user owns (`invite_to_bot_box`).
    pub(super) invite_to_bot: Option<quill::invite_to_bot::InviteToBot>,
    /// Theme and wallpaper picker for a chat.
    pub(super) chat_look_dialog: Option<super::chat_look_ui::ChatLookDialog>,
    /// The account wallpaper preview (gallery, `bg/` link, file).
    pub(super) wallpaper_preview: Option<super::wallpaper_preview::WallpaperPreview>,
    /// `setDefaultBackground` requests sent by Apply, still unanswered.
    /// They outlive the preview box (it closes at Apply, like tdesktop's),
    /// so the answer still flips the appearance; the account leaving the
    /// screen drops them with this struct.
    pub(super) wallpaper_applies: Vec<quill::ids::RequestId>,
    /// An installed wallpaper waiting for "Delete" to be confirmed.
    pub(super) wallpaper_remove: Option<i64>,
    /// The "Export chat history" box.
    pub(super) chat_export:
        super::export_state::ExportBox<super::export_box::ChatExportDraft, quill::export::Progress>,
    /// The "Export Telegram data" box (full account export).
    pub(super) account_export: super::export_state::ExportBox<
        super::account_export_box::AccountExportDraft,
        quill::export::account::AccountProgress,
    >,
    /// The Saved Messages sublist list, which pages near its end
    /// (`scroll_load`).
    pub(super) saved_scroll: ScrollHandle,
    pub(super) saved_asked: super::scroll_load::Asked,
    /// The comment field of the call-end card's rating editor. The stars
    /// and problems are the summary's own (`CallRating::Editing`); the
    /// comment stays here until the editor opens again.
    pub(super) rating_comment_input: Entity<TextareaState>,
    /// Business hours row of a profile: expanded schedule and time zone.
    pub(super) business_hours: super::profile_business::BusinessHoursUi,
    /// The Disable Sharing box for this private chat.
    pub(super) disable_sharing: Option<quill::ids::ChatId>,
    /// The Add-bot and Share-game boxes waiting for their request's answer.
    pub(super) box_send: super::bots_box_send::BoxSend,
}

/// The Business page saves its edits through the old client before it
/// goes (`close_business_saving`); the profile modal gives the session's
/// info column back, which would otherwise come back on switch-back as the
/// member's profile; the other boxes hold only flags.
impl crate::ui::on_screen::Farewell for DialogUi {
    fn farewell(
        app: &mut QuillApp,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<QuillApp>,
    ) {
        let _ = app.close_business_saving(false, window, cx);
        app.dismiss_profile_modal();
        // A shortcut change in flight is nobody's answer once the account
        // goes.
        app.close_quick_replies(cx);
        // The New Contact box's import opens no chat once the box is gone.
        if let Some(live) = app.main_client_mut() {
            live.driver.forget_new_contact();
        }
        // The appearance box's status choices are resolved while the
        // session's `status_picker` is `ChatAppearance`.
        app.close_chat_appearance_dialog(cx);
        // The color box's Apply waits on answers that are the old account's:
        // closing forgets them, or they sit in the acks for good.
        app.close_peer_color_dialog(cx);
        // An invite still out is the old account's answer.
        app.close_invite_to_bot(cx);
        if app
            .main_session()
            .is_some_and(|session| session.groups.private_sharing.request_box_chat().is_some())
        {
            app.close_sharing_request_box(cx);
        }
    }
}

impl DialogUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<QuillApp>) -> Self {
        // Phase C2i: comment field for the call-rating detail card.
        let rating_comment_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr(keys::Q_MISC_WHAT_WENT_WRONG_OPTIONAL))
                .auto_grow(1, 3)
                .submit_on_enter(false)
        });
        Self {
            statistics_export: Default::default(),
            profile_modal: None,
            profile_dialog: None,
            bot_verify_dialog: None,
            bot_edit_dialog: None,
            bot_create_dialog: None,
            box_send: Default::default(),
            quick_replies_dialog: None,
            business_dialog: None,
            edit_profile_dialog: None,
            peer_color_dialog: None,
            chat_appearance_dialog: None,
            pending_profile_gallery: None,
            photo_delete: None,
            add_contact_dialog: None,
            import_contacts_dialog: None,
            block_bar_dialog: None,
            invite_to_bot: None,
            chat_look_dialog: None,
            wallpaper_preview: None,
            wallpaper_applies: Vec::new(),
            wallpaper_remove: None,
            chat_export: Default::default(),
            account_export: Default::default(),
            saved_scroll: ScrollHandle::new(),
            saved_asked: Default::default(),
            rating_comment_input,
            business_hours: Default::default(),
            disable_sharing: None,
        }
    }
}
