//! Conference calls in the call window (docs/decisions/tgcalls-conference-calls.md):
//! - "Add People" in an established 1:1 call opens tdesktop's invite box
//!   (`ui::call_add_people`); either way the call moves into a new
//!   conference call.
//! - An incoming conference invitation rings in the call window as
//!   tdesktop's `conferenceInvite()` call does: "Telegram Group Call",
//!   who else joined, Decline or Join.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::call_panel::{CallPhase, CallSnap};
use super::link_info_boxes::finish;
use super::screen_chooser::bold_marked;
use super::shell::{DialogKind, QuillShell};
use crate::ui::status_note::StatusNote;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::Dialog;
use gpui_kit::*;
use quill::lang::{keys, tr, tr_with, trn_with};
use quill::state::{CallSummary, Session};

/// The call window's key for a ringing invitation: never a call id (those
/// are positive), and stable for the invitation's chat and message, so
/// two invitations from different chats with the same server message id
/// get different windows.
pub(super) fn ringing_invite_key(session: &Session) -> Option<i32> {
    let invite = session.calls.conference_invite.as_ref()?;
    Some(invite_key(invite.chat_id.0, invite.message_id.0))
}

/// A negative 31-bit mix of the chat and message ids (FNV-1a over both).
fn invite_key(chat_id: i64, message_id: i64) -> i32 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in chat_id
        .to_le_bytes()
        .into_iter()
        .chain(message_id.to_le_bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let folded = (hash ^ (hash >> 32)) & 0x3fff_ffff;
    -i32::try_from(folded).unwrap_or(0) - 1
}

/// The ended call's summary the call window shows: only while no call
/// goes on and no invitation rings. What happens now outranks an older
/// call's end screen (tdesktop shows the invitation as a new call).
pub(super) fn shown_call_summary(session: &Session) -> Option<&CallSummary> {
    if session.calls.active_call.is_some() || session.calls.conference_invite.is_some() {
        return None;
    }
    session.calls.summary.as_ref()
}

/// tdesktop `lng_confcall_already_joined_*`: up to three names, then a
/// count.
fn joined_line(names: &[String]) -> Option<String> {
    let name = |index: usize| names.get(index).map(String::as_str).unwrap_or_default();
    Some(match names.len() {
        0 => return None,
        1 => tr_with(keys::CONFCALL_ALREADY_JOINED_ONE, &[("user", name(0))]),
        2 => tr_with(
            keys::CONFCALL_ALREADY_JOINED_TWO,
            &[("user", name(0)), ("other", name(1))],
        ),
        3 => tr_with(
            keys::CONFCALL_ALREADY_JOINED_THREE,
            &[("user", name(0)), ("other", name(1)), ("third", name(2))],
        ),
        count => trn_with(
            keys::CONFCALL_ALREADY_JOINED_MANY,
            count - 2,
            &[("user", name(0)), ("other", name(1))],
        ),
    })
}

impl QuillApp {
    fn user_name(&self, user_id: i64) -> String {
        self.session()
            .and_then(|session| session.user(user_id))
            .map(|user| user.display_name())
            .unwrap_or_else(|| tr(keys::Q_OPS_TELEGRAM_USER).into())
    }

