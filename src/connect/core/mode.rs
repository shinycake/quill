//! Presentation mode of a [`ConnectDriver`]: on-screen vs background account.
//!
//! Background accounts stay connected to TDLib so they can raise notifications,
//! track unread counts, and switch to the screen without restarting, while
//! skipping UI-only work (chat-list avatars, profile thumbs, attach-bot icons,
//! direct-messages topic preloads, active story paging, and quick-reply
//! shortcuts). What the unread badges count is kept: the archive is paged as
//! on screen, and forum topics are preloaded (fewer at once) and refreshed.
//! Of the chat pictures, only those of chats with a queued notification are
//! downloaded, and of the user pictures only the account's own, for its row
//! in the main menu.
//! Promoting a driver from [`DriverMode::Background`] to
//! [`DriverMode::OnScreen`] triggers a catch-up refresh so everything the
//! screen shows populates immediately.
use super::*;

/// Whether a [`ConnectDriver`] currently drives the account on screen or a
/// signed-in account kept connected in the background.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DriverMode {
    /// The account currently shown in the UI.
    #[default]
    OnScreen,
    /// A signed-in background account (notifications, unread badge, instant
    /// account switching).
    Background,
}

impl<S: JsonSender> ConnectDriver<S> {
    /// The driver's current presentation mode.
    pub fn driver_mode(&self) -> DriverMode {
        self.driver_mode
    }

    /// True while this driver runs for a background account.
    pub fn is_background(&self) -> bool {
        self.driver_mode == DriverMode::Background
    }

    /// Switch presentation mode. Promoting from [`DriverMode::Background`] to
    /// [`DriverMode::OnScreen`] triggers a catch-up refresh for the UI-only
    /// fetches skipped while in the background.
    pub fn set_driver_mode(&mut self, mode: DriverMode) {
        let promoted = self.driver_mode == DriverMode::Background && mode == DriverMode::OnScreen;
        let demoted = self.driver_mode == DriverMode::OnScreen && mode == DriverMode::Background;
        self.driver_mode = mode;
        if demoted {
            // Pictures the screen asked for and no tick sent yet: no view
            // shows them now, and they are claimed again by one that does.
            let _ = self.session.take_avatar_claims();
        }
        if promoted {
            self.catch_up_on_screen();
        }
    }

    /// Populate UI-only resources skipped while running in
    /// [`DriverMode::Background`]. Send errors are non-fatal: each resource
    /// remains eligible for the next ingest or user action.
    fn catch_up_on_screen(&mut self) {
        if !self.chats_path_active() {
            return;
        }
        let chat_photos: Vec<i32> = self
            .session
            .chats
            .values()
            .filter_map(|chat| chat.photo_file_id)
            .collect();
        self.session.media.avatar_due.extend(chat_photos);
        self.preload_known_forums();
        self.ask_unlisted_open_topics();
        self.ask_owed_topics();
        let _ = self.maybe_load_active_stories(StoryListView::Main);
        let _ = self.maybe_load_active_stories(StoryListView::Archive);
        let _ = self.ensure_quick_reply_shortcuts();
        let _ = self.maybe_download_chat_list_photos();
        let _ = self.maybe_download_profile_thumbs();
        let _ = self.maybe_download_attach_bot_icons();
    }
}
