//! Methods moved out of `chat_list.rs` to keep files under 1000 lines.

use super::*;
use crate::ui::status_note::StatusNote;
use quill::lang::{keys, tr};
use quill::state::ChatSummary;
use quill::telegram::envelope::ChatList;

impl QuillApp {
    /// The list whose pin a chat's menu, swipe and select-bar actions read
    /// and change: the shown folder when the chat is in it, else the archive
    /// or the main list.
    pub(in crate::ui) fn chat_pin_list(&self, chat: &ChatSummary) -> ChatList {
        match self.chat_list.view.folder() {
            Some(folder_id) if chat.folder_positions.contains_key(&folder_id) => {
                ChatList::Folder(folder_id)
            }
            _ if chat.in_archive() => ChatList::Archive,
            _ => ChatList::Main,
        }
    }

    /// Slice CL1: Pin / Unpin from the chat-row context menu
    /// (`toggleChatIsPinned`, schema 1.8.67, line 13678). The pin-limit
    /// pre-check mirrors TGX `ChatsController`: count pinned chats of
    /// the same secrecy class in the target list against
    /// `pinned_chat_count_max` / `pinned_archived_chat_count_max`
    /// (`updateOption`); at the limit the request is never sent and the
    /// TGX message shows instead.
    pub(in crate::ui) fn toggle_chat_pin(&mut self, chat_id: ChatId, cx: &mut Context<Self>) {
        self.try_toggle_chat_pin(chat_id, cx);
    }

    /// [`Self::toggle_chat_pin`], saying whether the pin limit stopped it
    /// (the limit box is up): a bulk pin stops at the first refusal. A
    /// pin counts as soon as its request is sent (the driver flips the
    /// chat optimistically), so each chat of a batch sees the ones before
    /// it.
    pub(in crate::ui) fn try_toggle_chat_pin(
        &mut self,
        chat_id: ChatId,
        cx: &mut Context<Self>,
    ) -> bool {
        let session = match self.session() {
            Some(session) => session,
            None => return true,
        };
        let chat = match session.chats.get(&chat_id.0) {
            Some(chat) => chat,
            None => return true,
        };
        let list = self.chat_pin_list(chat);
        let pinned = chat.is_pinned_in(list);
        let secret = matches!(chat.kind, ChatKind::Secret { .. });
        // A folder's limit counts its included chats too, which only TDLib
        // knows for sure: it refuses, and the pin rolls back with a note.
        let limit = match list {
            ChatList::Main => Some((
                session.chat_list.pinned_chat_count_max,
                quill::premium_limits::PremiumLimitKind::Pins,
            )),
            ChatList::Archive => Some((
                session.chat_list.pinned_archived_chat_count_max,
                quill::premium_limits::PremiumLimitKind::PinsArchive,
            )),
            ChatList::Folder(_) | ChatList::Unknown => None,
        };
        if !pinned && let Some((limit, kind)) = limit {
            let pinned_count = session
                .chats
                .values()
                .filter(|c| {
                    c.is_pinned_in(list) && matches!(c.kind, ChatKind::Secret { .. }) == secret
                })
                .count() as i32;
            if pinned_count >= limit.max(0) {
                // tdesktop `PinsLimitBox`: the limit box, with Premium's
                // higher limit as the way out.
                self.show_premium_limit(kind, 0, cx);
                return false;
            }
        }
        if let Some(live) = self.clients.live.as_mut() {
            let result = live.driver.toggle_chat_pin(chat_id, list, !pinned);
            self.set_note(match result {
                Ok(Some(_)) if pinned => StatusNote::silent(tr(keys::Q_CHATLIST_UNPINNING)),
                Ok(Some(_)) => StatusNote::silent(tr(keys::Q_CHATLIST_PINNING)),
                Ok(None) => StatusNote::silent(tr(keys::Q_CHATLIST_PIN_REQUEST_ALREADY_IN_FLIGHT)),
                Err(_) => StatusNote::error(tr(keys::Q_CHATLIST_COULD_NOT_CHANGE_PIN)),
            });
            cx.notify();
            return true;
        }
        if self.clients.demo.as_deref().is_some() {
            self.apply_demo_pin(chat_id, !pinned, list);
            self.set_note(if pinned {
                StatusNote::silent(tr(keys::Q_LEFTOVERS_UNPINNED))
            } else {
                StatusNote::silent(tr(keys::SR_CHAT_PINNED))
            });
            cx.notify();
        }
        true
    }

    /// Slice CL1: Mark as read / Mark as unread from the chat-row
    /// context menu. Mark-as-read reads the whole chat
    /// (`ConnectDriver::mark_chat_as_read`, tdesktop `MarkAsReadThread`).
    /// Mark-as-unread is the plain toggle (TGX only offers it when
    /// `unreadCount == 0`, which the menu label gates).
    pub(in crate::ui) fn toggle_chat_marked_as_unread(
        &mut self,
        chat_id: ChatId,
        cx: &mut Context<Self>,
    ) {
        let marked = self
            .session()
            .and_then(|session| session.chats.get(&chat_id.0))
            .is_some_and(|chat| chat.is_marked_as_unread || chat.unread_count > 0);
        // Server-side unread with nothing known to read till (no last
        // message, no loaded rows, no loaded topics) can't be marked read;
        // say so instead of "request already in flight".
        let nothing_to_view = self.session().is_some_and(|session| {
            session.chats.get(&chat_id.0).is_some_and(|c| {
                c.unread_count > 0
                    && !c.is_marked_as_unread
                    && c.unread_mention_count == 0
                    && c.unread_reaction_count == 0
            }) && session.mark_read_target(chat_id).is_none()
                && session.unread_forum_topics(chat_id).is_empty()
        });
        if marked && nothing_to_view && self.clients.live.as_ref().is_some() {
            self.set_note(StatusNote::silent(tr(
                keys::Q_CHATLIST_OPEN_THE_CHAT_TO_MARK,
            )));
            cx.notify();
            return;
        }
        if let Some(live) = self.clients.live.as_mut() {
            let result = if marked {
                live.driver.mark_chat_as_read(chat_id)
            } else {
                live.driver.toggle_chat_marked_as_unread(chat_id, true)
            };
            self.set_note(match result {
                Ok(Some(_)) if marked => StatusNote::silent(tr(keys::Q_CHATLIST_MARKING_AS_READ)),
                Ok(Some(_)) => StatusNote::silent(tr(keys::Q_CHATLIST_MARKING_AS_UNREAD)),
                Ok(None) => StatusNote::silent(tr(keys::Q_CHATLIST_REQUEST_ALREADY_IN_FLIGHT)),
                Err(_) => StatusNote::error(tr(keys::Q_CHATLIST_COULD_NOT_CHANGE_READ_STATE)),
            });
            cx.notify();
            return;
        }
        if self.clients.demo.as_deref().is_some() {
            self.apply_demo_marked_as_unread(chat_id, !marked);
            self.set_note(if marked {
                StatusNote::silent(tr(keys::Q_CHATLIST_MARKED_AS_READ))
            } else {
                StatusNote::silent(tr(keys::Q_CHATLIST_MARKED_AS_UNREAD))
            });
            cx.notify();
        }
    }
}
