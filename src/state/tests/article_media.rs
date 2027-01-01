//! The files of an article reach everything that lists a message's files:
//! the file map, the automatic downloads under the settings of each kind,
//! the map tiles, and the items' own lookups.
use super::common::*;
use super::*;
use crate::ids::MessageId;
use crate::rich::ArticleOwner;
use crate::settings::SourceLimits;
use crate::telegram::envelope::MessageContent;
use serde_json::{Value, json};

const CHAT: ChatId = ChatId(1);
const ARTICLE: MessageId = MessageId(20);

fn file(id: i32) -> Value {
    serde_json::from_str(&media_file_json(id, "", false)).expect("a file")
}

fn caption() -> Value {
    json!({"@type": "pageBlockCaption", "text": {"@type": "richTextPlain", "text": "words"},
        "credit": {"@type": "richTextPlain", "text": ""}})
}

fn photo(small: i32, spoiler: bool) -> Value {
    json!({"@type": "pageBlockPhoto", "caption": caption(), "url": "", "has_spoiler": spoiler,
        "photo": {"@type": "photo", "has_stickers": false, "minithumbnail": null, "sizes": [
            {"@type": "photoSize", "type": "m", "photo": file(small), "width": 320, "height": 168,
             "progressive_sizes": []},
            {"@type": "photoSize", "type": "y", "photo": file(small + 1), "width": 1280,
             "height": 672, "progressive_sizes": []}]}})
}

fn with_thumb(kind: &str, field: &str, id: i32) -> Value {
    let mut media = json!({"@type": field, "duration": 5, "width": 640, "height": 360,
        "file_name": "a", "mime_type": "video/mp4", "has_stickers": false,
        "supports_streaming": true, "minithumbnail": null, "title": "", "performer": "",
        "thumbnail": {"@type": "thumbnail", "format": {"@type": "thumbnailFormatJpeg"},
            "width": 320, "height": 180, "file": file(id)}});
    media[field] = file(id + 1);
    json!({"@type": kind, "caption": caption(), "need_autoplay": false, "is_looped": false,
        "has_spoiler": false, field: media})
}

fn voice(id: i32) -> Value {
    json!({"@type": "pageBlockVoiceNote", "caption": caption(),
        "voice_note": {"@type": "voiceNote", "duration": 3, "waveform": "",
            "mime_type": "audio/ogg", "speech_recognition_result": null, "voice": file(id)}})
}

fn map() -> Value {
    json!({"@type": "pageBlockMap", "caption": caption(), "zoom": 13, "width": 600, "height": 300,
        "location": {"@type": "location", "latitude": 45.5, "longitude": 7.25,
            "horizontal_accuracy": 0.0}})
}

/// Every kind, half of it nested: thumbnails 31, 41, 51, 71, whole files
/// 32, 42, 52, 60, 72, 80, and a covered photo of files 91 and 92.
fn blocks() -> Value {
    json!([
        photo(31, false),
        {"@type": "pageBlockBlockQuote", "credit": null, "blocks": [
            with_thumb("pageBlockVideo", "video", 41),
            with_thumb("pageBlockAnimation", "animation", 51)]},
        {"@type": "pageBlockList", "items": [{"@type": "pageBlockListItem", "label": "•",
            "type": "", "blocks": [voice(60), map()]}]},
        {"@type": "pageBlockDetails", "is_open": true, "header": null, "blocks": [
            with_thumb("pageBlockDocument", "document", 71)]},
        {"@type": "pageBlockAudio", "caption": caption(), "audio": {"@type": "audio",
            "duration": 9, "title": "Song", "performer": "", "file_name": "s.mp3",
            "mime_type": "audio/mpeg", "album_cover_minithumbnail": null,
            "album_cover_thumbnail": null, "external_album_covers": [], "audio": file(80)}},
        photo(91, true),
    ])
}

fn apply(session: &mut Session, sink: &Arc<MemorySink>, update: &Value) {
    apply_json(session, &AtomicU64::new(0), sink, &update.to_string());
}

fn article() -> Session {
    let (mut session, sink) = session();
    session.open_chat(CHAT);
    apply(
        &mut session,
        &sink,
        &json!({"@type": "updateNewMessage", "message": {"id": ARTICLE.0, "chat_id": CHAT.0,
            "is_outgoing": false, "content": {"@type": "messageRichMessage", "message": {
                "@type": "richMessage", "blocks": blocks(), "is_rtl": false, "is_full": true}}}}),
    );
    session
}

