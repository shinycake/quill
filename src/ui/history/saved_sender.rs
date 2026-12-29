//! Who a forwarded message is from, as a style shows it: the small picture
//! before the name (`message.forward.photo`), and in Saved Messages the
//! name and picture of a sender like in a group (`message.saved.sender`).
#![deny(clippy::indexing_slicing)]

use crate::ui::history_row::{RowChrome, SenderLabel};
use gpui_kit::component::Sizable;
use gpui_kit::component::avatar::Avatar;
use gpui_kit::*;
use quill::ids::{ChatId, UserId};
use quill::local_path::sandboxed_display_path;
use quill::state::{ForwardHeader, ForwardLink, HistoryMessage, Session};
use quill::style::{ForwardLook, Shown};
use quill::telegram::envelope::{ChatKind, MessageSender};
use std::path::PathBuf;

/// The text of the forward line without a size of the style's.
const LINE_TEXT: f32 = 14.;

fn photo_of(
    link: &ForwardLink,
    session: Option<&Session>,
    media_roots: &[PathBuf],
) -> Option<PathBuf> {
    let session = session?;
    let path = match link {
        ForwardLink::User(user_id) => session.user_photo_path(user_id.0),
        ForwardLink::Chat { chat_id, .. } => session.chat_photo_path(*chat_id),
        ForwardLink::Hidden | ForwardLink::Imported | ForwardLink::None => None,
    }?;
    sandboxed_display_path(path, media_roots)
}

/// The picture before the name of a forward line whose text is `text` large:
/// theirs, or their initials. None where the line names nobody.
pub(in crate::ui) fn small_photo(
    header: &ForwardHeader,
    text: Option<f32>,
    session: Option<&Session>,
    media_roots: &[PathBuf],
) -> Option<AnyElement> {
    if header.name.is_empty() {
        return None;
    }
    let edge = text.unwrap_or(LINE_TEXT) + 2.;
    let avatar = Avatar::new().name(header.name.clone()).with_size(px(edge));
    let avatar = match photo_of(&header.link, session, media_roots) {
        Some(path) => avatar.src(path),
        None => avatar,
    };
    Some(
        div()
            .debug_selector(|| "forward-photo".into())
            .flex_none()
            .self_center()
            .size(px(edge))
            .child(avatar)
            .into_any_element(),
    )
}

/// The row's chrome with the sender a forward in Saved Messages is from,
/// and who to open from their picture. `None` leaves the row as it is.
pub(in crate::ui) fn saved_chrome(
    chrome: &RowChrome,
    message: &HistoryMessage,
    look: &ForwardLook,
    session: Option<&Session>,
    media_roots: &[PathBuf],
) -> Option<(RowChrome, Option<MessageSender>)> {
    if look.saved_sender != Shown::Shown || message.is_outgoing {
        return None;
    }
    let session = session?;
    let me = session.my_user_id?;
    let saved = matches!(
        session.chats.get(&message.chat_id.0).map(|chat| &chat.kind),
        Some(ChatKind::Private { user_id }) if user_id.0 == me
    );
    // An open sublist holds what was saved from one chat: its title names it.
    if !saved || session.threads.saved.sublist.is_some() {
        return None;
    }
    let header = session.forward_header(message)?;
    if header.name.is_empty() {
        return None;
    }
    let sender = match header.link {
        ForwardLink::User(UserId(user_id)) => Some(MessageSender::User { user_id }),
        ForwardLink::Chat {
            chat_id: ChatId(chat_id),
            ..
        } => Some(MessageSender::Chat { chat_id }),
        ForwardLink::Hidden | ForwardLink::Imported | ForwardLink::None => None,
    };
    if sender == Some(MessageSender::User { user_id: me }) {
        return None;
    }
    let mut chrome = chrome.clone();
    chrome.sender = Some(SenderLabel {
        name: header.name.clone(),
        accent: header.accent,
        status: None,
    });
    chrome.sender_avatar = Some((
        header.name.clone(),
        photo_of(&header.link, Some(session), media_roots),
    ));
    Some((chrome, sender))
}
