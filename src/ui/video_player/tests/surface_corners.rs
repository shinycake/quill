//! A clip drawn as a GPU surface is rounded by the surface's own corner
//! radii: nothing is painted over its corners, so the wallpaper shows there
//! (#1818).

use super::inline::{ROUND, TILE, ready_script, settle};
use super::queue_backend;
use crate::ui::app::QuillApp;
use crate::ui::appearance::test_window::{Named, follow, open_demo};
use crate::ui::test_act::ActAsMain as _;
use crate::ui::video_player::{Purpose, VideoPlayer, video_frame};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    Bounds, Context, Corners, Entity, IntoElement, ObjectFit, ParentElement, Pixels, Render,
    ScaledPixels, Styled, TestAppContext, VisualTestContext, Window, div, px,
};

/// One surface as painted, in points, and how many square pictures were painted
/// with it on one of its corners (as the old corner masks were).
#[derive(Debug, PartialEq)]
struct Painted {
    element: Bounds<Pixels>,
    radii: [f32; 4],
    over_corners: usize,
}

fn corners(bounds: &Bounds<ScaledPixels>) -> [(f32, f32); 4] {
    let (x, y) = (bounds.origin.x.0, bounds.origin.y.0);
    let (w, h) = (bounds.size.width.0, bounds.size.height.0);
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
}

/// Every surface of the last frame with corners of its own.
fn painted(vcx: &mut VisualTestContext) -> Vec<Painted> {
    vcx.update(|window, cx| {
        window.render_frame(cx);
        let scale = window.scale_factor();
        let scene = window.rendered_scene();
        let points = |v: ScaledPixels| v.0 / scale;
        scene
            .surfaces
            .iter()
            .filter(|surface| !surface.corner_mask.is_none())
            .map(|surface| {
                let shape = surface.corner_mask;
                let over_corners = scene
                    .polychrome_sprites
                    .iter()
                    .filter(|sprite| sprite.order >= surface.order)
                    // The still under the clip is a rounded picture itself.
                    .filter(|sprite| sprite.corner_radii == Corners::default())
                    .filter(|sprite| {
                        let own = corners(&shape.bounds);
                        corners(&sprite.bounds)
                            .iter()
                            .zip(own)
                            .any(|(a, b)| (a.0 - b.0).abs() < 1. && (a.1 - b.1).abs() < 1.)
                    })
                    .count();
                Painted {
                    element: shape.bounds.map(|v| px(points(v))),
                    radii: [
                        points(shape.radii.top_left),
                        points(shape.radii.top_right),
                        points(shape.radii.bottom_right),
                        points(shape.radii.bottom_left),
                    ],
                    over_corners,
                }
            })
            .collect()
    })
}

/// The chat of `inline.rs`, both clips playing as surfaces.
fn playing(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    for _ in 0..2 {
        let script = ready_script();
        script.borrow_mut().surfaces = true;
        queue_backend(&script);
    }
    let (app, mut vcx) = open_demo(cx, "ready-video-inline", 900.);
    vcx.update(|window, _| window.activate_window());
    settle(&mut vcx);
    app.peek(&vcx, |app, _| {
        for key in [TILE, ROUND] {
            assert!(app.players.inline_videos.player(key).is_some(), "{key:?}");
        }
    });
    (app, vcx)
}

/// The painted surfaces: the round video's, and the bubble's video tile.
fn split(vcx: &mut VisualTestContext) -> (Vec<Painted>, Vec<Painted>) {
    painted(vcx)
        .into_iter()
        .partition(|surface| surface.element.size.width == px(240.) && surface.radii == [120.; 4])
}

#[gpui_kit::test]
fn inline_clips_are_rounded_by_their_own_corners(cx: &mut TestAppContext) {
    let (_app, mut vcx) = playing(cx);
    let (round, tile) = split(&mut vcx);
    assert!(!round.is_empty(), "the round video is a circle");
    assert!(!tile.is_empty(), "the video tile is rounded");
    for surface in round.iter().chain(&tile) {
        assert_eq!(surface.over_corners, 0, "{surface:?}");
    }
}

/// `bubble.corner` of a style file reaches the picture: the bubble's radius
/// inside its 1 px line at the bubble's edge, the small radius at its caption.
#[gpui_kit::test]
fn a_style_files_bubble_corner_rounds_the_clip(cx: &mut TestAppContext) {
    let (app, mut vcx) = playing(cx);
    let file = Named::new("surface-corners");
    for corner in [16., 24.] {
        file.write(&format!("bubble.corner: {corner};"));
        follow(&app, &mut vcx, &file);
        settle(&mut vcx);
        let (round, tile) = split(&mut vcx);
        assert!(round.iter().all(|surface| surface.radii == [120.; 4]));
        assert!(!tile.is_empty());
        let inside = quill::style::BubbleSizes::picture_corner(corner);
        for surface in &tile {
            assert!(
                surface.radii.contains(&inside),
                "bubble.corner {corner}: {surface:?}"
            );
            assert!(
                surface.radii.iter().all(|radius| *radius <= inside),
                "bubble.corner {corner}: {surface:?}"
            );
        }
    }
}

struct Plain(VideoPlayer);

impl Render for Plain {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // As the viewer (fitted) and Picture-in-Picture (filled) draw it.
        let frame = |fit| {
            div()
                .w(px(160.))
                .h(px(90.))
                .child(video_frame(&self.0).object_fit(fit))
        };
        div()
            .child(frame(ObjectFit::Contain))
            .child(frame(ObjectFit::Fill))
    }
}

/// The viewer and Picture-in-Picture ask for no corners and get none.
#[gpui_kit::test]
fn a_frame_without_radii_stays_square(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let script = ready_script();
    script.borrow_mut().surfaces = true;
    queue_backend(&script);
    let player = cx.update(|cx| {
        VideoPlayer::open("clip.mp4".as_ref(), Purpose::Viewer, None, cx).expect("a player")
    });
    let (_, vcx) = cx.add_window_view(move |_, _| Plain(player));
    settle(vcx);
    vcx.update(|window, cx| {
        window.render_frame(cx);
        let surfaces = &window.rendered_scene().surfaces;
        assert_eq!(surfaces.len(), 2);
        for surface in surfaces {
            assert!(surface.corner_mask.is_none());
            assert_eq!(surface.corner_mask.radii, Corners::default());
        }
    });
}
