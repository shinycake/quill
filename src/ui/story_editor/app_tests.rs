//! The story editor in the real app: Save Draft and the draft opened again,
//! the day/night switch of a reposted post, and the music card.
#![deny(clippy::indexing_slicing)]

use super::post_card::{PostCard, PostCards};
use super::*;
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::{
    AppContext, Entity, Focusable, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};
use quill::ids::ChatId;
use quill::story_drafts::StoryDrafts;
use quill::story_music::{StoryMusicPick, StoryMusicSlot};
use quill::story_scene::{Background, MessageItem, Rgba, ShapeItem, StickerItem};

fn new_app(cx: &mut TestAppContext, width: f32) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(width), px(800.)), move |window, cx| {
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

/// A folder of one test's own, with a photo to pick and an empty drafts
/// folder.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("quill-editor-draft-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a test folder");
        Self(path)
    }

    fn photo(&self) -> PathBuf {
        let path = self.0.join("picked.png");
        RgbaImage::from_pixel(64, 128, image::Rgba([40, 80, 120, 255]))
            .save(&path)
            .expect("a photo");
        path
    }

    fn drafts(&self) -> StoryDrafts {
        StoryDrafts::empty(self.0.join("drafts"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn me(app: &mut QuillApp) -> ChatId {
    let session = app.demo_session.as_deref_mut().expect("demo session");
    ChatId(*session.my_user_id.get_or_insert(777))
}

fn editor(app: &mut QuillApp) -> &mut StoryEditor {
    app.stories.editor.as_deref_mut().expect("the editor")
}

fn star() -> ItemKind {
    ItemKind::Shape(ShapeItem {
        shape: ShapeKind::Star,
        color: Rgba::WHITE,
        stroke: 8.0,
        fill: true,
        bend: 0.0,
    })
}

/// Where the element `selector` is, from its left and top as shares of its
/// size.
fn at(vcx: &mut VisualTestContext, selector: &'static str, x: f32, y: f32) -> Point<Pixels> {
    let bounds = vcx.debug_bounds(selector).expect(selector);
    point(
        bounds.origin.x + bounds.size.width * x,
        bounds.origin.y + bounds.size.height * y,
    )
}

/// The only draft's id.
fn saved(app: &mut QuillApp) -> Option<u64> {
    let drafts = app.story_drafts()?;
    assert!(drafts.list().len() <= 1);
    drafts.list().first().map(|draft| draft.id)
}

/// A drop opens the editor; Cancel asks once something changed, Save Draft
/// keeps it, and the draft is offered before the next story and opens in
/// the editor with its scene, words and music, unchanged. Keep Draft saves
/// over it and Delete Draft deletes it.
#[gpui_kit::test]
fn a_changed_story_is_kept_as_a_draft_and_opens_again(cx: &mut TestAppContext) {
    let folder = Folder::new("roundtrip");
    let (app, mut vcx) = new_app(cx, 1100.);
    let song = folder.0.join("song.mp3");
    std::fs::write(&song, b"song").expect("a song");
    app.update_in(&mut vcx, |app, window, cx| {
        app.stories.posting.set_demo_drafts(folder.drafts());
        let me = me(app);
        app.start_new_story(me, Some(vec![folder.photo()]), window, cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, window, cx| {
        assert!(!editor(app).changed());
        editor(app).add_centered(star(), 1.0, 200.0);
        let sticker = StickerItem {
            document_id: 9,
            file_id: 0,
            set_name: String::new(),
            set_id: 0,
            set_hash: 0,
        };
        let pixels = RgbaImage::from_pixel(8, 8, image::Rgba([250, 10, 10, 255]));
        editor(app).place_sticker(sticker, pixels);
        editor(app).keep_paint();
        app.stories
            .composer_caption
            .update(cx, |input, cx| input.set_value("beach", window, cx));
        let mut music = StoryMusicPick::opening(song, "Song".into(), "Band".into(), 90.0);
        music.trim.from_ms = 10_000;
        music.trim.till_ms = 25_000;
        music.trim.volume = 0.5;
        app.stories.composer.music = StoryMusicSlot::Picked(music);
        app.story_editor_cancel(cx);
        assert_eq!(editor(app).panel, Panel::Discard);
        app.save_story_draft_and_close(cx);
        assert!(!app.stories.composer.is_open());
        assert!(app.stories.editor.is_none());
    });
    vcx.run_until_parked();
    let id = app.update(&mut vcx, |app, _| saved(app)).expect("saved");
    // The picked files can go: the draft has its own.
    let _ = std::fs::remove_file(folder.0.join("picked.png"));
    let _ = std::fs::remove_file(folder.0.join("song.mp3"));

    app.update_in(&mut vcx, |app, window, cx| {
        let me = me(app);
        app.start_new_story(me, None, window, cx);
        assert!(!app.stories.composer.is_open(), "the drafts come first");
        app.open_story_draft(id, window, cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, window, cx| {
        let opened = editor(app);
        assert_eq!(opened.scene.items().len(), 2);
        assert!(opened.assets.stickers.contains_key(&9), "drawn offline");
        let music = app.stories.composer.music.picked().expect("the music");
        assert_eq!(music.kept().from_ms, 10_000);
        assert_eq!(music.kept().volume, 0.5);
        app.story_editor_cancel(cx);
        assert!(!app.stories.composer.is_open(), "unchanged: no question");
        assert_eq!(saved(app), Some(id));
        app.open_story_draft(id, window, cx);
    });
    vcx.run_until_parked();
    // Only the volume changed: that is a change too, and Keep Draft keeps
    // the draft's place.
    app.update_in(&mut vcx, |app, _, cx| {
        app.set_story_music_volume(0.2, cx);
        app.story_editor_cancel(cx);
        assert_eq!(editor(app).panel, Panel::Discard);
        app.save_story_draft_and_close(cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, window, cx| {
        assert_eq!(saved(app), Some(id));
        app.open_story_draft(id, window, cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, _, cx| {
        let music = app.stories.composer.music.picked().expect("the music");
        assert_eq!(music.kept().volume, 0.2);
        assert_eq!(editor(app).scene.items().len(), 2);
        editor(app).rotate();
        app.story_editor_cancel(cx);
        app.discard_story_composer(cx);
        assert!(app.stories.editor.is_none());
        assert_eq!(saved(app), None, "Delete Draft deletes it");
    });
}

/// The prompt's buttons are what the person presses: Cancel keeps the
/// edit, Save Draft closes it into the drafts, also in a narrow window.
/// The photo was dropped on a channel's Add Story: the draft is the
/// channel's.
#[gpui_kit::test]
fn the_prompt_fits_a_narrow_window_and_saves(cx: &mut TestAppContext) {
    let folder = Folder::new("prompt");
    let (app, mut vcx) = new_app(cx, 380.);
    app.update_in(&mut vcx, |app, window, cx| {
        app.stories.posting.set_demo_drafts(folder.drafts());
        me(app);
        let channel = ChatId(-100);
        app.start_new_story(channel, Some(vec![folder.photo()]), window, cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, _, cx| {
        editor(app).flip();
        app.story_editor_cancel(cx);
    });
    vcx.run_until_parked();
    let card = vcx
        .debug_bounds("story-editor-discard-card")
        .expect("the prompt");
    assert!(card.origin.x >= px(0.) && card.right() <= px(380.));
    app.update(&mut vcx, |app, cx| app.save_story_draft_and_close(cx));
    vcx.run_until_parked();
    app.update(&mut vcx, |app, _| {
        assert!(app.has_story_drafts(Some(-100)));
        assert!(!app.has_story_drafts(None), "not offered for the own story");
    });
}

/// The people a story was posted to are the next one's, in the visual
/// editor's send box as in the form; another account's are not touched.
#[gpui_kit::test]
fn a_new_story_starts_with_the_privacy_chosen_last_time(cx: &mut TestAppContext) {
    use quill::connect::LiveConnect;
    use quill::connect::prepare_connect;
    use quill::story_composer::StoryPrivacy;
    let folder = Folder::new("privacy");
    let (app, mut vcx) = new_app(cx, 1100.);
    let credentials = quill::credentials::TelegramCredentials {
        api_id: 99,
        api_hash: "unit-test-hash-not-for-network".into(),
    };
    let prepared = prepare_connect(
        &folder.0.join("account"),
        quill::ids::AccountKey::primary(),
        &quill::platform::MemorySecretStore::new(),
        &credentials,
    )
    .expect("prepare");
    let sink = Arc::new(quill::diagnostics::MemorySink::new());
    let (live, _answers) = LiveConnect::stub(credentials, prepared, sink).expect("stub");
    let me = ChatId(777);
    app.update_in(&mut vcx, |app, window, cx| {
        app.demo_session = None;
        app.live = Some(live);
        app.session_mut().expect("a session").my_user_id = Some(me.0);
        app.start_new_story(me, Some(vec![folder.photo()]), window, cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, window, cx| {
        assert!(app.stories.editor.is_some());
        app.stories.composer.privacy = StoryPrivacy::SelectedUsers;
        app.stories.composer.selected_user_ids = vec![7, 9];
        app.story_post_sent(quill::ids::RequestId(1), cx);
        app.start_new_story(me, Some(vec![folder.photo()]), window, cx);
        assert_eq!(app.stories.composer.privacy, StoryPrivacy::SelectedUsers);
        assert_eq!(app.stories.composer.selected_user_ids, vec![7, 9]);
        let root = app.story_account_root().expect("the account's folder");
        quill::story_privacy::forget(&root);
    });
}

fn repost(composer: u64) -> StoryEditor {
    let cards = PostCards::draw(PostCard {
        channel: "Quill News".into(),
        text: "Hello".into(),
        footer: "12:30".into(),
        photo: Some(Arc::new(RgbaImage::from_pixel(
            40,
            30,
            image::Rgba([200, 30, 30, 255]),
        ))),
    })
    .expect("drawn");
    let post = MessageItem {
        chat_id: -100,
        message_id: 5,
        dark: Some(false),
        links_back: true,
    };
    StoryEditor::repost_of(composer, post, cards, Background::default())
}

/// The bubble's colour in the posted picture, just inside its bottom edge.
fn bubble(editor: &StoryEditor) -> [u8; 4] {
    let item = editor
        .scene
        .items()
        .into_iter()
        .map(|(_, item)| item.placement)
        .next()
        .expect("the post");
    let picture = editor.compose_job().draw(1080).expect("the story");
    let y = item.y + item.size().1 / 2.0 - 8.0;
    picture
        .get_pixel_checked(item.x as u32, y as u32)
        .expect("a pixel")
        .0
}

/// The button beside the canvas turns the bubble to night and back; the
/// posted picture follows, it counts as a change, and a draft keeps it.
#[gpui_kit::test]
fn a_reposted_post_turns_to_night_and_a_draft_keeps_it(cx: &mut TestAppContext) {
    let folder = Folder::new("night");
    // Wide and narrow: the button stays in reach beside or over the canvas.
    for width in [1100., 380.] {
        let (app, mut vcx) = new_app(cx, width);
        app.update_in(&mut vcx, |app, window, cx| {
            app.stories.posting.set_demo_drafts(folder.drafts());
            app.open_story_composer(window, cx);
            let composer = app.stories.composer.id;
            app.stories.editor = Some(Box::new(repost(composer)));
            assert_eq!(bubble(editor(app)), [255, 255, 255, 255]);
            cx.notify();
        });
        vcx.run_until_parked();
        let button = at(&mut vcx, "story-editor-post-look", 0.5, 0.5);
        assert!(button.x < px(width));
        vcx.simulate_click(button, Modifiers::none());
        app.update_in(&mut vcx, |app, _, cx| {
            let night = editor(app);
            assert_eq!(night.post_dark(), Some(true));
            assert_eq!(bubble(night), [0x18, 0x25, 0x33, 255]);
            assert!(night.changed());
            app.save_story_draft_and_close(cx);
        });
        vcx.run_until_parked();
        app.update_in(&mut vcx, |app, window, cx| {
            let id = saved(app).expect("saved");
            let channel = app
                .story_drafts()
                .and_then(|drafts| drafts.find(id)?.reposted_channel());
            assert_eq!(channel.as_deref(), Some("Quill News"), "the list names it");
            app.open_story_draft(id, window, cx);
        });
        vcx.run_until_parked();
        app.update_in(&mut vcx, |app, _, _| {
            let opened = editor(app);
            assert_eq!(opened.post_dark(), Some(true));
            assert_eq!(bubble(opened), [0x18, 0x25, 0x33, 255]);
            opened.set_post_dark(false);
            assert_eq!(bubble(opened), [255, 255, 255, 255]);
        });
    }
}

/// The disc opens the card; its handles, its middle and its volume change
/// the pick that is posted, and Remove Audio takes it off.
#[gpui_kit::test]
fn the_music_card_trims_and_sets_the_volume(cx: &mut TestAppContext) {
    let folder = Folder::new("music");
    let (app, mut vcx) = new_app(cx, 1100.);
    app.update_in(&mut vcx, |app, window, cx| {
        let me = me(app);
        app.start_new_story(me, Some(vec![folder.photo()]), window, cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, _, cx| {
        editor(app).enter_paint();
        app.stories.composer.music = StoryMusicSlot::Picked(StoryMusicPick::opening(
            "song.mp3".into(),
            "Song".into(),
            "Band".into(),
            120.0,
        ));
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("story-editor-music-card").is_none());
    let disc = at(&mut vcx, "story-editor-music-disc", 0.5, 0.5);
    vcx.simulate_click(disc, Modifiers::none());
    vcx.run_until_parked();
    let kept = |vcx: &mut VisualTestContext| {
        app.update(vcx, |app, _| {
            let music = app.stories.composer.music.picked().expect("the music");
            (music.kept().from_ms, music.kept().till_ms)
        })
    };
    let drag = |vcx: &mut VisualTestContext, from: f32, to: f32| {
        let from = at(vcx, "story-editor-music-trim", from, 0.5);
        let to = at(vcx, "story-editor-music-trim", to, 0.5);
        vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    };
    assert_eq!(kept(&mut vcx), (0, 60_000), "the first minute");
    // The end handle: from the middle of the track to a quarter of it.
    drag(&mut vcx, 0.51, 0.27);
    let (from, till) = kept(&mut vcx);
    assert_eq!(from, 0);
    assert!((27_000..35_000).contains(&till), "till {till}");
    // A click inside the range changes nothing; a drag carries all of it.
    let inside = at(&mut vcx, "story-editor-music-trim", 0.15, 0.5);
    vcx.simulate_click(inside, Modifiers::none());
    assert_eq!(kept(&mut vcx), (from, till));
    drag(&mut vcx, 0.15, 0.65);
    let (moved, end) = kept(&mut vcx);
    assert!((50_000..75_000).contains(&moved), "from {moved}");
    assert!(((end - moved) - (till - from)).abs() <= 1);

    app.update_in(&mut vcx, |app, _, cx| {
        app.set_story_music_volume(0.3, cx);
        assert_eq!(app.story_music_ms(), end - moved);
        assert!(editor(app).escape(), "Esc closes the card first");
        assert!(editor(app).mode.is_paint());
        app.toggle_story_music_card(cx);
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, _, cx| {
        let shown = app.stories.editor_music_volume.read(cx).value().end();
        assert_eq!(shown, 30.0, "the slider shows the pick's volume");
        let music = app.stories.composer.music.picked().expect("the music");
        assert_eq!(music.kept().volume, 0.3);
        app.remove_story_music(cx);
        assert_eq!(editor(app).panel, Panel::None);
    });
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("story-editor-music-disc").is_none());
}
