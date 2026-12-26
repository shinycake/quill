//! A media send from the request to the sent message: the video carries a
//! picture, `updateFile` redraws the bubble that shows it, cancelling
//! deletes the message (or puts an edit's media back), and the picture
//! stays when the server's message takes over.
use super::super::*;
use super::*;
use crate::composer::{AttachmentKind, ComposerAttachment, ComposerSnapshot, PreparedMedia};
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::{ChatId, FileId, MessageId};
use crate::platform::MemorySecretStore;
use crate::state::{EditUpload, RedrawNeed, redraw_need};
use crate::telegram::client::copy_and_parse;
use crate::upload_view::{UploadView, upload_view};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const CHAT: i64 = 7;
const SIZE: i64 = 1000;

struct Rig {
    driver: ConnectDriver<Arc<RecordingSender>>,
    recorder: Arc<RecordingSender>,
    sink: Arc<dyn DiagnosticSink>,
    seq: AtomicU64,
    dir: PathBuf,
}

impl Rig {
    fn new() -> Self {
        let (dir, prepared) = prepared_tmp(&MemorySecretStore::new());
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let recorder = Arc::new(RecordingSender::new());
        let seq = AtomicU64::new(0);
        let driver = ready_driver(&recorder, prepared, &sink, &seq);
        let mut rig = Self {
            driver,
            recorder,
            sink,
            seq,
            dir,
        };
        rig.take(
            json!({"@type": "updateNewChat", "chat": {"id": CHAT, "title": "Alice",
            "type": {"@type": "chatTypePrivate", "user_id": CHAT}, "unread_count": 0}}),
        );
        rig.driver.session.open = crate::state::OpenView::of(Some(ChatId(CHAT)));
        rig
    }

    fn take(&mut self, update: Value) {
        let parsed = copy_and_parse(&update.to_string(), &self.seq, &self.sink).expect("parses");
        self.driver.ingest(parsed).expect("ingests");
    }

    fn need(&self, update: Value) -> RedrawNeed {
        let parsed = copy_and_parse(&update.to_string(), &self.seq, &self.sink).expect("parses");
        redraw_need(&self.driver.session, &parsed.envelope)
    }

    fn last(&self) -> Value {
        serde_json::from_str(self.recorder.snapshot().last().expect("a request")).expect("json")
    }

    /// The clip fixture copied where the picker accepts it.
    fn clip(&self) -> ComposerAttachment {
        let path = self.dir.join("clip.mp4");
        std::fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clip-h264-aac.mp4"),
            &path,
        )
        .expect("copy the fixture");
        ComposerAttachment::pick(&path, AttachmentKind::Video).expect("a video")
    }

    /// Read `attachments` as Send does, then send them to the chat.
    fn send(&mut self, attachments: Vec<ComposerAttachment>) -> Value {
        let generation = self.driver.session.view_generation;
        let snapshot = if let [one] = attachments.as_slice() {
            ComposerSnapshot::capture_with_attachment(
                ChatId(CHAT),
                generation,
                "",
                Some(one.clone()),
            )
        } else {
            ComposerSnapshot::capture_album(ChatId(CHAT), generation, "", attachments)
        };
        let prepared = PreparedMedia::prepare(&snapshot, crate::clock::Instant::now())
            .expect("the files read");
        self.driver
            .send_snapshot(&snapshot.with_prepared(prepared))
            .expect("sent");
        self.last()
    }
}

/// A frame can be made from the fixture here: by the shipped decoder, or by
/// an installed `ffmpeg`.
fn can_make_pictures() -> bool {
    crate::video::write_video_thumbnail(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clip-h264-aac.mp4"),
        0,
    )
    .is_some()
}

fn assert_thumbnail(input: &Value) {
    assert_eq!(input["thumbnail"]["@type"], "inputThumbnail", "{input}");
    let path = input["thumbnail"]["thumbnail"]["path"]
        .as_str()
        .expect("a path");
    assert!(PathBuf::from(path).is_file(), "no picture at {path}");
}

#[test]
fn a_sent_video_carries_its_picture() {
    if !can_make_pictures() {
        return;
    }
    let mut rig = Rig::new();
    let request = rig.send(vec![rig.clip()]);
    let content = &request["input_message_content"];
    assert_eq!(content["@type"], "inputMessageVideo");
    assert_thumbnail(&content["video"]);
}

#[test]
fn every_video_of_an_album_carries_its_picture() {
    if !can_make_pictures() {
        return;
    }
    let mut rig = Rig::new();
    let first = rig.clip();
    let other = rig.dir.join("other.mp4");
    std::fs::copy(&first.path, &other).expect("copy");
    let second = ComposerAttachment::pick(&other, AttachmentKind::Video).expect("a video");
    let request = rig.send(vec![first, second]);
    let contents = request["input_message_contents"].as_array().expect("album");
    assert_eq!(contents.len(), 2);
    for content in contents {
        assert_thumbnail(&content["video"]);
    }
}

#[test]
fn a_video_sent_as_a_gif_carries_its_picture() {
    if !can_make_pictures() {
        return;
    }
    let mut rig = Rig::new();
    let mut att = rig.clip();
    att.extras.set_gif(true);
    let request = rig.send(vec![att]);
    let content = &request["input_message_content"];
    assert_eq!(content["@type"], "inputMessageAnimation");
    assert_thumbnail(&content["animation"]);
}

