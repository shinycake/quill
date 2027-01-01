//! Camera and microphone permission before recording (tdesktop
//! `Platform::GetPermissionStatus` / `RequestPermission`): Quill asks
//! macOS itself, so the system prompt names Quill and a refusal is
//! explained before any capture starts.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::mic_notice::MicNotice;
use crate::ui::status_note::StatusNote;
use gpui_kit::*;
use quill::lang::{keys, tr, tr_with};

/// Where macOS stands on one kind of capture device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "only macOS reports device permission")
)]
pub(super) enum Access {
    Granted,
    Denied,
    /// Not asked yet: requesting shows the system prompt.
    Undetermined,
}

#[cfg(target_os = "macos")]
fn media_type(camera: bool) -> Option<&'static objc2_av_foundation::AVMediaType> {
    // SAFETY: AVFoundation's media type constants are immutable statics.
    unsafe {
        if camera {
            objc2_av_foundation::AVMediaTypeVideo
        } else {
            objc2_av_foundation::AVMediaTypeAudio
        }
    }
}

#[cfg(target_os = "macos")]
fn access(camera: bool) -> Access {
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice};
    let Some(kind) = media_type(camera) else {
        return Access::Granted;
    };
    // SAFETY: a class method taking one of AVFoundation's own media types.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) } {
        AVAuthorizationStatus::Authorized => Access::Granted,
        AVAuthorizationStatus::NotDetermined => Access::Undetermined,
        _ => Access::Denied,
    }
}

/// Windows has no prompt for desktop apps: the privacy switches in
/// Settings decide, and a refusal is read from the consent store.
#[cfg(windows)]
fn access(camera: bool) -> Access {
    if quill::media_tools::windows_privacy_denied(camera) {
        Access::Denied
    } else {
        Access::Granted
    }
}

/// Linux has no central permission: the capture error says what failed.
#[cfg(not(any(target_os = "macos", windows)))]
fn access(_camera: bool) -> Access {
    Access::Granted
}

/// The system Quill runs on, as far as microphone access differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code, reason = "each system is its own"))]
pub(super) enum System {
    Mac,
    Windows,
    /// No settings page is known to be there.
    Linux,
}

impl System {
    fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// The settings page with the microphone switch.
    pub(super) fn microphone_page(self) -> Option<&'static str> {
        match self {
            Self::Mac => {
                Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
            }
            Self::Windows => Some("ms-settings:privacy-microphone"),
            Self::Linux => None,
        }
    }
}

/// The two OS questions behind a recording's start. The app's own value
/// asks the OS; a test sets its own, to put a prompt on screen without one.
#[derive(Clone)]
pub(super) struct DeviceOs {
    pub(super) system: System,
    pub(super) access: std::sync::Arc<dyn Fn(bool) -> Access + Send + Sync>,
    pub(super) request:
        std::sync::Arc<dyn Fn(bool, futures_channel::oneshot::Sender<bool>) + Send + Sync>,
}

impl Default for DeviceOs {
    fn default() -> Self {
        Self {
            system: System::current(),
            access: std::sync::Arc::new(access),
            request: std::sync::Arc::new(request),
        }
    }
}

/// Show the system prompt; `done` gets the answer on an arbitrary thread.
#[cfg(target_os = "macos")]
fn request(camera: bool, done: futures_channel::oneshot::Sender<bool>) {
    use objc2_av_foundation::AVCaptureDevice;
    let Some(kind) = media_type(camera) else {
        let _ = done.send(true);
        return;
    };
    // The block is called once, but the type says `Fn`: the sender waits in
    // a slot it is taken from.
    let done = std::sync::Mutex::new(Some(done));
    let block = block2::RcBlock::new(move |granted: objc2::runtime::Bool| {
        if let Some(done) = done.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = done.send(granted.as_bool());
        }
    });
    // SAFETY: AVFoundation copies the block and calls it once.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(kind, &block) };
}

#[cfg(not(target_os = "macos"))]
fn request(_camera: bool, done: futures_channel::oneshot::Sender<bool>) {
    let _ = done.send(true);
}

#[cfg(windows)]
fn denied_note(camera: bool) -> String {
    let (device, pane) = if camera {
        ("camera", tr(keys::Q_MISC_CAMERA))
    } else {
        ("microphone", tr(keys::Q_MISC_MICROPHONE))
    };
    tr_with(
        keys::Q_MISC_QUILL_NEEDS_ACCESS_TO_YOUR,
        &[
            ("device", &device.to_string()),
            ("device_2", &device.to_string()),
            ("pane", &pane.to_string()),
        ],
    )
}

#[cfg(not(windows))]
fn denied_note(camera: bool) -> String {
    let device = if camera { "camera" } else { "microphone" };
    let pane = if camera {
        tr(keys::Q_MISC_CAMERA)
    } else {
        tr(keys::Q_MISC_MICROPHONE)
    };
    tr_with(
        keys::Q_MISC_QUILL_NEEDS_ACCESS_TO_YOUR_2,
        &[("device", device), ("pane", pane)],
    )
}

