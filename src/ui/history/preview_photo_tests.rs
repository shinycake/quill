//! A link preview's large picture is decoded for the pixels it is drawn on,
//! and gives way to its full size as that lands, on the reaction chips demo.

use super::reaction_chip_tests::{bounds, frames, only, open, settle};
use crate::ui::app::QuillApp;
use crate::ui::appearance::test_window::{Named, follow};
use crate::ui::demo::demo_file_json;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::state::{RedrawNeed, redraw_need};
use quill::telegram::client::copy_and_parse;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const ID: i64 = 9_603;
const PHOTO: &str = "link-preview-photo-9603";
const SMALL: i32 = 8_801;
const LARGE: i32 = 8_802;

/// The two sizes of a picture on disk, where the demo may show them from.
struct Sizes(PathBuf);

impl Sizes {
    fn new(test: &str, small: (u32, u32), large: (u32, u32)) -> Self {
        let root = quill::voice::capture_root();
        let folder = Self(root.join(format!("preview-{test}-{}", std::process::id())));
        std::fs::create_dir_all(&folder.0).expect("a folder for the pictures");
        for (file, (width, height)) in [(SMALL, small), (LARGE, large)] {
            image::RgbImage::from_pixel(width, height, image::Rgb([40, 90, 160]))
                .save(folder.path(file))
                .expect("write the picture");
        }
        folder
    }

    fn path(&self, file: i32) -> PathBuf {
        self.0.join(format!("{file}.png"))
    }

    /// `file` as TDLib tells of it, downloaded or not.
    fn json(&self, file: i32, downloaded: bool) -> String {
        let path = self.path(file);
        let path = path.to_str().filter(|_| downloaded).unwrap_or_default();
        demo_file_json(file, path, downloaded)
    }
}

impl Drop for Sizes {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Apply an update to the demo's session; how urgently it redraws.
fn apply(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    seq: &AtomicU64,
    json: &str,
) -> RedrawNeed {
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::default());
    let envelope = copy_and_parse(json, seq, &sink).expect("an update");
    app.act(vcx, |app, _| {
        let session = app.clients.main_demo_mut().expect("the demo");
        let need = redraw_need(session, &envelope.envelope);
        session.apply(envelope);
        need
    })
}

fn message(
    sizes: &Sizes,
    text: &str,
    small: (u32, u32),
    large: (u32, u32),
    downloaded: bool,
) -> String {
    let size = |kind: &str, file: i32, (width, height): (u32, u32), downloaded: bool| {
        format!(
            r#"{{"@type":"photoSize","type":"{kind}","width":{width},"height":{height},"progressive_sizes":[],"photo":{}}}"#,
            sizes.json(file, downloaded)
        )
    };
    format!(
        r#"{{"@type":"updateNewMessage","message":{{"id":{ID},"chat_id":11,"is_outgoing":false,"date":1700000000,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"{text}","entities":[]}},"link_preview":{{"@type":"linkPreview","url":"https://example.org/a.jpg","display_url":"example.org/a.jpg","site_name":"","title":"","description":{{"@type":"formattedText","text":"","entities":[]}},"author":"","type":{{"@type":"linkPreviewTypePhoto","photo":{{"@type":"photo","has_stickers":false,"minithumbnail":null,"sizes":[{},{}]}}}},"has_large_media":true,"show_large_media":true,"show_media_above_description":false,"skip_confirmation":false,"show_above_text":false,"instant_view_version":0}}}}}}}}"#,
        size("m", SMALL, small, true),
        size("y", LARGE, large, downloaded),
    )
}

