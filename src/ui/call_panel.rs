//! The 1:1 call window (tdesktop `Calls::Panel`): a dark window of its
//! own (720 × 540, at least 380 × 520).
//! - The peer's photo (160 pt) sits on a radial background from their
//!   profile colors, with their name (21 pt semibold) and a gray status
//!   line: "requesting…", "ringing…", "exchanging encryption keys…",
//!   then the call's duration.
//! - The E2E emoji sit at the top.
//! - A row of round buttons (44 pt, 11 pt labels) runs along the bottom.
//! - With video, the peer fills the window and your camera floats in a
//!   corner (`calls::call_video`, which also holds the window's root).
//!
//! Closing the window doesn't end the call: the main window's call bar
//! brings it back.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::call_panel_backdrop::connecting_arc;
use super::call_panel_button::{ButtonLook, call_button};
use super::call_panel_devices::{self as devices, DeviceMenuTarget};
use super::call_panel_notices as notices;
use super::calls::call_video::CallPicture;
use super::chat_row::chat_avatar;
use super::frame_clock::follow_app;
use super::nested_click::SwallowPress;
use crate::ui::app_theme::call_chrome;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::calls::engine::TransportState;
use quill::lang::{keys, tr, tr_with};
use quill::telegram::envelope::CallState;
use std::path::PathBuf;
use std::time::Duration;

/// Where the round buttons' row ends, from the window's bottom: 8 px
/// under it, then a 44 px disc, a 6 px gap and the 11 px label's line.
const BUTTONS_TOP: f32 = 8. + 44. + 6. + 15.;

#[path = "call_window_sync.rs"]
mod sync;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CallPhase {
    Incoming,
    /// A conference call invitation rings (tdesktop's call panel for a
    /// `conferenceInvite()` call): Decline or Join.
    ConferenceInvite,
    Active,
    /// The peer didn't pick up or was busy: Redial or Cancel.
    BusyLine,
    Ended,
}

/// Everything the call window shows, read from the app each frame.
pub(super) struct CallSnap {
    pub(super) user_id: i64,
    pub(super) is_video: bool,
    pub(super) name: String,
    pub(super) photo: Option<PathBuf>,
    pub(super) phase: CallPhase,
    pub(super) status: CallStatusLine,
    pub(super) muted: bool,
    pub(super) camera_on: bool,
    pub(super) screen_sharing: bool,
    pub(super) can_share_screen: bool,
    pub(super) emojis: Vec<String>,
    /// The peer's microphone is off (tdesktop `lng_call_microphone_off`).
    pub(super) remote_muted: bool,
    /// The peer's battery is low (tdesktop `lng_call_battery_level_low`).
    pub(super) remote_battery_low: bool,
    /// The connection's signal bars, once established (tdesktop
    /// `Calls::SignalBars`).
    pub(super) signal_bars: Option<u8>,
    /// Why your microphone, level tap or shared screen stopped.
    pub(super) media_note: Option<String>,
    /// The peer's picture has a frame: it fills the window.
    pub(super) video: bool,
    /// Your camera's preview has a frame.
    pub(super) preview: bool,
    /// "Add People" is offered: the call can be taken into a conference
    /// call (tdesktop `_conferenceSupported`).
    pub(super) can_add_people: bool,
    /// A conference invitation: who else is in the call
    /// (`lng_confcall_already_joined_*`).
    pub(super) joined_line: Option<String>,
}

/// tdesktop `Ui::FormatDurationText`: `m:ss`, or `h:mm:ss`.
fn duration_text(secs: i64) -> String {
    let secs = secs.max(0);
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// tdesktop's status line for a live call, with whether the call is still
/// connecting (a ring spins around the photo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CallStatusLine {
    Steady(String),
    Connecting(String),
}

impl CallStatusLine {
    pub(super) fn line(&self) -> &str {
        match self {
            Self::Steady(line) | Self::Connecting(line) => line,
        }
    }

    pub(super) fn connecting(&self) -> bool {
        matches!(self, Self::Connecting(_))
    }
}

