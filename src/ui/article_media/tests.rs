//! An article's media in its bubble and in the Instant View reader (needs
//! the `demo-capture` feature for gpui-kit's test support). GPUI's test
//! platform draws no pixels: a picture is checked by the element that holds
//! it, its box and what a click on it does.
use super::demo::{
    ARTICLE, CHAT, FILES, Files, PAGE_URL, caption, group, map, paragraph, plain, rich_message,
};
use super::*;
use crate::ui::every_look_tests::in_looks;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use core::prelude::rust_2021::test;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use quill::ids::FileId;
use quill::media_viewer::{MediaViewerKind, ViewerSource};
use quill::state::DownloadOrigin;
use serde_json::{Value, json};

/// Where the article is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Bubble,
    Page,
}

const PLACES: [Place; 2] = [Place::Bubble, Place::Page];

impl Place {
    fn owner(self) -> ArticleOwner {
        match self {
            Self::Bubble => ArticleOwner::Message(ARTICLE),
            Self::Page => ArticleOwner::page(PAGE_URL),
        }
    }

    fn show(self, app: &Entity<QuillApp>, vcx: &mut VisualTestContext, blocks: &[Value]) {
        app.update(vcx, |app, cx| {
            match self {
                Self::Bubble => app.demo_article_open(blocks, false, true),
                Self::Page => {
                    app.demo_article_open(&[paragraph("a page")], false, true);
                    app.demo_page_open(blocks);
                }
            }
            cx.notify();
        });
        frames(vcx);
    }
}

pub(super) fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// A window tall enough to show the whole article.
pub(super) fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(crate::ui::keybindings::bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(5200.)), move |window, cx| {
        let demo = ScreenshotDemo::named("ready-chats");
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the builder fills the slot");
    (app, VisualTestContext::from_window(handle.into(), cx))
}

/// The box of what has the debug selector `name`.
pub(super) fn find(vcx: &mut VisualTestContext, name: String) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(name.into_boxed_str()))
}

pub(super) fn item(vcx: &mut VisualTestContext, index: usize) -> Bounds<Pixels> {
    find(vcx, format!("article-item-{index}"))
        .unwrap_or_else(|| panic!("item {index} is not drawn"))
}

pub(super) fn press(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    vcx.simulate_click(at, Modifiers::default());
    frames(vcx);
}

fn count(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, place: Place) -> usize {
    app.read_with(vcx, |app, _| {
        let session = app.session().expect("the demo session");
        let blocks = session
            .article_blocks(CHAT, place.owner())
            .expect("an article");
        article_items(blocks).count()
    })
}

fn has_file(app: &QuillApp, id: i32) -> bool {
    app.files_in_use().iter().any(|path| {
        app.session()
            .and_then(|session| session.file(FileId(FILES + id)))
            .and_then(|file| file.usable_path())
            .is_some_and(|known| std::path::Path::new(known) == path)
    })
}

#[gpui_kit::test]
fn every_block_draws_its_media_in_the_bubble_and_on_a_page(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for place in PLACES {
        for files in [Files::Local, Files::Remote, Files::Part { done: 10 }] {
            place.show(&app, vcx, &files.blocks());
            let items = count(&app, vcx, place);
            assert_eq!(items, 19, "the demo has every block");
            for index in 0..items {
                // The slideshow (items 6 to 8) shows its first picture.
                let hidden = matches!(index, 7 | 8);
                let found = find(vcx, format!("article-item-{index}"));
                assert_eq!(found.is_none(), hidden, "{place:?} {files:?} item {index}");
                if let Some(bounds) = found {
                    assert!(bounds.size.width >= px(100.), "item {index}: {bounds:?}");
                    assert!(bounds.size.height >= px(40.), "item {index}: {bounds:?}");
                }
            }
            // The elements that hold a picture, a clip, a waveform and a file.
            let row = |index| place.owner().item_id(index).0;
            for name in [
                format!("photo-{}", row(0)),
                format!("video-{}", row(1)),
                format!("waveform-{}", row(11)),
                format!("doc-meta-{}", row(12)),
            ] {
                assert!(find(vcx, name.clone()).is_some(), "{place:?}: {name}");
            }
        }
    }
}

