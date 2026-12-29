//! Dragging tiles of the send box with the pointer: the mosaic and the
//! messages that go out follow, each entry keeps what was chosen for it,
//! and every way out of a drag leaves no drag behind.

use super::reorder::TileDrag;
use crate::ui::app::QuillApp;
use crate::ui::send_box_tests::{fixture, new_app_sized, own_paid_channel, tray};
use crate::ui::task_rig_tests::{CHANNEL, Live};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    Entity, ImgResourceLoader, Modifiers, MouseButton, Pixels, Point, Resource, TestAppContext,
    VisualTestContext, point, px, size,
};
use quill::composer::{AttachmentKind, ComposerAttachment};
use quill::density::Density;
use quill::glass::Material;
use quill::layout_style::LayoutStyle;
use quill::settings::{AutoNight, ThemeChoice};

use AttachmentKind::{Document, Photo, Video};

const P1: (&str, AttachmentKind) = ("showcase/p1.jpg", Photo);
const P2: (&str, AttachmentKind) = ("showcase/p2.jpg", Photo);
const P3: (&str, AttachmentKind) = ("showcase/p3.jpg", Photo);
const CLIP: (&str, AttachmentKind) = ("demo-clip-12s.mp4", Video);
const NOTES: (&str, AttachmentKind) = ("demo-notes.txt", Document);

