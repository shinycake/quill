//! Keeps the native window title in step with the open chat and the unread
//! total (`quill::window_title`). `Window::set_window_title` is backed on
//! macOS, Linux and Windows, so this needs no per-platform code.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::window_title::{TitleChat, window_title};

impl QuillApp {
    /// Call once per frame; the title is only handed to the platform when
    /// it changed.
    pub(super) fn sync_window_title(&self, window: &mut Window) {
        let title = self.window_title_in_place();
        let unchanged = self
            .frame
            .window_title_shown
            .try_borrow()
            .is_ok_and(|shown| *shown == title);
        if unchanged {
            return;
        }
        window.set_window_title(&title);
        // `QUILL_TRACE_TITLE=1`: print each title (what the platform shows).
        if std::env::var_os("QUILL_TRACE_TITLE").is_some() {
            eprintln!(
                "title: {:?} (window reports {:?})",
                title,
                window.window_title()
            );
        }
        if let Ok(mut shown) = self.frame.window_title_shown.try_borrow_mut() {
            *shown = title;
        }
    }

    /// The title of the window whose state is in place: its chat (Saved
    /// Messages by that name, an open topic by the topic's), its unread
    /// count and the total. A chat window's title is this with its view in
    /// place (`chat_window_title`).
    pub(super) fn window_title_in_place(&self) -> String {
        // A locked app shows no chat name (tdesktop: `locked ? nullptr`).
        if self.account.passcode.is_locked() {
            return window_title(None, 0, None);
        }
        let Some(session) = self.window_session() else {
            return window_title(None, 0, None);
        };
        // Every account counts, like tdesktop's `Core::App().unreadBadge()`.
        // The count is copied out before another module is asked for the
        // other accounts', so no guard is held across that call.
        let own = self
            .frame
            .title_badge
            .try_borrow_mut()
            .map(|mut badge| badge.get(session, &session.settings.badge_prefs))
            .unwrap_or_default();
        let total = own.saturating_add(quill::notify_accounts::other_accounts_unread().count);
        let open = session
            .open_chat_id()
            .and_then(|id| session.chats.get(&id.0));
        let topic = open.and_then(|chat| session.open_topic_info(chat.id));
        let name = open.map(|chat| {
            if let Some(topic) = &topic {
                topic.name.clone()
            } else if session.is_saved_messages(chat.id) {
                tr(keys::SAVED_MESSAGES).to_string()
            } else {
                chat.title.clone()
            }
        });
        let unread = match (&topic, open) {
            (Some(topic), _) => topic.unread_count,
            (None, Some(chat)) => chat.unread_count,
            (None, None) => 0,
        };
        let chat = name.as_deref().map(|name| TitleChat {
            name,
            unread: unread.max(0) as u32,
        });
        window_title(chat, total, self.title_account_name().as_deref())
    }
}