/// The boxes of the demo's pictures: whole width, own proportions, inside
/// what holds them, in every look.
#[gpui_kit::test]
fn pictures_fill_the_article_in_every_look(cx: &mut TestAppContext) {
    let _own = crate::ui::appearance::own_appearance_prefs("article-media");
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for place in PLACES {
        place.show(&app, vcx, &Files::Local.blocks());
        let solid = |look: &crate::ui::every_look_tests::Look| {
            look.material == quill::glass::Material::Solid
                && look.folders == quill::folder_icons::FolderTabsView::Top
        };
        in_looks(&app, vcx, 5200., solid, |vcx, look| {
            let cover = item(vcx, 0);
            let ratio = cover.size.width / cover.size.height;
            assert!(
                (ratio - 1100. / 739.).abs() < 0.02,
                "{place:?} {look:?}: {cover:?}"
            );
            assert!(cover.size.width > px(230.), "{place:?} {look:?}: {cover:?}");
            assert!(
                cover.left() >= px(0.) && cover.right() <= px(look.width),
                "{place:?} {look:?}: {cover:?}"
            );
            // The video under it is as wide; the nested ones narrower, and
            // no wider than what they stand in.
            let video = item(vcx, 1);
            assert_eq!(video.size.width, cover.size.width, "{place:?} {look:?}");
            for nested in [14, 16, 18] {
                let inside = item(vcx, nested);
                assert!(inside.left() > cover.left(), "{place:?} {look:?} {nested}");
                assert!(
                    inside.right() <= cover.right() + px(1.),
                    "{place:?} {look:?} {nested}: {inside:?} in {cover:?}"
                );
            }
            // The collage takes the width too, its tiles apart.
            let (first, second, third) = (item(vcx, 3), item(vcx, 4), item(vcx, 5));
            assert!(first.left() == cover.left() && third.right() <= cover.right() + px(1.));
            assert!(
                !second.intersects(&third) && !first.intersects(&second),
                "{look:?}"
            );
        });
    }
}

#[gpui_kit::test]
fn a_right_to_left_article_keeps_its_media_inside(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let wide = "showcase/p1.jpg";
    let blocks = [
        paragraph("שלום עולם"),
        Files::Local.photo(1, wide, (1100, 739), "תמונה"),
        json!({"@type": "pageBlockList", "items": [{"@type": "pageBlockListItem", "label": "1.",
            "has_checkbox": false, "is_checked": false, "value": 1, "type": "1",
            "blocks": [paragraph("פריט"), Files::Local.photo(2, wide, (1100, 739), "")]}]}),
    ];
    for place in PLACES {
        place.show(&app, vcx, &blocks);
        let (photo, listed) = (item(vcx, 0), item(vcx, 1));
        // The marker stands on the right, so the picture ends before it; a
        // page lays its right-to-left list out from the window's right edge.
        let right = match place {
            Place::Bubble => photo.right(),
            Place::Page => px(1100.),
        };
        assert!(
            listed.left() >= photo.left() - px(1.),
            "{place:?}: {listed:?}"
        );
        assert!(listed.right() < right, "{place:?}: {listed:?}");
    }
}

#[gpui_kit::test]
fn a_click_opens_the_picture_and_the_viewer_steps_through_the_article(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for place in PLACES {
        place.show(&app, vcx, &Files::Local.blocks());
        // Photos, videos and GIFs: 3 alone, 3 in the collage, 3 slides, the
        // covered one, and 3 nested.
        let kinds = [
            (0, MediaViewerKind::Photo, 1),
            (4, MediaViewerKind::Photo, 5),
        ];
        for (index, kind, position) in kinds {
            let at = item(vcx, index).center();
            press(vcx, at);
            app.read_with(vcx, |app, _| {
                let viewer = &app.viewer.state;
                assert_eq!(viewer.position(), Some((position, 13)), "{place:?} {index}");
                assert_eq!(viewer.current().map(|item| item.kind), Some(kind));
                assert_eq!(
                    viewer.source(),
                    match place {
                        Place::Bubble => ViewerSource::Chat,
                        Place::Page => ViewerSource::Page,
                    }
                );
            });
            app.update_in(vcx, |app, _, cx| app.close_media_viewer(cx));
            frames(vcx);
        }
        // The video's disc opens the viewer, which plays it there.
        let at = item(vcx, 1).center();
        press(vcx, at);
        app.update_in(vcx, |app, _, cx| {
            let current = app.viewer.state.current().expect("the video is open");
            assert_eq!(current.kind, MediaViewerKind::Video);
            assert_eq!(current.caption, "The way up");
            assert!(has_file(app, 3), "the open clip is in use");
            app.viewer.state.next();
            let next = app.viewer.state.current().map(|item| item.kind);
            assert_eq!(next, Some(MediaViewerKind::Animation));
            app.close_media_viewer(cx);
        });
        frames(vcx);
    }
    app.read_with(vcx, |app, _| {
        assert!(has_file(app, 3), "an open page's files are in use");
    });
}

