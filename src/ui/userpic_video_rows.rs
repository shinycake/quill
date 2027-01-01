//! Where video userpics play ([`super::userpic_videos`]): the userpic
//! beside a user's messages and a private chat's row in the chat list,
//! the places tdesktop calls `validateVideoUserpic` (history_inner_widget,
//! history_view_list_widget, dialogs_inner_widget). The chat header and
//! search results keep the still, as in tdesktop.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::history_row::{RowChrome, SenderAvatar};
use super::userpic_videos::{Surface, UserpicFrame};
use gpui_kit::*;
use quill::ids::FileId;
use quill::state::UserpicVideo;
use quill::telegram::envelope::{ChatKind, MessageSender};

/// The userpic's side beside messages (`message_chrome`).
pub(super) const HISTORY_USERPIC: f32 = 32.;

impl QuillApp {
    /// `user_id`'s playing clip on `surface`, `size` pt; `None`
    /// keeps the still. A clip still unknown asks for the user's full info;
    /// one not downloaded yet downloads.
    pub(super) fn userpic_frame(
        &self,
        surface: Surface,
        user_id: i64,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Option<UserpicFrame> {
        if !super::video_player::supported() {
            return None;
        }
        let session = self.window_session()?;
        let clip = match session.userpic_video(user_id) {
            UserpicVideo::Still => return None,
            UserpicVideo::Unknown => {
                self.defer_userpic_fetch(UserpicFetch::FullInfo(user_id), cx);
                return None;
            }
            UserpicVideo::Clip(clip) => clip,
        };
        // A clip whose file entry TDLib has not reported yet downloads too:
        // `should_download` asks for a file nobody knows.
        let usable = session
            .media
            .files
            .get(&clip.0)
            .and_then(|file| file.usable_path());
        let Some(path) = usable else {
            if session.should_download(clip) {
                self.defer_userpic_fetch(UserpicFetch::Clip(clip), cx);
            }
            return None;
        };
        let roots = self.media_display_roots();
        let videos = &self.players.userpic_videos;
        let key = (surface, user_id);
        let player = videos.frame(
            key,
            clip,
            size,
            || quill::local_path::sandboxed_display_path(path, &roots),
            cx,
        )?;
        Some(UserpicFrame::new(videos.clone(), key, player))
    }

    fn defer_userpic_fetch(&self, fetch: UserpicFetch, cx: &mut Context<Self>) {
        self.defer_screen(cx, move |this, _| {
            let Some(live) = this.window_client_mut() else {
                return;
            };
            let _ = match fetch {
                UserpicFetch::FullInfo(user_id) => live.driver.fetch_userpic_full_info(user_id),
                UserpicFetch::Clip(file_id) => live.driver.download_file(file_id, 1),
            };
        });
    }

    /// A history row's userpic: the chrome's, with the sender's clip.
    pub(super) fn history_sender_avatar(
        &self,
        chrome: &RowChrome,
        sender: Option<MessageSender>,
        cx: &mut Context<Self>,
    ) -> Option<SenderAvatar> {
        let (name, photo) = chrome.sender_avatar.clone()?;
        let video = match sender {
            Some(MessageSender::User { user_id }) if !name.is_empty() => {
                let surface = self.history_userpic_surface();
                self.userpic_frame(surface, user_id, HISTORY_USERPIC, cx)
            }
            _ => None,
        };
        Some(SenderAvatar { name, photo, video })
    }

    /// A chat-list row's clip: a private chat's user, except Saved
    /// Messages.
    pub(super) fn chat_row_userpic(
        &self,
        kind: &ChatKind,
        saved: bool,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Option<UserpicFrame> {
        let ChatKind::Private { user_id } = kind else {
            return None;
        };
        if saved {
            return None;
        }
        self.userpic_frame(Surface::ChatList, user_id.0, size, cx)
    }

    /// The history surface of the window being built: the main window's,
    /// or that of the chat window in scope (each history keeps its own
    /// players, as each tdesktop history widget does).
    pub(super) fn history_userpic_surface(&self) -> Surface {
        Surface::History(self.windows.here().os())
    }

    /// The view to redraw for the history being built: its window's
    /// conversation slice.
    pub(super) fn history_redraw_target(&self) -> Option<EntityId> {
        self.slices.current()
    }

    /// Whether something covers the chat of the window being built, as
    /// tdesktop pauses the clips for any `GifPauseReason` (a layer, the
    /// emoji panel, inline results, a round video with sound).
    fn userpics_covered(&self) -> bool {
        self.viewer.state.is_open()
            || self.stories.viewer.is_open()
            || self.kit_dialog_open()
            || self.profile_modal_active()
            || self.media_panel_open()
            || self.chat_ui.inline.is_open()
            || self.players.inline_videos.any_sounding()
    }

    /// At the start of every main-window frame: the clips hold still while
    /// no Quill window is in front, and the main window's while something
    /// covers its chat.
    pub(super) fn sync_userpic_videos(&self, active: bool, scale: f32, history_drawn: bool) {
        if let Some(session) = self.window_session() {
            self.players.userpic_videos.own(&session.account);
        }
        self.players.userpic_videos.frame_start(
            !active,
            self.userpics_covered(),
            scale,
            history_drawn,
        );
    }

    /// At each render of the chat window `key`, its state in place: its clips
    /// hold still while something covers its chat.
    pub(super) fn sync_window_userpic_videos(&self, key: super::chat_window::WindowKey) {
        self.players
            .userpic_videos
            .cover_window(key.os(), self.userpics_covered());
    }
}

#[derive(Clone, Copy)]
enum UserpicFetch {
    FullInfo(i64),
    Clip(FileId),
}