    /// The call window for the ringing invitation.
    pub(super) fn conference_invite_snapshot(&mut self) -> Option<CallSnap> {
        let session = self.session()?;
        let invite = session.calls.conference_invite.clone()?;
        let photo = session.user_photo_path(invite.user_id).and_then(|path| {
            quill::local_path::sandboxed_display_path(path, &self.media_display_roots())
        });
        let others: Vec<String> = invite
            .others
            .iter()
            .map(|user_id| self.user_name(*user_id))
            .collect();
        let name = self.user_name(invite.user_id);
        Some(CallSnap {
            user_id: invite.user_id,
            is_video: invite.is_video,
            joined_line: joined_line(&others).or_else(|| {
                Some(tr_with(
                    keys::CONFCALL_JOIN_TEXT_INVITER,
                    &[("user", &name)],
                ))
            }),
            name,
            photo,
            phase: CallPhase::ConferenceInvite,
            status: super::call_panel::CallStatusLine::Steady(
                tr(keys::CALL_STATUS_GROUP_INVITE).into(),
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
        })
    }

    /// Join the ringing invitation.
    pub(super) fn accept_conference_invite(&mut self, cx: &mut Context<Self>) {
        let Some(invite) = self
            .session()
            .and_then(|session| session.calls.conference_invite.clone())
        else {
            return;
        };
        self.accept_group_call_invitation(invite.chat_id, invite.message_id, cx);
    }

    /// Decline the ringing invitation.
    pub(super) fn decline_conference_invite(&mut self, cx: &mut Context<Self>) {
        let Some(invite) = self
            .session()
            .and_then(|session| session.calls.conference_invite.clone())
        else {
            return;
        };
        self.decline_group_call_invitation(invite.chat_id, invite.message_id, cx);
    }

    /// The toast with how "Add People"'s invitations went, once all have
    /// answered (tdesktop `Panel::migrationInviteUsers`); a click
    /// dismisses it.
    pub(super) fn conference_invite_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session()?;
        let current = session.calls.active_group_call.as_ref()?.id;
        let results = session
            .calls
            .invite_results()
            .filter(|r| r.is_done() && r.group_call_id == current)?;
        let text = quill::state::conference_invite_toast(results, |user_id| {
            session
                .user(user_id)
                .map(|user| user.first_name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| self.user_name(user_id))
        });
        if text.is_empty() {
            return None;
        }
        Some(
            div()
                .id("conference-invite-toast")
                .mx(px(16.))
                .mb(px(8.))
                .p(px(10.))
                .rounded(px(10.))
                // tdesktop `toastBg`: black at 0xb2.
                .bg(hsla(0., 0., 0., 0xb2 as f32 / 255.))
                .text_size(px(13.))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(live) = this.clients.live.as_mut() {
                        live.driver.session.calls.clear_invite_results();
                    } else if let Some(session) = this.clients.demo.as_deref_mut() {
                        session.calls.clear_invite_results();
                    }
                    cx.notify();
                }))
                .child(bold_marked(&text))
                .into_any_element(),
        )
    }

    /// A conference call's link in the invite panel, with "Copy Link"
    /// (tdesktop's invite box for a conference starts with the link).
    pub(super) fn conference_link_row(
        &self,
        call: &quill::state::ActiveGroupCall,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !call.is_conference() || call.invite_link.is_empty() {
            return None;
        }
        let link = call.invite_link.clone();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(tr(keys::CONFCALL_LINK_TITLE)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(div().text_sm().truncate().child(link.clone()))
                        .child(
                            Button::new("conference-copy-link")
                                .label(tr(keys::GROUP_INVITE_COPY))
                                .ghost()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                                    this.set_note(StatusNote::silent(tr(
                                        super::group_call_share::LINK_COPIED,
                                    )));
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The invite panel was closed: a conference's "Share link" is done.
    pub(super) fn close_conference_link(&mut self) {
        if let Some(conference) = self
            .clients
            .live
            .as_mut()
            .and_then(|live| live.driver.session.calls.active_group_call.as_mut())
            .and_then(|call| call.conference.as_mut())
        {
            conference.close_link();
        }
    }
}

impl QuillApp {
    /// "Join Group Call" on a conference call's link.
    fn join_conference_link(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.call_boxes.conference_link.take() else {
            return;
        };
        match self.clients.live.as_mut() {
            Some(live) => {
                if live.driver.join_conference_link(link).is_err() {
                    self.set_note(StatusNote::error(tr(
                        keys::Q_AV_COULDNT_JOIN_THE_VOICE_CHAT,
                    )));
                }
            }
            None => self.set_note(StatusNote::info(tr(keys::Q_AV_VOICE_CHATS_NEED_A_LIVE))),
        }
        cx.notify();
    }

    /// tdesktop's confirmation for a call link (`lng_confcall_join_*`).
    pub(super) fn build_conference_link_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::ConferenceLink, |this, _, cx| {
                this.call_boxes.conference_link = None;
                cx.notify();
            });
        app.update(cx, |_, cx| {
            let body = div()
                .id("conference-link-text")
                .text_sm()
                .child(tr(keys::CONFCALL_JOIN_TEXT))
                .into_any_element();
            let footer = div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("conference-link-cancel")
                        .label(tr(keys::CALL_CANCEL))
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.call_boxes.conference_link = None;
                            this.close_kit_dialog_if_done(DialogKind::ConferenceLink, window, cx);
                        })),
                )
                .child(
                    Button::new("conference-link-join")
                        .label(tr(keys::CONFCALL_JOIN_BUTTON))
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.join_conference_link(cx);
                            this.close_kit_dialog_if_done(DialogKind::ConferenceLink, window, cx);
                        })),
                )
                .into_any_element();
            finish(
                dialog,
                tr(keys::CONFCALL_JOIN_TITLE),
                body,
                footer,
                on_close,
            )
        })
    }
}

