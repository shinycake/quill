//! Repeat video in the media viewer: off for each clip opened, on it
//! starts the clip over at its end, off the clip stops there. A GIF keeps
//! looping and has no toggle.

use super::{Script, queue_backend};
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::video_player::PlayState;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, ElementId, Entity, TestAppContext, VisualTestContext, px, size};
use quill::ids::{ChatId, FileId, MessageId};
use quill::telegram::envelope::{MessageContent, VideoAlternative};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;

const CHAT: ChatId = ChatId(11);
/// The viewer's clip (`apply_ready_video_viewer`).
const CLIP: MessageId = MessageId(204);
const TOGGLE: (&str, u64) = ("media-viewer-repeat", 204);

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
}

/// One backend for every player the test opens.
fn scripts() -> Vec<Rc<RefCell<Script>>> {
    (0..24)
        .map(|_| {
            let script = Rc::new(RefCell::new(Script {
                ready: true,
                picture: true,
                ..Script::default()
            }));
            queue_backend(&script);
            script
        })
        .collect()
}

/// The demo chat with the viewer open on its downloaded video.
fn viewing(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = Rc::new(RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(900.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(
                window,
                cx,
                None,
                Some(ScreenshotDemo::named("ready-video-inline")),
            )
        });
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().unwrap();
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|window, _| window.activate_window());
    app.update(&mut vcx, |app, _| {
        let session = app.demo_session.as_mut().expect("the demo session");
        app.demo_ui.seq.store(session.last_seq, Ordering::SeqCst);
        crate::ui::demos::video_fixtures::apply_ready_video_viewer(
            session,
            &app.demo_ui.sink,
            &app.demo_ui.seq,
        );
        session.settings.media_prefs.autoplay_videos = false;
    });
    settle(&mut vcx);
    open(&app, &mut vcx);
    (app, vcx)
}

fn open(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update(vcx, |app, cx| app.open_media_viewer(CHAT, CLIP, cx));
    settle(vcx);
}