/// The preview's picture as it is drawn and as it was decoded (the part of
/// it the frame shows), in device pixels; `None` when its place is empty.
fn picture(vcx: &mut VisualTestContext) -> Option<((f32, f32), (f32, f32))> {
    let area = bounds(vcx, PHOTO).expect(PHOTO);
    vcx.update(|window, _| {
        let area = area.scale(window.scale_factor());
        let scene = window.rendered_scene();
        let sprite = scene
            .polychrome_sprites
            .iter()
            .find(|sprite| area.contains(&sprite.bounds.center()))?;
        let (drawn, tile) = (sprite.bounds.size, sprite.tile.bounds.size);
        Some((
            (drawn.width.as_f32(), drawn.height.as_f32()),
            (i32::from(tile.width) as f32, i32::from(tile.height) as f32),
        ))
    })
}

#[gpui_kit::test]
fn the_full_size_takes_the_small_ones_place_as_it_lands(cx: &mut TestAppContext) {
    let (small, large) = ((320, 168), (1280, 672));
    let sizes = Sizes::new("swap", small, large);
    let (app, mut vcx) = open(cx);
    let vcx = &mut vcx;
    vcx.update(|window, _| window.activate_window());
    vcx.simulate_scale_factor_change(2.);
    only(&app, vcx, &[]);
    let seq = AtomicU64::new(10_000);
    apply(
        &app,
        vcx,
        &seq,
        &message(&sizes, "look", small, large, false),
    );
    app.act(vcx, |_, cx| cx.notify());
    settle(&app, vcx);
    let (drawn, decoded) = picture(vcx).expect("the small size");
    assert_eq!(decoded.0, 320.);
    assert!(drawn.0 > 700., "stretched over the card: {drawn:?}");

    let landed = format!(
        r#"{{"@type":"updateFile","file":{}}}"#,
        sizes.json(LARGE, true)
    );
    let need = apply(&app, vcx, &seq, &landed);
    assert_eq!(need, RedrawNeed::Now);
    app.act(vcx, |app, cx| app.redraw_polled(need, false, cx));
    // Drawn before the full size is decoded: the small one still shows.
    vcx.update(|window, cx| window.render_frame(cx));
    let (_, decoded) = picture(vcx).expect("a picture while the full size decodes");
    assert_eq!(decoded.0, 320.);
    // Decoded: the cached conversation draws it without another nudge.
    frames(vcx);
    let (drawn, decoded) = picture(vcx).expect("the full size");
    assert!(
        decoded.0 >= drawn.0.floor() && decoded.1 >= drawn.1.floor(),
        "{decoded:?} for {drawn:?}"
    );
}

/// Wide and tall pictures, in a card as narrow as the picture and in
/// one a long message widens, in every look.
#[gpui_kit::test]
fn a_large_picture_is_decoded_for_the_pixels_it_is_drawn_on(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-style-prefs-preview");
    let (app, mut vcx) = open(cx);
    let vcx = &mut vcx;
    let file = Named::new("sharp-previews");
    let seq = AtomicU64::new(10_000);
    let long = "a message long enough to widen its bubble all the way ".repeat(4);
    for (small, large) in [((320, 168), (2560, 1344)), ((180, 320), (1440, 2560))] {
        let sizes = Sizes::new(&format!("sharp-{}x{}", large.0, large.1), small, large);
        for text in ["look", &long] {
            only(&app, vcx, &[]);
            apply(&app, vcx, &seq, &message(&sizes, text, small, large, true));
            for look in [
                "base: classic;",
                "base: floating;",
                "base: classic; bubble.side_padding: 4;",
            ] {
                file.write(look);
                follow(&app, vcx, &file);
                for scale in [1., 1.25, 1.5, 2.] {
                    vcx.simulate_scale_factor_change(scale);
                    frames(vcx);
                    frames(vcx);
                    let (drawn, decoded) = picture(vcx).expect("the picture");
                    assert!(
                        decoded.0 >= drawn.0.floor() && decoded.1 >= drawn.1.floor(),
                        "{large:?} {look} at {scale}, text {}: {decoded:?} for {drawn:?}",
                        text.len()
                    );
                    // Nor much larger than that.
                    assert!(
                        decoded.0 <= drawn.0 * 2.5,
                        "{large:?} {look} at {scale}: {decoded:?} for {drawn:?}"
                    );
                }
            }
        }
    }
}
