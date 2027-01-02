//! Why the microphone cannot be used, said at the message field of the chat
//! that wanted it, with the way to change it. It belongs to that chat's view
//! (`ChatUi`), so it goes when another chat opens.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::capture_access::{Access, System};
use super::recording_state::CaptureFor;
use super::status_note::StatusNote;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::voice::MicFault;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MicNotice {
    /// The system does not let Quill use the microphone.
    Refused,
    /// Still so after the person came back from the settings. macOS gives a
    /// program access given while it runs only at its next start.
    RefusedAfterSettings,
    /// None is connected.
    Missing,
    /// Another program holds it.
    HeldElsewhere,
}

impl MicNotice {
    fn text(self, system: System) -> &'static str {
        tr(match (self, system) {
            (Self::RefusedAfterSettings, System::Mac) => keys::Q_DICTATION_MIC_RESTART_MACOS,
            (Self::Refused, System::Mac) => keys::Q_AV_MIC_PERMISSION_MACOS,
            (Self::Refused | Self::RefusedAfterSettings, System::Windows) => {
                keys::Q_AV_MIC_PERMISSION_WINDOWS
            }
            (Self::Refused | Self::RefusedAfterSettings, System::Linux) => {
                keys::Q_DICTATION_MIC_REFUSED_LINUX
            }
            (Self::Missing, _) => keys::Q_DICTATION_MIC_MISSING,
            (Self::HeldElsewhere, _) => keys::Q_DICTATION_MIC_BUSY,
        })
    }

    fn is_refusal(self) -> bool {
        matches!(self, Self::Refused | Self::RefusedAfterSettings)
    }
}

impl QuillApp {
    pub(super) fn show_mic_notice(&mut self, notice: MicNotice, cx: &mut Context<Self>) {
        self.chat_ui.mic_notice = Some(notice);
        cx.notify();
    }

    /// The microphone that seemed to be missing delivers after all.
    pub(super) fn take_back_mic_missing(&mut self, cx: &mut Context<Self>) {
        if self.chat_ui.mic_notice == Some(MicNotice::Missing) {
            self.chat_ui.mic_notice = None;
            cx.notify();
        }
    }

    /// The microphone did not open. At the message field a known reason is
    /// said there; anything else, and elsewhere, is the status note.
    pub(super) fn tell_mic_fault(
        &mut self,
        purpose: CaptureFor,
        fault: MicFault,
        cx: &mut Context<Self>,
    ) {
        let notice = match &fault {
            MicFault::NoAccess(_) => Some(MicNotice::Refused),
            MicFault::NoDevice => Some(MicNotice::Missing),
            MicFault::HeldElsewhere => Some(MicNotice::HeldElsewhere),
            MicFault::Other(_) => None,
        };
        match notice.filter(|_| purpose.is_at_field()) {
            Some(notice) => self.show_mic_notice(notice, cx),
            None => self.set_note(StatusNote::error(fault.to_string())),
        }
        cx.notify();
    }

    /// Once per frame of this window: a refusal it shows is checked again
    /// whenever the window comes back to the front.
    pub(super) fn mic_notice_upkeep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chat_ui.mic_notice.is_some_and(MicNotice::is_refusal) {
            self.chat_ui.mic_return = None;
            return;
        }
        if self.chat_ui.mic_return.is_some() {
            return;
        }
        let here = self.windows.here();
        self.chat_ui.mic_return = Some(cx.observe_window_activation(
            window,
            move |this, window, cx| {
                if window.is_window_active() {
                    this.in_window_scope(here, cx, |this, cx| this.recheck_mic_access(cx));
                }
            },
        ));
    }

    /// The window came to the front: the person may have given access in the
    /// system's settings.
    pub(super) fn recheck_mic_access(&mut self, cx: &mut Context<Self>) {
        if !self.chat_ui.mic_notice.is_some_and(MicNotice::is_refusal) {
            return;
        }
        let os = &self.recording.device_os;
        // Linux has no central answer: the next try tells.
        if os.system != System::Linux && (os.access)(false) == Access::Granted {
            self.chat_ui.mic_notice = None;
            self.set_note(StatusNote::info(tr(keys::Q_DICTATION_MIC_GIVEN)));
            cx.notify();
        }
    }

    fn open_microphone_settings(&mut self, page: &'static str, cx: &mut Context<Self>) {
        self.open_system_settings(page, tr(keys::Q_DICTATION_MIC_SETTINGS_FAILED), cx);
        self.chat_ui.mic_notice = Some(MicNotice::RefusedAfterSettings);
        cx.notify();
    }

    /// The notice over the message field, if there is one.
    pub(super) fn mic_notice_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notice = self.chat_ui.mic_notice?;
        let system = self.recording.device_os.system;
        let text = notice.text(system);
        let page = system.microphone_page().filter(|_| notice.is_refusal());
        Some(
            div()
                .id("mic-notice")
                .debug_selector(|| "mic-notice".into())
                .role(Role::Alert)
                .aria_label(text)
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .min_w_0()
                .child(
                    Icon::new(IconName::MicOff)
                        .size_4()
                        .flex_none()
                        .text_color(cx.theme().danger),
                )
                .child(div().flex_1().min_w_0().text_sm().child(text))
                .when_some(page, |this, page| {
                    this.child(
                        Button::new("mic-notice-settings")
                            .label(tr(keys::GROUP_CALL_MAC_SETTINGS))
                            .outline()
                            .small()
                            .flex_none()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_microphone_settings(page, cx);
                            })),
                    )
                })
                .child(
                    Button::new("mic-notice-close")
                        .icon(IconName::Close)
                        .ghost()
                        .small()
                        .flex_none()
                        .tooltip(tr(keys::CLOSE))
                        .accessibility_label(tr(keys::CLOSE))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.chat_ui.mic_notice = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "mic_notice_tests.rs"]
mod tests;

fn demo_refused(app: &mut QuillApp, _: &mut Window, cx: &mut Context<QuillApp>) {
    // The settings button is for the systems that have the page.
    app.recording.device_os.system = System::Mac;
    app.recording.device_os.access = std::sync::Arc::new(|_| Access::Denied);
    app.start_voice_recording(cx);
}

fn demo_missing(app: &mut QuillApp, _: &mut Window, cx: &mut Context<QuillApp>) {
    app.show_mic_notice(MicNotice::Missing, cx);
}

crate::ui::screenshot_demo::register_demos! {
    crate::ui::screenshot_demo::DemoSpec::chats(
        "ready-mic-refused-voice",
        "screenshot demo — a voice message without microphone access",
    )
    .setup(demo_refused),
    crate::ui::screenshot_demo::DemoSpec::chats(
        "ready-mic-missing",
        "screenshot demo — no microphone connected",
    )
    .setup(demo_missing),
}
