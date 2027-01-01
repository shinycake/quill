//! An article's clips: a GIF its author lets start by itself loops in the
//! message and in the Instant View reader, one that does not waits for a
//! press, and a looped video repeats in the viewer.

use super::script_every_backend;
use crate::ui::app::QuillApp;
use crate::ui::article_media::demo::{ARTICLE, CHAT, Files, PAGE_URL, paragraph};
use crate::ui::inline_players::clip_key;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::ids::{FileId, MessageId};
use quill::rich::ArticleOwner;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let slot = Rc::new(RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(1600.)), move |window, cx| {
        let demo = ScreenshotDemo::named("ready-chats");
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the builder fills the slot");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|window, _| window.activate_window());
    (app, vcx)
}

/// Draws the window, and the history by itself in between.
fn settle(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        app.update_in(vcx, |app, _, cx| app.notify_conversation(cx));
        vcx.run_until_parked();
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
}

/// A GIF that starts by itself, a video and a GIF that do not.
fn blocks() -> [Value; 3] {
    let mut waits = Files::Local.animation(7, "");
    waits["need_autoplay"] = json!(false);
    [
        Files::Local.animation(5, ""),
        Files::Local.video(3, ""),
        waits,
    ]
}

fn playing(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, id: MessageId) -> bool {
    app.read_with(vcx, |app, _| {
        let player = app.players.inline_videos.player(clip_key(CHAT, id));
        player.is_some_and(|player| player.wants_play())
    })
}

#[gpui_kit::test]
fn an_articles_gif_loops_where_its_author_lets_it(cx: &mut TestAppContext) {
    script_every_backend();
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for owner in [ArticleOwner::Message(ARTICLE), ArticleOwner::page(PAGE_URL)] {
        let page = matches!(owner, ArticleOwner::Page(_));
        app.update(vcx, |app, cx| {
            if page {
                app.demo_article_open(&[paragraph("a page")], false, true);
                app.demo_page_open(&blocks());
            } else {
                app.demo_article_open(&blocks(), false, true);
            }
            cx.notify();
        });
        settle(&app, vcx);
        assert!(playing(&app, vcx, owner.item_id(0)), "{owner:?}");
        assert!(!playing(&app, vcx, owner.item_id(1)), "{owner:?}");
        assert!(!playing(&app, vcx, owner.item_id(2)), "{owner:?}");
        // A press plays the GIF that waited.
        app.update_in(vcx, |app, _, cx| {
            let (id, file) = (owner.item_id(2), FileId(demo_file(7)));
            app.toggle_animation_playback(id, file, "video/mp4".into(), cx);
        });
        settle(&app, vcx);
        assert!(playing(&app, vcx, owner.item_id(2)), "{owner:?}: pressed");
    }
    // Closing the reader ends its clips.
    app.update(vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("the demo session");
        session.messages.instant_view = None;
        cx.notify();
    });
    settle(&app, vcx);
    assert!(!playing(&app, vcx, ArticleOwner::page(PAGE_URL).item_id(0)));
}

fn demo_file(id: i32) -> i32 {
    crate::ui::article_media::demo::FILES + id
}

#[gpui_kit::test]
fn autoplay_off_keeps_an_articles_gif_still(cx: &mut TestAppContext) {
    script_every_backend();
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        app.demo_article_open(&blocks(), false, true);
        let session = app.demo_session.as_mut().expect("the demo session");
        session.settings.media_prefs.autoplay_gifs = false;
        cx.notify();
    });
    settle(&app, vcx);
    assert!(!playing(
        &app,
        vcx,
        ArticleOwner::Message(ARTICLE).item_id(0)
    ));
}

#[gpui_kit::test]
fn a_looped_video_repeats_in_the_viewer(cx: &mut TestAppContext) {
    script_every_backend();
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let mut looped = Files::Local.video(3, "");
    looped["is_looped"] = json!(true);
    app.update(vcx, |app, cx| {
        app.demo_article_open(&[looped, Files::Local.video(8, "")], false, true);
        cx.notify();
    });
    settle(&app, vcx);
    for (index, loops) in [(0, true), (1, false)] {
        app.update_in(vcx, |app, _, cx| {
            let id = ArticleOwner::Message(ARTICLE).item_id(index);
            app.open_media_viewer(CHAT, id, cx);
        });
        settle(&app, vcx);
        app.update_in(vcx, |app, _, cx| {
            let player = app.viewer.clip.player().expect("the clip plays");
            assert_eq!(player.is_looping(), loops, "video {index}");
            app.close_media_viewer(cx);
        });
    }
}

/// The file the player at item `index` of the message plays.
fn clip_path(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, index: usize) -> Option<String> {
    app.read_with(vcx, |app, _| {
        let id = ArticleOwner::Message(ARTICLE).item_id(index);
        let path = app.players.inline_videos.source(clip_key(CHAT, id))?;
        Some(path.file_name()?.to_string_lossy().into_owned())
    })
}

