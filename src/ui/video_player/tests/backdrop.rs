//! What the viewer paints behind a video: see-through in the window, as
//! tdesktop's `mediaviewBg`, and opaque black in full screen.

use super::Script;
use super::viewer::{open_scripted, settle};
use crate::ui::app::QuillApp;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, Hsla, TestAppContext, VisualTestContext, black, rgba};
use std::cell::RefCell;
use std::rc::Rc;

/// The fills of the quads covering the whole window, bottom to top.
pub(super) fn window_fills(vcx: &mut VisualTestContext) -> Vec<Hsla> {
    vcx.update(|window, cx| {
        window.render_frame(cx);
        let size = window.viewport_size();
        let scale = window.scale_factor();
        let mut quads = window.painted_quads();
        quads.sort_by_key(|quad| quad.order);
        quads
            .iter()
            .filter(|quad| {
                quad.bounds.size.width.0 >= f32::from(size.width) * scale
                    && quad.bounds.size.height.0 >= f32::from(size.height) * scale
            })
            .filter_map(|quad| quad.background.as_solid())
            .collect()
    })
}

fn fill_behind_the_viewer(vcx: &mut VisualTestContext) -> Option<Hsla> {
    window_fills(vcx).pop()
}

fn set_fullscreen(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update_in(vcx, |app, window, cx| {
        app.viewer_toggle_fullscreen(window, cx)
    });
    settle(vcx);
}

#[gpui_kit::test]
fn a_video_shows_the_window_through_except_in_full_screen(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        ready: true,
        ..Script::default()
    }));
    let (app, mut vcx) = open_scripted(cx, &script);
    let vcx = &mut vcx;
    // The fade runs by the wall clock: take it at its end.
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    app.update_in(vcx, |app, _, cx| {
        app.close_settings();
        cx.notify();
    });
    settle(vcx);
    assert_eq!(
        fill_behind_the_viewer(vcx),
        Some(rgba(0x222222eb).into()),
        "in the window"
    );
    set_fullscreen(&app, vcx);
    assert_eq!(fill_behind_the_viewer(vcx), Some(black()), "full screen");
    set_fullscreen(&app, vcx);
    assert_eq!(
        fill_behind_the_viewer(vcx),
        Some(rgba(0x222222eb).into()),
        "back in the window"
    );
}
