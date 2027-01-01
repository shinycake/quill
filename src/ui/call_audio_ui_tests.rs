//! Settings > Calls' microphone test while the device opens off the UI
//! thread (needs the `demo-capture` feature for gpui-kit's test support).
use crate::ui::test_act::ActAsMain as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::component::Root;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::calls::level_tap::LevelSource;

use super::MicTestRun;
use crate::ui::app::QuillApp;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;

/// A microphone that counts how many times it is open.
struct Microphone(Arc<AtomicUsize>, bool);

impl LevelSource for Microphone {
    fn take_level(&self) -> Option<f32> {
        Some(0.5)
    }

    fn error(&self) -> Option<String> {
        self.1.then(|| "device lost".to_string())
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn settings_with_a_microphone(
    cx: &mut TestAppContext,
) -> (Entity<QuillApp>, VisualTestContext, Arc<AtomicUsize>) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(800.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("demo app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    let open = Arc::new(AtomicUsize::new(0));
    let counted = open.clone();
    app.act(&mut vcx, |app, _| {
        app.call_boxes.open_mic_test = Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Microphone(counted.clone(), false)) as Box<dyn LevelSource + Send>)
        });
    });
    (app, vcx, open)
}

fn testing(app: &Entity<QuillApp>, vcx: &VisualTestContext) -> bool {
    app.peek(vcx, |app, _| {
        matches!(
            app.call_boxes.mic_test,
            MicTestRun::Opening(_) | MicTestRun::On(_)
        )
    })
}

#[gpui_kit::test]
fn the_test_shows_as_running_from_the_click(cx: &mut TestAppContext) {
    let (app, mut vcx, open) = settings_with_a_microphone(cx);
    app.act(&mut vcx, |app, cx| app.toggle_mic_test(cx));
    assert!(testing(&app, &vcx), "the button reads Stop test at once");
    vcx.run_until_parked();
    assert!(testing(&app, &vcx));
    assert_eq!(open.load(Ordering::SeqCst), 1, "the microphone is on");
}

#[gpui_kit::test]
fn stopping_the_test_while_the_microphone_opens_leaves_it_off(cx: &mut TestAppContext) {
    let (app, mut vcx, open) = settings_with_a_microphone(cx);
    app.act(&mut vcx, |app, cx| app.toggle_mic_test(cx));
    app.act(&mut vcx, |app, cx| app.toggle_mic_test(cx));
    assert!(
        !testing(&app, &vcx),
        "the button reads Test microphone again"
    );
    vcx.run_until_parked();
    assert!(
        !testing(&app, &vcx),
        "the late device did not start the test"
    );
    assert_eq!(open.load(Ordering::SeqCst), 0, "the microphone was closed");
}

#[gpui_kit::test]
fn closing_settings_while_the_microphone_opens_leaves_it_off(cx: &mut TestAppContext) {
    let (app, mut vcx, open) = settings_with_a_microphone(cx);
    app.act(&mut vcx, |app, cx| {
        app.open_settings(Some(quill::settings_catalog::Page::Calls), cx);
        app.toggle_mic_test(cx);
        app.close_settings();
    });
    vcx.run_until_parked();
    assert!(!testing(&app, &vcx));
    assert_eq!(open.load(Ordering::SeqCst), 0, "the microphone was closed");
}

#[gpui_kit::test]
fn a_device_that_fails_ends_the_test_in_failed(cx: &mut TestAppContext) {
    let (app, mut vcx, open) = settings_with_a_microphone(cx);
    app.act(&mut vcx, |app, _| {
        let counted = open.clone();
        app.call_boxes.open_mic_test = Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Microphone(counted.clone(), true)) as Box<dyn LevelSource + Send>)
        });
    });
    app.act(&mut vcx, |app, cx| app.toggle_mic_test(cx));
    vcx.run_until_parked();
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    vcx.run_until_parked();
    let reason = app.peek(&vcx, |app, _| match &app.call_boxes.mic_test {
        MicTestRun::Failed(reason) => Some(reason.clone()),
        _ => None,
    });
    assert_eq!(reason.as_deref(), Some("device lost"));
    assert_eq!(open.load(Ordering::SeqCst), 0, "the device was closed");
    assert!(!testing(&app, &vcx), "a failed test is over");
    // The button reads "Test microphone" again: one click starts over.
    app.act(&mut vcx, |app, cx| app.toggle_mic_test(cx));
    assert!(
        app.peek(&vcx, |app, _| matches!(
            app.call_boxes.mic_test,
            MicTestRun::Opening(_)
        )),
        "a click after the failure starts a new test"
    );
}
