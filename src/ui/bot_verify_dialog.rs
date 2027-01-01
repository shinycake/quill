//! "Verify accounts" for the owner of a bot that can verify others (Telegram
//! Desktop `MakeVerifyPeersBox`, `boxes/peers/verify_peers_box.cpp`): a list
//! of chats; picking one confirms verifying it with the bot, with an optional
//! description when the bot may customise it, or removing the verification
//! the bot already gave. Rules and requests: `quill::bot_verification`.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::pressable::action_row;
use super::shell::{DialogKind, QuillShell};
use crate::ui::status_note::StatusNote;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::*;
use gpui_kit::*;
use quill::bot_verification::{
    DESCRIPTION_LIMIT_DEFAULT, VerifyTarget, description_to_send, verified_by_bot,
};
use quill::ids::RequestId;
use quill::lang::{keys, tr, tr_with};
use quill::state::ChatSummary;
use quill::telegram::envelope::ChatKind;
use quill::telegram::requests::MessageSenderRef;
use std::cell::Cell;
use std::rc::Rc;

/// Chats the list shows at most (the list is the loaded chat list).
const LIST_LIMIT: usize = 80;

/// What a confirm step does for its chat.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Verify,
    Remove,
}

/// Where the box is. Every stage has a way out: the answer, a refusal, Back
/// or Close, the account going away (`DialogUi` is replaced whole).
#[derive(Clone, PartialEq, Eq)]
enum Step {
    Pick,
    Add(i64),
    Remove(i64),
    /// The request is out as `request`; its answer (taken from the
    /// session's acks) returns to the list, its refusal to `Refused`.
    Sending {
        request: RequestId,
        chat: i64,
        act: Act,
    },
    /// TDLib refused: the confirm step again, with the reason.
    Refused {
        chat: i64,
        act: Act,
        reason: String,
    },
}

impl Step {
    /// The step after the answer to what `Sending` sent for `chat`.
    fn answered(chat: i64, act: Act, answer: quill::state::Answer) -> Self {
        match answer {
            quill::state::Answer::Done => Self::Pick,
            quill::state::Answer::Failed(reason) => Self::Refused { chat, act, reason },
        }
    }
}

pub(super) struct BotVerifyDialog {
    bot_id: i64,
    step: Step,
    input: Entity<TextareaState>,
}

/// Who a chat row verifies: the user, or the supergroup or channel chat.
fn sender_for(chat: &ChatSummary) -> Option<(MessageSenderRef, VerifyTarget)> {
    match chat.kind {
        ChatKind::Private { user_id } => {
            Some((MessageSenderRef::User(user_id.0), VerifyTarget::User))
        }
        ChatKind::Supergroup { is_channel, .. } => Some((
            MessageSenderRef::Chat(chat.id.0),
            if is_channel {
                VerifyTarget::Channel
            } else {
                VerifyTarget::Group
            },
        )),
        _ => None,
    }
}