fn file(uploaded: i64, active: bool) -> Value {
    json!({"@type": "file", "id": 41, "size": SIZE, "expected_size": SIZE,
        "local": {"@type": "localFile", "path": "/x/clip.mp4", "can_be_downloaded": true,
            "can_be_deleted": true, "is_downloading_active": false,
            "is_downloading_completed": true, "download_offset": 0,
            "downloaded_prefix_size": SIZE, "downloaded_size": SIZE},
        "remote": {"@type": "remoteFile", "id": "", "unique_id": "",
            "is_uploading_active": active, "is_uploading_completed": false,
            "uploaded_size": uploaded}})
}

fn video_message(id: i64, thumb: Option<Value>, pending: bool) -> Value {
    let mut message = json!({"id": id, "chat_id": CHAT, "is_outgoing": true,
        "date": 1790640000,
        "content": {"@type": "messageVideo", "video": {"@type": "video", "duration": 3,
            "width": 640, "height": 360, "file_name": "clip.mp4", "mime_type": "video/mp4",
            "has_stickers": false, "supports_streaming": true, "minithumbnail": null,
            "thumbnail": thumb, "video": file(0, pending)},
            "caption": {"@type": "formattedText", "text": "", "entities": []},
            "show_caption_above_media": false, "has_spoiler": false, "is_secret": false}});
    if pending {
        message["sending_state"] = json!({"@type": "messageSendingStatePending", "sending_id": 1});
    }
    message
}

fn update_file(uploaded: i64) -> Value {
    json!({"@type": "updateFile", "file": file(uploaded, true)})
}

#[test]
fn update_file_reaches_the_bubble_without_redrawing_the_window() {
    let mut rig = Rig::new();
    rig.take(json!({"@type": "updateNewMessage", "message": video_message(5, None, true)}));
    rig.driver
        .session
        .note_rows_on_screen(Some(&[MessageId(5)]));
    let view = |rig: &Rig| {
        let session = &rig.driver.session;
        let message = session
            .loaded_message(ChatId(CHAT), MessageId(5))
            .expect("the row");
        upload_view(message, &session.media.files)
    };
    assert_eq!(view(&rig), Some(UploadView::Queued { total: SIZE }));
    // The conversation alone: not the whole window, and not later.
    assert_eq!(rig.need(update_file(250)), RedrawNeed::Conversation);
    rig.take(update_file(250));
    assert_eq!(
        view(&rig),
        Some(UploadView::Progress {
            done: 250,
            total: SIZE
        })
    );
    // Off screen it keeps the coalesced redraw it always had.
    rig.driver.session.note_rows_on_screen(Some(&[]));
    assert_eq!(rig.need(update_file(500)), RedrawNeed::Later);
}

#[test]
fn cancelling_a_send_deletes_the_message() {
    let mut rig = Rig::new();
    rig.take(json!({"@type": "updateNewMessage", "message": video_message(5, None, true)}));
    rig.driver
        .cancel_upload(ChatId(CHAT), MessageId(5))
        .expect("cancels");
    let request = rig.last();
    assert_eq!(request["@type"], "deleteMessages");
    assert_eq!(request["message_ids"], json!([5]));
}

#[test]
fn cancelling_a_media_edit_puts_the_media_back_by_file_id() {
    let mut rig = Rig::new();
    rig.take(json!({"@type": "updateNewMessage", "message": video_message(5, None, false)}));
    let held = rig.driver.session.request_for_message(
        crate::state::RequestPurpose::EditMessage,
        ChatId(CHAT),
        MessageId(5),
    );
    let session = &mut rig.driver.session;
    session.media.edit_uploads.start(
        EditUpload {
            request: held,
            chat_id: ChatId(CHAT),
            message_id: MessageId(5),
            path: "/x/clip.mp4".into(),
            file: None,
        },
        &session.requests,
    );
    // TDLib's `updateFile` names the file the edit is uploading.
    rig.take(update_file(100));
    let session = &rig.driver.session;
    let edit = session
        .media
        .edit_uploads
        .of(ChatId(CHAT), MessageId(5), &session.requests)
        .expect("still out");
    assert_eq!(edit.file, Some(FileId(41)));
    rig.driver
        .cancel_media_edit(ChatId(CHAT), MessageId(5))
        .expect("cancels");
    let request = rig.last();
    assert_eq!(request["@type"], "editMessageMedia");
    let video = &request["input_message_content"]["video"]["video"];
    assert_eq!(video["@type"], "inputFileId");
    assert_eq!(video["id"], 41);
    // The cancelled request is gone, so TDLib's "canceled" is not reported.
    assert!(rig.driver.session.requests.get(held).is_none());
}

#[test]
fn the_picture_stays_when_the_server_message_takes_over() {
    let mut rig = Rig::new();
    let picture = rig.dir.join("thumb.jpg");
    std::fs::write(&picture, b"jpeg").expect("write");
    let thumb = json!({"@type": "thumbnail", "format": {"@type": "thumbnailFormatJpeg"},
        "width": 320, "height": 180, "file": {"@type": "file", "id": 42, "size": 4,
            "expected_size": 4,
            "local": {"@type": "localFile", "path": picture, "can_be_downloaded": true,
                "can_be_deleted": true, "is_downloading_active": false,
                "is_downloading_completed": true, "download_offset": 0,
                "downloaded_prefix_size": 4, "downloaded_size": 4},
            "remote": {"@type": "remoteFile", "id": "", "unique_id": "",
                "is_uploading_active": false, "is_uploading_completed": false,
                "uploaded_size": 0}}});
    rig.take(json!({"@type": "updateNewMessage",
        "message": video_message(5, Some(thumb), true)}));
    rig.take(
        json!({"@type": "updateMessageSendSucceeded", "old_message_id": 5,
        "message": video_message(1_048_576, None, false)}),
    );
    let files = &rig.driver.session.media.files;
    assert_eq!(files.sent_picture(41), picture.to_str());
}