/// A chat window draws its own viewer: the reader it was opened from gives
/// way to it, and is back when it closes.
#[gpui_kit::test]
fn a_chat_windows_reader_gives_way_to_its_viewer(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    Place::Bubble.show(&app, vcx, &[paragraph("a page")]);
    app.update_in(vcx, |app, window, cx| {
        app.open_chat_window_at(CHAT, None, window, cx)
    });
    vcx.run_until_parked();
    let main = vcx.update(|window, _| window.window_handle().window_id());
    let own = vcx
        .windows()
        .into_iter()
        .find(|handle| handle.window_id() != main)
        .expect("the chat window opened");
    let reader = |vcx: &mut VisualTestContext| {
        own.update(vcx, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("instant-view-body").is_some()
        })
        .expect("the window is open")
    };
    let in_it = |vcx: &mut VisualTestContext, run: fn(&mut QuillApp, &mut Context<QuillApp>)| {
        app.update(vcx, |app, cx| {
            app.in_window_scope(Some(CHAT), cx, |app, cx| {
                run(app, cx);
                cx.notify();
            })
            .expect("the window's scope");
        });
        frames(vcx);
    };
    in_it(vcx, |app, _| app.demo_page_open(&Files::Local.blocks()));
    assert!(reader(vcx));
    in_it(vcx, |app, cx| {
        app.open_media_viewer(CHAT, Place::Page.owner().item_id(0), cx);
        assert_eq!(app.viewer.state.source(), ViewerSource::Page);
    });
    assert!(!reader(vcx), "the viewer shows, not the reader over it");
    in_it(vcx, |app, cx| app.close_media_viewer(cx));
    assert!(reader(vcx));
}

#[gpui_kit::test]
fn a_page_photo_with_a_link_opens_it_and_a_messages_does_not(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let mut linked = Files::Local.photo(1, "showcase/p1.jpg", (1100, 739), "");
    linked["url"] = json!("https://example.com/full");
    for place in PLACES {
        place.show(&app, vcx, &[linked.clone()]);
        let link = format!("article-photo-link-{}", place.owner().item_id(0).0);
        let at = item(vcx, 0).center();
        press(vcx, at);
        let viewer = app.read_with(vcx, |app, _| app.viewer.state.is_open());
        assert_eq!(viewer, place == Place::Bubble, "{link}");
        app.update_in(vcx, |app, _, cx| app.close_media_viewer(cx));
    }
}

#[gpui_kit::test]
fn a_spoiler_is_covered_until_it_is_clicked(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for place in PLACES {
        place.show(&app, vcx, &Files::Remote.blocks());
        let (id, at) = (place.owner().item_id(9), item(vcx, 9).center());
        let photo = format!("photo-{}", id.0);
        assert!(find(vcx, photo.clone()).is_none(), "{place:?}: covered");
        press(vcx, at);
        app.read_with(vcx, |app, _| {
            assert!(
                !app.viewer.state.is_open(),
                "{place:?}: the click only reveals"
            );
            // It is fetched at once, to show.
            let downloads = &app.session().expect("session").media.downloads;
            assert!(downloads.is_user(FILES + 30), "{place:?}");
        });
        assert!(find(vcx, photo).is_some(), "{place:?}: revealed");
        app.update(vcx, |app, _| {
            let session = app.demo_session.as_mut().expect("session");
            session.abort_download(FileId(FILES + 30));
        });
        press(vcx, at);
        app.update_in(vcx, |app, _, cx| {
            assert!(
                app.viewer.state.is_open(),
                "{place:?}: the next click opens it"
            );
            app.close_media_viewer(cx);
        });
    }
}

#[gpui_kit::test]
fn a_slideshow_steps_and_keeps_its_place_and_height(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for place in PLACES {
        place.show(&app, vcx, &Files::Local.blocks());
        let show = place.owner().item_id(6).0;
        let button = |vcx: &mut VisualTestContext, side: &str| {
            let id: &'static str = format!("article-slide-{side}-{show}").leak();
            vcx.update(|window, cx| window.click(id, cx));
            frames(vcx);
        };
        let below = item(vcx, 10).top();
        button(vcx, "next");
        assert!(find(vcx, "article-item-6".into()).is_none());
        // A click opens the slide shown.
        let at = item(vcx, 7).center();
        press(vcx, at);
        app.update_in(vcx, |app, _, cx| {
            assert_eq!(app.viewer.state.position(), Some((8, 13)), "{place:?}");
            app.close_media_viewer(cx);
        });
        frames(vcx);
        button(vcx, "previous");
        button(vcx, "previous");
        assert!(
            find(vcx, "article-item-8".into()).is_some(),
            "it wraps around"
        );
        assert_eq!(item(vcx, 10).top(), below, "the article does not jump");
    }
}