impl QuillApp {
    /// The profile row shown only for a bot the viewer can verify with.
    pub(super) fn bot_verify_accounts_row(
        &self,
        bot_id: i64,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let params = self.window_session()?.bot_verification_parameters(bot_id)?;
        if !quill::bot_verification::offers_verify_accounts(Some(params)) {
            return None;
        }
        Some(
            action_row(
                "info-panel-verify-accounts",
                Some(IconName::BadgeCheck),
                tr(keys::MANAGE_PEER_BOT_VERIFY),
                false,
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_bot_verify(bot_id, window, cx);
            }))
            .into_any_element(),
        )
    }

    /// The bot's default description, what each pick's field starts with.
    fn bot_verify_default_description(&self, bot_id: i64) -> String {
        self.window_session()
            .and_then(|s| s.bot_verification_parameters(bot_id))
            .map(|p| p.default_description.clone())
            .unwrap_or_default()
    }

    fn open_bot_verify(&mut self, bot_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.bot_verify_default_description(bot_id);
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr(keys::Q_MEDIA_DESCRIPTION_OPTIONAL))
                .auto_grow(1, 3)
                .submit_on_enter(false)
        });
        input.update(cx, |input, cx| input.set_value(placeholder, window, cx));
        self.dialogs.bot_verify_dialog = Some(BotVerifyDialog {
            bot_id,
            step: Step::Pick,
            input,
        });
        self.open_box(DialogKind::BotVerify);
        cx.notify();
    }

    fn close_bot_verify(&mut self, cx: &mut Context<Self>) {
        self.forget_bot_verify_request();
        self.dialogs.bot_verify_dialog = None;
        cx.notify();
    }

    /// Nothing waits for the box's request any more (Back, Close): its
    /// answer is dropped.
    fn forget_bot_verify_request(&mut self) {
        let Some(BotVerifyDialog {
            step: Step::Sending { request, .. },
            ..
        }) = self.dialogs.bot_verify_dialog.as_ref()
        else {
            return;
        };
        let request = *request;
        if let Some(live) = self.window_client_mut() {
            live.driver.session.acks.forget(request);
        }
    }

    /// Each frame of the window hosting the box: the answer of its request
    /// returns the box to the list, a refusal puts the reason on the
    /// confirm step.
    pub(super) fn pump_bot_verify(&mut self, cx: &mut Context<Self>) {
        let Some(BotVerifyDialog {
            step: Step::Sending { request, chat, act },
            ..
        }) = self.dialogs.bot_verify_dialog.as_ref()
        else {
            return;
        };
        let (request, chat, act) = (*request, *chat, *act);
        let answer = self
            .window_client_mut()
            .map(|live| live.driver.session.acks.take(request));
        let next = match answer {
            // The client went away: nothing can answer.
            None => Step::Pick,
            Some(None) => return,
            Some(Some(answer)) => Step::answered(chat, act, answer),
        };
        if let Some(dialog) = self.dialogs.bot_verify_dialog.as_mut() {
            dialog.step = next;
        }
        cx.notify();
    }

    /// Move the box to `step`. Each Add starts from the bot's default
    /// description (tdesktop makes the confirm box per pick): the text
    /// typed for one chat is never sent for the next.
    fn set_bot_verify_step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot_id) = self.dialogs.bot_verify_dialog.as_ref().map(|d| d.bot_id) else {
            return;
        };
        self.forget_bot_verify_request();
        let default = self.bot_verify_default_description(bot_id);
        if let Some(dialog) = self.dialogs.bot_verify_dialog.as_mut() {
            if matches!(step, Step::Add(_)) {
                dialog
                    .input
                    .update(cx, |input, cx| input.set_value(default, window, cx));
            }
            dialog.step = step;
        }
        cx.notify();
    }

    /// Loaded users and channels to pick from, in chat-list order.
    fn bot_verify_candidates(&self, bot_id: i64) -> Vec<(i64, String, bool)> {
        let Some(session) = self.window_session() else {
            return Vec::new();
        };
        let params = session.bot_verification_parameters(bot_id);
        session
            .local_search_chats("")
            .into_iter()
            .filter(|chat| sender_for(chat).is_some())
            // The bot itself and the viewer are not offered.
            .filter(|chat| {
                !matches!(chat.kind, ChatKind::Private { user_id }
                    if user_id.0 == bot_id || Some(user_id.0) == session.my_user_id)
            })
            .take(LIST_LIMIT)
            .map(|chat| {
                let status_icon = match chat.kind {
                    ChatKind::Private { user_id } => session
                        .user(user_id.0)
                        .map(|u| u.verification.bot_icon)
                        .unwrap_or(0),
                    ChatKind::Supergroup { supergroup_id, .. } => session
                        .groups
                        .supergroup_verification
                        .get(&supergroup_id)
                        .map(|v| v.bot_icon)
                        .unwrap_or(0),
                    _ => 0,
                };
                (
                    chat.id.0,
                    chat.title.clone(),
                    verified_by_bot(bot_id, params, None, status_icon),
                )
            })
            .collect()
    }

    /// Send the verification (or its removal) for the picked chat. `true`:
    /// the box goes back to the list; `false`: it stays (the description is
    /// not sendable, or the request is out and the box waits for it).
    fn submit_bot_verify(&mut self, remove: bool, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.dialogs.bot_verify_dialog.as_ref() else {
            return true;
        };
        let (Step::Add(chat_id) | Step::Remove(chat_id) | Step::Refused { chat: chat_id, .. }) =
            dialog.step
        else {
            return false;
        };
        let bot_id = dialog.bot_id;
        let typed = dialog.input.read(cx).value().to_string();
        let Some(session) = self.window_session() else {
            return true;
        };
        let Some((sender, target)) = session.chats.get(&chat_id).and_then(sender_for) else {
            return true;
        };
        let name = session
            .chats
            .get(&chat_id)
            .map(|c| c.title.clone())
            .unwrap_or_default();
        let description = if remove {
            String::new()
        } else {
            let Some(params) = session.bot_verification_parameters(bot_id) else {
                return true;
            };
            match description_to_send(params, &typed, DESCRIPTION_LIMIT_DEFAULT) {
                Ok(text) => text,
                // The dialog shows the counter in red and keeps the button off.
                Err(_) => return false,
            }
        };
        let Some(live) = self.window_client_mut() else {
            self.set_note(StatusNote::info(tr(
                keys::Q_MEDIA_DEMO_MODE_VERIFYING_NEEDS_A,
            )));
            cx.notify();
            return true;
        };
        let sent = if remove {
            live.driver.remove_bot_verification(bot_id, sender)
        } else {
            live.driver
                .set_bot_verification(bot_id, sender, &description)
        };
        let request = sent.as_ref().ok().copied();
        if let Some(request) = request {
            live.driver.session.acks.expect(request);
            if let Some(dialog) = self.dialogs.bot_verify_dialog.as_mut() {
                dialog.step = Step::Sending {
                    request,
                    chat: chat_id,
                    act: if remove { Act::Remove } else { Act::Verify },
                };
            }
        }
        self.set_note(match (sent, remove) {
            (Ok(_), false) => StatusNote::silent(tr_with(
                keys::Q_MEDIA_VERIFYING_AS_A,
                &[("name", &name.to_string()), ("noun", (target.noun()))],
            )),
            (Ok(_), true) => StatusNote::silent(tr_with(
                keys::Q_MEDIA_REMOVING_THE_VERIFICATION_FROM,
                &[("name", &name.to_string())],
            )),
            (Err(_), _) => StatusNote::error(tr(keys::Q_MEDIA_COULD_NOT_SEND_THE_VERIFICATION)),
        });
        cx.notify();
        request.is_none()
    }

    pub(super) fn build_bot_verify_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::BotVerify, |this, _, cx| {
                this.close_bot_verify(cx);
            });
        app.update(cx, |this, cx| {
            let Some(state) = this.dialogs.bot_verify_dialog.as_ref() else {
                return dialog.on_close(on_close);
            };
            let (bot_id, step, input) = (state.bot_id, state.step.clone(), state.input.clone());
            let muted = cx.theme().muted_foreground;
            let (title, body, footer) = match step {
                Step::Pick => {
                    let mut list = div().flex().flex_col().gap_0p5().child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .pb_1()
                            .child(tr(keys::Q_MEDIA_CHOOSE_A_USER_CHANNEL_OR)),
                    );
                    let candidates = this.bot_verify_candidates(bot_id);
                    if candidates.is_empty() {
                        list = list.child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .child(tr(keys::Q_MEDIA_NO_CHATS_LOADED_YET)),
                        );
                    }
                    for (id, name, verified) in candidates {
                        let label = if verified {
                            tr_with(keys::Q_MEDIA_VERIFIED, &[("name", &name.to_string())])
                        } else {
                            name
                        };
                        list = list.child(
                            action_row(
                                ("bot-verify-chat", id.unsigned_abs()),
                                verified.then_some(IconName::BadgeCheck),
                                label,
                                false,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.set_bot_verify_step(
                                        if verified {
                                            Step::Remove(id)
                                        } else {
                                            Step::Add(id)
                                        },
                                        window,
                                        cx,
                                    );
                                    window.refresh();
                                },
                            )),
                        );
                    }
                    let footer = div().flex().justify_end().child(
                        Button::new("bot-verify-done")
                            .label(tr(keys::BOX_DONE))
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_bot_verify(cx);
                                this.close_kit_dialog_if_done(DialogKind::BotVerify, window, cx);
                            })),
                    );
                    (
                        tr(keys::MANAGE_PEER_BOT_VERIFY),
                        list.into_any_element(),
                        footer,
                    )
                }
                Step::Add(chat_id)
                | Step::Remove(chat_id)
                | Step::Sending { chat: chat_id, .. }
                | Step::Refused { chat: chat_id, .. } => {
                    let remove = match &step {
                        Step::Remove(_) => true,
                        Step::Sending { act, .. } | Step::Refused { act, .. } => {
                            *act == Act::Remove
                        }
                        _ => false,
                    };
                    let sending = matches!(step, Step::Sending { .. });
                    let refusal = match &step {
                        Step::Refused { reason, .. } => Some(reason.clone()),
                        _ => None,
                    };
                    let chat = this.window_session().and_then(|s| s.chats.get(&chat_id));
                    let name = chat.map(|c| c.title.clone()).unwrap_or_default();
                    let target = chat
                        .and_then(sender_for)
                        .map_or(VerifyTarget::User, |(_, target)| target);
                    let params = this
                        .window_session()
                        .and_then(|s| s.bot_verification_parameters(bot_id))
                        .cloned();
                    let org = params
                        .as_ref()
                        .map(|p| p.organization_name.clone())
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| tr(keys::Q_MEDIA_YOUR_ORGANIZATION).into());
                    let custom = params
                        .as_ref()
                        .is_some_and(|p| p.can_set_custom_description);
                    let typed_len = input.read(cx).value().chars().count();
                    let too_long = custom && typed_len > DESCRIPTION_LIMIT_DEFAULT;
                    let text = if remove {
                        tr_with(
                            keys::Q_MEDIA_REMOVE_THE_VERIFICATION_OF_GIVEN,
                            &[("name", &name.to_string()), ("org", &org.to_string())],
                        )
                    } else {
                        tr_with(
                            keys::Q_MEDIA_VERIFY_NAME_AS_A_ON_BEHALF,
                            &[
                                ("name", &name.to_string()),
                                ("noun", target.noun()),
                                ("org", &org.to_string()),
                            ],
                        )
                    };
                    let mut body = div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(div().text_sm().child(text));
                    if custom && !remove && !sending {
                        body = body
                            .child(
                                Textarea::new(&input)
                                    .aria_label(tr(keys::Q_MEDIA_VERIFICATION_DESCRIPTION)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if too_long { cx.theme().danger } else { muted })
                                    .child(tr_with(
                                        keys::Q_MEDIA_DESCRIPTION_LIMIT_SHOWN_ON,
                                        &[
                                            ("typed", &typed_len.to_string()),
                                            ("limit", &DESCRIPTION_LIMIT_DEFAULT.to_string()),
                                            ("name", &name.to_string()),
                                        ],
                                    )),
                            );
                    }
                    if sending {
                        body = body.child(div().text_xs().text_color(muted).child(if remove {
                            tr_with(
                                keys::Q_MEDIA_REMOVING_THE_VERIFICATION_FROM,
                                &[("name", &name.to_string())],
                            )
                        } else {
                            tr_with(
                                keys::Q_MEDIA_VERIFYING_AS_A,
                                &[("name", &name.to_string()), ("noun", target.noun())],
                            )
                        }));
                    }
                    if let Some(reason) = refusal {
                        body =
                            body.child(div().text_xs().text_color(cx.theme().danger).child(reason));
                    }
                    let footer = div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("bot-verify-back")
                                .label(tr(keys::Q_MEDIA_BACK))
                                .ghost()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_bot_verify_step(Step::Pick, window, cx);
                                    window.refresh();
                                })),
                        )
                        .child({
                            let button = Button::new("bot-verify-submit")
                                .label(if remove {
                                    tr(keys::BOT_VERIFY_REMOVE_SUBMIT)
                                } else {
                                    target.title()
                                })
                                .disabled(too_long || sending);
                            let button = if remove {
                                button.danger()
                            } else {
                                button.primary()
                            };
                            button.on_click(cx.listener(move |this, _, window, cx| {
                                if this
                                    .dialogs
                                    .bot_verify_dialog
                                    .as_ref()
                                    .is_some_and(|d| matches!(d.step, Step::Sending { .. }))
                                {
                                    return;
                                }
                                if this.submit_bot_verify(remove, cx) {
                                    this.set_bot_verify_step(Step::Pick, window, cx);
                                    window.refresh();
                                }
                            }))
                        });
                    (
                        if remove {
                            tr(keys::BOT_VERIFY_REMOVE_TITLE)
                        } else {
                            target.title()
                        },
                        body.into_any_element(),
                        footer,
                    )
                }
            };
            let content = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(body)
                .child(footer)
                .into_any_element();
            let content = Rc::new(Cell::new(Some(content)));
            dialog
                .overlay(true)
                .title(crate::ui::shell::dialog_title(title))
                .content(crate::ui::shell::scrollable_dialog_content(
                    move |slot, _, _| {
                        let body = content.take().unwrap_or_else(|| div().into_any_element());
                        slot.child(body)
                    },
                ))
                .on_close(on_close)
        })
    }
}

crate::ui::shell::register_dialogs! {
    BotVerify => DialogSpec::new(
        5410,
        |app| app.dialogs.bot_verify_dialog.is_some(),
        QuillApp::build_bot_verify_dialog,
    )
    .close(|app, _, cx| app.close_bot_verify(cx)),
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "bot_verify_dialog_tests.rs"]
mod tests;