/// tdesktop's status line for a live call.
pub(super) fn call_status(
    state: &CallState,
    is_outgoing: bool,
    transport: Option<TransportState>,
    connected_secs: i64,
) -> CallStatusLine {
    use CallStatusLine::{Connecting, Steady};
    match state {
        CallState::Pending { .. } if !is_outgoing => Steady(tr(keys::CALL_STATUS_INCOMING).into()),
        CallState::Pending {
            is_created,
            is_received,
        } => Connecting(
            if !is_created {
                tr(keys::CALL_STATUS_REQUESTING)
            } else if *is_received {
                tr(keys::CALL_STATUS_RINGING)
            } else {
                tr(keys::CALL_STATUS_WAITING)
            }
            .into(),
        ),
        CallState::ExchangingKeys => Connecting(tr(keys::CALL_STATUS_EXCHANGING).into()),
        CallState::Ready(_) => match transport {
            Some(TransportState::Connected) => Steady(duration_text(connected_secs)),
            Some(TransportState::Failed) => Steady(tr(keys::CALL_STATUS_FAILED).into()),
            _ => Connecting(tr(keys::CALL_STATUS_CONNECTING).into()),
        },
        CallState::HangingUp => Steady(tr(keys::CALL_STATUS_HANGING).into()),
        _ => Steady(tr(keys::CALL_STATUS_ENDED).into()),
    }
}

impl QuillApp {
    /// What the call window shows now, or `None` when there's no call
    /// (and no ended call still lingering).
    pub(super) fn call_snapshot(&mut self) -> Option<CallSnap> {
        let session = self.main_session()?;
        let call = session.calls.active_call.clone();
        let summary = super::call_conference_ui::shown_call_summary(session).cloned();
        let (user_id, is_video) = match (&call, &summary) {
            (Some(call), _) => (call.user_id, call.is_video),
            (None, Some(summary)) => (summary.user_id, summary.is_video),
            (None, None) => return self.conference_invite_snapshot(),
        };
        let user = session.user(user_id);
        let name = user
            .map(|u| u.display_name())
            .unwrap_or_else(|| tr(keys::Q_OPS_TELEGRAM_USER).into());
        let photo = session.user_photo_path(user_id).and_then(|path| {
            quill::local_path::sandboxed_display_path(path, &self.media_display_roots())
        });
        let Some(call) = call else {
            let summary = summary?;
            let busy = summary.busy();
            return Some(CallSnap {
                user_id,
                is_video,
                name,
                photo,
                phase: if busy {
                    CallPhase::BusyLine
                } else {
                    CallPhase::Ended
                },
                status: CallStatusLine::Steady(
                    if busy {
                        tr(keys::CALL_STATUS_BUSY)
                    } else {
                        tr(keys::CALL_STATUS_ENDED)
                    }
                    .into(),
                ),
                muted: false,
                camera_on: false,
                screen_sharing: false,
                can_share_screen: false,
                emojis: Vec::new(),
                remote_muted: false,
                remote_battery_low: false,
                signal_bars: None,
                media_note: None,
                video: false,
                preview: false,
                can_add_people: false,
                joined_line: None,
            });
        };
        let status = call_status(
            &call.phase(),
            call.is_outgoing,
            call.transport.state(),
            call.connected_secs(),
        );
        let ready = matches!(call.phase(), CallState::Ready(_));
        Some(CallSnap {
            user_id,
            is_video,
            name,
            photo,
            phase: if matches!(call.phase(), CallState::Pending { .. }) && !call.is_outgoing {
                CallPhase::Incoming
            } else {
                CallPhase::Active
            },
            status,
            muted: call.muted,
            camera_on: call.camera_on(),
            screen_sharing: call.screen_sharing(),
            can_share_screen: ready && quill::calls::capture::screen::can_share(),
            emojis: call
                .ready_params()
                .map(|r| r.emojis.clone())
                .unwrap_or_default(),
            remote_muted: ready && call.remote_audio_muted,
            remote_battery_low: ready && call.remote_battery_low,
            signal_bars: notices::shown_signal_bars(&call),
            media_note: call.media_note.clone(),
            // The root made the players follow the call before this draw.
            video: self.call_picture_drawn(CallPicture::Remote),
            preview: self.call_picture_drawn(CallPicture::Local),
            // Not under the lock (`calls::lock_layers`).
            can_add_people: !self.refused_while_locked()
                && call
                    .ready_params()
                    .is_some_and(|ready| ready.is_group_call_supported),
            joined_line: None,
        })
    }