#[gpui_kit::test]
fn tracks_notes_and_gifs_play_where_they_are(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for place in PLACES {
        place.show(&app, vcx, &Files::Local.blocks());
        let disc = |bounds: Bounds<Pixels>| bounds.origin + point(px(20.), px(22.));
        for (index, title) in [(10, "Night Drive"), (11, "Voice message")] {
            let id = place.owner().item_id(index);
            let at = disc(item(vcx, index));
            press(vcx, at);
            app.read_with(vcx, |app, _| {
                assert_eq!(app.active_playback_id(), Some(id), "{place:?} {index}");
                let track = app.playback.active.track().expect("a track");
                let meta = track.meta.as_ref().expect("its text");
                assert_eq!(meta.title, title, "{place:?}");
                // Two songs in the article: each leads to the other.
                let songs = (true, true);
                let wanted = if index == 10 { songs } else { (false, false) };
                assert_eq!(app.playlist_can_move(), wanted, "{place:?} {index}");
            });
        }
        app.update_in(vcx, |app, window, cx| {
            app.play_message(CHAT, place.owner().item_id(10), cx);
            app.player_step(quill::playlist::Step::Next, cx);
            let next = Some(place.owner().item_id(15));
            assert_eq!(app.active_playback_id(), next, "{place:?}: the quoted song");
            // Its title leads to the message; a page's track leads nowhere.
            app.jump_to_playing(window, cx);
            app.check_playing_track(cx);
            assert_eq!(app.active_playback_id(), next, "{place:?}: still playing");
            app.close_player(cx);
        });
        frames(vcx);
    }
}

#[gpui_kit::test]
fn a_file_downloads_cancels_retries_and_opens(cx: &mut TestAppContext) {
    const FILE: i32 = FILES + 22;
    for place in PLACES {
        // Its own app: a file once on disk stays so to the session.
        let (app, mut vcx) = new_app(cx);
        let vcx = &mut vcx;
        place.show(&app, vcx, &Files::Remote.blocks());
        let disc = item(vcx, 12).origin + point(px(20.), px(22.));
        let state = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
            app.read_with(vcx, |app, _| {
                let downloads = &app.session().expect("session").media.downloads;
                (downloads.is_user(FILE), downloads.is_failed(FILE))
            })
        };
        press(vcx, disc);
        assert_eq!(state(&app, vcx), (true, false), "{place:?}: asked for");
        press(vcx, disc);
        assert!(!state(&app, vcx).0, "{place:?}: cancelled");
        press(vcx, disc);
        app.update(vcx, |app, cx| {
            let session = app.demo_session.as_mut().expect("session");
            session.media.downloads.end_as(FILE, DownloadOrigin::User);
            cx.notify();
        });
        frames(vcx);
        assert!(state(&app, vcx).1, "{place:?}: failed");
        press(vcx, disc);
        assert_eq!(state(&app, vcx), (true, false), "{place:?}: tried again");
        app.update(vcx, |app, cx| {
            let done = Files::Local.json(22, "demo-notes.txt");
            app.demo_article_apply(&json!({"@type": "updateFile", "file": done}));
            cx.notify();
        });
        frames(vcx);
        app.update(vcx, |app, cx| {
            let origin = DocOrigin::Message(CHAT, place.owner().item_id(12));
            origin.open(FileId(FILE), app, cx);
            assert!(!app.viewer.state.is_open(), "a text file is no picture");
            assert!(has_file(app, 22), "{place:?}: handed to another app");
        });
    }
}

#[gpui_kit::test]
fn a_picture_sent_as_a_file_opens_in_the_viewer(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let mut block = Files::Local.document(22, "");
    block["document"]["file_name"] = json!("ridge.jpg");
    block["document"]["mime_type"] = json!("image/jpeg");
    block["document"]["document"] = Files::Local.json(23, "showcase/p1.jpg");
    for place in PLACES {
        place.show(&app, vcx, &[block.clone()]);
        app.update(vcx, |app, cx| {
            app.open_document(CHAT, place.owner().item_id(0), FileId(FILES + 23), cx);
            let kind = app.viewer.state.current().map(|item| item.kind);
            assert_eq!(kind, Some(MediaViewerKind::ImageFile), "{place:?}");
            app.close_media_viewer(cx);
        });
    }
}