/// Whether the clip repeats, and how its player stands.
fn player(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> (bool, PlayState) {
    app.read_with(vcx, |app, _| {
        let player = app.viewer.clip.player().expect("the viewer plays");
        (player.is_looping(), player.state())
    })
}

fn press_toggle(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update(vcx, |app, cx| {
        app.viewer.visibility.show(cx.background_executor().now())
    });
    settle(vcx);
    vcx.update(|window, cx| window.click(ElementId::from(TOGGLE), cx));
    settle(vcx);
}

/// The backend playing now reaches the end of its clip; returns what it
/// was told afterwards.
fn reach_end(scripts: &[Rc<RefCell<Script>>], vcx: &mut VisualTestContext) -> Vec<String> {
    let script = scripts
        .iter()
        .find(|script| {
            let script = script.borrow();
            !script.dropped && script.running
        })
        .expect("a playing backend")
        .clone();
    let mark = {
        let mut script = script.borrow_mut();
        script.position = 10.0;
        script.at_end = true;
        script.calls.len()
    };
    settle(vcx);
    let script = script.borrow();
    script.calls.get(mark..).unwrap_or_default().to_vec()
}

#[gpui_kit::test]
fn a_video_stops_at_its_end_unless_repeat_is_on(cx: &mut TestAppContext) {
    let scripts = scripts();
    let (app, mut vcx) = viewing(cx);
    let vcx = &mut vcx;
    assert_eq!(player(&app, vcx), (false, PlayState::Playing), "off");
    let told = reach_end(&scripts, vcx);
    assert!(!told.iter().any(|call| call == "seek 0"), "{told:?}");
    assert_eq!(player(&app, vcx), (false, PlayState::Ended));
}

#[gpui_kit::test]
fn repeat_starts_the_video_over_until_turned_off(cx: &mut TestAppContext) {
    let scripts = scripts();
    let (app, mut vcx) = viewing(cx);
    let vcx = &mut vcx;
    press_toggle(&app, vcx);
    assert!(player(&app, vcx).0, "on");
    for round in 0..3 {
        let told = reach_end(&scripts, vcx);
        assert_eq!(
            told.iter().filter(|call| *call == "seek 0").count(),
            1,
            "round {round}: {told:?}"
        );
        assert!(
            told.iter().any(|call| call.starts_with("play")),
            "round {round}: {told:?}"
        );
        assert!(!told.iter().any(|call| call == "pause"), "{told:?}");
        assert_eq!(player(&app, vcx), (true, PlayState::Playing));
        // The clock moves on, so the seek back has landed.
        for script in &scripts {
            script.borrow_mut().position = 1.0;
        }
        settle(vcx);
    }
    press_toggle(&app, vcx);
    let told = reach_end(&scripts, vcx);
    assert!(!told.iter().any(|call| call == "seek 0"), "{told:?}");
    assert_eq!(player(&app, vcx), (false, PlayState::Ended));
}

#[gpui_kit::test]
fn repeat_is_off_again_when_the_video_is_reopened(cx: &mut TestAppContext) {
    let _scripts = scripts();
    let (app, mut vcx) = viewing(cx);
    let vcx = &mut vcx;
    press_toggle(&app, vcx);
    assert!(player(&app, vcx).0);
    app.update(vcx, |app, cx| app.close_media_viewer(cx));
    settle(vcx);
    open(&app, vcx);
    assert!(!player(&app, vcx).0);
}

#[gpui_kit::test]
fn repeat_survives_picture_in_picture_and_back(cx: &mut TestAppContext) {
    let _scripts = scripts();
    let (app, mut vcx) = viewing(cx);
    let vcx = &mut vcx;
    press_toggle(&app, vcx);
    app.update(vcx, |app, cx| app.open_video_pip(cx));
    settle(vcx);
    assert!(app.read_with(vcx, |app, _| app.viewer.pip.is_some()));
    open(&app, vcx);
    assert!(player(&app, vcx).0);
}

/// Another quality opens another file in a new player: Repeat stays on,
/// and the rendition goes on looping.
#[gpui_kit::test]
fn repeat_stays_on_through_a_quality_change(cx: &mut TestAppContext) {
    let _scripts = scripts();
    let (app, mut vcx) = viewing(cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| app.close_media_viewer(cx));
    app.update(vcx, |app, _| {
        let session = app.demo_session.as_mut().expect("the demo session");
        let mut other = session.media.files.get(&96).expect("the clip").clone();
        other.id = FileId(9096);
        session.media.files.insert(other);
        let message = session
            .histories
            .get_mut(&CHAT.0)
            .and_then(|history| history.messages.get_mut(&CLIP.0));
        let Some(MessageContent::Video(video)) = message.map(|m| &mut m.content) else {
            panic!("message 204 is a video");
        };
        (video.width, video.height) = (1920, 1080);
        video.alternatives.push(VideoAlternative {
            width: 1280,
            height: 720,
            codec: "h264".into(),
            file_id: FileId(9096),
        });
    });
    settle(vcx);
    open(&app, vcx);
    press_toggle(&app, vcx);
    let before = app.read_with(vcx, |app, _| app.viewer.clip.player().cloned());
    app.update(vcx, |app, cx| app.set_viewer_video_quality(720, cx));
    settle(vcx);
    let after = app.read_with(vcx, |app, _| app.viewer.clip.player().cloned());
    assert!(
        !before
            .expect("playing before")
            .same_as(&after.expect("playing after")),
        "the new rendition has its own player"
    );
    assert!(player(&app, vcx).0);
}

#[gpui_kit::test]
fn a_gif_keeps_looping_and_has_no_toggle(cx: &mut TestAppContext) {
    let _scripts = scripts();
    let (app, mut vcx) = viewing(cx);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| app.close_media_viewer(cx));
    app.update(vcx, |app, _| {
        let session = app.demo_session.as_mut().expect("the demo session");
        crate::ui::demos::video_fixtures::apply_ready_gifs(
            session,
            &app.demo_ui.sink,
            &app.demo_ui.seq,
        );
        session.stickers.gifs.open = false;
    });
    app.update(vcx, |app, cx| {
        app.open_media_viewer(CHAT, MessageId(501), cx)
    });
    settle(vcx);
    assert!(app.read_with(vcx, |app, _| app.viewer_loops()));
    let shown = vcx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find(ElementId::from(("media-viewer-repeat", 501u64)))
            .is_some()
    });
    assert!(!shown);
    app.update(vcx, |app, cx| app.toggle_viewer_repeat(cx));
    if let Some(looping) = app.read_with(vcx, |app, _| {
        app.viewer.clip.player().map(|player| player.is_looping())
    }) {
        assert!(looping, "a GIF's loop can't be turned off");
    }
}
