use super::*;
use crate::chat_row_a11y::{ChatRowA11yInput, format_chat_row_label};
use crate::density::Density;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::AccountKey;
use crate::state::Session;
use crate::style::{Style, classic};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const PHOTO: &str = r#"{"@type":"messagePhoto","photo":{"@type":"photo","sizes":[]},"caption":{"@type":"formattedText","text":"","entities":[]}}"#;
const VIDEO: &str = r#"{"@type":"messageVideo","video":{"@type":"video","duration":1,"width":32,"height":18,"video":{"@type":"file","id":4}},"caption":{"@type":"formattedText","text":"","entities":[]}}"#;
const STICKER: &str = r#"{"@type":"messageSticker","sticker":{"@type":"sticker","id":"1","set_id":"0","width":512,"height":512,"emoji":"😀","format":{"@type":"stickerFormatWebp"},"sticker":{"@type":"file","id":5}}}"#;
const TEXT: &str =
    r#"{"@type":"messageText","text":{"@type":"formattedText","text":"😀","entities":[]}}"#;
const FORWARDED: &str = r#","forward_info":{"@type":"messageForwardInfo","origin":{"@type":"messageOriginHiddenUser","sender_name":"Eve"},"date":1}"#;

fn shape(body: &str) -> Arc<Shape> {
    let loaded = Style::parse(format!("format: 1;\n{body}").as_bytes()).expect("used");
    loaded.style.at_full_width(Density::Standard).clone()
}

/// A chat with these messages, all of album 5; the last is its last one.
fn session(contents: &[&str], more: &str) -> Session {
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let mut session = Session::new(AccountKey::primary(), Arc::new(MemorySink::new()));
    let seq = AtomicU64::new(session.last_seq);
    let mut apply = |json: &str| {
        let update = crate::telegram::client::copy_and_parse(json, &seq, &sink);
        session.apply(update.expect("the update is read"));
    };
    apply(
        r#"{"@type":"updateNewChat","chat":{"id":7,"title":"Lake","type":{"@type":"chatTypePrivate","user_id":7},"unread_count":0,"photo":null}}"#,
    );
    for (id, content) in contents.iter().enumerate() {
        let message = format!(
            r#"{{"@type":"message","id":{},"chat_id":7,"is_outgoing":false,"date":1790700000,"media_album_id":"5"{more},"content":{content}}}"#,
            id + 1
        );
        apply(&format!(
            r#"{{"@type":"updateNewMessage","message":{message}}}"#
        ));
        apply(&format!(
            r#"{{"@type":"updateChatLastMessage","chat_id":7,"last_message":{message},"positions":[]}}"#
        ));
    }
    session
}

fn words(contents: &[&str], shape: &Shape) -> Option<String> {
    let session = session(contents, "");
    let chat = session.chats.get(&7).expect("the chat");
    label(chat, session.last_album(chat).as_ref(), shape)
}

#[test]
fn an_album_says_how_many_and_a_sticker_what_it_is() {
    let asked = shape("chat_row.album.label: count; chat_row.sticker.label: word;");
    let plain = classic(Density::Standard);
    for (contents, said) in [
        (&[PHOTO, PHOTO][..], Some("2 photos")),
        (&[VIDEO, VIDEO, VIDEO], Some("3 videos")),
        (&[PHOTO, VIDEO], Some("Album")),
        // Alone, or as far as Quill knows.
        (&[PHOTO], None),
        (&[STICKER], Some("😀 Sticker")),
        // An emoji someone wrote is no sticker.
        (&[TEXT], None),
    ] {
        assert_eq!(words(contents, &asked).as_deref(), said, "{contents:?}");
        assert_eq!(words(contents, plain), None, "{contents:?}");
    }
    let caption = PHOTO.replace(r#""text":"""#, r#""text":"The lake""#);
    assert_eq!(words(&[&caption, PHOTO], &asked), None, "it has a caption");
}

#[test]
fn a_screen_reader_says_what_the_row_shows() {
    let session = session(&[PHOTO, PHOTO], FORWARDED);
    let chat = session.chats.get(&7).expect("the chat");
    assert!(chat.last_is_forwarded());
    let said = |label: Option<&str>, forwarded: bool| {
        format_chat_row_label(&ChatRowA11yInput {
            chat,
            title: "Lake",
            self_chat: false,
            pin_list: crate::telegram::envelope::ChatList::Main,
            is_bot: false,
            online: false,
            title_badge: None,
            muted: false,
            preview_sender: None,
            caption: None,
            label,
            forwarded,
            forum: None,
            promotion: None,
            date_audio: None,
        })
    };
    assert_eq!(said(None, false), "Lake, Photo, Received");
    assert_eq!(
        said(Some("2 photos"), true),
        "Lake, Forwarded message, 2 photos, Received"
    );
}
