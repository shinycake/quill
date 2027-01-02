//! Each answer a system can give about the microphone, injected.
use super::{MicNotice, QuillApp};
use crate::ui::capture_access::{Access, System};
use crate::ui::task_rig_tests::{CHAT, OTHER, demo_app, frames};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use quill::lang::{keys, tr};
use quill::voice::{MicFault, VoiceCapture};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

type Prompt = Arc<Mutex<Option<futures_channel::oneshot::Sender<bool>>>>;

/// A window on `system`, whose microphone answers `access`. The counter is
/// how often it was opened; the prompt is answered by the test.
fn rig(
    cx: &mut TestAppContext,
    system: System,
    access: Access,
) -> (
    Entity<QuillApp>,
    VisualTestContext,
    Arc<AtomicUsize>,
    Prompt,
) {
    let (app, mut vcx) = demo_app(cx);
    let opens = Arc::new(AtomicUsize::new(0));
    let prompt: Prompt = Arc::default();
    let (counted, asked) = (opens.clone(), prompt.clone());
    app.act(&mut vcx, |app, _| {
        app.recording.open_voice = Arc::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join("quill-mic-notice.ogg");
            Ok(VoiceCapture::preview(path, 1, vec![4]))
        });
        let os = &mut app.recording.device_os;
        os.system = system;
        os.access = Arc::new(move |_| access);
        os.request = Arc::new(move |_, answer| {
            *asked.lock().unwrap() = Some(answer);
        });
    });
    (app, vcx, opens, prompt)
}

fn press(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.act(vcx, |app, cx| app.start_voice_recording(cx));
    frames(vcx);
}

fn notice(app: &Entity<QuillApp>, vcx: &VisualTestContext) -> Option<MicNotice> {
    app.peek(vcx, |app, _| app.chat_ui.mic_notice)
}

fn answer(prompt: &Prompt, granted: bool, vcx: &mut VisualTestContext) {
    let sender = prompt.lock().unwrap().take().expect("the system asks");
    let _ = sender.send(granted);
    frames(vcx);
}

#[gpui_kit::test]
fn a_refused_microphone_records_nothing_and_names_the_settings(cx: &mut TestAppContext) {
    for (system, button) in [
        (System::Mac, true),
        (System::Windows, true),
        (System::Linux, false),
    ] {
        let (app, mut vcx, opens, _) = rig(cx, system, Access::Denied);
        press(&app, &mut vcx);
        assert_eq!(notice(&app, &vcx), Some(MicNotice::Refused));
        assert_eq!(opens.load(Ordering::SeqCst), 0, "{system:?}");
        assert!(app.peek(&vcx, |app, _| !app.recording_busy()));
        assert!(vcx.debug_bounds("mic-notice").is_some());
        assert_eq!(system.microphone_page().is_some(), button, "{system:?}");
    }
}

#[gpui_kit::test]
fn access_given_at_the_question_goes_on_by_itself(cx: &mut TestAppContext) {
    let (app, mut vcx, opens, prompt) = rig(cx, System::Mac, Access::Undetermined);
    press(&app, &mut vcx);
    assert_eq!(opens.load(Ordering::SeqCst), 0, "not before the answer");
    app.act(&mut vcx, |app, _| {
        app.recording.device_os.access = Arc::new(|_| Access::Granted);
    });
    answer(&prompt, true, &mut vcx);
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    assert!(app.peek(&vcx, |app, _| app.recording_active()));
}

#[gpui_kit::test]
fn no_at_the_question_is_a_refusal(cx: &mut TestAppContext) {
    let (app, mut vcx, opens, prompt) = rig(cx, System::Mac, Access::Undetermined);
    press(&app, &mut vcx);
    answer(&prompt, false, &mut vcx);
    assert_eq!(notice(&app, &vcx), Some(MicNotice::Refused));
    assert_eq!(opens.load(Ordering::SeqCst), 0);
}