    /// tdesktop `Calls::TopBar`: while a call runs, a 38 pt bar over the
    /// chat (the accent color, gray when muted): mute, who and how long,
    /// hang up. A click anywhere else brings the call window back.
    pub(super) fn call_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.main_session()?;
        let call = session.calls.active_call.as_ref()?;
        let name = session
            .user(call.user_id)
            .map(|u| u.display_name())
            .unwrap_or_else(|| tr(keys::Q_OPS_TELEGRAM_USER).into());
        let status = call_status(
            &call.phase(),
            call.is_outgoing,
            call.transport.state(),
            call.connected_secs(),
        );
        let muted = call.muted;
        let bg: Hsla = if muted {
            call_chrome::muted_fill()
        } else {
            cx.theme().primary
        };
        let icon_button = |id: &'static str, icon: IconName, label: &'static str, turn: f32| {
            div()
                .id(id)
                .w(px(41.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(label)
                .hover(|style| style.bg(call_chrome::wash()))
                .child(
                    Icon::new(icon)
                        .with_size(px(18.))
                        .text_color(white())
                        .rotate(radians(turn)),
                )
        };
        Some(
            div()
                .id("call-bar")
                .h(px(38.))
                .map(|this| self.tinted_tile_frame(this, cx))
                .flex_none()
                .flex()
                .items_center()
                .bg(bg)
                .text_color(white())
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.show_call_window(cx)))
                .child(
                    icon_button(
                        "call-bar-mute",
                        if muted {
                            IconName::MicOff
                        } else {
                            IconName::Mic
                        },
                        if muted {
                            tr(keys::CALL_UNMUTE_AUDIO)
                        } else {
                            tr(keys::CALL_MUTE_AUDIO)
                        },
                        0.,
                    )
                    .swallow_press()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_call_mute(cx);
                    })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_center()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(name),
                        )
                        .child(div().opacity(0.85).child(status.line().to_string())),
                )
                .children(
                    notices::shown_signal_bars(call)
                        .map(|bars| notices::signal_bars(bars, notices::BarsStyle::Bar)),
                )
                .child(
                    icon_button(
                        "call-bar-hangup",
                        IconName::Phone,
                        tr(keys::CALL_END_CALL),
                        std::f32::consts::PI * 0.75,
                    )
                    .swallow_press()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hang_up_call(cx);
                    })),
                )
                .into_any_element(),
        )
    }
}

/// The call the window shows: its id is the account's own, so the account
/// is part of it.
pub(super) type ShownCall = (quill::ids::AccountKey, i32);

impl QuillApp {
    /// The call the call window shows, with its account.
    pub(super) fn shown_call(&self) -> Option<ShownCall> {
        let id = self.call_window_target().id()?;
        Some((self.main_session()?.account.clone(), id))
    }
}

/// The call window's panel: everything over the pictures.
pub(crate) struct CallPanel {
    owner: WeakEntity<QuillApp>,
    _observe: Subscription,
    /// The window stays above the others (tdesktop "pin on top").
    pinned_on_top: bool,
    /// The open device menu (`call_panel_devices`) and the call it was
    /// opened in: the window is reused, and another call's menu is not
    /// this one's. TDLib numbers calls per account, so the call is named
    /// with its account.
    devices_menu: Option<(ShownCall, DeviceMenuTarget)>,
}

impl CallPanel {
    pub(crate) fn new(owner: &Entity<QuillApp>, cx: &mut Context<Self>) -> Self {
        Self {
            owner: owner.downgrade(),
            _observe: follow_app(owner, cx),
            pinned_on_top: false,
            devices_menu: demo_devices_menu(owner.read(cx)),
        }
    }
}

/// `QUILL_DEMO_DEVICES=1` (demo-capture only): the call window opens with
/// the audio device menu showing.
fn demo_devices_menu(app: &QuillApp) -> Option<(ShownCall, DeviceMenuTarget)> {
    #[cfg(feature = "demo-capture")]
    if std::env::var_os("QUILL_DEMO_DEVICES").is_some() {
        return Some((app.shown_call()?, DeviceMenuTarget::Audio));
    }
    let _ = app;
    None
}

