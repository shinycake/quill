//! Picture-in-Picture of a clip that still downloads, over a client whose
//! `tdjson` only records: closing the window stops the download.

use super::{Script, queue_backend};
use crate::ui::test_act::ActAsMain as _;
use crate::ui::two_accounts_rig_tests::{Two, frames};
use crate::ui::video_player::{Purpose, VideoPlayer};
use crate::ui::viewer_parts::ActiveVideoStream;
use gpui_kit::{Task, TestAppContext, VisualTestContext};
use quill::ids::{ChatId, FileId, MessageId};
use quill::media_viewer::{MediaViewer, MediaViewerItem, MediaViewerKind};
use quill::video_stream::StreamBuffer;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

const CHAT: ChatId = ChatId(100);
const CLIP: FileId = FileId(9001);
const MESSAGE: MessageId = MessageId(1_048_576);

/// A clip of the chat, half way down.
fn downloading(_: usize) -> Vec<Value> {
    vec![
        json!({"@type": "updateAuthorizationState",
            "authorization_state": {"@type": "authorizationStateReady"}}),
        json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": CHAT.0,
            "title": "A chat", "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": CHAT.0},
            "positions": []}}),
        json!({"@type": "updateFile", "file": {"@type": "file", "id": CLIP.0,
            "size": 1000, "expected_size": 1000,
            "local": {"@type": "localFile", "path": "", "can_be_downloaded": true,
                "can_be_deleted": false, "is_downloading_active": true,
                "is_downloading_completed": false, "download_offset": 0,
                "downloaded_prefix_size": 500, "downloaded_size": 500},
            "remote": {"@type": "remoteFile", "id": "x", "unique_id": "u",
                "is_uploading_active": false, "is_uploading_completed": true,
                "uploaded_size": 1000}}}),
    ]
}

fn clip() -> MediaViewerItem {
    MediaViewerItem {
        group: None,
        file_name: None,
        chat_id: CHAT,
        message_id: MESSAGE,
        kind: MediaViewerKind::Video,
        display_file_ids: vec![CLIP],
        download_file_id: CLIP,
        play_file_id: Some(CLIP),
        duration_secs: Some(60),
        mime_type: Some("video/mp4".into()),
        start_timestamp: None,
        caption: String::new(),
        caption_entities: Vec::new(),
        duration_label: None,
        supports_streaming: true,
        natural_size: Some((640, 360)),
        quality_options: Vec::new(),
    }
}

#[gpui_kit::test]
fn closing_the_window_on_an_unfinished_stream_stops_its_download(cx: &mut TestAppContext) {
    let mut two = Two::new(cx, 1100., downloading);
    let app = two.app.clone();
    let script = Rc::new(RefCell::new(Script {
        ready: true,
        picture: true,
        ..Script::default()
    }));
    queue_backend(&script);
    app.act(&mut two.vcx, |app, cx| {
        let player = VideoPlayer::open("clip.mp4".as_ref(), Purpose::Viewer, None, cx)
            .expect("the scripted player");
        let stream = ActiveVideoStream {
            buffer: StreamBuffer::new(CLIP, 1000, "video/mp4"),
            _driver: Task::ready(()),
        };
        app.viewer.state = MediaViewer::open(vec![clip()], 0);
        app.viewer
            .clip
            .play_with_stream(MESSAGE, player, Some(stream));
        app.open_video_pip(cx);
    });
    frames(&mut two.vcx);
    let cancels = |two: &mut Two| {
        let sent = two.app.peek(&two.vcx, |app, _| {
            app.main_client().expect("live").stub_sent()
        });
        sent.iter()
            .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
            .filter(|ask| ask["@type"] == "cancelDownloadFile" && ask["file_id"] == CLIP.0)
            .count()
    };
    assert_eq!(cancels(&mut two), 0, "the clip plays on in the window");
    let (window, view) = super::pip::pip_of(&app, &mut two.vcx);
    drop(view);
    let mut pip = VisualTestContext::from_window(window.into(), &two.vcx);
    pip.update(|window, _| window.activate_window());
    pip.simulate_keystrokes("escape");
    pip.run_until_parked();
    frames(&mut two.vcx);
    assert!(app.peek(&two.vcx, |app, _| app.viewer.pip.is_none()));
    assert_eq!(cancels(&mut two), 1);
}