fn frames(vcx: &mut VisualTestContext) {
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

fn open_box(
    cx: &mut TestAppContext,
    files: &[(&str, AttachmentKind)],
) -> (Entity<QuillApp>, VisualTestContext) {
    let (app, mut vcx) = new_app_sized(cx, 1100.);
    vcx.update(|window, _| window.activate_window());
    app.update_in(&mut vcx, |app, _, cx| {
        tray(app, files);
        app.check_tray_videos(cx);
        cx.notify();
    });
    frames(&mut vcx);
    (app, vcx)
}

fn names(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Vec<String> {
    app.read_with(vcx, |app, _| {
        app.pending_attachments()
            .iter()
            .map(|file| file.file_name.clone())
            .collect()
    })
}

fn tray_now(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Vec<ComposerAttachment> {
    app.read_with(vcx, |app, _| app.pending_attachments().to_vec())
}

fn idle(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> bool {
    app.read_with(vcx, |app, _| {
        matches!(app.composer_ui.send_box.tile_drag, TileDrag::Idle)
    })
}

/// A spot of tile `index` under its pill.
fn body(vcx: &mut VisualTestContext, index: usize) -> Point<Pixels> {
    let selector: &'static str = format!("send-card-tile-{index}").leak();
    let tile = vcx.debug_bounds(selector).expect("the tile is drawn");
    point(tile.center().x, tile.bottom() - tile.size.height / 4.)
}

/// Press on tile `from` and carry it to `to`, still holding the button.
fn lift(vcx: &mut VisualTestContext, from: usize, to: Point<Pixels>) {
    let start = body(vcx, from);
    vcx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(
        start + point(px(8.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    frames(vcx);
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    frames(vcx);
}

fn release(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    frames(vcx);
}

fn drag(vcx: &mut VisualTestContext, from: usize, onto: usize) {
    let to = body(vcx, onto);
    lift(vcx, from, to);
    release(vcx, to);
}

fn dragging(vcx: &mut VisualTestContext) -> bool {
    vcx.update(|_, cx| cx.has_active_drag())
}

#[test]
fn moving_shifts_the_media_between_and_leaves_files_in_place() {
    let mut list: Vec<ComposerAttachment> = [P1, P2, NOTES, P3, CLIP]
        .iter()
        .map(|(name, kind)| ComposerAttachment::pick(&fixture(name), *kind).expect("fixture"))
        .collect();
    let order = |list: &[ComposerAttachment]| -> Vec<String> {
        list.iter().map(|file| file.file_name.clone()).collect()
    };
    let ids: Vec<_> = list.iter().map(|file| file.id).collect();
    let id = |at: usize| ids.get(at).copied().expect("five files");

    assert!(ComposerAttachment::move_media(&mut list, id(0), id(3)));
    assert_eq!(
        order(&list),
        [
            "p2.jpg",
            "p3.jpg",
            "demo-notes.txt",
            "p1.jpg",
            "demo-clip-12s.mp4"
        ]
    );
    assert!(ComposerAttachment::move_media(&mut list, id(4), id(1)));
    assert_eq!(
        order(&list),
        [
            "demo-clip-12s.mp4",
            "p2.jpg",
            "demo-notes.txt",
            "p3.jpg",
            "p1.jpg"
        ]
    );
    let kept = order(&list);
    // Onto itself, onto a file, a file, or an entry that is gone: nothing.
    for (moved, onto) in [(id(0), id(0)), (id(0), id(2)), (id(2), id(0))] {
        assert!(!ComposerAttachment::move_media(&mut list, moved, onto));
    }
    assert!(!ComposerAttachment::move_media(
        &mut list,
        Default::default(),
        id(0)
    ));
    assert_eq!(order(&list), kept);
}

#[gpui_kit::test]
fn a_tile_dragged_later_and_earlier_shifts_the_others(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2, P3]);
    let vcx = &mut vcx;
    let to = body(vcx, 2);
    lift(vcx, 0, to);
    assert!(dragging(vcx));
    assert!(vcx.debug_bounds("send-card-lifted-0").is_some());
    assert!(vcx.debug_bounds("send-card-drop-2").is_some());
    assert!(vcx.debug_bounds("send-card-drop-0").is_none());
    assert_eq!(names(&app, vcx), ["p1.jpg", "p2.jpg", "p3.jpg"]);
    release(vcx, to);
    assert_eq!(names(&app, vcx), ["p2.jpg", "p3.jpg", "p1.jpg"]);
    assert!(idle(&app, vcx) && !dragging(vcx));
    assert!(vcx.debug_bounds("send-card-drop-2").is_none());

    drag(vcx, 2, 0);
    assert_eq!(names(&app, vcx), ["p1.jpg", "p2.jpg", "p3.jpg"]);
}

#[gpui_kit::test]
fn a_release_outside_every_tile_moves_nothing(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    let out = point(px(20.), px(20.));
    lift(vcx, 0, out);
    release(vcx, out);
    assert_eq!(names(&app, vcx), ["p1.jpg", "p2.jpg"]);
    assert!(idle(&app, vcx) && !dragging(vcx));
}

#[gpui_kit::test]
fn each_entry_keeps_its_own_choices(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, CLIP, P2]);
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        app.update_pending_attachment(0, |photo| photo.spoiler = true);
        app.update_pending_attachment(1, |video| {
            video.extras.cover = Some(fixture("demo-thumb.png"));
        });
        app.update_pending_send(|send| send.hd_photos = Some(true));
        cx.notify();
    });
    frames(vcx);
    let before = tray_now(&app, vcx);
    drag(vcx, 2, 0);
    let after = tray_now(&app, vcx);
    let mut expected = before.clone();
    expected.rotate_right(1);
    assert_eq!(after, expected, "whole entries moved");
    assert!(app.read_with(vcx, |app, _| app.tray_hd_photos()));
}

#[gpui_kit::test]
fn one_file_attached_twice_moves_the_tile_that_was_dragged(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2, P1]);
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        app.update_pending_attachment(2, |photo| photo.spoiler = true);
        cx.notify();
    });
    frames(vcx);
    let before = tray_now(&app, vcx);
    drag(vcx, 2, 0);
    let ids = |list: &[ComposerAttachment]| list.iter().map(|a| a.id).collect::<Vec<_>>();
    let mut expected = before.clone();
    expected.rotate_right(1);
    assert_eq!(ids(&tray_now(&app, vcx)), ids(&expected));
    assert_eq!(tray_now(&app, vcx), expected, "the hidden one came first");
}

#[gpui_kit::test]
fn a_drag_crosses_messages_files_and_separate_sends(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2, NOTES]);
    let vcx = &mut vcx;
    drag(vcx, 1, 0);
    assert_eq!(names(&app, vcx), ["p2.jpg", "p1.jpg", "demo-notes.txt"]);

    // Separate messages: a tile is a message, and they trade the same way.
    app.update_in(vcx, |app, _, cx| {
        tray(app, &[P1, P2]);
        app.set_send_card_grouped(false, cx);
        cx.notify();
    });
    frames(vcx);
    drag(vcx, 0, 1);
    assert_eq!(names(&app, vcx), ["p2.jpg", "p1.jpg"]);

    // Eleven pictures are two albums; the last one is its own.
    let mut many = vec![P1; 10];
    many.push(P2);
    app.update_in(vcx, |app, _, cx| {
        app.set_send_card_grouped(true, cx);
        tray(app, &many);
        cx.notify();
    });
    vcx.simulate_resize(size(px(1100.), px(1400.)));
    frames(vcx);
    let before = tray_now(&app, vcx);
    drag(vcx, 10, 0);
    let after = tray_now(&app, vcx);
    assert_eq!(after.len(), 11);
    assert_eq!(after.first(), before.get(10), "it joined the first album");
    assert_eq!(after.get(10), before.get(9), "and its last one moved down");
    assert!(vcx.debug_bounds("send-card-message-10").is_some());
}

