//! The system is read again when a window becomes active (issue #1748).

use super::{SystemGlass, answered, next_read, start_with};
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, px, size};
use quill::glass::{GlassCoverage, GlassLook, Material, SolidReason};
use quill::glass_tuning::GlassTuning;
use std::sync::{Arc, Mutex};

const OFF: SystemGlass = SystemGlass {
    reduce_transparency: false,
    increase_contrast: false,
};
const REDUCE: SystemGlass = SystemGlass {
    reduce_transparency: true,
    increase_contrast: false,
};
const PAUSED: GlassLook = GlassLook::Solid(SolidReason::ReduceTransparency);

struct Nothing;

impl gpui_kit::Render for Nothing {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        gpui_kit::Empty
    }
}

/// The probe over a system the test sets, with glass chosen and one window.
fn probe(
    cx: &mut TestAppContext,
    overridden: SystemGlass,
) -> (Arc<Mutex<SystemGlass>>, VisualTestContext) {
    quill::power_saving::isolate_for_tests();
    cx.update(gpui_kit::init);
    let system = Arc::new(Mutex::new(OFF));
    let read = system.clone();
    cx.update(|cx| {
        start_with(
            overridden,
            Arc::new(move || *read.lock().expect("the fake system")),
            cx,
        );
        crate::ui::glass::set_choice(
            Material::Glass,
            GlassCoverage::default(),
            GlassTuning::default(),
            false,
            cx,
        );
    });
    let handle = cx.open_window(size(px(200.), px(200.)), |window, cx| {
        Root::new(cx.new(|_| Nothing), window, cx)
    });
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    come_back(&mut vcx);
    (system, vcx)
}

/// Leave for another app and come back.
fn come_back(vcx: &mut VisualTestContext) {
    vcx.deactivate_window();
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
}

fn look(vcx: &mut VisualTestContext) -> GlassLook {
    vcx.update(|_, cx| crate::ui::glass::look(cx))
}

#[gpui_kit::test]
fn coming_back_follows_the_changed_setting_both_ways(cx: &mut TestAppContext) {
    let (system, mut vcx) = probe(cx, OFF);
    assert!(look(&mut vcx).is_glass());

    *system.lock().expect("the fake system") = REDUCE;
    vcx.run_until_parked();
    assert!(look(&mut vcx).is_glass(), "no polling");
    come_back(&mut vcx);
    assert_eq!(look(&mut vcx), PAUSED);

    *system.lock().expect("the fake system") = OFF;
    come_back(&mut vcx);
    assert!(look(&mut vcx).is_glass());
}

#[gpui_kit::test]
fn an_older_answer_arriving_late_is_dropped(cx: &mut TestAppContext) {
    let (_system, mut vcx) = probe(cx, OFF);
    vcx.update(|_, cx| {
        let (older, _) = next_read(cx).expect("the probe");
        let (newer, _) = next_read(cx).expect("the probe");
        answered(newer, REDUCE, cx);
        answered(older, OFF, cx);
    });
    assert_eq!(look(&mut vcx), PAUSED);
}

#[gpui_kit::test]
fn an_override_wins_over_the_system(cx: &mut TestAppContext) {
    let (system, mut vcx) = probe(cx, REDUCE);
    assert_eq!(look(&mut vcx), PAUSED);
    *system.lock().expect("the fake system") = OFF;
    come_back(&mut vcx);
    assert_eq!(look(&mut vcx), PAUSED);
}