fn ids(files: Vec<FileId>) -> Vec<i32> {
    files.into_iter().map(|id| id.0).collect()
}

#[test]
fn an_articles_files_download_as_a_messages_do() {
    let mut session = article();
    for id in [31, 32, 41, 42, 51, 52, 60, 71, 72, 80, 91, 92] {
        assert!(session.file(FileId(id)).is_some(), "file {id} is known");
    }
    // The covered photo is never asked for by itself.
    assert_eq!(ids(session.thumb_file_ids_to_download()), [31, 41, 51, 71]);
    let all = [32, 42, 52, 60, 72, 80];
    assert_eq!(ids(session.auto_download_media_file_ids()), all);

    // Each kind under its own setting.
    session.settings.media_prefs.auto_download.private.video = 0;
    let fewer = ids(session.auto_download_media_file_ids());
    assert!(!fewer.contains(&42) && fewer.contains(&32), "{fewer:?}");
    let usual = session.settings.media_prefs.auto_download.private;
    session.settings.media_prefs.auto_download.private = SourceLimits::DISABLED;
    assert!(session.auto_download_media_file_ids().is_empty());
    session.settings.media_prefs.auto_download.private = usual;
    session.settings.media_prefs.data_saver = true;
    assert!(session.auto_download_media_file_ids().is_empty());
}

#[test]
fn an_articles_place_asks_for_its_map() {
    let session = article();
    assert_eq!(session.map_thumbs_to_request().len(), 1);
}

#[test]
fn a_page_downloads_and_is_found_while_it_is_open() {
    let (mut session, sink) = session();
    session.open_chat(CHAT);
    let page = json!({"@type": "webPageInstantView", "blocks": blocks(), "version": 2,
        "view_count": 0, "is_rtl": false, "is_full": true});
    apply(&mut session, &sink, &page);
    assert!(
        session.file(FileId(72)).is_some(),
        "the answer's files are kept"
    );
    let (blocks, is_full) = crate::rich::parse_rich_message(&page);
    let url = "https://example.com/a".to_string();
    let owner = ArticleOwner::page(&url);
    session.messages.instant_view = Some(InstantViewPage {
        url,
        rich: crate::telegram::envelope::RichMessageContent {
            blocks,
            is_full,
            quote_texts: Default::default(),
        },
    });
    assert_eq!(ids(session.thumb_file_ids_to_download()), [31, 41, 51, 71]);
    assert_eq!(
        ids(session.auto_download_media_file_ids()),
        [32, 42, 52, 60, 72, 80]
    );
    assert_eq!(session.map_thumbs_to_request().len(), 1);
    let mut held = ids(session.open_page_files());
    held.sort_unstable();
    assert_eq!(held, [31, 32, 41, 42, 51, 52, 60, 71, 72, 80, 91, 92]);
    assert!(matches!(
        session.content_of_id(CHAT, owner.item_id(1)),
        Some(MessageContent::Video(_))
    ));
    session.messages.instant_view = None;
    assert!(session.content_of_id(CHAT, owner.item_id(1)).is_none());
    assert!(session.auto_download_media_file_ids().is_empty());
    assert!(session.open_page_files().is_empty());
}

#[test]
fn an_item_is_found_by_its_id_and_by_nothing_else() {
    let session = article();
    let owner = ArticleOwner::Message(ARTICLE);
    let content = |id| session.content_of_id(CHAT, id);
    assert!(matches!(
        content(ARTICLE),
        Some(MessageContent::RichMessage(_))
    ));
    assert!(matches!(
        content(owner.item_id(0)),
        Some(MessageContent::Photo(_))
    ));
    assert!(matches!(
        content(owner.item_id(4)),
        Some(MessageContent::Location(_))
    ));
    assert!(content(owner.item_id(99)).is_none());
    assert!(session.loaded_message(CHAT, owner.item_id(0)).is_none());
    let around = session.message_around(CHAT, owner.item_id(3)).map(|m| m.id);
    assert_eq!(around, Some(ARTICLE));
    let other = ArticleOwner::Message(MessageId(21)).item_id(0);
    assert!(content(other).is_none() && session.message_around(CHAT, other).is_none());
}