#[gpui_kit::test]
fn the_pill_buttons_click_and_never_start_a_drag(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    for (selector, check) in [
        ("send-card-spoiler-0", true),
        ("send-card-spoiler-0", false),
    ] {
        let at = vcx.debug_bounds(selector).expect("drawn").center();
        vcx.simulate_click(at, Modifiers::none());
        frames(vcx);
        assert_eq!(tray_now(&app, vcx).first().map(|a| a.spoiler), Some(check));
    }
    // A press on a button that slides off it carries no tile.
    let button = vcx
        .debug_bounds("send-card-spoiler-0")
        .expect("drawn")
        .center();
    let other = body(vcx, 1);
    vcx.simulate_mouse_down(button, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(other, MouseButton::Left, Modifiers::none());
    frames(vcx);
    assert!(idle(&app, vcx) && !dragging(vcx));
    release(vcx, other);
    assert_eq!(names(&app, vcx), ["p1.jpg", "p2.jpg"]);
}

/// Press on `control` and carry the pointer to another tile: no drag.
fn carries_nothing(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    control: Point<Pixels>,
    other: Point<Pixels>,
) {
    vcx.simulate_mouse_down(control, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(other, MouseButton::Left, Modifiers::none());
    frames(vcx);
    assert!(idle(app, vcx) && !dragging(vcx));
    release(vcx, other);
}

#[gpui_kit::test]
fn cover_edit_and_remove_click_and_never_start_a_drag(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[]);
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        own_paid_channel(app, true);
        app.sync_chat_ui(cx);
        tray(app, &[CLIP, P1]);
        app.check_tray_videos(cx);
        cx.notify();
    });
    frames(vcx);
    // The video's pill, from its right: Remove, Cover, Spoiler, Edit.
    let tile = vcx.debug_bounds("send-card-tile-0").expect("drawn");
    let control = |from_right: f32| {
        point(
            tile.right() - px(17. + 22. * from_right),
            tile.top() + px(17.),
        )
    };
    let other = body(vcx, 1);
    for from_right in [1., 3.] {
        carries_nothing(&app, vcx, control(from_right), other);
    }
    assert_eq!(names(&app, vcx), ["demo-clip-12s.mp4", "p1.jpg"]);

    vcx.simulate_click(control(0.), Modifiers::none());
    frames(vcx);
    assert_eq!(names(&app, vcx), ["p1.jpg"], "Remove removed its video");

    let tile = vcx.debug_bounds("send-card-tile-0").expect("drawn");
    // A lone photo: Remove, Spoiler, Edit.
    let edit = point(tile.right() - px(17. + 22. * 2.), tile.top() + px(17.));
    vcx.simulate_click(edit, Modifiers::none());
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.viewer.photo_editor.is_some()));
}

#[gpui_kit::test]
fn a_narrow_tiles_menu_button_opens_without_a_drag(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1; 10]);
    let vcx = &mut vcx;
    let selector = (0..10)
        .find_map(|index| {
            let tile: &'static str = format!("send-card-tile-{index}").leak();
            let bounds = vcx.debug_bounds(tile)?;
            (bounds.size.width < px(98.)).then_some(bounds)
        })
        .expect("a narrow tile");
    let ids: Vec<_> = tray_now(&app, vcx).iter().map(|a| a.id).collect();
    // The one control of a narrow tile sits in its top right corner.
    let more = point(selector.right() - px(15.), selector.top() + px(15.));
    vcx.simulate_click(more, Modifiers::none());
    frames(vcx);
    assert!(idle(&app, vcx) && !dragging(vcx));
    assert_eq!(
        tray_now(&app, vcx).iter().map(|a| a.id).collect::<Vec<_>>(),
        ids
    );
}

#[gpui_kit::test]
fn a_single_picture_cannot_be_dragged(cx: &mut TestAppContext) {
    for files in [&[P1][..], &[P1, NOTES][..]] {
        let (app, mut vcx) = open_box(cx, files);
        let vcx = &mut vcx;
        lift(vcx, 0, point(px(20.), px(20.)));
        assert!(idle(&app, vcx) && !dragging(vcx));
    }
}

