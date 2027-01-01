//! The items of one message in the viewer (an article's pictures and
//! clips, a bought paid album): all share the message's id, so what the
//! viewer keeps per item must tell them apart. Stepping with the arrows or
//! the thumbnail strip starts the next item afresh.

use super::pip::{new_app, settle};
use super::script_every_backend;
use crate::ui::app::QuillApp;
use crate::ui::article_media::demo::{ARTICLE, CHAT, FILES, Files};
use crate::ui::demo::{demo_file_json, demo_media_allowlist};
use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext};
use quill::ids::{ChatId, MessageId};
use quill::rich::ArticleOwner;
use serde_json::{Value, json};

/// The viewer on item `index` of an article of `blocks`.
fn open_article(
    cx: &mut TestAppContext,
    blocks: &[Value],
    index: usize,
) -> (Entity<QuillApp>, VisualTestContext) {
    script_every_backend();
    let (app, mut vcx) = new_app(cx);
    app.update_in(&mut vcx, |app, _, cx| {
        app.demo_article_open(blocks, false, true);
        let id = ArticleOwner::Message(ARTICLE).item_id(index);
        app.open_media_viewer(CHAT, id, cx);
    });
    settle(&mut vcx);
    (app, vcx)
}

fn step(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, delta: i32) {
    app.update(vcx, |app, cx| app.step_media_viewer(delta, cx));
    settle(vcx);
}

fn asked(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, file: i32) -> bool {
    app.read_with(vcx, |app, _| {
        let session = app.demo_session.as_ref().expect("the demo session");
        session.media.downloads.is_requested(file)
    })
}

fn plays(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> bool {
    app.read_with(vcx, |app, _| app.viewer.clip.player().is_some())
}

fn photo(files: Files, id: i32) -> Value {
    files.photo(id, "showcase/p1.jpg", (1100, 739), "")
}

#[gpui_kit::test]
fn the_next_picture_of_an_article_downloads_in_full(cx: &mut TestAppContext) {
    let blocks = [photo(Files::Local, 1), photo(Files::Remote, 2)];
    let (app, mut vcx) = open_article(cx, &blocks, 0);
    let vcx = &mut vcx;
    assert!(!asked(&app, vcx, FILES + 2));
    step(&app, vcx, 1);
    assert!(asked(&app, vcx, FILES + 2));
}

#[gpui_kit::test]
fn a_playing_clip_of_an_article_stops_at_the_next_picture(cx: &mut TestAppContext) {
    let blocks = [Files::Local.video(3, ""), photo(Files::Local, 1)];
    let (app, mut vcx) = open_article(cx, &blocks, 0);
    let vcx = &mut vcx;
    assert!(plays(&app, vcx));
    step(&app, vcx, 1);
    assert!(!plays(&app, vcx), "the picture has no player");
    step(&app, vcx, -1);
    assert!(plays(&app, vcx), "back on the clip");
    step(&app, vcx, -1);
    assert!(plays(&app, vcx), "a step past the first changes nothing");
}

#[gpui_kit::test]
fn zoom_and_turns_stay_with_their_item_of_an_article(cx: &mut TestAppContext) {
    let blocks = [
        Files::Local.video(3, ""),
        photo(Files::Local, 1),
        photo(Files::Local, 2),
    ];
    let (app, mut vcx) = open_article(cx, &blocks, 0);
    let vcx = &mut vcx;
    let look = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| {
            let turns = app.viewer.reorient.orientation().turns;
            (app.viewer.zoom.is_zoomed(), turns)
        })
    };
    app.update(vcx, |app, cx| app.rotate_viewer_video(cx));
    settle(vcx);
    assert_eq!(look(&app, vcx), (false, 1));
    step(&app, vcx, 1);
    assert_eq!(look(&app, vcx), (false, 0), "a picture stands upright");
    app.update(vcx, |app, cx| app.viewer_zoom_step(true, cx));
    settle(vcx);
    assert_eq!(look(&app, vcx), (true, 0));
    step(&app, vcx, 1);
    assert_eq!(look(&app, vcx), (false, 0), "the next one fits again");
    step(&app, vcx, -1);
    step(&app, vcx, -1);
    assert_eq!(look(&app, vcx), (false, 1), "a clip's turn is remembered");
}

#[gpui_kit::test]
fn a_clip_that_lands_while_another_is_shown_does_not_start(cx: &mut TestAppContext) {
    let mut waits = Files::Remote.video(3, "");
    waits["video"]["supports_streaming"] = json!(false);
    let mut shown = Files::Remote.video(8, "");
    shown["video"]["supports_streaming"] = json!(false);
    let (app, mut vcx) = open_article(cx, &[waits, shown], 0);
    let vcx = &mut vcx;
    let parked = app.read_with(vcx, |app, _| app.playback.intent.clone());
    let parked = parked.expect("the first clip waits for its file");
    step(&app, vcx, 1);
    let waiting = app.read_with(vcx, |app, _| {
        app.playback.intent.as_ref().map(|intent| intent.file.0)
    });
    assert_eq!(waiting, Some(FILES + 8), "the one shown waits now");
    // The first lands, and its press is still on its way.
    app.update(vcx, |app, cx| {
        let file = Files::Local.json(3, "demo-clip-12s.mp4");
        app.demo_article_apply(&json!({"@type": "updateFile", "file": file}));
        app.playback.intent = Some(parked);
        app.resume_play_intent(cx);
    });
    settle(vcx);
    assert!(!plays(&app, vcx));
    let waiting = app.read_with(vcx, |app, _| {
        app.playback.intent.as_ref().map(|intent| intent.file.0)
    });
    assert_eq!(waiting, None, "the first clip's press asked for nothing");
}