crate::ui::shell::register_dialogs! {
    /// A conference call's link: join it?
    ConferenceLink => DialogSpec::new(
        2961,
        |app| app.call_boxes.conference_link.is_some(),
        QuillApp::build_conference_link_dialog,
    )
    .close(|app, _, cx| {
            app.call_boxes.conference_link = None;
            cx.notify();
        }),
}

/// A conference call's encryption under its title (tdesktop
/// `lng_confcall_e2e_badge_small` and the emoji it shows once verified):
/// the four emoji every participant should see the same.
pub(super) fn e2e_badge(call: &quill::state::ActiveGroupCall) -> Option<AnyElement> {
    if !call.is_conference() {
        return None;
    }
    let emojis = call
        .verification
        .as_ref()
        .map(|state| state.emojis.clone())
        .unwrap_or_default();
    let tip: SharedString = tr(keys::CONFCALL_E2E_ABOUT).into();
    let pill = div()
        .id("conference-e2e")
        .mt(px(4.))
        .px(px(8.))
        .py(px(2.))
        .rounded_full()
        .bg(crate::ui::app_theme::call_chrome::pill())
        .flex()
        .gap(px(4.))
        .text_size(px(12.))
        .text_color(crate::ui::app_theme::call_chrome::text())
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        });
    let pill = if emojis.is_empty() {
        pill.child(tr(keys::CONFCALL_E2E_BADGE_SMALL))
    } else {
        pill.children(emojis.into_iter().map(|emoji| div().child(emoji)))
    };
    Some(pill.into_any_element())
}

/// tdesktop's `**bold**` count in "already joined", as on its panel.
pub(super) fn joined_line_element(line: &str) -> Div {
    bold_marked(line)
}

#[cfg(test)]
mod tests {
    use super::{invite_key, joined_line};

    /// Two invitations with the same server message id from different
    /// chats open different windows; neither key can be a call id.
    #[test]
    fn an_invitation_key_names_its_chat_and_message() {
        let message = 7 << 20;
        let first = invite_key(41, message);
        assert_ne!(first, invite_key(42, message));
        assert_ne!(first, invite_key(41, 8 << 20));
        assert_eq!(first, invite_key(41, message), "stable while it rings");
        for (chat, message) in [(41, message), (i64::MIN, 0), (-1, i64::MAX), (0, 0)] {
            assert!(invite_key(chat, message) < 0);
        }
    }

    #[test]
    fn up_to_three_names_then_a_count() {
        let names = |n: usize| (0..n).map(|i| format!("P{i}")).collect::<Vec<_>>();
        assert_eq!(joined_line(&names(0)), None);
        assert_eq!(
            joined_line(&names(1)).as_deref(),
            Some("P0 already joined this call.")
        );
        assert_eq!(
            joined_line(&names(3)).as_deref(),
            Some("P0, P1 and P2 already joined this call.")
        );
        assert_eq!(
            joined_line(&names(5)).as_deref(),
            Some("P0, P1 and **3** other people already joined this call.")
        );
    }
}