#[gpui_kit::test]
fn escape_ends_the_drag_and_keeps_the_box(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    let to = body(vcx, 1);
    lift(vcx, 0, to);
    vcx.simulate_keystrokes("escape");
    frames(vcx);
    assert!(idle(&app, vcx) && !dragging(vcx));
    release(vcx, to);
    assert_eq!(names(&app, vcx), ["p1.jpg", "p2.jpg"]);
    vcx.simulate_keystrokes("escape");
    frames(vcx);
    assert!(
        names(&app, vcx).is_empty(),
        "the next Escape closes the box"
    );
}

#[gpui_kit::test]
fn a_change_under_the_drag_ends_it(cx: &mut TestAppContext) {
    type Change = fn(&mut QuillApp, &mut gpui_kit::Context<QuillApp>);
    let changes: [(&str, Change); 5] = [
        ("group media", |app, cx| {
            app.set_send_card_grouped(false, cx)
        }),
        ("as files", |app, cx| {
            app.set_send_card_quality(super::Quality::File, cx)
        }),
        ("removed", |app, cx| app.remove_attachment(2, cx)),
        ("added", |app, _| {
            let more = ComposerAttachment::pick(&fixture(P1.0), Photo).expect("fixture");
            app.update_pending_attachments(|tray| tray.push(more));
        }),
        ("closed", |app, cx| app.clear_attachment(cx)),
    ];
    for (what, change) in changes {
        let (app, mut vcx) = open_box(cx, &[P1, P2, P3]);
        let vcx = &mut vcx;
        let to = body(vcx, 1);
        lift(vcx, 0, to);
        app.update(vcx, |app, cx| {
            change(app, cx);
            cx.notify();
        });
        frames(vcx);
        let changed = names(&app, vcx);
        assert!(idle(&app, vcx), "{what}");
        release(vcx, to);
        assert_eq!(names(&app, vcx), changed, "{what}");
        assert!(!dragging(vcx), "{what}");
    }
}

#[gpui_kit::test]
fn another_chat_or_a_blurred_window_ends_the_drag(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    let to = body(vcx, 1);
    lift(vcx, 0, to);
    vcx.deactivate_window();
    frames(vcx);
    assert!(idle(&app, vcx) && !dragging(vcx));
    release(vcx, to);
    assert_eq!(names(&app, vcx), ["p1.jpg", "p2.jpg"]);

    vcx.update(|window, _| window.activate_window());
    frames(vcx);
    lift(vcx, 0, to);
    app.update_in(vcx, |app, _, cx| {
        app.demo_session
            .as_mut()
            .expect("demo")
            .open_chat(quill::ids::ChatId(13));
        app.sync_chat_ui(cx);
        cx.notify();
    });
    frames(vcx);
    assert!(idle(&app, vcx));
    release(vcx, to);
}

#[gpui_kit::test]
fn the_carried_picture_stays_out_of_gpuis_cache(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    let to = body(vcx, 1);
    lift(vcx, 0, to);
    assert!(vcx.debug_bounds("send-card-ghost").is_some());
    let path = tray_now(&app, vcx)
        .first()
        .map(|file| file.path.clone())
        .expect("a picture");
    let kept = vcx.update(|_, cx| cx.has_asset::<ImgResourceLoader>(&Resource::Path(path.into())));
    assert!(!kept, "it is drawn through the window's bounded cache");
    release(vcx, to);
}

#[gpui_kit::test]
fn the_carried_tile_shrinks_about_its_middle(cx: &mut TestAppContext) {
    let (_app, mut vcx) = open_box(cx, &[P1, P2, P3]);
    let vcx = &mut vcx;
    let tile = vcx.debug_bounds("send-card-tile-0").expect("drawn").size;
    assert_ne!(tile.width, tile.height, "a tile that is not square");
    let to = body(vcx, 1);
    lift(vcx, 0, to);
    let frame = vcx.debug_bounds("send-card-ghost-frame").expect("carried");
    let ghost = vcx.debug_bounds("send-card-ghost").expect("carried");
    assert!(ghost.size.width < frame.size.width);
    assert!(ghost.size.height < frame.size.height);
    // Layout rounds to whole pixels.
    for off in [
        ghost.center().x - frame.center().x,
        ghost.center().y - frame.center().y,
    ] {
        assert!(off.abs() <= px(1.), "{ghost:?} in {frame:?}");
    }
    release(vcx, to);
}

