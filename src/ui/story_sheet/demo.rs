//! Screenshot demo of the New Story sheet (`ready-story-sheet`). The
//! composer opens over the chat list with three places to post to, one of
//! them a channel named in Hebrew. `QUILL_DEMO_STORY_SHEET` picks the scene:
//!
//! - `photo` (the default): a photo picked, ready to post;
//! - `empty`: nothing picked yet, the drop place;
//! - `selected`: Selected Users with two contacts ticked;
//! - `channel`: posting as the Hebrew channel (no privacy, its page switch);
//! - `video`: a video picked straight in, so the link and reaction stickers
//!   show;
//! - `editor`: the sheet after the story editor's Next, with Edit to go
//!   back to it (the editor's areas, so no sticker fields).
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use crate::ui::demo::demo_media_allowlist;
use crate::ui::screenshot_demo::{DemoSpec, register_demos};
use gpui_kit::*;
use quill::diagnostics::DiagnosticSink;
use quill::state::fetch::Fetch;
use quill::story_composer::StoryPrivacy;
use quill::telegram::client::copy_and_parse;
use std::sync::Arc;
use std::sync::atomic::Ordering;

register_demos![
    DemoSpec::chats(
        "ready-story-sheet",
        "screenshot demo — the New Story sheet with its media and choices"
    )
    .setup(QuillApp::demo_story_sheet),
];

const DEV_CHANNEL: i64 = 9101;
const HEBREW_CHANNEL: i64 = 9102;
const GROUP: i64 = 9103;

const CHATS: [&str; 3] = [
    r#"{"@type":"updateNewChat","chat":{"id":9101,"title":"Quill Dev","type":{"@type":"chatTypeSupergroup","supergroup_id":9101,"is_channel":true},"unread_count":0}}"#,
    r#"{"@type":"updateNewChat","chat":{"id":9102,"title":"האריות השואגים של ציון 🚀","type":{"@type":"chatTypeSupergroup","supergroup_id":9102,"is_channel":true},"unread_count":0}}"#,
    r#"{"@type":"updateNewChat","chat":{"id":9103,"title":"מועדון המרק והסלט core","type":{"@type":"chatTypeSupergroup","supergroup_id":9103,"is_channel":false},"unread_count":0}}"#,
];

impl QuillApp {
    fn demo_story_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scene = std::env::var("QUILL_DEMO_STORY_SHEET").unwrap_or_default();
        if let Some(session) = self.clients.demo.as_deref_mut() {
            self.demo_ui.seq.store(session.last_seq, Ordering::SeqCst);
            let sink: Arc<dyn DiagnosticSink> = self.demo_ui.sink.clone();
            for json in CHATS {
                if let Some(owned) = copy_and_parse(json, &self.demo_ui.seq, &sink) {
                    session.apply(owned);
                }
            }
        }
        self.open_story_composer(window, cx);
        // After the open, which asks for the list afresh.
        if let Some(session) = self.clients.demo.as_deref_mut() {
            session.stories.post_as = Fetch::Ready(vec![DEV_CHANNEL, HEBREW_CHANNEL, GROUP]);
        }
        let fixtures = demo_media_allowlist();
        let composer = &mut self.stories.composer;
        match scene.as_str() {
            "empty" => {}
            "video" => {
                composer.pick_media(&fixtures.join("demo-clip-12s.mp4"));
            }
            "selected" => {
                composer.pick_media(&fixtures.join("showcase/p2.jpg"));
                composer.privacy = StoryPrivacy::SelectedUsers;
                let contacts: Vec<i64> = self
                    .session()
                    .map(|session| {
                        session
                            .contact_rows()
                            .into_iter()
                            .take(2)
                            .map(|row| row.user_id)
                            .collect()
                    })
                    .unwrap_or_default();
                for user in contacts {
                    self.stories.composer.toggle_user(user);
                }
            }
            "editor" => {
                let photo = fixtures.join("showcase/p3.jpg");
                if let Some(pixels) = crate::ui::story_editor::load_photo(&photo) {
                    let mut editor = crate::ui::story_editor::StoryEditor::new(composer.id, pixels);
                    editor.stage = crate::ui::story_editor::Stage::Sending;
                    self.stories.editor = Some(Box::new(editor));
                }
                self.stories
                    .composer
                    .pick_edited(&photo, serde_json::json!([]));
            }
            "channel" => {
                composer.pick_media(&fixtures.join("showcase/p2.jpg"));
                composer.set_post_as(Some(HEBREW_CHANNEL));
            }
            _ => {
                composer.pick_media(&fixtures.join("showcase/p2.jpg"));
            }
        }
        cx.notify();
    }
}