#[gpui_kit::test]
fn a_clip_never_plays_in_the_place_of_another(cx: &mut TestAppContext) {
    script_every_backend();
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let one = Files::Local.animation(5, "");
    // Another GIF, of another file.
    let mut two = Files::Local.animation(7, "");
    two["animation"]["animation"] = Files::Local.json(7, "demo-clip-12s.mp4");
    let edit = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext, blocks: &[Value]| {
        app.update(vcx, |app, cx| {
            app.demo_article_apply(&json!({"@type": "updateMessageContent", "chat_id": CHAT.0,
                "message_id": ARTICLE.0, "new_content": {"@type": "messageRichMessage",
                    "message": crate::ui::article_media::demo::rich_message(blocks, true)}}));
            cx.notify();
        });
        settle(app, vcx);
    };
    app.update(vcx, |app, cx| {
        app.demo_article_open(std::slice::from_ref(&one), false, true);
        cx.notify();
    });
    settle(&app, vcx);
    assert_eq!(
        clip_path(&app, vcx, 0).as_deref(),
        Some("demo-gif-loop-wide.mp4")
    );
    edit(&app, vcx, &[two.clone(), one.clone()]);
    assert_eq!(
        clip_path(&app, vcx, 0).as_deref(),
        Some("demo-clip-12s.mp4")
    );
    assert_eq!(
        clip_path(&app, vcx, 1).as_deref(),
        Some("demo-gif-loop-wide.mp4")
    );
    // A press on a GIF that waits is not a press on the one that takes its
    // place.
    two["need_autoplay"] = json!(false);
    let mut waits = one;
    waits["need_autoplay"] = json!(false);
    edit(&app, vcx, std::slice::from_ref(&waits));
    app.update_in(vcx, |app, _, cx| {
        let id = ArticleOwner::Message(ARTICLE).item_id(0);
        app.toggle_animation_playback(id, FileId(demo_file(5)), "video/mp4".into(), cx);
    });
    settle(&app, vcx);
    assert!(clip_path(&app, vcx, 0).is_some(), "pressed");
    edit(&app, vcx, &[two, waits]);
    assert_eq!(clip_path(&app, vcx, 0), None);
}

/// A page of clips as wide as it, more than the decoded-picture budget holds.
#[gpui_kit::test]
fn a_pages_last_clip_plays_when_it_is_scrolled_to(cx: &mut TestAppContext) {
    const CLIPS: usize = 10;
    script_every_backend();
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let clips: Vec<Value> = (0..CLIPS)
        .map(|n| {
            let mut clip = Files::Local.animation(2 * n as i32, "");
            clip["animation"]["width"] = json!(1920);
            clip["animation"]["height"] = json!(1080);
            // The first waits for a press.
            clip["need_autoplay"] = json!(n > 0);
            clip
        })
        .collect();
    app.update(vcx, |app, cx| {
        app.demo_article_open(&[paragraph("a page")], false, true);
        app.demo_page_open(&clips);
        cx.notify();
    });
    settle(&app, vcx);
    let id = |index| ArticleOwner::page(PAGE_URL).item_id(index);
    app.update_in(vcx, |app, _, cx| {
        app.toggle_animation_playback(id(0), FileId(demo_file(0)), "video/mp4".into(), cx);
    });
    settle(&app, vcx);
    assert!(playing(&app, vcx, id(0)) && playing(&app, vcx, id(1)));
    let opened = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext, index| {
        app.read_with(vcx, |app, _| {
            let videos = &app.players.inline_videos;
            videos.player(clip_key(CHAT, id(index))).is_some()
        })
    };
    assert!(!opened(&app, vcx, CLIPS - 1), "it is not on screen yet");
    let scroll = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext, by: f32| {
        vcx.simulate_event(gpui_kit::ScrollEvent {
            position: gpui_kit::point(px(550.), px(800.)),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(by))),
            modifiers: Default::default(),
            touch_phase: gpui_kit::TouchPhase::Moved,
            source: gpui_kit::ScrollSource::Pointer,
        });
        settle(app, vcx);
    };
    scroll(&app, vcx, -50_000.);
    assert!(playing(&app, vcx, id(CLIPS - 1)));
    assert!(!opened(&app, vcx, 1), "off screen it holds nothing");
    // Back at the top both play again, the pressed one without a press.
    scroll(&app, vcx, 50_000.);
    assert!(playing(&app, vcx, id(0)) && playing(&app, vcx, id(1)));
    assert!(!opened(&app, vcx, CLIPS - 1));
}

/// A clip that slept off screen wakes at a bubble's size when others have
/// taken the room for its own.
#[gpui_kit::test]
fn a_sleeping_wide_clip_wakes_at_a_smaller_size(cx: &mut TestAppContext) {
    use crate::ui::inline_players::{InlineVideos, RELEASE_AFTER};
    use crate::ui::inline_video::InlineTile;
    script_every_backend();
    let videos = Rc::new(InlineVideos::default());
    let pass = |cx: &mut TestAppContext, rows: &[i64], painted: &[i64]| {
        cx.update(|cx| {
            videos.begin_render(None, None, px(800.), cx);
            for row in rows {
                let tile = InlineTile::article(1920, 1080, (px(720.), px(405.)));
                videos.frame(None, (11, *row), tile, None, || Some("c.mp4".into()), cx);
            }
            for row in painted {
                if let Some(player) = videos.player((11, *row)) {
                    player.note_shown();
                }
            }
        });
        cx.run_until_parked();
    };
    pass(cx, &[1], &[1]);
    pass(cx, &[1], &[]);
    cx.executor().advance_clock(RELEASE_AFTER);
    cx.run_until_parked();
    assert!(videos.is_asleep((11, 1)));
    pass(cx, &[1, 2, 3, 4], &[2, 3, 4]);
    pass(cx, &[1, 2, 3, 4], &[1, 2, 3, 4]);
    assert!(!videos.is_asleep((11, 1)));
}
