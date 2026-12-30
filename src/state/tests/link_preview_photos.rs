//! What downloads by itself for the picture of a link preview: the small
//! size always, the full size of a large picture under the photo settings.
use super::common::*;
use super::*;
use crate::settings::{AutoDownloadOverride, SourceLimits};

const SMALL: i32 = 31;
const MIDDLE: i32 = 32;
const LARGE: i32 = 33;

fn size_json(kind: &str, file: i32, width: i32, height: i32) -> String {
    format!(
        r#"{{"@type":"photoSize","type":"{kind}","photo":{},"width":{width},"height":{height},"progressive_sizes":[]}}"#,
        media_file_json(file, "", false)
    )
}

fn photo_json(sizes: &[String]) -> String {
    format!(
        r#"{{"@type":"photo","has_stickers":false,"minithumbnail":null,"sizes":[{}]}}"#,
        sizes.join(",")
    )
}

/// A private chat with one message whose link preview is of `kind`.
fn session_with(kind: &str, large: bool) -> Session {
    let (mut session, sink) = session();
    session.open_chat(ChatId(1));
    apply_json(
        &mut session,
        &AtomicU64::new(0),
        &sink,
        &format!(
            r#"{{"@type":"updateNewMessage","message":{{"id":20,"chat_id":1,"is_outgoing":false,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"https://example.org/a","entities":[]}},"link_preview":{{"@type":"linkPreview","url":"https://example.org/a","display_url":"example.org/a","site_name":"Example","title":"A title","description":{{"@type":"formattedText","text":"","entities":[]}},"author":"","type":{kind},"has_large_media":true,"show_large_media":{large},"show_media_above_description":false,"skip_confirmation":false,"show_above_text":false,"instant_view_version":0}}}}}}}}"#
        ),
    );
    session
}

fn with_photo(large: bool) -> Session {
    let photo = photo_json(&[
        size_json("m", SMALL, 320, 168),
        size_json("x", MIDDLE, 800, 420),
        size_json("y", LARGE, 1280, 672),
    ]);
    session_with(
        &format!(r#"{{"@type":"linkPreviewTypePhoto","photo":{photo}}}"#),
        large,
    )
}

fn full_size(session: &Session) -> Vec<i32> {
    let ids = session.auto_download_media_file_ids();
    ids.into_iter().map(|id| id.0).collect()
}

fn small_size(session: &Session) -> Vec<i32> {
    let ids = session.thumb_file_ids_to_download();
    ids.into_iter().map(|id| id.0).collect()
}

#[test]
fn a_large_preview_picture_downloads_its_full_size() {
    let mut session = with_photo(true);
    assert_eq!(small_size(&session), [SMALL]);
    assert_eq!(full_size(&session), [LARGE]);
    // Asked for once.
    session.begin_download(FileId(LARGE));
    assert!(full_size(&session).is_empty());
}

/// tdesktop `WebPage::ensurePhotoMediaCreated`: an article's small picture
/// only wants `PhotoSize::Thumbnail`.
#[test]
fn an_articles_small_picture_downloads_its_small_size_only() {
    let session = with_photo(false);
    assert_eq!(small_size(&session), [SMALL]);
    assert!(full_size(&session).is_empty());
}

#[test]
fn a_preview_pictures_full_size_follows_the_photo_settings() {
    let mut session = with_photo(true);
    session.settings.media_prefs.data_saver = true;
    assert!(full_size(&session).is_empty(), "data saver");
    session.settings.media_prefs.data_saver = false;

    session.media.disk = crate::state::DiskPressure::Full;
    assert!(full_size(&session).is_empty(), "full disk");
    session.media.disk = crate::state::DiskPressure::Healthy;

    // The file is 24 bytes.
    session.settings.media_prefs.auto_download.private.photo = 23;
    assert!(full_size(&session).is_empty(), "over the limit");
    session.settings.media_prefs.auto_download.private.photo = 24;
    assert_eq!(full_size(&session), [LARGE]);

    let never = AutoDownloadOverride::Never;
    let always = AutoDownloadOverride::Always;
    let auto = &mut session.settings.media_prefs.auto_download;
    auto.exceptions.insert(1, never);
    assert!(full_size(&session).is_empty(), "never in this chat");
    let auto = &mut session.settings.media_prefs.auto_download;
    auto.exceptions.insert(1, always);
    auto.private = SourceLimits::DISABLED;
    assert_eq!(full_size(&session), [LARGE], "always in this chat");
    session
        .settings
        .media_prefs
        .auto_download
        .exceptions
        .clear();
    assert!(full_size(&session).is_empty(), "off for private chats");
    // The small size shows whatever the settings say.
    assert_eq!(small_size(&session), [SMALL]);
}

#[test]
fn an_album_previews_strip_downloads_its_small_sizes() {
    let item = |small: i32, large: i32| {
        let photo = photo_json(&[
            size_json("m", small, 320, 240),
            size_json("x", large, 800, 600),
        ]);
        format!(r#"{{"@type":"linkPreviewAlbumMediaPhoto","photo":{photo}}}"#)
    };
    let album = format!(
        r#"{{"@type":"linkPreviewTypeAlbum","media":[{},{}],"caption":""}}"#,
        item(41, 42),
        item(43, 44)
    );
    let mut session = session_with(&album, true);
    assert_eq!(small_size(&session), [41, 43]);
    session.begin_download(FileId(41));
    assert_eq!(small_size(&session), [43]);
    // The strip's tiles are small.
    assert!(full_size(&session).is_empty());
}
