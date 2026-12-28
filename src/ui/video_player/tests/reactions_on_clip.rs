//! Reactions on a clip (`message.media.reactions: on_picture`): the animation
//! layer draws a playing clip over the row, so it draws the reactions again
//! above it, and the row keeps its own for clicks, focus and hover.

use super::inline::{TILE, new_app, ready_script, settle};
use super::queue_backend;
use crate::ui::app::QuillApp;
use crate::ui::appearance::test_window::{Named, follow};
use crate::ui::frame_clock::take_slice_renders;
use gpui_kit::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, px};
use std::collections::BTreeMap;

const REACTIONS: &str = r#"{"@type":"updateMessageInteractionInfo","chat_id":11,"message_id":204,"interaction_info":{"@type":"messageInteractionInfo","view_count":0,"forward_count":0,"reactions":{"@type":"messageReactions","reactions":[{"@type":"messageReaction","type":{"@type":"reactionTypeEmoji","emoji":"👍"},"total_count":3,"is_chosen":false,"recent_sender_ids":[]},{"@type":"messageReaction","type":{"@type":"reactionTypeEmoji","emoji":"🔥"},"total_count":12,"is_chosen":true,"recent_sender_ids":[]}],"are_tags":false,"can_get_added_reactions":false}}}"#;

fn react(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update(vcx, |app, cx| {
        let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
        let session = app.demo_session.as_mut().expect("a session");
        let seq = std::sync::atomic::AtomicU64::new(session.last_seq);
        let update = quill::telegram::client::copy_and_parse(REACTIONS, &seq, &sink);
        session.apply(update.expect("the update is read"));
        app.notify_conversation(cx);
    });
    settle(vcx);
}

fn named(vcx: &mut VisualTestContext, name: &'static str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(name)
}

/// Where the fill of a reaction at `chip` stands among all that is painted
/// (the topmost one), and the topmost picture under it.
fn heights(vcx: &mut VisualTestContext, chip: Bounds<Pixels>) -> (u32, u32) {
    vcx.update(|window, _| {
        let scale = window.scale_factor();
        let at = chip.scale(scale);
        let scene = window.rendered_scene();
        let same = |a: Bounds<gpui_kit::ScaledPixels>| {
            (a.origin.x - at.origin.x).as_f32().abs() < 1.5
                && (a.size.width - at.size.width).as_f32().abs() < 1.5
                && (a.origin.y - at.origin.y).as_f32().abs() < 1.5
        };
        let fills = scene.quads.iter().filter(|quad| same(quad.bounds));
        let wide = |a: Bounds<gpui_kit::ScaledPixels>| {
            a.contains(&at.center()) && a.size.width > at.size.width * 1.5
        };
        let pictures = scene
            .polychrome_sprites
            .iter()
            .filter(|sprite| wide(sprite.bounds))
            .map(|sprite| sprite.order);
        let videos = scene
            .surfaces
            .iter()
            .filter(|surface| wide(surface.bounds))
            .map(|surface| surface.order);
        (
            fills.map(|quad| quad.order).max().unwrap_or(0),
            pictures.chain(videos).max().unwrap_or(0),
        )
    })
}

/// What is written and drawn inside `chip`, each with how often it is there.
fn marks(vcx: &mut VisualTestContext, chip: Bounds<Pixels>) -> BTreeMap<[i32; 4], usize> {
    vcx.update(|window, _| {
        let at = chip.scale(window.scale_factor());
        let scene = window.rendered_scene();
        let letters = scene.monochrome_sprites.iter().map(|sprite| sprite.bounds);
        let pictures = scene.polychrome_sprites.iter().map(|sprite| sprite.bounds);
        let mut all = BTreeMap::new();
        for mark in letters.chain(pictures) {
            if at.contains(&mark.center()) && mark.size.width <= at.size.height {
                let place = [
                    mark.origin.x,
                    mark.origin.y,
                    mark.size.width,
                    mark.size.height,
                ];
                *all.entry(place.map(|side| side.as_f32().round() as i32))
                    .or_default() += 1;
            }
        }
        all
    })
}