impl Render for CallPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        super::frame_clock::trace_slice_render("call-panel");
        let Some(owner) = self.owner.upgrade() else {
            window.remove_window();
            return div().into_any_element();
        };
        let Some(snap) = owner.update(cx, |app, _| app.call_snapshot()) else {
            return div().size_full().into_any_element();
        };
        let app = self.owner.clone();
        let act = move |f: fn(&mut QuillApp, &mut Context<QuillApp>)| {
            let app = app.clone();
            move |cx: &mut App| {
                let _ = app.update(cx, f);
            }
        };
        let video = snap.video;
        // The layout's own size (screen size shrinks by the interface scale).
        let bounds = window.viewport_size();
        let compact = bounds.height < px(480.);
        let photo_size = if snap.preview && !video || compact {
            100.
        } else {
            160.
        };

        // The menu of this call's active phase only: another call's (the
        // window is reused), or one left from the phase before, is dead.
        let shown_call = owner.read(cx).shown_call();
        let menu_open = self
            .devices_menu
            .as_ref()
            .filter(|(call, _)| {
                Some(call) == shown_call.as_ref() && snap.phase == CallPhase::Active
            })
            .map(|(_, target)| *target);
        let corner = |button: AnyElement,
                      id: &'static str,
                      target: DeviceMenuTarget,
                      cx: &mut Context<Self>| {
            devices::with_corner(button, id, target, menu_open == Some(target), cx, {
                let shown_call = shown_call.clone();
                move |this, target, _, cx| {
                    let open = this
                        .devices_menu
                        .as_ref()
                        .filter(|(call, _)| Some(call) == shown_call.as_ref())
                        .map(|(_, open)| *open);
                    this.devices_menu = shown_call.clone().zip(devices::toggled(open, target));
                    cx.notify();
                }
            })
        };
        // The buttons for this moment of the call.
        let buttons: Vec<AnyElement> = match snap.phase {
            CallPhase::Incoming => vec![
                call_button(
                    "call-video",
                    if snap.camera_on {
                        IconName::Video
                    } else {
                        IconName::VideoOff
                    },
                    if snap.camera_on {
                        tr(keys::CALL_STOP_VIDEO)
                    } else {
                        tr(keys::CALL_START_VIDEO)
                    },
                    if snap.camera_on {
                        ButtonLook::Plain
                    } else {
                        ButtonLook::Active
                    },
                    act(QuillApp::toggle_call_camera),
                )
                .into_any_element(),
                call_button(
                    "call-decline",
                    IconName::Phone,
                    tr(keys::CALL_DECLINE),
                    ButtonLook::Hangup,
                    act(QuillApp::hang_up_call),
                )
                .into_any_element(),
                call_button(
                    "call-accept",
                    IconName::Phone,
                    tr(keys::CALL_ACCEPT),
                    ButtonLook::Answer,
                    act(QuillApp::accept_incoming_call),
                )
                .into_any_element(),
            ],
            CallPhase::Active => {
                let mut row = vec![
                    call_button(
                        "call-video",
                        if snap.camera_on {
                            IconName::Video
                        } else {
                            IconName::VideoOff
                        },
                        if snap.camera_on {
                            tr(keys::CALL_STOP_VIDEO)
                        } else {
                            tr(keys::CALL_START_VIDEO)
                        },
                        if snap.camera_on {
                            ButtonLook::Plain
                        } else {
                            ButtonLook::Active
                        },
                        act(QuillApp::toggle_call_camera),
                    )
                    .into_any_element(),
                ];
                if let Some(first) = row.try_remove(0) {
                    row.insert(
                        0,
                        corner(first, "call-video-devices", DeviceMenuTarget::Camera, cx),
                    );
                }
                if snap.can_share_screen {
                    row.push(
                        call_button(
                            "call-screen",
                            IconName::ScreenShare,
                            tr(keys::CALL_SCREENCAST),
                            if snap.screen_sharing {
                                ButtonLook::Plain
                            } else {
                                ButtonLook::Active
                            },
                            act(QuillApp::toggle_call_screen_share),
                        )
                        .into_any_element(),
                    );
                }
                row.push(
                    call_button(
                        "call-mute",
                        if snap.muted {
                            IconName::MicOff
                        } else {
                            IconName::Mic
                        },
                        if snap.muted {
                            tr(keys::CALL_UNMUTE_AUDIO)
                        } else {
                            tr(keys::CALL_MUTE_AUDIO)
                        },
                        if snap.muted {
                            ButtonLook::Active
                        } else {
                            ButtonLook::Plain
                        },
                        act(QuillApp::toggle_call_mute),
                    )
                    .into_any_element(),
                );
                let mute = row.pop().unwrap_or_else(|| div().into_any_element());
                row.push(corner(
                    mute,
                    "call-mute-devices",
                    DeviceMenuTarget::Audio,
                    cx,
                ));
                if snap.can_add_people {
                    row.push(
                        call_button(
                            "call-add-people",
                            IconName::UserPlus,
                            tr(keys::CALL_ADD_PEOPLE),
                            ButtonLook::Plain,
                            act(QuillApp::open_call_add_people),
                        )
                        .into_any_element(),
                    );
                }
                row.push(
                    call_button(
                        "call-end",
                        IconName::Phone,
                        tr(keys::CALL_END_CALL),
                        ButtonLook::Hangup,
                        act(QuillApp::hang_up_call),
                    )
                    .into_any_element(),
                );
                row
            }
            CallPhase::BusyLine => {
                let (user_id, is_video) = (snap.user_id, snap.is_video);
                let redial_app = self.owner.clone();
                vec![
                    call_button(
                        "call-cancel",
                        IconName::Close,
                        tr(keys::CALL_CANCEL),
                        ButtonLook::Active,
                        act(QuillApp::dismiss_call_summary),
                    )
                    .into_any_element(),
                    call_button(
                        "call-redial",
                        IconName::Phone,
                        tr(keys::CALL_REDIAL),
                        ButtonLook::Answer,
                        move |cx| {
                            let _ = redial_app.update(cx, |app, cx| {
                                app.redial(user_id, is_video, cx);
                            });
                        },
                    )
                    .into_any_element(),
                ]
            }
            CallPhase::ConferenceInvite => vec![
                call_button(
                    "conference-decline",
                    IconName::Phone,
                    tr(keys::CALL_DECLINE),
                    ButtonLook::Hangup,
                    act(QuillApp::decline_conference_invite),
                )
                .into_any_element(),
                call_button(
                    "conference-join",
                    IconName::Phone,
                    tr(keys::GROUP_CALL_JOIN),
                    ButtonLook::Answer,
                    act(QuillApp::accept_conference_invite),
                )
                .into_any_element(),
            ],
            CallPhase::Ended => Vec::new(),
        };

        let photo = div()
            .relative()
            .size(px(photo_size))
            .child(chat_avatar(&snap.name, snap.photo.as_deref(), photo_size))
            // A ring turns around the photo until the call connects
            // (tdesktop `callConnectingRadial`).
            .when(snap.status.connecting(), |this| {
                let ring = div().absolute().inset(px(-8.));
                if quill::power_saving::on(quill::power_saving::Flag::Calls) {
                    // Battery and animations: the arc holds still.
                    this.child(ring.child(connecting_arc(0.)))
                } else {
                    this.child(ring.with_animation(
                        "call-connecting",
                        Animation::new(Duration::from_millis(1400)).repeat(),
                        |ring, delta| ring.child(connecting_arc(delta)),
                    ))
                }
            });

        let name = div()
            .text_size(px(21.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(call_chrome::text())
            .truncate()
            .child(snap.name.clone());
        let status = div()
            .text_size(px(14.))
            .text_color(call_chrome::muted())
            .child(snap.status.line().to_string());
        // tdesktop `callRemoteAudioMute`: a 12 px line under the status
        // while the peer's microphone is off.
        let mic_off = snap.remote_muted.then(|| {
            div()
                .text_size(px(12.))
                .text_color(call_chrome::muted())
                .child(notices::microphone_off_line(&snap.name))
        });

        let media_note = snap.media_note.clone().map(|note| {
            div()
                .id("call-media-note")
                .max_w(px(420.))
                .text_size(px(12.))
                .text_color(call_chrome::muted())
                .text_center()
                .child(note)
        });

        // tdesktop's low-battery notice over the buttons, while the
        // microphone notice is not showing.
        let battery_low = notices::battery_notice_shown(snap.remote_battery_low, snap.remote_muted)
            .then(|| notices::battery_low_notice(&snap.name, BUTTONS_TOP));

        // The 4 emoji everyone in the call should see the same.
        let fingerprint = (!snap.emojis.is_empty()).then(|| {
            div()
                .id("call-fingerprint")
                .absolute()
                .top(px(10.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("call-fingerprint-pill")
                        .px(px(10.))
                        .py(px(4.))
                        .rounded_full()
                        .bg(call_chrome::pill())
                        .text_size(px(18.))
                        .flex()
                        .gap(px(4.))
                        .children(snap.emojis.iter().map(|emoji| div().child(emoji.clone())))
                        .children(
                            snap.signal_bars
                                .map(|bars| notices::signal_bars(bars, notices::BarsStyle::Panel)),
                        )
                        .tooltip({
                            let tip: SharedString = tr_with(
                                keys::CALL_FINGERPRINT_TOOLTIP,
                                &[("user", &snap.name.to_string())],
                            )
                            .into();
                            move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                    .build(window, cx)
                            }
                        }),
                )
        });

        let body = if video {
            // Over the peer's video: name and status up top, legible.
            div()
                .absolute()
                .top(px(54.))
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(name.text_size(px(17.)))
                .child(status)
                .children(mic_off)
                .children(media_note)
                .into_any_element()
        } else {
            div()
                .absolute()
                .inset_0()
                .pb(px(87.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(photo)
                .child(div().mt(px(16.)).max_w(px(420.)).child(name))
                .child(status)
                .children(mic_off)
                .children(media_note)
                .children(snap.joined_line.clone().map(|line| {
                    div()
                        .max_w(px(420.))
                        .text_size(px(13.))
                        .text_color(call_chrome::muted())
                        .text_center()
                        .child(super::call_conference_ui::joined_line_element(&line))
                }))
                .into_any_element()
        };

        let device_menu = menu_open.map(|target| {
            let sections = owner.update(cx, |app, _| app.call_device_sections(target));
            let app = self.owner.clone();
            devices::menu_overlay(
                sections,
                cx,
                move |this, kind, id, _, cx| {
                    this.devices_menu = None;
                    let _ = app.update(cx, |app, cx| app.select_call_device(kind, &id, cx));
                    cx.notify();
                },
                |this, _, cx| {
                    this.devices_menu = None;
                    cx.notify();
                },
            )
        });

        let _ = cx.theme();
        div()
            .id("call-panel")
            .size_full()
            .relative()
            .overflow_hidden()
            .font_family(tr(keys::Q_OPS_SYSTEMUIFONT))
            // Shades under the overlays when the peer's video fills it.
            .when(video, |this| {
                this.child(div().absolute().top_0().left_0().right_0().h(px(124.)).bg(
                    linear_gradient(
                        180.,
                        linear_color_stop(call_chrome::video_shade_top(), 0.),
                        linear_color_stop(call_chrome::clear(), 1.),
                    ),
                ))
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(124.))
                        .bg(linear_gradient(
                            0.,
                            linear_color_stop(call_chrome::video_shade_bottom(), 0.),
                            linear_color_stop(call_chrome::clear(), 1.),
                        )),
                )
            })
            .child(body)
            .children(fingerprint)
            .children(battery_low)
            // tdesktop's pin-on-top control, in the corner under the title.
            .child(
                super::window_control::pin_on_top_button(
                    "call-pin-on-top",
                    self.pinned_on_top,
                    cx,
                    |this, pinned, _, cx| {
                        this.pinned_on_top = pinned;
                        cx.notify();
                    },
                )
                .text_color(call_chrome::text())
                .top(px(10.)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(8.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .gap(px(8.))
                    .children(buttons),
            )
            .children(device_menu)
            .children(owner.update(cx, |app, cx| {
                app.in_helper_window(cx, |app, cx| app.call_add_people_overlay(window, cx))
            }))
            .children(owner.update(cx, |app, cx| {
                app.in_helper_window(cx, |app, cx| app.screen_privacy_overlay(false, cx))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "call_panel_tests.rs"]
mod tests;
