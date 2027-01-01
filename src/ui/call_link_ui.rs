//! UI half of the voice chat, video chat and live stream links
//! (`parity:deeplink-voice-chat`, see `quill::call_link`).
#![deny(clippy::indexing_slicing)]
use super::app::QuillApp;
use super::group_call_stream_layout::StreamJoinIntent;
use super::link_info_boxes::finish;
use super::shell::{DialogKind, QuillShell};
use crate::ui::status_note::StatusNote;
use crate::ui::user_error::user_error_for;
use gpui_kit::component::button::*;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::*;
use quill::call_link::{BAD_LINK_NOTE, CallLinkStep, OfferMode, step_note};
use quill::connect::ConnectSendError;
use quill::ids::ChatId;
use quill::lang::{keys, tr};

/// What an offered call asks the window to do: the Calls tab's Join takes
/// the call whatever its kind, while a link opens a stream (and keeps the
/// call screen's Join for the other kinds). Pure, so the choice is tested
/// without a live driver.
pub(super) fn offered_call_intent(group_call_id: i32, mode: OfferMode) -> StreamJoinIntent {
    match mode {
        OfferMode::Join => StreamJoinIntent::Join(group_call_id),
        OfferMode::OpenScreen => StreamJoinIntent::Call(group_call_id),
    }
}

impl QuillApp {
    /// The link's chat is open: offer its call. The call screen's Join
    /// button joins, with the link's hash.
    pub(super) fn offer_call_link(
        &mut self,
        chat_id: ChatId,
        invite_hash: &str,
        live_stream: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.clients.live.as_mut() else {
            self.set_note(StatusNote::info(tr(keys::Q_OPS_CALLS_NEED_A_SIGNED_IN)));
            cx.notify();
            return;
        };
        let step = live
            .driver
            .offer_call_link(chat_id, invite_hash, live_stream);
        self.show_call_offer(step, live_stream, OfferMode::OpenScreen, cx);
    }

    /// What the window does with an offer's step, for a link and for the
    /// Calls tab's Join alike: the offered call is noted for the window
    /// (`offered_call_intent`), a busy one asks to leave the running call
    /// first, and the note says what happened. A link that leads nowhere
    /// says the link is bad; a listed call that cannot be offered says
    /// something went wrong.
    pub(super) fn show_call_offer(
        &mut self,
        step: Result<CallLinkStep, ConnectSendError>,
        live_stream: bool,
        mode: OfferMode,
        cx: &mut Context<Self>,
    ) {
        let failed = |err: Option<&ConnectSendError>| match (mode, err) {
            (OfferMode::OpenScreen, _) => StatusNote::info(BAD_LINK_NOTE),
            (OfferMode::Join, Some(err)) => {
                StatusNote::error(user_error_for(keys::Q_NOTES_SOMETHING_WENT_WRONG, err))
            }
            (OfferMode::Join, None) => StatusNote::error(tr(keys::Q_NOTES_SOMETHING_WENT_WRONG)),
        };
        let note = match step {
            Ok(CallLinkStep::Offer { group_call_id }) => {
                self.note_stream_join_intent(offered_call_intent(group_call_id, mode));
                opening_note(live_stream)
            }
            // Busy: the leave confirmation shows in this window.
            Ok(CallLinkStep::OtherCallOn) => {
                self.open_box(crate::ui::shell::DialogKind::CallLinkLeave);
                self.screen.connection.note().clone()
            }
            Ok(step @ CallLinkStep::AlreadyJoined) => step_note(step, live_stream)
                .map_or_else(|| self.screen.connection.note().clone(), StatusNote::info),
            Ok(step @ (CallLinkStep::JustOpen | CallLinkStep::NoCall)) => match mode {
                OfferMode::OpenScreen => step_note(step, live_stream)
                    .map_or_else(|| self.screen.connection.note().clone(), StatusNote::info),
                // The call ended between the list and the press.
                OfferMode::Join => failed(None),
            },
            Err(err) => failed(Some(&err)),
        };
        self.set_note(note);
        cx.notify();
    }

    /// A confirmed link offered its call once the old one ended: what the
    /// link's own press does, a stream opening in its window, the Calls tab
    /// joining the call, and the note.
    pub(super) fn take_offered_call_link(&mut self, cx: &mut Context<Self>) {
        let Some(offered) = self
            .clients
            .live
            .as_mut()
            .and_then(|live| live.driver.session.calls.call_link_stage.take_offered())
        else {
            return;
        };
        self.note_stream_join_intent(offered_call_intent(offered.group_call_id, offered.mode));
        self.set_note(opening_note(offered.live_stream));
        cx.notify();
    }

    pub(super) fn cancel_call_link_leave(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.clients.live.as_mut() {
            live.driver.cancel_call_link_leave();
        }
        cx.notify();
    }

    fn confirm_call_link_leave(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.clients.live.as_mut()
            && live.driver.confirm_call_link_leave().is_err()
        {
            self.set_note(StatusNote::error(tr(keys::Q_OPS_COULDNT_LEAVE_THE_CALL)));
        }
        self.take_offered_call_link(cx);
        cx.notify();
    }

    /// tdesktop `confirmLeaveCurrent`: leave the current call to join the
    /// link's.
    pub(super) fn build_call_link_leave_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::CallLinkLeave, |this, _, cx| {
                this.cancel_call_link_leave(cx);
            });
        app.update(cx, |this, cx| {
            let Some(ask) = this
                .session()
                .and_then(|session| session.calls.call_link_stage.confirm().cloned())
            else {
                return dialog.overlay(true).on_close(on_close.clone());
            };
            let body = div()
                .id("call-link-leave-text")
                .text_sm()
                .child(ask.text())
                .into_any_element();
            let footer = div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("call-link-leave-cancel")
                        .label(tr(keys::CALL_CANCEL))
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_call_link_leave(cx);
                            this.close_kit_dialog_if_done(DialogKind::CallLinkLeave, window, cx);
                        })),
                )
                .child(
                    Button::new("call-link-leave-confirm")
                        .label(ask.button())
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_call_link_leave(cx);
                            this.close_kit_dialog_if_done(DialogKind::CallLinkLeave, window, cx);
                        })),
                )
                .into_any_element();
            finish(dialog, tr(keys::VIEW_BUTTON_CALL), body, footer, on_close)
        })
    }
}

crate::ui::shell::register_dialogs! {
    /// A call link while another call is on: leave it and join?
    CallLinkLeave => DialogSpec::new(
        2960,
        |app| app.session().is_some_and(|s| s.calls.call_link_stage.confirm().is_some()),
        QuillApp::build_call_link_leave_dialog,
    )
    .close(|app, _, cx| app.cancel_call_link_leave(cx)),
}

/// The quiet note while an offered call opens.
fn opening_note(live_stream: bool) -> StatusNote {
    StatusNote::silent(tr(if live_stream {
        keys::Q_OPS_OPENING_THE_LIVE_STREAM
    } else {
        keys::Q_OPS_OPENING_THE_VOICE_CHAT
    }))
}
