//! An edit that moves an article's items: what was revealed, stepped to or
//! played follows its own file, and never lands on the item that took its
//! place (needs the `demo-capture` feature for gpui-kit's test support).
use super::demo::{ARTICLE, CHAT, FILES, Files, group, rich_message};
use super::tests::{find, frames, item, new_app, press};
use super::*;
use core::prelude::rust_2021::test;
use gpui_kit::test::TestWindowExt as _;
use quill::rich::ArticleOwner;
use serde_json::{Value, json};

const OWNER: ArticleOwner = ArticleOwner::Message(ARTICLE);

fn show(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, blocks: &[Value]) {
    app.update(vcx, |app, cx| {
        app.demo_article_open(blocks, false, true);
        cx.notify();
    });
    frames(vcx);
}

/// The author edits the article to `blocks`.
fn edit(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, blocks: &[Value]) {
    edit_to(app, vcx, rich(blocks, true));
}

fn rich(blocks: &[Value], is_full: bool) -> Value {
    json!({"@type": "messageRichMessage", "message": rich_message(blocks, is_full)})
}

fn edit_to(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, content: Value) {
    app.update(vcx, |app, cx| {
        app.demo_article_apply(&json!({"@type": "updateMessageContent", "chat_id": CHAT.0,
            "message_id": ARTICLE.0, "new_content": content}));
        app.check_playing_track(cx);
        cx.notify();
    });
    frames(vcx);
}

fn covered(id: i32) -> Value {
    let mut photo = Files::Local.photo(id, "showcase/p1.jpg", (1100, 739), "");
    photo["has_spoiler"] = json!(true);
    photo
}

fn slide(id: i32) -> Value {
    Files::Local.photo(id, "showcase/p1.jpg", (1100, 739), "")
}

/// The items whose picture shows: a covered one has no photo element.
fn shown(vcx: &mut VisualTestContext, count: usize) -> Vec<usize> {
    (0..count)
        .filter(|index| find(vcx, format!("photo-{}", OWNER.item_id(*index).0)).is_some())
        .collect()
}

#[gpui_kit::test]
fn a_revealed_picture_never_uncovers_the_one_put_before_it(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    show(&app, vcx, &[covered(1), covered(2)]);
    assert!(shown(vcx, 2).is_empty());
    let first = item(vcx, 0).center();
    press(vcx, first);
    assert_eq!(shown(vcx, 2), [0]);
    // A third covered picture takes the first place.
    edit(&app, vcx, &[covered(3), covered(1), covered(2)]);
    assert_eq!(shown(vcx, 3), [1], "only the one that was clicked");
    // And the first one's place goes to the second.
    edit(&app, vcx, &[covered(2)]);
    assert!(shown(vcx, 1).is_empty());
}

#[gpui_kit::test]
fn a_slideshow_stays_on_its_picture(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let slides = |ids: &[i32]| {
        let ids = ids.iter().map(|id| slide(*id)).collect();
        group("pageBlockSlideshow", ids, "")
    };
    let next = |vcx: &mut VisualTestContext, first: usize| {
        let id: &'static str = format!("article-slide-next-{}", OWNER.item_id(first).0).leak();
        vcx.update(|window, cx| window.click(id, cx));
        frames(vcx);
    };
    show(&app, vcx, &[slides(&[1, 2, 3]), slides(&[4, 5])]);
    next(vcx, 0);
    assert_eq!(shown(vcx, 5), [1, 3]);
    // Another slideshow comes first, and a picture before the shown one.
    edit(&app, vcx, &[slides(&[4, 5]), slides(&[6, 1, 2, 3])]);
    assert_eq!(shown(vcx, 6), [0, 4], "still on picture 2");
    // Its picture is gone: back to the first.
    edit(&app, vcx, &[slides(&[4, 5]), slides(&[1, 3])]);
    assert_eq!(shown(vcx, 4), [0, 2]);
}

#[gpui_kit::test]
fn a_song_plays_on_at_its_new_place_and_stops_when_it_is_gone(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let (one, two) = (Files::Local.audio(20, ""), Files::Local.audio(41, ""));
    show(&app, vcx, std::slice::from_ref(&one));
    let disc = item(vcx, 0).origin + point(px(20.), px(22.));
    press(vcx, disc);
    let playing = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| app.active_playback_id())
    };
    assert_eq!(playing(&app, vcx), Some(OWNER.item_id(0)));
    app.update(vcx, |app, cx| {
        app.seek_active_to(100., cx);
        app.pause_active_playback();
    });
    edit(&app, vcx, &[two.clone(), one]);
    assert_eq!(playing(&app, vcx), Some(OWNER.item_id(1)), "the same song");
    app.read_with(vcx, |app, _| {
        let at = |index| {
            app.seek_bar_view(CHAT, OWNER.item_id(index), 214.)
                .display_secs
        };
        assert_eq!((at(0), at(1)), (0., 100.));
    });
    edit(&app, vcx, &[two]);
    assert_eq!(playing(&app, vcx), None);
    app.read_with(vcx, |app, _| {
        let bar = app.seek_bar_view(CHAT, OWNER.item_id(0), 214.);
        assert_eq!(bar.display_secs, 0., "the other song starts at its start");
    });
}

