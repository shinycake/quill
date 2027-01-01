//! Screenshot demo of story posting (`story_posting.rs`,
//! `story_upload_strip.rs`): the README showcase list with the user's own
//! story first in the strip. `QUILL_DEMO_STORY_POSTING` picks the scene:
//!
//! - `upload` (the default): the own story on its way at 62%, and a red
//!   ring on a channel whose post failed;
//! - `badge`: nothing on its way, so the own place shows the "+" badge;
//! - `drafts` / `chooser`: the drafts list from the menu, or offered
//!   before a new story;
//! - `discard`: the close prompt of a new story with a photo;
//! - `stop`: the question before an upload stops;
//! - `empty`: no stories at all, so Add Story sits by the search field.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use crate::ui::demo::{demo_file_json, demo_media_allowlist};
use crate::ui::screenshot_demo::{DemoSpec, register_demos};
use crate::ui::showcase_demo as sc;
use gpui_kit::*;
use quill::diagnostics::DiagnosticSink;
use quill::ids::ChatId;
use quill::state::{RequestPurpose, Session};
use quill::story_drafts::{DraftInput, DraftMedia, StoryDrafts, store_media};
use quill::telegram::client::copy_and_parse;
use std::sync::Arc;
use std::sync::atomic::Ordering;

register_demos![
    DemoSpec::chats(
        "ready-story-posting",
        "screenshot demo — own story first in the strip, uploads, drafts and Add Story"
    )
    .setup(QuillApp::demo_story_posting)
    .timing(2500, 3500),
];

/// The demo user.
const ME: i64 = 120;
/// The failed post's channel (it has a story in the showcase).
const FAILED_POSTER: i64 = 54;
const TEMP_STORY: i32 = 900;
const UPLOAD_FILE: i32 = 4901;

fn ingest(
    session: &mut Session,
    sink: &Arc<dyn DiagnosticSink>,
    seq: &std::sync::atomic::AtomicU64,
    json: &str,
) {
    if let Some(owned) = copy_and_parse(json, seq, sink) {
        session.apply(owned);
    }
}

