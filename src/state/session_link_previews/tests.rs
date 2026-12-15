use super::*;
use crate::telegram::envelope::PhotoSizeView;

fn photo() -> PhotoContent {
    PhotoContent {
        sizes: [(100, 60, 1), (320, 192, 2), (640, 384, 3), (1280, 768, 4)]
            .into_iter()
            .map(|(width, height, id)| PhotoSizeView {
                type_name: if id == 2 { "m".into() } else { String::new() },
                width,
                height,
                file_id: FileId(id),
            })
            .collect(),
        caption: String::new(),
        caption_entities: Vec::new(),
        show_caption_above_media: false,
        is_secret: false,
        has_spoiler: false,
        has_stickers: false,
        minithumbnail: None,
    }
}

#[test]
fn selects_smallest_sufficient_size_for_both_dimensions() {
    let photo = photo();
    assert_eq!(
        preview_photo_size(&photo, 180, 100).map(|s| s.file_id),
        Some(FileId(2))
    );
    assert_eq!(
        preview_photo_size(&photo, 640, 385).map(|s| s.file_id),
        Some(FileId(4))
    );
    assert_eq!(
        preview_photo_size(&photo, 900, 500).map(|s| s.file_id),
        Some(FileId(4))
    );
    assert_eq!(
        preview_photo_size(&photo, 2000, 1000).map(|s| s.file_id),
        Some(FileId(4))
    );
}

#[test]
fn ignores_invalid_sizes_and_handles_empty_photos() {
    let mut photo = photo();
    photo.sizes.truncate(1);
    if let Some(size) = photo.sizes.first_mut() {
        size.width = 0;
    }
    assert!(preview_photo_size(&photo, 1, 1).is_none());
    photo.sizes.clear();
    assert!(preview_photo_size(&photo, 1, 1).is_none());
}

fn session() -> Session {
    let sink: Arc<dyn DiagnosticSink> = Arc::new(crate::diagnostics::MemorySink::new());
    Session::new(AccountKey::primary(), sink)
}

fn local_file(id: i32) -> ParsedFile {
    ParsedFile {
        id: FileId(id),
        size: 100,
        expected_size: 100,
        remote_unique_id: String::new(),
        local: crate::telegram::envelope::LocalFileState::from_parts(
            "/cached/image",
            true,
            false,
            true,
            100,
        ),
    }
}

#[test]
fn upgrades_after_the_thumbnail_and_stops_when_quality_arrives() {
    let mut session = session();
    let photo = photo();
    assert_eq!(
        session.link_preview_downloads(ChatId(1), &photo, 600, 350),
        PreviewDownloads {
            thumbnail: Some(FileId(2)),
            quality: Some(FileId(3)),
        }
    );
    session.media.files.insert(local_file(2));
    assert_eq!(
        session.link_preview_downloads(ChatId(1), &photo, 600, 350),
        PreviewDownloads {
            thumbnail: None,
            quality: Some(FileId(3)),
        }
    );
    session.media.files.insert(local_file(3));
    assert_eq!(
        session.link_preview_downloads(ChatId(1), &photo, 600, 350),
        PreviewDownloads::default()
    );
}

#[test]
fn data_saver_keeps_the_thumbnail_and_inflight_files_are_not_requested_again() {
    let mut session = session();
    session.settings.media_prefs.data_saver = true;
    let photo = photo();
    assert_eq!(
        session.link_preview_downloads(ChatId(1), &photo, 600, 350),
        PreviewDownloads {
            thumbnail: Some(FileId(2)),
            quality: None,
        }
    );
    session.begin_download(FileId(2));
    assert_eq!(
        session.link_preview_downloads(ChatId(1), &photo, 600, 350),
        PreviewDownloads::default()
    );
}

#[test]
fn a_large_only_image_respects_the_download_policy() {
    let mut session = session();
    session.settings.media_prefs.data_saver = true;
    let mut photo = photo();
    photo.sizes.retain(|size| size.width >= 640);
    assert_eq!(
        session.link_preview_downloads(ChatId(1), &photo, 600, 350),
        PreviewDownloads::default()
    );
    session.settings.media_prefs.data_saver = false;
    assert_eq!(
        session.link_preview_downloads(ChatId(1), &photo, 600, 350),
        PreviewDownloads {
            thumbnail: None,
            quality: Some(FileId(3)),
        }
    );
}