/// A finished download redraws the article's row, whatever file it is for.
#[gpui_kit::test]
fn every_file_of_an_article_redraws_its_row(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    Place::Bubble.show(&app, vcx, &Files::Remote.blocks());
    let value = rich_message(&Files::Remote.blocks(), true);
    let files = quill::rich::rich_message_files(&value);
    assert!(files.len() > 20, "{}", files.len());
    app.read_with(vcx, |app, _| {
        let session = app.session();
        let rows = |id: i32| {
            app.history
                .rows
                .iter()
                .any(|row| row.references_file(session, &|file| file == id))
        };
        for file in &files {
            assert!(rows(file.id.0), "file {} redraws nothing", file.id.0);
        }
        assert!(rows(FILES + 99), "the map's tile");
        assert!(!rows(FILES + 98));
    });
}

/// A message that came in part shows what it has and then the rest; a block
/// whose media TDLib left out shows its words.
#[gpui_kit::test]
fn a_partial_article_and_missing_media_show_what_there_is(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let first = Files::Local.photo(1, "showcase/p1.jpg", (1100, 739), "one");
    app.update(vcx, |app, cx| {
        app.demo_article_open(std::slice::from_ref(&first), false, false);
        cx.notify();
    });
    frames(vcx);
    item(vcx, 0);
    assert!(find(vcx, "article-item-1".into()).is_none());
    let full = [
        first,
        group("pageBlockCollage", vec![], "no pictures"),
        json!({"@type": "pageBlockPhoto", "photo": null, "caption": caption("gone", ""),
            "url": "", "has_spoiler": false}),
        json!({"@type": "pageBlockDetails", "is_open": true, "header": plain("More"),
            "blocks": [map("place"), json!({"@type": "pageBlockVideo", "video": null,
                "caption": caption("gone too", "")})]}),
    ];
    app.update(vcx, |app, cx| {
        app.demo_article_apply(&json!({"@type": "updateMessageContent", "chat_id": CHAT.0,
            "message_id": ARTICLE.0, "new_content": {"@type": "messageRichMessage",
                "message": rich_message(&full, true)}}));
        cx.notify();
    });
    frames(vcx);
    item(vcx, 0);
    item(vcx, 1);
    assert!(find(vcx, "article-item-2".into()).is_none());
}

#[test]
fn a_picture_keeps_its_proportions_within_reason() {
    let frame = |size, width| {
        let (w, h) = picture_frame(size, width);
        (f32::from(w), f32::from(h))
    };
    assert_eq!(frame(Some((1600, 900)), 400), (400., 225.));
    // A small picture is drawn across the article too.
    assert_eq!(frame(Some((100, 100)), 400), (400., 400.));
    assert_eq!(frame(Some((900, 1800)), 400), (400., 800.));
    assert_eq!(frame(Some((10, 9000)), 400), (400., 800.));
    assert_eq!(frame(Some((9000, 10)), 400), (400., 100.));
    for size in [None, Some((0, 0)), Some((-5, 7)), Some((i32::MAX, 1))] {
        let (w, h) = frame(size, 0);
        assert!(w == 1. && h.is_finite() && h > 0., "{size:?}");
    }
}

/// Saving from a page is not saving from the chat it was opened over: in
/// Telegram Desktop a page's file has a web page for its origin and no
/// message, so no chat's protection reaches it.
#[gpui_kit::test]
fn a_page_file_saves_over_a_protected_chat_and_a_messages_does_not(cx: &mut TestAppContext) {
    for place in PLACES {
        let (app, mut vcx) = new_app(cx);
        let vcx = &mut vcx;
        place.show(&app, vcx, &Files::Local.blocks());
        app.update(vcx, |app, _| {
            app.demo_article_apply(&json!({"@type": "updateChatHasProtectedContent",
                "chat_id": CHAT.0, "has_protected_content": true}));
            let origin = DocOrigin::Message(CHAT, place.owner().item_id(12));
            let page = (place == Place::Page).then(|| "demo-notes.txt".to_string());
            assert_eq!(app.savable_document_name(origin), page, "{place:?}");
        });
    }
}

