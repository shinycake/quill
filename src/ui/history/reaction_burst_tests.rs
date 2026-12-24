//! A burst draws past its bubble, cut only at the message list. On the
//! reaction chips demo.

use super::reaction_chip_tests::{add_thumb, open, play_for, settle};
use crate::ui::app::QuillApp;
use gpui_kit::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext, point, px};
use quill::ids::{ChatId, ChatMessage, MessageId};
use std::time::Duration;

const CHAT: ChatId = ChatId(11);
const COUNTS: MessageId = MessageId(9_603);
/// `AROUND_SIDE`: the effect's box.
const AROUND: f32 = 64.;

/// Each sprite `side` wide in the last frame: its bounds and the mask it
/// was painted under, in points.
fn sprites(vcx: &mut VisualTestContext, side: f32) -> Vec<(Bounds<Pixels>, Bounds<Pixels>)> {
    vcx.update(|window, _| {
        let scale = window.scale_factor();
        let points = |b: Bounds<gpui_kit::ScaledPixels>| {
            Bounds::new(
                point(px(b.origin.x.0 / scale), px(b.origin.y.0 / scale)),
                gpui_kit::size(px(b.size.width.0 / scale), px(b.size.height.0 / scale)),
            )
        };
        window
            .rendered_scene()
            .polychrome_sprites
            .iter()
            .filter(|sprite| (sprite.bounds.size.width.0 - side * scale).abs() < 0.5)
            .map(|sprite| (points(sprite.bounds), points(sprite.content_mask.bounds)))
            .collect()
    })
}

fn list(app: &Entity<QuillApp>, vcx: &VisualTestContext) -> Bounds<Pixels> {
    app.read_with(vcx, |app, _| {
        app.history.viewport.get().expect("painted").full
    })
}

#[gpui_kit::test]
fn a_burst_passes_its_bubble_and_stops_at_the_list(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    vcx.update(|window, _| window.activate_window());
    settle(&app, &mut vcx);
    add_thumb(&app, &mut vcx);
    settle(&app, &mut vcx);
    play_for(&app, &mut vcx, Duration::from_millis(200));
    let bubble = crate::ui::vanish::painted(ChatMessage::new(CHAT, COUNTS))
        .and_then(|(_, bubble)| bubble)
        .expect("the bubble");
    let list = list(&app, &vcx);
    let drawn = sprites(&mut vcx, AROUND);
    let (effect, mask) = *drawn.first().expect("the effect is painted");
    // The chip is at the bubble's lower left: what flies down and left
    // leaves the bubble.
    let shows = effect.intersect(&mask);
    assert!(
        shows.left() < bubble.left() || shows.bottom() > bubble.bottom(),
        "cut at the bubble: {shows:?} in {bubble:?}"
    );
    assert_eq!(shows, effect.intersect(&list), "whole, up to the list");
    assert_eq!(mask, list, "and cut there");
}
