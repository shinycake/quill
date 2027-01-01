//! "Clear all" on the Calls list (tdesktop `ClearCallsBox`): a confirm box
//! with a "Delete for everyone" checkbox. Copy and rules are in
//! `quill::chatlist_calls`.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::folder_share::finish_dialog;
use super::shell::{DialogKind, QuillShell};
use crate::ui::status_note::StatusNote;
use crate::ui::user_error::user_error_for;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::*;
use quill::chatlist_calls::{
    can_clear, clear_about, clear_button, clear_revoke_label, clear_title,
};
use quill::lang::{keys, tr};

impl QuillApp {
    pub(super) fn open_clear_calls(&mut self, cx: &mut Context<Self>) {
        let (count, clearing) = self
            .session()
            .map(|s| {
                (
                    s.calls.recent_calls.rows().len(),
                    s.calls.recent_calls_clearing(),
                )
            })
            .unwrap_or_default();
        if !can_clear(count, clearing) {
            return;
        }
        self.chat_list.global.clear_calls = Some(Default::default());
        self.open_box(DialogKind::ClearCalls);
        cx.notify();
    }

    /// Confirmed: send the request. Demo sessions have no driver and
    /// only empty their own fixture, so a capture never reaches an account.
    fn confirm_clear_calls(&mut self, cx: &mut Context<Self>) {
        let revoke = self
            .chat_list
            .global
            .clear_calls
            .take()
            .is_some_and(|clear| clear.revoke);
        match self.clients.live.as_mut() {
            Some(live) => {
                if let Err(err) = live.driver.clear_call_history(revoke) {
                    self.set_note(StatusNote::error(user_error_for(
                        keys::Q_NOTES_FAILED_CLEAR_CALL_HISTORY,
                        &err,
                    )));
                }
            }
            None => {
                if let Some(session) = self.clients.demo.as_deref_mut() {
                    session.calls.recent_calls.reset();
                }
            }
        }
        cx.notify();
    }

    pub(super) fn build_clear_calls_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::ClearCalls, |this, _, cx| {
                this.chat_list.global.clear_calls = None;
                cx.notify();
            });
        app.update(cx, |this, cx| {
            let revoke = this
                .chat_list
                .global
                .clear_calls
                .is_some_and(|clear| clear.revoke);
            let body = div()
                .id("clear-calls")
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_sm().child(clear_about()))
                .child(
                    Checkbox::new("clear-calls-revoke")
                        .checked(revoke)
                        .label(clear_revoke_label())
                        .on_click(cx.listener(|this, &on, _, cx| {
                            if let Some(clear) = this.chat_list.global.clear_calls.as_mut() {
                                clear.revoke = on;
                            }
                            cx.notify();
                        })),
                );
            let footer = div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("clear-calls-cancel")
                        .label(tr(keys::CANCEL))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.chat_list.global.clear_calls = None;
                            cx.notify();
                            this.close_kit_dialog_if_done(DialogKind::ClearCalls, window, cx);
                        })),
                )
                .child(
                    Button::new("clear-calls-confirm")
                        .label(clear_button())
                        .danger()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_clear_calls(cx);
                            this.close_kit_dialog_if_done(DialogKind::ClearCalls, window, cx);
                        })),
                );
            finish_dialog(
                dialog,
                clear_title().to_string(),
                body.into_any_element(),
                Some(footer.into_any_element()),
                on_close,
            )
        })
    }
}

crate::ui::shell::register_dialogs! {
    /// "Clear all" on the Calls list.
    ClearCalls => DialogSpec::new(
        1600,
        |app| app.chat_list.global.clear_calls.is_some(),
        QuillApp::build_clear_calls_dialog,
    )
    .close(|app, _, cx| {
            app.chat_list.global.clear_calls = None;
            cx.notify();
        }),
}