/// The demo user, with a photo and a chat of their own (Saved Messages).
fn add_me(
    session: &mut Session,
    sink: &Arc<dyn DiagnosticSink>,
    seq: &std::sync::atomic::AtomicU64,
) {
    let path = demo_media_allowlist().join("showcase/av06.png");
    let small = demo_file_json(UPLOAD_FILE + 1, &path.to_string_lossy(), true);
    ingest(
        session,
        sink,
        seq,
        &format!(r#"{{"@type":"updateFile","file":{small}}}"#),
    );
    ingest(
        session,
        sink,
        seq,
        &format!(
            r#"{{"@type":"updateUser","user":{{"@type":"user","id":{ME},"first_name":"Alex","last_name":"Moreau","usernames":null,"phone_number":"","status":{{"@type":"userStatusOnline","expires":4102444800}},"profile_photo":{{"@type":"profilePhoto","id":4902,"small":{small},"big":null,"minithumbnail":null,"has_animation":false,"is_personal":false}},"is_contact":false,"type":{{"@type":"userTypeRegular"}}}}}}"#
        ),
    );
    ingest(
        session,
        sink,
        seq,
        &format!(
            r#"{{"@type":"updateNewChat","chat":{{"id":{ME},"title":"Alex Moreau","type":{{"@type":"chatTypePrivate","user_id":{ME}}},"photo":{{"@type":"chatPhotoInfo","small":{small},"big":{small},"minithumbnail":null,"has_animation":false,"is_personal":false}},"unread_count":0}}}}"#
        ),
    );
    session.my_user_id = Some(ME);
}

/// The own story on its way: TDLib made the temporary story, and 62% of
/// its photo is on the server.
fn add_upload(
    session: &mut Session,
    sink: &Arc<dyn DiagnosticSink>,
    seq: &std::sync::atomic::AtomicU64,
) {
    let path = demo_media_allowlist().join("showcase/p3.jpg");
    let path = serde_json::to_string(&path.to_string_lossy()).unwrap_or_default();
    let file = format!(
        r#"{{"@type":"file","id":{UPLOAD_FILE},"size":1000,"expected_size":1000,"local":{{"@type":"localFile","path":{path},"can_be_downloaded":false,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":true,"download_offset":0,"downloaded_prefix_size":1000,"downloaded_size":1000}},"remote":{{"@type":"remoteFile","id":"","unique_id":"","is_uploading_active":true,"is_uploading_completed":false,"uploaded_size":620}}}}"#
    );
    ingest(
        session,
        sink,
        seq,
        &format!(r#"{{"@type":"updateFile","file":{file}}}"#),
    );
    ingest(
        session,
        sink,
        seq,
        &format!(
            r#"{{"@type":"story","id":{TEMP_STORY},"poster_chat_id":{ME},"date":0,"is_being_posted":true,"privacy_settings":null,"repost_info":null,"content":{{"@type":"storyContentPhoto","photo":{{"@type":"photo","has_stickers":false,"sizes":[{{"@type":"photoSize","type":"x","photo":{file},"width":1080,"height":1920,"progressive_sizes":[]}}]}}}},"caption":{{"@type":"formattedText","text":"","entities":[]}}}}"#
        ),
    );
    let request = session.request(RequestPurpose::PostStory, None);
    session
        .stories
        .uploads
        .begin(ChatId(ME), serde_json::json!({}), request);
    session.requests.take(request);
    session.stories.uploads.made(request, TEMP_STORY);

    let failed = session.request(RequestPurpose::PostStory, None);
    session
        .stories
        .uploads
        .begin(ChatId(FAILED_POSTER), serde_json::json!({}), failed);
    session.requests.take(failed);
    session
        .stories
        .uploads
        .refused(failed, "STORIES_TOO_MUCH".into());
}

/// Two saved drafts of the user's own stories, in a folder of the demo's.
fn demo_drafts() -> StoryDrafts {
    let folder =
        std::env::temp_dir().join(format!("quill-demo-story-drafts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut drafts = StoryDrafts::empty(folder);
    let now = quill::local_time::now_unix();
    for (index, (file, caption, age)) in [
        // Oldest first: each save goes to the top, as in use.
        ("showcase/p5.jpg", "", 26 * 3600),
        ("showcase/p1.jpg", "Ridge at first light", 3 * 3600),
    ]
    .into_iter()
    .enumerate()
    {
        let pending = drafts.prepare(
            DraftInput {
                replaces: None,
                poster: None,
                media: demo_media_allowlist().join(file),
                kind: DraftMedia::Photo,
                caption: caption.into(),
                period: 86400,
                link_url: String::new(),
                reactions: String::new(),
                scene: None,
                scene_files: Vec::new(),
                music: None,
            },
            now - age,
            index as u64 + 1,
        );
        if store_media(&pending).is_ok() {
            drafts.commit(pending.draft);
        }
    }
    drafts
}

impl QuillApp {
    fn demo_story_posting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scene = std::env::var("QUILL_DEMO_STORY_POSTING").unwrap_or_default();
        let sink: Arc<dyn DiagnosticSink> = self.demo_ui.sink.clone();
        if let Some(session) = self.clients.main_demo_mut() {
            self.demo_ui.seq.store(session.last_seq, Ordering::SeqCst);
            sc::apply_ready_showcase(
                session,
                &self.demo_ui.sink,
                &self.demo_ui.seq,
                sc::Scene::Hikers,
            );
            let seq = &self.demo_ui.seq;
            add_me(session, &sink, seq);
            match scene.as_str() {
                "badge" | "drafts" | "chooser" | "discard" => {}
                "empty" => session.stories.tray.clear(),
                _ => add_upload(session, &sink, seq),
            }
        }
        self.stories.posting.set_demo_drafts(demo_drafts());
        match scene.as_str() {
            "drafts" => self.open_story_drafts(cx),
            "chooser" => self.start_new_story(ChatId(ME), None, window, cx),
            "discard" => {
                self.open_story_composer(window, cx);
                let photo = demo_media_allowlist().join("showcase/p2.jpg");
                self.take_story_media(&[photo], cx);
                self.close_story_composer(cx);
            }
            "stop" => {
                let upload = self
                    .main_session()
                    .and_then(|s| s.stories.uploads.active_for(ChatId(ME)))
                    .map(|upload| upload.id);
                if let Some(id) = upload {
                    self.ask_stop_story_upload(id, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }
}