#[gpui_kit::test]
fn reactions_stay_above_a_playing_clip(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-style-prefs-chips-on-clip");
    for _ in 0..12 {
        queue_backend(&ready_script());
    }
    let file = Named::new("chips-on-clip");
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    react(&app, vcx);
    vcx.update(|window, _| window.activate_window());
    for base in ["classic", "floating"] {
        file.write(&format!(
            "base: {base}; message.media.reactions: on_picture;"
        ));
        follow(&app, vcx, &file);
        settle(vcx);
        let player = app.read_with(vcx, |app, _| app.players.inline_videos.player(TILE));
        assert!(
            player.is_some_and(|player| player.state().animates()),
            "it plays, {base}"
        );
        for (chip, copy) in [
            ("reaction-chip-204-0", "reaction-chip-204-0-copy"),
            ("reaction-chip-204-1", "reaction-chip-204-1-copy"),
        ] {
            let chip = named(vcx, chip).expect("a reaction");
            assert_eq!(named(vcx, copy), Some(chip), "its copy, {base}");
            // The row's own and the copy: all of it twice, in the same place.
            let marks = marks(vcx, chip);
            assert!(!marks.is_empty(), "something is in it, {base}");
            assert!(marks.values().all(|times| *times == 2), "{base}: {marks:?}");
            let (fill, clip) = heights(vcx, chip);
            assert!(clip > 0, "a clip is under it, {base}");
            assert!(fill > clip, "{base}: {fill} over {clip}");
        }
        // The layer still draws alone: nothing it builds takes the pointer.
        let interactive = vcx.update(|window, _| window.interactive_live_views());
        assert_eq!(interactive, 0, "{base}");
        let (_, layer) = app
            .read_with(vcx, |app, _| app.slices.conversation_ids())
            .expect("the conversation");
        let _ = take_slice_renders();
        vcx.update(|_, cx| cx.notify(layer));
        vcx.run_until_parked();
        let drawn = take_slice_renders();
        assert!(drawn.contains_key("animation layer"), "{drawn:?}");
        assert!(!drawn.contains_key("conversation"), "{base}: {drawn:?}");
        let chip = named(vcx, "reaction-chip-204-0").expect("a reaction");
        let (fill, clip) = heights(vcx, chip);
        assert!(fill > clip, "after a tick, {base}: {fill} over {clip}");
    }
}

/// The row's own reaction is under the clip, and takes the click.
#[gpui_kit::test]
fn a_reaction_on_a_playing_clip_is_clicked(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-style-prefs-click-on-clip");
    for _ in 0..12 {
        queue_backend(&ready_script());
    }
    let file = Named::new("click-on-clip");
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    react(&app, vcx);
    vcx.update(|window, _| window.activate_window());
    file.write("base: classic; message.media.reactions: on_picture;");
    follow(&app, vcx, &file);
    settle(vcx);
    let chosen = |vcx: &VisualTestContext| {
        app.read_with(vcx, |app, _| {
            let session = app.session().expect("a session");
            let history = session.histories.get(&TILE.0).expect("the chat");
            let message = history.messages.get(&TILE.1).expect("the clip");
            let chips = message.reaction_chips();
            chips.iter().filter(|chip| chip.is_chosen).count()
        })
    };
    assert_eq!(chosen(vcx), 1);
    let chip = named(vcx, "reaction-chip-204-0").expect("a reaction");
    assert!(chip.size.width > px(20.));
    vcx.simulate_click(chip.center(), Modifiers::default());
    settle(vcx);
    assert_ne!(chosen(vcx), 1, "it reacted");
    app.read_with(vcx, |app, _| assert!(!app.viewer.state.is_open()));
}
