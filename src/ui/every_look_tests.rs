//! The looks a UI test goes through: a wide window and one of a single
//! column, both layouts, with and without glass, both densities, the folders
//! on top and on the left, light and dark.
#![cfg(test)]
#![cfg(feature = "demo-capture")]

use super::app::QuillApp;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::ThemeMode;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, VisualTestContext, px, size};
use quill::density::Density;
use quill::folder_icons::FolderTabsView;
use quill::glass::{GlassCoverage, Glassiness, Material};
use quill::layout_style::LayoutStyle;

/// One look; `Debug` names it in a failure.
#[derive(Clone, Copy, Debug)]
pub(in crate::ui) struct Look {
    pub(in crate::ui) width: f32,
    pub(in crate::ui) layout: LayoutStyle,
    pub(in crate::ui) material: Material,
    pub(in crate::ui) density: Density,
    pub(in crate::ui) folders: FolderTabsView,
    pub(in crate::ui) mode: ThemeMode,
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// Runs `check` in every look. The caller isolates the appearance choices
/// (`own_appearance_prefs`).
pub(in crate::ui) fn in_every_look(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    height: f32,
    check: impl FnMut(&mut VisualTestContext, Look),
) {
    in_looks(app, vcx, height, |_| true, check);
}

/// [`in_every_look`], in the looks `keep` picks: for a test whose window is
/// slow to draw.
pub(in crate::ui) fn in_looks(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    height: f32,
    keep: impl Fn(&Look) -> bool,
    mut check: impl FnMut(&mut VisualTestContext, Look),
) {
    let mut looks = Vec::new();
    for width in [1100., 460.] {
        for layout in [LayoutStyle::Classic, LayoutStyle::Floating] {
            for material in [Material::Solid, Material::Glass] {
                for density in [Density::Standard, Density::Compact] {
                    for folders in [FolderTabsView::Top, FolderTabsView::Left] {
                        for mode in [ThemeMode::Light, ThemeMode::Dark] {
                            looks.push(Look {
                                width,
                                layout,
                                material,
                                density,
                                folders,
                                mode,
                            });
                        }
                    }
                }
            }
        }
    }
    for look in looks.into_iter().filter(keep) {
        vcx.simulate_resize(size(px(look.width), px(height)));
        vcx.update(|window, cx| {
            cx.set_reduce_motion(true);
            super::chat_theme::set_theme_mode(look.mode, Some(window), cx);
            app.act(cx, |app, cx| {
                app.set_appearance(cx, |appearance| {
                    appearance.layout = look.layout;
                    appearance.material = look.material;
                    appearance.glassiness = GlassCoverage::Notch(Glassiness::Full);
                    appearance.density = look.density;
                    appearance.folder_tabs_view = look.folders;
                });
                app.notify_sidebar(cx);
                cx.notify();
            });
        });
        frames(vcx);
        check(vcx, look);
    }
}

/// A language's own strings, on this test's thread only (`isolate_thread`
/// first).
pub(in crate::ui) fn speak(code: &str) {
    if code == "en" {
        quill::lang::install(None);
        return;
    }
    let plural = code.split('-').next().unwrap_or(code);
    let mut pack = quill::lang::Snapshot::new(code, plural, false);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("lang")
        .join(code);
    for entry in std::fs::read_dir(dir).expect("the language folder") {
        let text = std::fs::read_to_string(entry.expect("a file").path()).expect("readable");
        pack.layer_entries(&quill::lang::parse::parse_strings(&text).expect("parses"));
    }
    quill::lang::install(Some(pack));
}
