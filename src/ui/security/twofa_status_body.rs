//! Methods moved out of `security.rs` to keep files under 1000 lines.

use super::*;
use crate::ui::status_note::StatusNote;
use quill::lang::{keys, tr, tr_with};

/// The four forms of the two-step box that send something: the three
/// password forms and the recovery email. Not a view, so the submit match
/// is total and the views that draw their own buttons cannot reach it.
#[derive(Clone, Copy)]
pub(in crate::ui) enum TwofaForm {
    Password(PasswordForm),
    Email,
}

impl QuillApp {
    /// Slice A2: the status screen — current state plus the pending
    /// confirmation card (TGX `PendingEmailText`) when a recovery email
    /// is awaiting confirmation.
    pub(in crate::ui) fn twofa_status_body(
        &self,
        cx: &mut Context<Self>,
        mut body: Div,
        state: &PasswordState,
        loading: bool,
    ) -> Div {
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_semibold()
                        .text_sm()
                        .child(tr(keys::PROXY_BOX_STATUS)),
                )
                .child(div().text_sm().child(if state.has_password {
                    tr(keys::SETTINGS_CLOUD_PASSWORD_ON)
                } else {
                    tr(keys::SETTINGS_CLOUD_PASSWORD_OFF)
                })),
        );
        if state.has_password && !state.password_hint.is_empty() {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr_with(
                        keys::Q_PREFS_HINT,
                        &[("password_hint", &state.password_hint.to_string())],
                    )),
            );
        }
        // B13: the server asked whether the user still remembers the
        // password (`suggestedActionCheckPassword`).
        if state.has_password
            && self
                .window_session()
                .is_some_and(|s| s.check_password_suggested())
        {
            let field = self.twofa.status_check_password.clone();
            body = body.child(self.password_check_card(&field, cx));
        }
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_semibold()
                        .text_sm()
                        .child(tr(keys::SETTINGS_CLOUD_PASSWORD_EMAIL_TITLE)),
                )
                .child(div().text_sm().child(if state.has_recovery_email_address {
                    tr(keys::Q_PREFS_SET)
                } else {
                    tr(keys::Q_PREFS_NOT_SET)
                })),
        );
        if let Some(pending) = &state.pending_email {
            body = body.child(self.twofa_pending_email_block(cx, &pending.pattern, loading));
        }
        if let Some(row) = self.twofa_login_email_row(cx, state) {
            body = body.child(row);
        }
        let mut actions = div().flex().gap_2().flex_wrap();
        if state.has_password {
            // TGX `ChangePassword`, verbatim.
            actions = actions.child(
                Button::new("twofa-goto-change")
                    .label(tr(keys::SETTINGS_CLOUD_PASSWORD_MANAGE_PASSWORD_CHANGE))
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.goto_twofa_view(TwofaView::Change, window, cx);
                        cx.notify();
                    })),
            );
            actions = actions.child(
                Button::new("twofa-goto-disable")
                    .label(tr(keys::Q_PREFS_TURN_OFF))
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.goto_twofa_view(TwofaView::Disable, window, cx);
                        cx.notify();
                    })),
            );
            actions = actions.child(
                Button::new("twofa-goto-email")
                    // TGX `SetRecoveryEmail` / `ChangeRecoveryEmail`.
                    .label(if state.has_recovery_email_address {
                        tr(keys::SETTINGS_CLOUD_PASSWORD_MANAGE_EMAIL_CHANGE)
                    } else {
                        tr(keys::SETTINGS_CLOUD_PASSWORD_MANAGE_EMAIL_NEW)
                    })
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.goto_twofa_view(TwofaView::Email, window, cx);
                        cx.notify();
                    })),
            );
        } else {
            // TGX `SetAdditionalPassword`, verbatim.
            actions = actions.child(
                Button::new("twofa-goto-enable")
                    .label(tr(keys::Q_PREFS_SET_ADDITIONAL_PASSWORD))
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.goto_twofa_view(TwofaView::Enable, window, cx);
                        cx.notify();
                    })),
            );
        }
        if loading {
            actions = actions.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr(keys::Q_PREFS_WORKING)),
            );
        }
        body.child(actions)
    }

    /// Slice A2: enable form — new password + hint + optional recovery
    /// email in one `setPassword` (the TGX `PasswordController`
    /// MODE_NEW convention).
    pub(in crate::ui) fn twofa_enable_body(&self, cx: &mut Context<Self>, body: Div) -> Div {
        body.child(
            div()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_SET_ADDITIONAL_PASSWORD)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_NEW_PASSWORD)),
        )
        .child(
            Input::new(&self.twofa.new_password)
                .aria_label(tr(keys::Q_PREFS_NEW_TWO_STEP_VERIFICATION_PASSWORD))
                .content_type(InputContentType::Password)
                .h(px(40.)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_HINT_OPTIONAL)),
        )
        .child(
            Textarea::new(&self.twofa.hint)
                .aria_label(tr(keys::SETTINGS_CLOUD_PASSWORD_HINT_TITLE))
                .h(px(40.)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_RECOVERY_EMAIL_OPTIONAL)),
        )
        .child(
            Textarea::new(&self.twofa.email)
                .aria_label(tr(keys::Q_PREFS_RECOVERY_EMAIL_ADDRESS))
                .h(px(40.)),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(tr(keys::Q_PREFS_SENT_SECURELY_TO_TELEGRAM)),
        )
        .child(self.twofa_form_buttons(
            cx,
            TwofaForm::Password(PasswordForm::Enable),
            tr(keys::RIGHTS_TRANSFER_SET_PASSWORD),
        ))
    }

    /// Slice A2: change form — current + new password + hint.
    pub(in crate::ui) fn twofa_change_body(&self, cx: &mut Context<Self>, body: Div) -> Div {
        body.child(
            div()
                .font_semibold()
                .text_sm()
                .child(tr(keys::SETTINGS_CLOUD_PASSWORD_MANAGE_PASSWORD_CHANGE)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_CURRENT_PASSWORD)),
        )
        .child(
            Input::new(&self.twofa.current_password)
                .aria_label(tr(keys::Q_PREFS_CURRENT_TWO_STEP_VERIFICATION_PASSWORD))
                .content_type(InputContentType::Password)
                .h(px(40.)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_NEW_PASSWORD)),
        )
        .child(
            Input::new(&self.twofa.new_password)
                .aria_label(tr(keys::Q_PREFS_NEW_TWO_STEP_VERIFICATION_PASSWORD))
                .content_type(InputContentType::Password)
                .h(px(40.)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_HINT_OPTIONAL)),
        )
        .child(
            Textarea::new(&self.twofa.hint)
                .aria_label(tr(keys::SETTINGS_CLOUD_PASSWORD_HINT_TITLE))
                .h(px(40.)),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(tr(keys::Q_PREFS_SENT_SECURELY_TO_TELEGRAM)),
        )
        .child(self.twofa_forgot_link(cx))
        .child(self.twofa_form_buttons(
            cx,
            TwofaForm::Password(PasswordForm::Change),
            tr(keys::SETTINGS_CLOUD_PASSWORD_MANAGE_PASSWORD_CHANGE),
        ))
    }

    /// Slice A2: disable form — current password, `setPassword` with an
    /// empty new password (schema 1.8.67, line 11434).
    pub(in crate::ui) fn twofa_disable_body(&self, cx: &mut Context<Self>, body: Div) -> Div {
        body.child(
            div()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_TURN_OFF_TWO_STEP_VERIFICATION)),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(tr(keys::Q_PREFS_YOU_WILL_NO_LONGER_BE)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_CURRENT_PASSWORD)),
        )
        .child(
            Input::new(&self.twofa.current_password)
                .aria_label(tr(keys::Q_PREFS_CURRENT_TWO_STEP_VERIFICATION_PASSWORD))
                .content_type(InputContentType::Password)
                .h(px(40.)),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(tr(keys::Q_PREFS_SENT_SECURELY_TO_TELEGRAM)),
        )
        .child(self.twofa_forgot_link(cx))
        .child(self.twofa_form_buttons(
            cx,
            TwofaForm::Password(PasswordForm::Disable),
            tr(keys::Q_PREFS_TURN_OFF),
        ))
    }

    /// Slice A2: recovery-email form — current password + new address
    /// (`setRecoveryEmailAddress`, schema 1.8.67, line 11458).
    pub(in crate::ui) fn twofa_email_body(&self, cx: &mut Context<Self>, body: Div) -> Div {
        body.child(
            div()
                .font_semibold()
                .text_sm()
                .child(tr(keys::SETTINGS_CLOUD_PASSWORD_EMAIL_TITLE)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_CURRENT_PASSWORD)),
        )
        .child(
            Input::new(&self.twofa.current_password)
                .aria_label(tr(keys::Q_PREFS_CURRENT_TWO_STEP_VERIFICATION_PASSWORD))
                .content_type(InputContentType::Password)
                .h(px(40.)),
        )
        .child(
            div()
                .mt_1()
                .font_semibold()
                .text_sm()
                .child(tr(keys::Q_PREFS_NEW_RECOVERY_EMAIL)),
        )
        .child(
            Textarea::new(&self.twofa.email)
                .aria_label(tr(keys::Q_PREFS_RECOVERY_EMAIL_ADDRESS))
                .h(px(40.)),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(tr(keys::Q_PREFS_THE_CHANGE_STAYS_PENDING_UNTIL)),
        )
        .child(self.twofa_forgot_link(cx))
        .child(self.twofa_form_buttons(cx, TwofaForm::Email, tr(keys::SETTINGS_SAVE)))
    }

    /// Slice A2: the shared submit/back row for the 2FA forms. Submit
    /// dispatches to the password or email round-trip; back returns to
    /// the status screen without sending anything. A local validation
    /// notice renders above the buttons when a submit was refused.
    pub(in crate::ui) fn twofa_form_buttons(
        &self,
        cx: &mut Context<Self>,
        form: TwofaForm,
        submit_label: &'static str,
    ) -> Div {
        let submit_id = match form {
            TwofaForm::Password(PasswordForm::Enable) => "twofa-submit-enable",
            TwofaForm::Password(PasswordForm::Change) => "twofa-submit-change",
            TwofaForm::Password(PasswordForm::Disable) => "twofa-submit-disable",
            TwofaForm::Email => "twofa-submit-email",
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when_some(self.twofa.notice().cloned(), |this, note| {
                this.child(div().text_xs().text_color(danger()).child(note))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new(submit_id).label(submit_label).ghost().on_click(
                        cx.listener(move |this, _, window, cx| {
                            match form {
                                TwofaForm::Email => this.submit_twofa_email(window, cx),
                                TwofaForm::Password(password) => {
                                    this.submit_twofa_password(window, cx, password)
                                }
                            }
                            this.close_kit_dialog_if_done(DialogKind::TwoFa, window, cx);
                        }),
                    ))
                    .child(
                        Button::new("twofa-back")
                            .label(tr(keys::Q_PREFS_BACK))
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.goto_twofa_view(TwofaView::Status, window, cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    /// Slice A4: flip `toggleSessionCanAcceptSecretChats` for one session.
    /// Direct toggle — TGX's `EditSessionController` shows no
    /// confirmation — live only. The toggled value arrives in the
    /// authoritative list refetch; the row is never flipped
    /// optimistically.
    pub(in crate::ui) fn toggle_session_secret_chats(
        &mut self,
        session_id: i64,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = self.window_client_mut() {
            match live
                .driver
                .toggle_session_can_accept_secret_chats(session_id)
            {
                Ok(_) => self.set_note(StatusNote::silent(tr(
                    keys::Q_PREFS_UPDATING_SESSION_SETTING,
                ))),
                Err(_) => self.set_note(StatusNote::error(tr(
                    keys::Q_PREFS_COULD_NOT_UPDATE_THE_SESSION,
                ))),
            }
        }
        cx.notify();
    }

    /// Slice A4: flip `toggleSessionCanAcceptCalls` for one session — the
    /// `toggle_session_secret_chats` twin.
    pub(in crate::ui) fn toggle_session_calls(&mut self, session_id: i64, cx: &mut Context<Self>) {
        if let Some(live) = self.window_client_mut() {
            match live.driver.toggle_session_can_accept_calls(session_id) {
                Ok(_) => self.set_note(StatusNote::silent(tr(
                    keys::Q_PREFS_UPDATING_SESSION_SETTING,
                ))),
                Err(_) => self.set_note(StatusNote::error(tr(
                    keys::Q_PREFS_COULD_NOT_UPDATE_THE_SESSION,
                ))),
            }
        }
        cx.notify();
    }

    /// Slice A4: open the Connected Websites overlay. Live: guarded fetch
    /// of the authoritative `getConnectedWebsites` answer (cached state
    /// reused, in-flight fetch deduped). Demo: the fixture is already
    /// injected.
    pub(in crate::ui) fn open_websites(&mut self, cx: &mut Context<Self>) {
        if quill::agent::ui_driver::guard::refuse_hard_if_injecting(
            quill::agent::ui_driver::guard::HardSurface::Security,
        ) {
            return;
        }
        self.privacy.websites.open();
        self.open_box(DialogKind::Websites);
        // The last open's failure line goes: a cached list skips the fetch.
        if let Some(session) = self.window_session_mut() {
            session.settings.connected_websites.clear_error();
        }
        if let Some(live) = self.window_client_mut() {
            let _ = live.driver.maybe_fetch_connected_websites();
        }
        cx.notify();
    }

    /// Slice A4: close the overlay and drop any pending disconnect
    /// confirmation.
    pub(in crate::ui) fn close_websites(&mut self, cx: &mut Context<Self>) {
        self.privacy.websites.close();
        if let Some(session) = self.window_session_mut() {
            session.settings.leave_websites();
        }
        cx.notify();
    }

    /// Slice A4: refresh the list — live drops the cache so the guarded
    /// fetch refires; demo re-injects the fixture.
    pub(in crate::ui) fn refresh_websites(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.window_client_mut() {
            let _ = live.driver.refresh_connected_websites();
        } else if let Some(session) = self.window_demo_mut() {
            session.settings.connected_websites = Fetch::Ready(demo_websites());
        }
        cx.notify();
    }

    /// Slice A4: arm the disconnect confirmation for one website (TGX
    /// `TerminateWebSessionQuestion` "Disconnect %1$s?").
    pub(in crate::ui) fn begin_disconnect_website(
        &mut self,
        website_id: i64,
        cx: &mut Context<Self>,
    ) {
        self.privacy
            .websites
            .ask(WebsitesConfirm::DisconnectOne { website_id });
        cx.notify();
    }

    /// Slice A4: arm the "disconnect all websites" confirmation (TGX
    /// `DisconnectAllWebsitesHint` "Are you sure you want to disconnect
    /// all websites?").
    pub(in crate::ui) fn begin_disconnect_all_websites(&mut self, cx: &mut Context<Self>) {
        self.privacy.websites.ask(WebsitesConfirm::DisconnectAll);
        cx.notify();
    }

    /// Slice A4: drop the pending disconnect confirmation.
    pub(in crate::ui) fn cancel_websites_confirm(&mut self, cx: &mut Context<Self>) {
        self.privacy.websites.drop_confirm();
        cx.notify();
    }

    /// Slice A4: send the confirmed disconnect. Live only — the demo has
    /// no TDLib; the list refreshes from the authoritative `ok` answer,
    /// never optimistically.
    pub(in crate::ui) fn confirm_websites_disconnect(&mut self, cx: &mut Context<Self>) {
        let confirm = self.privacy.websites.take_confirm();
        if let (Some(live), Some(confirm)) = (self.window_client_mut(), confirm) {
            let result = match confirm {
                WebsitesConfirm::DisconnectOne { website_id } => {
                    live.driver.disconnect_website(website_id).map(|_| ())
                }
                WebsitesConfirm::DisconnectAll => live.driver.disconnect_all_websites().map(|_| ()),
            };
            self.set_note(match result {
                Ok(()) => StatusNote::silent(tr(keys::Q_PREFS_DISCONNECTING_WEBSITE)),
                Err(_) => StatusNote::error(tr(keys::Q_PREFS_COULD_NOT_DISCONNECT_THE_WEBSITE)),
            });
        }
        cx.notify();
    }

    /// Slice A4: the disconnect confirmation banner (the
    /// `sessions_confirm_banner` pattern) — TGX
    /// `TerminateWebSessionQuestion` "Disconnect %1$s?" /
    /// `DisconnectAllWebsitesHint` "Are you sure you want to disconnect
    /// all websites?", verbatim. (TGX's optional "Block %1$s" checkbox is
    /// out of this slice — see DECISIONS.md.)
    pub(in crate::ui) fn websites_confirm_banner(
        &self,
        confirm: WebsitesConfirm,
        websites: &[ParsedWebsite],
        mutating: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let question = match confirm {
            WebsitesConfirm::DisconnectOne { website_id } => websites
                .iter()
                .find(|w| w.id == website_id)
                .map(|w| {
                    if w.domain_name.trim().is_empty() {
                        tr(keys::Q_PREFS_DISCONNECT_THIS_WEBSITE).to_string()
                    } else {
                        tr_with(
                            keys::Q_PREFS_DISCONNECT,
                            &[("trim", (w.domain_name.trim()))],
                        )
                    }
                })
                .unwrap_or_else(|| tr(keys::Q_PREFS_DISCONNECT_THIS_WEBSITE).to_string()),
            WebsitesConfirm::DisconnectAll => tr(keys::Q_PREFS_ARE_YOU_SURE_YOU_WANT).to_string(),
        };
        div()
            .id("websites-confirm")
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(danger())
            .bg(danger_bg())
            .child(
                div()
                    .text_sm()
                    .font_medium()
                    .text_color(danger())
                    .child(question),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("websites-confirm-cancel")
                            .label(tr(keys::CANCEL))
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_websites_confirm(cx);
                            })),
                    )
                    .child(
                        Button::new("websites-confirm-disconnect")
                            .label(if mutating {
                                tr(keys::Q_PREFS_WORKING)
                            } else {
                                tr(keys::SETTINGS_DISCONNECT)
                            })
                            .danger()
                            .disabled(mutating)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_websites_disconnect(cx);
                            })),
                    ),
            )
    }

    /// Slice A4: one website row — domain title, browser · platform,
    /// logged-in date, IP · location · last active; a Disconnect button
    /// (TGX `SettingsWebsitesController` row content; the bot username
    /// subtext needs a users-cache lookup — out of this slice).
    pub(in crate::ui) fn website_row(
        &self,
        w: &ParsedWebsite,
        mutating: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut sub = Vec::new();
        if !w.browser.trim().is_empty() {
            sub.push(w.browser.clone());
        }
        if !w.platform.trim().is_empty() {
            sub.push(w.platform.clone());
        }
        let mut meta = Vec::new();
        if w.log_in_date > 0 {
            meta.push(tr_with(
                keys::Q_PREFS_LOGGED_IN_2,
                &[(
                    "log_in_date",
                    &(format_session_last_active(w.log_in_date)).to_string(),
                )],
            ));
        }
        if !w.ip_address.is_empty() {
            meta.push(w.ip_address.clone());
        }
        if !w.location.is_empty() {
            meta.push(w.location.clone());
        }
        meta.push(tr_with(
            keys::Q_PREFS_LAST_ACTIVE,
            &[(
                "last_active_date",
                &(format_session_last_active(w.last_active_date)).to_string(),
            )],
        ));
        sub.push(meta.join(" · "));
        let title = if w.domain_name.trim().is_empty() {
            tr(keys::Q_PREFS_UNKNOWN_WEBSITE).to_string()
        } else {
            w.domain_name.clone()
        };
        let website_id = w.id;
        div()
            .id(format!("website-row-{website_id}"))
            .flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_medium().child(title))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(sub.join("\n")),
                    ),
            )
            .child(
                // TGX `DisconnectWebsiteAction` "Disconnect Website".
                div().flex_shrink_0().child(
                    Button::new(format!("disconnect-website-{website_id}"))
                        .label(tr(keys::SETTINGS_DISCONNECT))
                        .small()
                        .custom(quiet_danger(cx))
                        .disabled(mutating)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.begin_disconnect_website(website_id, cx);
                        })),
                ),
            )
            .into_any_element()
    }
}