#[gpui_kit::test]
fn a_press_waiting_for_its_song_follows_it(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let (one, two) = (Files::Remote.audio(20, ""), Files::Remote.audio(41, ""));
    show(&app, vcx, std::slice::from_ref(&one));
    app.update(vcx, |app, cx| {
        let file = quill::ids::FileId(FILES + 20);
        app.toggle_audio_playback(CHAT, OWNER.item_id(0), file, 214., cx);
    });
    edit(&app, vcx, &[two.clone(), one]);
    let waits = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| {
            let intent = app.playback.intent.as_ref();
            intent.map(|intent| intent.target.message())
        })
    };
    assert_eq!(waits(&app, vcx), Some(OWNER.item_id(1)));
    edit(&app, vcx, &[two]);
    assert_eq!(waits(&app, vcx), None);
}

fn playing(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<MessageId> {
    app.read_with(vcx, |app, _| app.active_playback_id())
}

/// An edit may arrive cut short: a song not in that part is not gone.
#[gpui_kit::test]
fn a_song_outlives_an_edit_that_is_not_fully_loaded(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let (one, two) = (Files::Local.audio(20, ""), Files::Local.audio(41, ""));
    show(&app, vcx, std::slice::from_ref(&one));
    let disc = item(vcx, 0).origin + point(px(20.), px(22.));
    press(vcx, disc);
    edit_to(&app, vcx, rich(std::slice::from_ref(&two), false));
    let now = playing(&app, vcx);
    assert!(now.is_some(), "it plays on");
    assert_ne!(now, Some(OWNER.item_id(0)), "not as the song shown there");
    // All of it came: the song is at its place again.
    edit(&app, vcx, &[two.clone(), one]);
    assert_eq!(playing(&app, vcx), Some(OWNER.item_id(1)));
    edit_to(&app, vcx, rich(&[], false));
    assert!(playing(&app, vcx).is_some(), "nothing of it came yet");
    edit(&app, vcx, &[two]);
    assert_eq!(playing(&app, vcx), None, "the whole article is without it");
}

/// A press that waited while its song was not loaded plays it, and the song
/// is still found when the rest comes.
#[gpui_kit::test]
fn a_song_that_lands_in_a_cut_article_is_found_again(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let (one, two) = (Files::Remote.audio(20, ""), Files::Local.audio(41, ""));
    show(&app, vcx, std::slice::from_ref(&one));
    app.update(vcx, |app, cx| {
        let file = quill::ids::FileId(FILES + 20);
        app.toggle_audio_playback(CHAT, OWNER.item_id(0), file, 214., cx);
    });
    edit_to(&app, vcx, rich(std::slice::from_ref(&two), false));
    app.update(vcx, |app, cx| {
        let file = Files::Local.json(20, "demo-voice.ogg");
        app.demo_article_apply(&json!({"@type": "updateFile", "file": file}));
        app.resume_play_intent(cx);
    });
    assert!(playing(&app, vcx).is_some());
    edit(&app, vcx, &[two, one]);
    assert_eq!(playing(&app, vcx), Some(OWNER.item_id(1)));
}

#[gpui_kit::test]
fn an_article_edited_into_a_text_ends_what_played_in_it(cx: &mut TestAppContext) {
    let text = json!({"@type": "messageText", "text": {"@type": "formattedText",
        "text": "gone", "entities": []}});
    for files in [Files::Local, Files::Remote] {
        let (app, mut vcx) = new_app(cx);
        let vcx = &mut vcx;
        show(&app, vcx, &[files.audio(20, "")]);
        app.update(vcx, |app, cx| {
            let file = quill::ids::FileId(FILES + 20);
            app.toggle_audio_playback(CHAT, OWNER.item_id(0), file, 214., cx);
            let waits = app.playback.intent.is_some();
            assert_ne!(app.active_playback_id().is_some(), waits, "{files:?}");
        });
        edit_to(&app, vcx, text.clone());
        app.read_with(vcx, |app, _| {
            assert_eq!(app.active_playback_id(), None, "{files:?}");
            assert!(app.playback.intent.is_none(), "{files:?}");
        });
    }
}
