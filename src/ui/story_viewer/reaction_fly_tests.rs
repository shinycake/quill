//! The story viewer's selector plays its reactions, a pick flies to the
//! heart, and the heart shows what was chosen.
use crate::ui::app::QuillApp;
use crate::ui::demo::{demo_file_json, demo_media_allowlist};
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use quill::sticker_playback::player::DecodedFrames;
use std::sync::Arc;
use std::time::Duration;

const FIRE: &str = "\u{1f525}";
const CLIP: i32 = 7_601;
const BURST: i32 = 7_605;

fn sticker(file: i32, name: &str) -> String {
    let path = demo_media_allowlist().join(name);
    let file_json = demo_file_json(file, &path.to_string_lossy(), true);
    format!(
        r#"{{"@type":"sticker","id":"{file}","set_id":"0","width":512,"height":512,"emoji":"{FIRE}","format":{{"@type":"stickerFormatTgs"}},"full_type":{{"@type":"stickerFullTypeRegular","premium_animation":null}},"thumbnail":null,"sticker":{file_json}}}"#
    )
}

/// TDLib's `getEmojiReaction` answer for the reaction, with its stickers.
fn answer_fire(session: &mut quill::state::Session) {
    let extra = session.request(quill::state::RequestPurpose::GetEmojiReaction, None);
    session.stickers.reaction_art.asked(FIRE, extra);
    let clip = sticker(CLIP, "demo-reaction-center.tgs");
    let burst = sticker(BURST, "demo-star-burst.tgs");
    let json = format!(
        r#"{{"@type":"emojiReaction","@extra":"{}","emoji":"{FIRE}","title":"","is_active":true,"appear_animation":{clip},"select_animation":{clip},"center_animation":{clip},"around_animation":{burst}}}"#,
        extra.0
    );
    let sink: Arc<dyn quill::diagnostics::DiagnosticSink> =
        Arc::new(quill::diagnostics::MemorySink::new());
    let seq = std::sync::atomic::AtomicU64::new(session.last_seq);
    let parsed = quill::telegram::client::copy_and_parse(&json, &seq, &sink);
    session.apply(parsed.expect("an answer"));
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// A photo story with the selector open on one reaction that has stickers.
fn selector(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(900.)), move |window, cx| {
        let demo = ScreenshotDemo::named("ready-story-photo");
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        for file in [CLIP, BURST] {
            view.read(cx).players.stickers.set_fixture(
                file,
                Arc::new(|edge| DecodedFrames {
                    frames: (0..30u8)
                        .map(|i| vec![i; (edge as usize).pow(2) * 4])
                        .collect(),
                    fps: 30.0,
                }),
            );
        }
        view.read(cx).players.stickers.freeze();
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|window, _| window.activate_window());
    frames(&mut vcx);
    app.update(&mut vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("demo session");
        answer_fire(session);
        session.stories.available_reactions = quill::state::fetch::Fetch::Ready(vec![
            quill::telegram::envelope::StoryAvailableReactionView {
                kind: quill::telegram::envelope::StoryAvailableReactionKind::Emoji(FIRE.into()),
                needs_premium: false,
            },
        ]);
        app.toggle_story_reaction_picker(cx);
    });
    frames(&mut vcx);
    (app, vcx)
}

#[gpui_kit::test]
fn a_picked_story_reaction_plays_flies_and_stands_in_for_the_heart(cx: &mut TestAppContext) {
    let (app, mut vcx) = selector(cx);
    assert!(
        vcx.debug_bounds("story-reaction-animated-0").is_some(),
        "the selector plays the reaction"
    );
    let option = vcx.debug_bounds("story-reaction-option-0").expect("cell");
    let heart = vcx.debug_bounds("story-heart").expect("heart");
    vcx.simulate_click(option.center(), Modifiers::default());
    frames(&mut vcx);
    vcx.executor().advance_clock(Duration::from_millis(150));
    app.update(&mut vcx, |_, cx| cx.notify());
    frames(&mut vcx);
    let flying = vcx
        .debug_bounds("story-reaction-flight")
        .expect("on its way");
    assert!(
        flying.center().y < option.center().y.max(heart.center().y),
        "{flying:?}"
    );
    vcx.executor().advance_clock(Duration::from_millis(200));
    app.update(&mut vcx, |_, cx| cx.notify());
    frames(&mut vcx);
    assert!(vcx.debug_bounds("story-reaction-flight").is_none());
    assert!(
        vcx.debug_bounds("story-reaction-burst").is_some(),
        "it bursts at the heart"
    );
    // TDLib's update says what is chosen now.
    app.update(&mut vcx, |app, cx| {
        let key = app
            .stories
            .viewer
            .current()
            .map(|item| (item.chat_id.0, item.story_id))
            .expect("a story");
        let session = app.demo_session.as_mut().expect("demo session");
        let story = session.stories.stories.get_mut(&key).expect("loaded");
        story.chosen_reaction = Some(quill::telegram::envelope::StoryReaction::Emoji(FIRE.into()));
        cx.notify();
    });
    frames(&mut vcx);
    assert!(vcx.debug_bounds("story-heart-reaction").is_some());
}