#[gpui_kit::test]
fn a_video_with_no_frame_is_carried_as_an_icon(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[]);
    let vcx = &mut vcx;
    app.update_in(vcx, |app, _, cx| {
        // Its frame is never read: nothing has checked the tray's videos.
        tray(app, &[CLIP, P1]);
        cx.notify();
    });
    frames(vcx);
    let to = body(vcx, 1);
    lift(vcx, 0, to);
    assert!(vcx.debug_bounds("send-card-ghost-icon").is_some());
    release(vcx, to);
}

#[gpui_kit::test]
fn a_release_on_another_tiles_pill_lands_on_that_tile(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    let pill = vcx
        .debug_bounds("send-card-spoiler-1")
        .expect("drawn")
        .center();
    lift(vcx, 0, pill);
    assert!(vcx.debug_bounds("send-card-drop-1").is_some());
    release(vcx, pill);
    assert_eq!(names(&app, vcx), ["p2.jpg", "p1.jpg"]);
    assert_eq!(
        tray_now(&app, vcx).first().map(|file| file.spoiler),
        Some(false),
        "and pressed nothing"
    );
}

#[gpui_kit::test]
fn locking_takes_the_carried_picture_off_the_screen(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    let to = body(vcx, 1);
    lift(vcx, 0, to);
    assert!(vcx.debug_bounds("send-card-ghost").is_some());
    app.update(vcx, |app, cx| {
        app.account.passcode.enabled = true;
        app.lock_by_passcode(cx);
    });
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.account.passcode.is_locked()));
    assert!(idle(&app, vcx));
    assert!(vcx.debug_bounds("send-card-ghost").is_none());
    release(vcx, to);
}

/// The paths of the newest album TDLib was asked to send.
fn sent_album(rig: &mut Live) -> Vec<String> {
    let ask = rig.sent("sendMessageAlbum").pop().expect("an album");
    ask["input_message_contents"]
        .as_array()
        .expect("contents")
        .iter()
        .map(|content| {
            let file = [&content["photo"]["photo"], &content["video"]["video"]]
                .into_iter()
                .find_map(|input| input["path"].as_str())
                .unwrap_or_else(|| panic!("no file in {content}"));
            file.rsplit('/').next().unwrap_or(file).to_string()
        })
        .collect()
}

#[gpui_kit::test]
fn telegram_is_sent_the_album_in_the_dragged_order(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(CHANNEL);
    rig.app.update(&mut rig.vcx, |app, cx| {
        tray(app, &[P1, P2, P3]);
        app.check_tray_videos(cx);
        cx.notify();
    });
    frames(&mut rig.vcx);
    drag(&mut rig.vcx, 0, 2);
    drag(&mut rig.vcx, 1, 0);
    assert_eq!(
        names(&rig.app, &mut rig.vcx),
        ["p3.jpg", "p2.jpg", "p1.jpg"]
    );
    let send = rig
        .vcx
        .debug_bounds("send-box-send")
        .expect("Send")
        .center();
    rig.vcx.simulate_click(send, Modifiers::none());
    frames(&mut rig.vcx);
    assert_eq!(sent_album(&mut rig), ["p3.jpg", "p2.jpg", "p1.jpg"]);
}

#[gpui_kit::test]
fn dragging_works_in_every_appearance(cx: &mut TestAppContext) {
    let (app, mut vcx) = open_box(cx, &[P1, P2]);
    let vcx = &mut vcx;
    for bits in 0..32u8 {
        let (dark, floating, glass) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
        let (compact, wide) = (bits & 8 != 0, bits & 16 != 0);
        vcx.simulate_resize(size(px(if wide { 1700. } else { 800. }), px(900.)));
        app.update_in(vcx, |app, _, cx| {
            tray(app, &[P1, P2]);
            app.appearance.theme = if dark {
                ThemeChoice::Dark
            } else {
                ThemeChoice::Light
            };
            app.appearance.auto_night = AutoNight::Off;
            app.appearance.layout = if floating {
                LayoutStyle::Floating
            } else {
                LayoutStyle::Classic
            };
            app.appearance.material = if glass {
                Material::Glass
            } else {
                Material::Solid
            };
            app.appearance.density = if compact {
                Density::Compact
            } else {
                Density::Standard
            };
            app.preferences.appearance_applied = None;
            app.apply_appearance(cx);
            cx.notify();
        });
        frames(vcx);
        drag(vcx, 0, 1);
        assert_eq!(names(&app, vcx), ["p2.jpg", "p1.jpg"], "look {bits:05b}");
        assert!(idle(&app, vcx), "look {bits:05b}");
    }
}