/// Where a refusal is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The status note.
    Note,
    /// At the message field, with the way to the settings (`mic_notice`).
    Field,
}

/// What runs once access is granted: it carries what asked, so an answer
/// to one prompt never starts another request's work.
type AfterAccess = Box<dyn FnOnce(&mut QuillApp, &mut Context<QuillApp>)>;

impl QuillApp {
    /// Run `start` once the devices a recording needs are allowed: the
    /// microphone, plus the camera for a video message. Asks for any not
    /// decided yet, one prompt at a time; a refusal leaves a note instead.
    pub(super) fn with_capture_access(
        &mut self,
        camera: bool,
        start: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        // One owner of the microphone: a call or a recording takes it.
        self.stop_dictation_anywhere(cx);
        let devices: &'static [bool] = if camera { &[true, false] } else { &[false] };
        self.with_device_access(devices, Refusal::Note, Box::new(start), cx);
    }

    /// Run `start` once the microphone is allowed, for what is recorded at
    /// the message field: in the conversation that was open at the press,
    /// or not at all. A refusal is said there, with the way to change it.
    pub(super) fn with_field_microphone(
        &mut self,
        start: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.chat_ui.mic_notice = None;
        let conversation = self.open_conversation();
        let start = move |this: &mut Self, cx: &mut Context<Self>| {
            if this.open_conversation() == conversation {
                start(this, cx);
            }
        };
        self.with_device_access(&[false], Refusal::Field, Box::new(start), cx);
    }

    /// Run `start` once the camera is allowed (a call turning it on), or
    /// say why it can't be used.
    pub(super) fn with_camera_access(
        &mut self,
        start: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.with_device_access(&[true], Refusal::Note, Box::new(start), cx);
    }

    /// `devices`: `true` for the camera, `false` for the microphone.
    fn with_device_access(
        &mut self,
        devices: &'static [bool],
        refusal: Refusal,
        start: AfterAccess,
        cx: &mut Context<Self>,
    ) {
        // A prompt already up belongs to an earlier press: this one must not
        // wipe it (its Allow would be ignored), nor start behind it.
        if self.recording.asking() {
            return;
        }
        for &device in devices {
            match (self.recording.device_os.access)(device) {
                Access::Granted => {}
                Access::Denied => {
                    self.say_refused(device, refusal, cx);
                    return;
                }
                Access::Undetermined => {
                    // Another recording is starting or running: nobody would
                    // wait for this prompt's answer, so none is shown.
                    if self.recording.busy() {
                        self.set_note(StatusNote::silent(tr(
                            keys::Q_MISC_FINISH_THE_RECORDING_FIRST,
                        )));
                        cx.notify();
                        return;
                    }
                    let call = self.active_call_id();
                    let ask = self.recording.next_start_id();
                    self.set_note(StatusNote::silent(tr(if device {
                        keys::Q_LEFTOVERS_ALLOW_CAMERA
                    } else {
                        keys::Q_LEFTOVERS_ALLOW_MICROPHONE
                    })));
                    let (sender, answer) = futures_channel::oneshot::channel();
                    (self.recording.device_os.request)(device, sender);
                    // The wait belongs to the account on screen, so the stage
                    // ends whichever window asked; the recording starts in
                    // the window that asked, or not at all once it closed.
                    let asker = self.scoped_app(cx);
                    // window-scope: what follows the answer runs through
                    // `asker`, which puts that window's state in place.
                    let wait = self.spawn_screen(cx, async move |this, cx| {
                        // The prompt's answer wakes this; a prompt that went
                        // away without one counts as a refusal.
                        let granted = answer.await.unwrap_or(false);
                        let ended = this.update(cx, |this, cx| {
                            let mine = this.recording.finish_asking(ask);
                            if mine {
                                cx.notify();
                            }
                            mine
                        });
                        if !ended.is_ok_and(|mine| mine) {
                            return;
                        }
                        let _ = asker.update(cx, |this, cx| {
                            // The call the press was for ended or changed
                            // while the prompt was up: nothing to start.
                            if call.is_some() && this.active_call_id() != call {
                                return;
                            }
                            if granted {
                                this.with_device_access(devices, refusal, start, cx);
                            } else {
                                this.say_refused(device, refusal, cx);
                            }
                        });
                    });
                    self.recording.begin_asking(ask, wait);
                    cx.notify();
                    return;
                }
            }
        }
        start(self, cx);
    }

    fn say_refused(&mut self, camera: bool, refusal: Refusal, cx: &mut Context<Self>) {
        match refusal {
            Refusal::Field if !camera => self.show_mic_notice(MicNotice::Refused, cx),
            Refusal::Field | Refusal::Note => {
                self.set_note(StatusNote::error(denied_note(camera)));
                cx.notify();
            }
        }
    }

    /// The id of the call on screen, if any.
    fn active_call_id(&self) -> Option<i32> {
        self.main_client()
            .and_then(|live| live.driver.session.calls.active_call.as_ref())
            .map(|call| call.id)
    }
}
