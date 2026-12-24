//! "Save" in the viewer before the photo has finished downloading
//! (issue #1689). tdesktop `OverlayWidget::saveAs` returns while the large
//! photo is not loaded; it never writes a smaller size as the photo.
use super::wheel_ui_tests::{new_app, open};
use crate::ui::demo::demo_media_allowlist;
use quill::ids::{FileId, MessageId};
use quill::telegram::envelope::{
    LocalFileState, MessageContent, ParsedFile, PhotoContent, PhotoSizeView,
};

const SMALL: i32 = 9201;
const LARGE: i32 = 9202;

fn size(type_name: &str, width: i32, file_id: i32) -> PhotoSizeView {
    PhotoSizeView {
        type_name: type_name.into(),
        width,
        height: width,
        file_id: FileId(file_id),
    }
}

#[gpui_kit::test]
fn save_does_not_write_the_thumbnail_as_the_photo(cx: &mut gpui_kit::TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let small_path = demo_media_allowlist().join("demo-gif-still-photo.jpg");
    app.update_in(vcx, |app, _, cx| {
        let session = app.demo_session.as_mut().expect("demo session");
        session.media.files.insert(ParsedFile {
            id: FileId(SMALL),
            size: 100,
            expected_size: 100,
            remote_unique_id: String::new(),
            local: LocalFileState::from_parts(small_path.to_string_lossy(), true, false, true, 100),
        });
        let history = session.histories.get_mut(&11).expect("history");
        let mut message = history
            .ordered()
            .into_iter()
            .next()
            .expect("a message")
            .clone();
        message.id = MessageId(9200);
        message.content = MessageContent::Photo(PhotoContent {
            caption: String::new(),
            caption_entities: Vec::new(),
            show_caption_above_media: false,
            sizes: vec![size("m", 320, SMALL), size("y", 1280, LARGE)],
            is_secret: false,
            has_spoiler: false,
            has_stickers: false,
            minithumbnail: None,
        });
        history.messages.insert(9200, message);
        cx.notify();
    });
    open(&app, vcx, 9200);
    app.update(vcx, |app, cx| app.save_viewer_media(cx));
    let saved = app.read_with(vcx, |app, _| {
        app.viewer.extra.saved_toast.toast().map(|toast| {
            format!(
                "{}{}{}",
                toast.text.before, toast.text.folder, toast.text.after
            )
        })
    });
    assert_eq!(
        saved, None,
        "the 320 px size was saved and reported as saved"
    );
}