#[gpui_kit::test]
fn another_chat_meanwhile_or_a_cancel_starts_nothing(cx: &mut TestAppContext) {
    let (app, mut vcx, opens, prompt) = rig(cx, System::Mac, Access::Undetermined);
    let allow = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.act(vcx, |app, _| {
            app.recording.device_os.access = Arc::new(|_| Access::Granted);
        });
    };
    press(&app, &mut vcx);
    app.act_in(&mut vcx, |app, window, cx| {
        app.select_listed_chat(OTHER, window, cx)
    });
    frames(&mut vcx);
    allow(&app, &mut vcx);
    answer(&prompt, true, &mut vcx);
    assert_eq!(opens.load(Ordering::SeqCst), 0, "another chat is open");
    app.act_in(&mut vcx, |app, window, cx| {
        app.select_listed_chat(CHAT, window, cx);
        app.recording.device_os.access = Arc::new(|_| Access::Undetermined);
    });
    press(&app, &mut vcx);
    app.act(&mut vcx, |app, cx| app.cancel_recording(cx));
    allow(&app, &mut vcx);
    answer(&prompt, true, &mut vcx);
    assert_eq!(opens.load(Ordering::SeqCst), 0, "it was cancelled");
}

#[gpui_kit::test]
fn access_given_in_the_settings_is_noticed_on_the_way_back(cx: &mut TestAppContext) {
    let (app, mut vcx, opens, _) = rig(cx, System::Mac, Access::Denied);
    press(&app, &mut vcx);
    // Back without a change: macOS may need a restart to hand it over.
    app.act(&mut vcx, |app, cx| {
        app.chat_ui.mic_notice = Some(MicNotice::RefusedAfterSettings);
        app.recheck_mic_access(cx);
    });
    assert_eq!(notice(&app, &vcx), Some(MicNotice::RefusedAfterSettings));
    assert_eq!(
        MicNotice::RefusedAfterSettings.text(System::Mac),
        tr(keys::Q_DICTATION_MIC_RESTART_MACOS)
    );
    app.act(&mut vcx, |app, cx| {
        app.recording.device_os.access = Arc::new(|_| Access::Granted);
        app.recheck_mic_access(cx);
    });
    assert_eq!(notice(&app, &vcx), None);
    assert_eq!(opens.load(Ordering::SeqCst), 0, "nothing records by itself");
}

#[gpui_kit::test]
fn a_refusal_looks_again_when_its_window_comes_to_the_front(cx: &mut TestAppContext) {
    let (app, mut vcx, _, _) = rig(cx, System::Mac, Access::Denied);
    press(&app, &mut vcx);
    frames(&mut vcx);
    vcx.deactivate_window();
    app.act(&mut vcx, |app, _| {
        app.recording.device_os.access = Arc::new(|_| Access::Granted);
    });
    frames(&mut vcx);
    assert!(notice(&app, &vcx).is_some(), "still away");
    vcx.update(|window, _| window.activate_window());
    frames(&mut vcx);
    assert_eq!(notice(&app, &vcx), None);
}

#[gpui_kit::test]
fn a_missing_and_a_busy_microphone_are_not_a_refusal(cx: &mut TestAppContext) {
    for (fault, shown) in [
        (MicFault::NoDevice, MicNotice::Missing),
        (MicFault::HeldElsewhere, MicNotice::HeldElsewhere),
        (MicFault::NoAccess("no".into()), MicNotice::Refused),
    ] {
        let (app, mut vcx, ..) = rig(cx, System::Linux, Access::Granted);
        app.act(&mut vcx, |app, _| {
            app.recording.open_voice = Arc::new(move |_| Err(fault.clone()));
        });
        press(&app, &mut vcx);
        assert_eq!(notice(&app, &vcx), Some(shown));
        // The next try says its own.
        app.act(&mut vcx, |app, _| {
            app.recording.open_voice = Arc::new(|_| {
                let path = std::env::temp_dir().join("quill-mic-notice.ogg");
                Ok(VoiceCapture::preview(path, 1, vec![4]))
            });
        });
        press(&app, &mut vcx);
        assert_eq!(notice(&app, &vcx), None);
    }
}

#[gpui_kit::test]
fn the_notice_stays_with_its_chat(cx: &mut TestAppContext) {
    let (app, mut vcx, ..) = rig(cx, System::Mac, Access::Denied);
    press(&app, &mut vcx);
    app.act_in(&mut vcx, |app, window, cx| {
        app.select_listed_chat(OTHER, window, cx)
    });
    frames(&mut vcx);
    assert_eq!(notice(&app, &vcx), None);
}