#[gpui_kit::test]
fn a_spoiler_revealed_in_a_caption_is_revealed_in_that_one_alone(cx: &mut TestAppContext) {
    let blocks = [photo(Files::Local, 1), photo(Files::Local, 2)];
    let (app, mut vcx) = open_article(cx, &blocks, 0);
    let vcx = &mut vcx;
    let key = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| {
            app.viewer_caption_key(app.viewer.state.current().expect("a picture"))
        })
    };
    let first = key(&app, vcx);
    step(&app, vcx, 1);
    assert_ne!(key(&app, vcx), first);
    step(&app, vcx, -1);
    assert_eq!(key(&app, vcx), first);
}

/// A timestamp link to a self-destructing video, which opens alone.
#[gpui_kit::test]
fn a_timestamp_link_starts_a_timed_video_at_its_moment(cx: &mut TestAppContext) {
    use quill::telegram::envelope::{MessageSelfDestruct, SelfDestructClock, SelfDestructKind};
    for timed in [false, true] {
        let (app, mut vcx) = new_app(cx);
        let vcx = &mut vcx;
        let script = super::playing_script();
        super::queue_backend(&script);
        app.update_in(vcx, |app, _, cx| {
            let video = Files::Local.video(3, "");
            app.demo_article_apply(&json!({"@type": "updateNewMessage", "message": {
                "id": 205, "chat_id": 11, "is_outgoing": false, "date": 1_790_640_000,
                "content": {"@type": "messageVideo", "video": video["video"],
                    "alternative_videos": [], "storyboards": [], "cover": null,
                    "start_timestamp": 0, "show_caption_above_media": false,
                    "has_spoiler": false, "is_secret": timed,
                    "caption": {"@type": "formattedText", "text": "", "entities": []}}}}));
            let session = app.demo_session.as_mut().expect("the demo session");
            let history = session.histories.get_mut(&11).expect("the chat");
            let message = history.messages.get_mut(&205).expect("the video");
            message.self_destruct = timed.then_some(MessageSelfDestruct {
                kind: SelfDestructKind::Timer { secs: 600 },
                clock: SelfDestructClock::Counting {
                    expires_in_ms: 600_000,
                    fetched_at_ms: quill::state::unix_ms_now(),
                },
            });
            app.seek_media_timestamp(ChatId(11), MessageId(205), 5, cx);
        });
        settle(vcx);
        assert!(plays(&app, vcx), "timed {timed}");
        let calls = super::calls(&script);
        assert!(
            calls.iter().any(|call| call.starts_with("seek 5")),
            "{timed}: {calls:?}"
        );
    }
}

const ALBUM: MessageId = MessageId(205);

/// A bought paid album: a clip, a picture on disk and one that is not.
fn open_paid_album(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    script_every_backend();
    let (app, mut vcx) = new_app(cx);
    let file = |id: i32, name: &str, local: bool| -> Value {
        let path = match local {
            true => demo_media_allowlist().join(name).to_string_lossy().into(),
            false => String::new(),
        };
        serde_json::from_str(&demo_file_json(id, &path, local)).expect("a file")
    };
    let photo = |id: i32, local: bool| {
        json!({"@type": "paidMediaPhoto", "photo": {"@type": "photo", "has_stickers": false,
            "minithumbnail": null, "sizes": [{"@type": "photoSize", "type": "x", "width": 1100,
                "height": 739, "progressive_sizes": [],
                "photo": file(id, "showcase/p1.jpg", local)}]}})
    };
    let video = json!({"@type": "paidMediaVideo", "cover": null, "start_timestamp": 0,
        "video": {"@type": "video", "duration": 12, "width": 320, "height": 180,
            "file_name": "clip.mp4", "mime_type": "video/mp4", "has_stickers": false,
            "supports_streaming": true, "minithumbnail": null, "thumbnail": null,
            "video": file(98, "demo-clip-12s.mp4", true)}});
    app.update_in(&mut vcx, |app, _, cx| {
        app.demo_article_apply(&json!({"@type": "updateNewMessage", "message": {
            "id": ALBUM.0, "chat_id": 11, "is_outgoing": false, "date": 1_790_640_000,
            "content": {"@type": "messagePaidMedia", "star_count": 5,
                "media": [video, photo(99, true), photo(100, false)],
                "caption": {"@type": "formattedText", "text": "", "entities": []},
                "show_caption_above_media": false}}}));
        app.open_media_viewer(ChatId(11), ALBUM, cx);
    });
    settle(&mut vcx);
    (app, vcx)
}

#[gpui_kit::test]
fn a_paid_album_starts_each_item_afresh(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_paid_album(cx);
    let vcx = &mut vcx;
    assert!(plays(&app, vcx));
    step(&app, vcx, 1);
    assert!(!plays(&app, vcx), "the clip stopped");
    step(&app, vcx, 1);
    assert!(asked(&app, vcx, 100), "the last picture is on its way");
}

#[gpui_kit::test]
fn the_strip_starts_each_item_of_a_paid_album_afresh(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_paid_album(cx);
    let vcx = &mut vcx;
    assert!(plays(&app, vcx));
    // The strip's own small pictures are asked for when it opens.
    app.update(vcx, |app, _| {
        let session = app.demo_session.as_mut().expect("the demo session");
        session.media.downloads = Default::default();
    });
    let third = vcx
        .debug_bounds("media-viewer-group-thumb-3")
        .expect("the third thumb");
    vcx.simulate_click(third.center(), Modifiers::default());
    settle(vcx);
    assert_eq!(
        app.read_with(vcx, |app, _| app.viewer.state.current_offset()),
        2
    );
    assert!(!plays(&app, vcx), "the clip stopped");
    assert!(asked(&app, vcx, 100), "the picture is on its way");
}
