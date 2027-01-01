//! Posts on their way through the real app: a lost request fails the
//! post, a live one deletes its draft, and the menu offers what fits.
#![deny(clippy::indexing_slicing)]

use super::super::story_posting::PostingBox;
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::{AppContext, Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use quill::ids::{ChatId, RequestId};
use quill::state::{RequestPurpose, UploadId, UploadStage};

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let focus = view.focus_handle(cx);
        window.focus(&focus, cx);
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("the window made the app");
    (app, VisualTestContext::from_window(handle.into(), cx))
}

const POSTER: ChatId = ChatId(777);

/// A post as the driver starts one: the request and the upload.
fn post(app: &mut QuillApp) -> (UploadId, RequestId) {
    let session = app.clients.main_demo_mut().expect("demo session");
    let request = session.request(RequestPurpose::PostStory, None);
    let id = session
        .stories
        .uploads
        .begin(POSTER, serde_json::json!({}), request);
    (id, request)
}

fn stage(app: &QuillApp, id: UploadId) -> Option<UploadStage> {
    app.main_session()
        .and_then(|s| s.stories.uploads.get(id))
        .map(|upload| upload.stage.clone())
}

/// A `postStory` the session let go of unanswered fails the post, and
/// its menu then offers Try Again and Remove.
#[gpui_kit::test]
fn a_lost_post_fails_and_can_be_removed(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        let (id, request) = post(app);
        app.settle_story_uploads(cx);
        assert!(matches!(stage(app, id), Some(UploadStage::Sending { .. })));
        if let Some(session) = app.clients.main_demo_mut() {
            session.requests.take(request);
        }
        app.settle_story_uploads(cx);
        assert!(matches!(stage(app, id), Some(UploadStage::Failed { .. })));
        let facts = app.story_menu_posting(POSTER);
        assert_eq!(facts.failed, vec![id]);
        assert_eq!(facts.uploading, None);
        app.remove_story_upload(id, cx);
        assert_eq!(stage(app, id), None);
    });
}

/// An upload with its temporary story can be stopped: the hover and the
/// menu offer it, and Stop asks first.
#[gpui_kit::test]
fn an_upload_offers_stop(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        let (id, request) = post(app);
        assert_eq!(
            app.stoppable_upload_of(POSTER),
            None,
            "no story to stop yet"
        );
        if let Some(session) = app.clients.main_demo_mut() {
            session.requests.take(request);
            session.stories.uploads.made(request, -1);
        }
        app.settle_story_uploads(cx);
        assert_eq!(app.stoppable_upload_of(POSTER), Some(id));
        assert_eq!(app.story_menu_posting(POSTER).uploading, Some(id));
        assert!(
            app.upload_ring_of(POSTER).is_some(),
            "the avatar shows the upload"
        );
        app.ask_stop_story_upload(id, cx);
        assert_eq!(app.stories.posting.boxed, PostingBox::StopUpload(id));
        app.close_posting_box(cx);
        assert_eq!(app.stories.posting.boxed, PostingBox::Closed);
    });
}

/// A post that went live keeps its ring until the fold ends, then the
/// strip forgets it.
#[gpui_kit::test]
fn a_live_post_is_forgotten_after_its_fold(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        let (id, request) = post(app);
        if let Some(session) = app.clients.main_demo_mut() {
            session.requests.take(request);
            session.stories.uploads.made(request, -1);
            session.stories.uploads.succeeded(POSTER, -1, 30);
        }
        // First seen live: nothing is left to fold, so it goes at once.
        app.settle_story_uploads(cx);
        assert_eq!(stage(app, id), None);
    });
}