#[gpui_kit::test]
fn a_slideshow_says_which_picture_it_is_on(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    for place in PLACES {
        place.show(&app, vcx, &Files::Local.blocks());
        let show = place.owner().item_id(6).0;
        let said = |vcx: &mut VisualTestContext, text: &str| {
            vcx.update(|window, cx| {
                window.draw(cx).clear(cx);
                gpui_base::test_support::snapshots(window)
                    .into_iter()
                    .any(|node| node.role() == Some(Role::Group) && node.label() == Some(text))
            })
        };
        assert!(said(vcx, "Photo 1 of 3"), "{place:?}");
        let next: &'static str = format!("article-slide-next-{show}").leak();
        vcx.update(|window, cx| window.click(next, cx));
        frames(vcx);
        assert!(said(vcx, "Photo 2 of 3"), "{place:?}");
    }
}

/// A map's card ends under its link, however narrow the article is.
#[gpui_kit::test]
fn a_map_card_has_no_empty_strip(cx: &mut TestAppContext) {
    for width in [1100., 420., 360.] {
        for place in PLACES {
            let (app, mut vcx) = new_app(cx);
            let vcx = &mut vcx;
            vcx.simulate_resize(size(px(width), px(900.)));
            place.show(&app, vcx, &[map("")]);
            let row = place.owner().item_id(0).0;
            let card = find(vcx, format!("location-row-{row}")).expect("the card");
            let tile = find(vcx, format!("location-map-{row}")).expect("the map");
            let link = find(vcx, format!("location-open-map-{row}")).expect("the link");
            let (left, right) = (tile.left() - card.left(), card.right() - tile.right());
            assert!((left - right).abs() < px(1.), "{place:?} {width}: {tile:?}");
            // The tile's shape, until that would be too tall.
            let (w, h) = (f32::from(tile.size.width), f32::from(tile.size.height));
            let wanted = (w * 3. / 4.).min(360.);
            assert!((h - wanted).abs() < 1.5, "{place:?} {width}: {tile:?}");
            // The card's own padding and border are all that follows.
            let rest = f32::from(card.bottom() - link.bottom());
            assert!(
                (5. ..=12.).contains(&rest),
                "{place:?} {width}: {rest} under the link"
            );
        }
    }
}

#[gpui_kit::test]
fn the_message_demo_scrolls_to_its_start_and_its_groups(cx: &mut TestAppContext) {
    use super::demo::Scrolled;
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let view = size(px(1100.), px(900.));
    vcx.simulate_resize(view);
    Place::Bubble.show(&app, vcx, &Files::Local.blocks());
    for (place, seen) in [
        (Scrolled::Start, &[0][..]),
        (Scrolled::Groups, &[3, 4, 5, 6]),
    ] {
        app.update(vcx, |app, cx| app.demo_article_scroll(place, cx));
        for _ in 0..3 {
            frames(vcx);
        }
        for index in seen {
            let at = item(vcx, *index);
            assert!(
                at.top() > px(40.) && at.bottom() < view.height - px(40.),
                "{place:?}: item {index} at {at:?}"
            );
        }
    }
}

/// The words of a collapsible block are quieter; a link in them is not.
#[gpui_kit::test]
fn details_dim_the_text_and_not_its_links(cx: &mut TestAppContext) {
    let styled = |kind: &str| {
        json!({"@type": "pageBlockParagraph", "text":
            {"@type": kind, "text": plain("words"), "url": "https://example.com/"}})
    };
    for outgoing in [true, false] {
        for media in [true, false] {
            let (app, mut vcx) = new_app(cx);
            let vcx = &mut vcx;
            let mut inside = vec![styled("richTextUrl"), styled("richTextUnderline")];
            inside.extend(media.then(|| Files::Local.document(22, "")));
            let details = json!({"@type": "pageBlockDetails", "is_open": true,
                "header": plain("More"), "blocks": inside});
            app.update(vcx, |app, cx| {
                app.demo_article_open(&[details], outgoing, true);
                cx.notify();
            });
            frames(vcx);
            // An underline has its text's color; only an own link has one.
            let mut lines = vcx.update(|window, _| {
                let scene = window.rendered_scene();
                let lines = scene.underlines.iter();
                lines
                    .map(|line| (line.bounds.origin.y.0, line.color.a))
                    .collect::<Vec<_>>()
            });
            lines.sort_by(|a, b| a.0.total_cmp(&b.0));
            let inks: Vec<f32> = lines.iter().map(|line| line.1).collect();
            let wanted: &[f32] = if outgoing { &[1., 0.8] } else { &[0.8] };
            assert_eq!(inks, wanted, "outgoing {outgoing}, media {media}");
        }
    }
}
