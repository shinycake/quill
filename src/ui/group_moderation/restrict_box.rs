//! The Restrict / Ban box: what it starts from, its submit and how it
//! draws.
#![deny(clippy::indexing_slicing)]

use super::super::app::QuillApp;
use super::super::groups::{CHAT_PERMISSION_LABELS, chat_permission_get, chat_permission_set};
use super::super::scheduled::{new_date_time_picker, picked_unix};
use super::super::shell::{DialogKind, QuillShell};
use super::super::*;
use super::restrict_narrow::{ByWidth, more_below_fade};
use crate::ui::dialogs::RestrictStep;
use crate::ui::status_note::StatusNote;
use crate::ui::wall_clock::WallClock;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::date_picker::DatePicker;
use gpui_kit::component::dialog::{Dialog, DialogContent};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::*;
use gpui_kit::*;
use quill::ids::ChatId;
use quill::lang::{keys, tr, tr_with};
use quill::moderation::{
    MIN_RESTRICT_SECS, RestrictUntil, UntilError, is_muted_entirely, restriction_takes_away,
    set_muted_entirely, validate_restrict_until,
};
use quill::moderation_exceptions::initial_until;
use quill::state::{BoxLookup, RefusalShownIn, SubmitView};
use quill::telegram::envelope::{ChannelMemberStatus, ChatPermissions, ParsedChatMember};

/// The duration at `index` of the tabs.
fn until_choice(index: usize) -> RestrictUntil {
    match index {
        0 => RestrictUntil::Forever,
        1 => RestrictUntil::Day,
        2 => RestrictUntil::Week,
        3 => RestrictUntil::Month,
        _ => RestrictUntil::Custom(0),
    }
}

/// The box's scrolling body, with the fade that says it goes on.
fn tracked_content(
    body: AnyElement,
    scroll: ScrollHandle,
) -> impl Fn(DialogContent, &mut Window, &mut App) -> DialogContent {
    let slot = std::rc::Rc::new(std::cell::Cell::new(Some(body)));
    let area = crate::ui::shell::scrollable_dialog_content_tracked(
        Some(scroll.clone()),
        move |c, _, _| c.child(slot.take().unwrap_or_else(|| div().into_any_element())),
    );
    move |content, window, cx| area(content, window, cx).child(more_below_fade(scroll.clone()))
}

impl QuillApp {
    /// Slice G1: open the restrict/ban dialog. A restriction starts from
    /// what the person is now: their own rights and end date when they have
    /// one (tdesktop `EditRestrictedBox` with the old rights), else the
    /// group's permissions. A ban needs no permissions.
    pub(in crate::ui) fn open_restrict_dialog(
        &mut self,
        chat_id: ChatId,
        user_id: i64,
        ban: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let defaults = self.group_permissions(chat_id);
        self.admin.restrict_dialog = Some(RestrictDialog::new(
            window, cx, chat_id, user_id, ban, defaults,
        ));
        if !ban {
            // What a current member list holds is only a preview: a change
            // another moderator made never reaches it, so TDLib is asked
            // every time.
            let held = self
                .session()
                .and_then(|session| session.groups.held_member(chat_id.0, user_id))
                .cloned();
            if let Some(member) = &held {
                self.show_restrict_status(member, window, cx);
            }
            match held {
                // The offline demos have nobody to ask (and nowhere to save).
                Some(member) if self.live.is_none() => {
                    if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
                        dialog.start = RestrictStart::Ready(member.status());
                    }
                }
                _ => self.ask_restrict_start(),
            }
        }
        self.open_box(DialogKind::Restrict);
        cx.notify();
    }

    fn group_permissions(&self, chat_id: ChatId) -> ChatPermissions {
        self.session()
            .and_then(|session| session.chats.get(&chat_id.0))
            .and_then(|chat| chat.permissions)
            .unwrap_or_else(ChatPermissions::all)
    }

    /// The box shows what `member` is: their own rights and end date, else
    /// the group's permissions. Replaces whatever a preview showed.
    fn show_restrict_status(
        &mut self,
        member: &ParsedChatMember,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = WallClock::of(cx).now();
        let Some(chat_id) = self.admin.restrict_dialog.as_ref().map(|d| d.chat_id) else {
            return;
        };
        let defaults = self.group_permissions(chat_id);
        let restriction = member.restriction();
        let until =
            restriction.map_or(RestrictUntil::Forever, |r| initial_until(r.until_date, now));
        let custom = match until {
            RestrictUntil::Custom(unix) => unix,
            _ => now + 86_400,
        };
        let custom = new_date_time_picker(window, cx, custom, 366 * 86_400);
        if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
            dialog.permissions = restriction.map_or(defaults, |r| r.permissions);
            dialog.until = until;
            dialog.custom = custom;
        }
        cx.notify();
    }

    /// The box can be edited once TDLib has said what the person is.
    fn restrict_editable(&self) -> bool {
        self.admin
            .restrict_dialog
            .as_ref()
            .is_some_and(|dialog| matches!(dialog.start, RestrictStart::Ready(_)))
    }

    /// Ask TDLib what the person is; also the box's Retry.
    fn ask_restrict_start(&mut self) {
        let Some((chat_id, user_id)) = self
            .admin
            .restrict_dialog
            .as_ref()
            .map(|dialog| (dialog.chat_id, dialog.user_id))
        else {
            return;
        };
        let start = match self.live.as_mut() {
            Some(live) => match live.driver.look_up_member_for_restriction(chat_id, user_id) {
                Ok(request) => RestrictStart::Asking(request),
                Err(_) => RestrictStart::Failed(tr(keys::Q_PEOPLE_ACTION_FAILED).to_string()),
            },
            None => {
                RestrictStart::Failed(tr(keys::Q_PEOPLE_MEMBER_ACTIONS_NEED_A_LIVE).to_string())
            }
        };
        if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
            dialog.start = start;
        }
    }

    /// The box's lookup answered. Runs on a frame, which has the window the
    /// date picker needs.
    pub(in crate::ui) fn restrict_box_upkeep(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(RestrictStart::Asking(request)) =
            self.admin.restrict_dialog.as_ref().map(|d| &d.start)
        else {
            return;
        };
        let request = *request;
        let Some(session) = self.live.as_mut().map(|live| &mut live.driver.session) else {
            return;
        };
        if !matches!(&session.groups.box_lookup, BoxLookup::Answered(id, _) if *id == request) {
            return;
        }
        let BoxLookup::Answered(_, answer) = std::mem::take(&mut session.groups.box_lookup) else {
            return;
        };
        match answer {
            Ok(member) => {
                self.show_restrict_status(&member, window, cx);
                if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
                    dialog.start = RestrictStart::Ready(member.status());
                }
            }
            Err(reason) => {
                if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
                    dialog.start = RestrictStart::Failed(reason);
                }
                cx.notify();
            }
        }
    }

    pub(super) fn close_restrict_dialog(&mut self, cx: &mut Context<Self>) {
        // A request still out answers with no box to show a refusal.
        if let Some(dialog) = self.admin.restrict_dialog.take()
            && let quill::state::Submit::Sending(requests) = dialog.submit
            && let Some(live) = self.live.as_mut()
        {
            for request in requests {
                live.driver
                    .session
                    .show_member_refusal_in(request, RefusalShownIn::Note);
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_restrict_permission(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.restrict_editable() {
            return;
        }
        if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
            let enabled = chat_permission_get(&dialog.permissions, index);
            chat_permission_set(&mut dialog.permissions, index, !enabled);
            cx.notify();
        }
    }

    /// The warning's "Upgrade and restrict": the box closes and the
    /// outcome is a status note.
    pub(super) fn confirm_group_upgrade(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.admin.restrict_dialog.as_ref() else {
            return;
        };
        let RestrictStep::ConfirmUpgrade { until_date } = dialog.step else {
            return;
        };
        let (chat_id, user_id, permissions) = (dialog.chat_id, dialog.user_id, dialog.permissions);
        let note = match self.live.as_mut() {
            Some(live) => {
                match live
                    .driver
                    .upgrade_and_restrict(chat_id, user_id, until_date, &permissions)
                {
                    Ok(true) => None,
                    Ok(false) | Err(_) => Some(StatusNote::error(tr(
                        keys::Q_PEOPLE_COULD_NOT_UPDATE_MEMBER_STATUS,
                    ))),
                }
            }
            None => Some(StatusNote::info(tr(
                keys::Q_PEOPLE_MEMBER_ACTIONS_NEED_A_LIVE,
            ))),
        };
        match note {
            Some(note) => self.set_note(note),
            None => self.admin.restrict_dialog = None,
        }
        cx.notify();
    }

    /// The warning's "Cancel": back to the box, nothing sent.
    pub(super) fn cancel_group_upgrade(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
            dialog.step = RestrictStep::Editing;
            cx.notify();
        }
    }

    /// The box's page before a basic group is upgraded.
    fn upgrade_warning(dialog: Dialog, title: String, cx: &mut Context<Self>) -> Dialog {
        let body = div()
            .id("g1-restrict-upgrade-warning")
            .text_sm()
            .child(tr(keys::Q_PEOPLE_RESTRICT_UPGRADES_THE_GROUP))
            .test_support();
        let footer = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .child(
                Button::new("g1-restrict-upgrade-cancel")
                    .label(tr(keys::CANCEL))
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_group_upgrade(cx))),
            )
            .child(
                Button::new("g1-restrict-upgrade-confirm")
                    .label(tr(keys::Q_PEOPLE_UPGRADE_AND_RESTRICT))
                    .danger()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.confirm_group_upgrade(cx);
                        this.close_kit_dialog_if_done(DialogKind::Restrict, window, cx);
                    })),
            );
        dialog
            .title(crate::ui::shell::dialog_title(title))
            .content(crate::ui::shell::one_shot_dialog_content(
                body.into_any_element(),
            ))
            .footer(footer)
    }

    /// The switch at the top of the box.
    pub(in crate::ui) fn mute_everything(&mut self, muted: bool, cx: &mut Context<Self>) {
        if !self.restrict_editable() {
            return;
        }
        let Some(chat_id) = self.admin.restrict_dialog.as_ref().map(|d| d.chat_id) else {
            return;
        };
        let group = self.group_permissions(chat_id);
        if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
            set_muted_entirely(&mut dialog.permissions, muted, &group);
            cx.notify();
        }
    }

    /// Choose how long the restriction or ban lasts.
    pub(super) fn pick_restrict_until(&mut self, until: RestrictUntil, cx: &mut Context<Self>) {
        // A ban needs no status; a restriction does.
        let ban = self.admin.restrict_dialog.as_ref().is_some_and(|d| d.ban);
        if !ban && !self.restrict_editable() {
            return;
        }
        if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
            dialog.until = until;
            cx.notify();
        }
    }

    /// Slice G1: submit restrict/ban (`setChatMemberStatus`, schema
    /// 1.8.67 line 13592). Duration is now + days; 0 = forever.
    pub(super) fn submit_restrict_dialog(&mut self, cx: &mut Context<Self>) {
        let requests = self.session().map(|session| &session.requests);
        let Some(dialog) = self.admin.restrict_dialog.as_ref() else {
            return;
        };
        if dialog.submit.is_sending(requests) {
            return;
        }
        let RestrictStart::Ready(standing) = dialog.start else {
            return;
        };
        // A custom time is read from the picker and bounded like
        // tdesktop's `ChooseDateTimeBox` (30 seconds to 366 days ahead);
        // a bad pick keeps the dialog open with the reason.
        let now = WallClock::of(cx).now();
        let until_date = match dialog.until {
            RestrictUntil::Custom(_) => match picked_unix(&dialog.custom, MIN_RESTRICT_SECS, cx)
                .ok_or(UntilError::Invalid)
                .and_then(|unix| validate_restrict_until(unix, now))
            {
                Ok(unix) => RestrictUntil::Custom(unix).until_date(now),
                Err(err) => {
                    let picked = picked_unix(&dialog.custom, MIN_RESTRICT_SECS, cx);
                    if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
                        dialog.error = Some(RestrictRefusal::Time(TimeRefusal {
                            picked,
                            reason: err.message(),
                        }));
                    }
                    cx.notify();
                    return;
                }
            },
            preset => preset.until_date(now),
        };
        let (chat_id, user_id, ban) = (dialog.chat_id, dialog.user_id, dialog.ban);
        let permissions = dialog.permissions;
        // TDLib turns an all-allowed restriction into plain membership, so
        // saving this one would change nothing for them.
        // A basic group is never upgraded for a save that changes nothing,
        // whoever the person is.
        let basic = self.chat_is_basic_group(chat_id);
        if !ban
            && (basic
                || matches!(
                    standing,
                    ChannelMemberStatus::Member | ChannelMemberStatus::Left
                ))
            && !restriction_takes_away(&self.group_permissions(chat_id), &permissions)
        {
            if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
                dialog.error = Some(RestrictRefusal::NothingSwitchedOff);
            }
            cx.notify();
            return;
        }
        if !ban && basic {
            if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
                dialog.step = RestrictStep::ConfirmUpgrade { until_date };
            }
            cx.notify();
            return;
        }
        let sent = match self.live.as_mut() {
            Some(live) => {
                let result = if ban {
                    live.driver.ban_chat_member(chat_id, user_id, until_date)
                } else {
                    live.driver
                        .restrict_chat_member(chat_id, user_id, until_date, &permissions)
                };
                match result {
                    // `Ok(None)` means the driver refused to send (no
                    // rights, or restrict in a channel): not success.
                    Ok(Some(id)) => {
                        live.driver
                            .session
                            .show_member_refusal_in(id, RefusalShownIn::Asker);
                        Ok(id)
                    }
                    Ok(None) | Err(_) => Err(StatusNote::error(tr(
                        keys::Q_PEOPLE_COULD_NOT_UPDATE_MEMBER_STATUS,
                    ))),
                }
            }
            None => Err(StatusNote::info(tr(
                keys::Q_PEOPLE_MEMBER_ACTIONS_NEED_A_LIVE,
            ))),
        };
        match sent {
            Ok(id) => {
                if let Some(dialog) = self.admin.restrict_dialog.as_mut() {
                    dialog.submit = quill::state::Submit::sent(vec![id]);
                }
            }
            Err(note) => self.set_note(note),
        }
        cx.notify();
    }

    /// The Restrict box's answers, pumped by `settle_box_submits`: its
    /// lookup's is taken on the next frame, its Submit's here. TDLib's
    /// acceptance is confirmed by the session (`confirm_member_status`), for
    /// every way of asking.
    pub(in crate::ui) fn settle_restrict_box(&mut self, cx: &mut Context<Self>) {
        if self
            .session()
            .is_some_and(|s| matches!(s.groups.box_lookup, BoxLookup::Answered(..)))
        {
            cx.notify();
        }
        let requests = self.session().map(|session| &session.requests);
        let view = self
            .admin
            .restrict_dialog
            .as_ref()
            .map(|dialog| dialog.submit.view(requests));
        match view {
            Some(SubmitView::Done) => {
                let done = self.admin.restrict_dialog.take();
                // The picker the restriction came from closes with it; the
                // picker of another group stays.
                if let Some(done) = done
                    && self
                        .admin
                        .add_special
                        .as_ref()
                        .is_some_and(|picker| picker.chat_id == done.chat_id)
                {
                    self.admin.add_special = None;
                }
                cx.notify();
            }
            Some(SubmitView::Failed(reason)) => {
                if let Some(dialog) = self.admin.restrict_dialog.as_mut()
                    && dialog.submit != quill::state::Submit::Failed(reason.clone())
                {
                    dialog.submit = quill::state::Submit::Failed(reason);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// kit Phase 2 (redo): restrict/ban hosted in a kit `Dialog` via
    /// `window.open_dialog`. Esc / backdrop / ✕ clear state via `on_close`.
    pub(super) fn build_restrict_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::Restrict, |this, _, cx| {
                this.close_restrict_dialog(cx);
            });
        app.update(cx, |this, cx| {
            let dialog = dialog.overlay(true);
            let Some(dialog_state) = this.admin.restrict_dialog.as_ref() else {
                return dialog
                    .title(crate::ui::shell::dialog_title(tr(keys::Q_PEOPLE_RESTRICT)))
                    .on_close(on_close);
            };
            let name = this
                .session()
                .and_then(|session| session.user(dialog_state.user_id))
                .map(|user| user.display_name())
                .unwrap_or_else(|| {
                    tr_with(
                        keys::Q_PEOPLE_USER,
                        &[("user_id", &dialog_state.user_id.to_string())],
                    )
                });
            let title = format!(
                "{} {name}",
                if dialog_state.ban {
                    tr(keys::Q_PEOPLE_BAN)
                } else {
                    tr(keys::Q_PEOPLE_RESTRICT)
                }
            );
            if matches!(dialog_state.step, RestrictStep::ConfirmUpgrade { .. }) {
                return Self::upgrade_warning(dialog, title, cx).on_close(on_close);
            }
            let mut body = div().flex().flex_col().gap_2();
            let ready = matches!(dialog_state.start, RestrictStart::Ready(_));
            let failed = matches!(dialog_state.start, RestrictStart::Failed(_));
            // Drawn disabled while the lookup is out, so the answer changes
            // what the box says and not its size.
            let editable = dialog_state.ban || ready;
            match &dialog_state.start {
                RestrictStart::Failed(reason) => {
                    body = body
                        .child(
                            div()
                                .id("g1-restrict-lookup-failed")
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(tr_with(
                                    keys::Q_PEOPLE_COULDNT_LOAD_PERMISSIONS,
                                    &[("reason", reason)],
                                )),
                        )
                        .child(
                            Button::new("g1-restrict-retry")
                                .label(tr(keys::Q_PEOPLE_RETRY))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ask_restrict_start();
                                    cx.notify();
                                })),
                        );
                }
                RestrictStart::Asking(_) | RestrictStart::Ready(_) => {}
            }
            if !dialog_state.ban && !failed {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            Switch::new("g1-restrict-mute-all")
                                .disabled(!ready)
                                .label(tr(keys::Q_PEOPLE_MUTE_EVERYTHING))
                                .checked(is_muted_entirely(dialog_state.permissions))
                                .accessibility_label(tr(keys::Q_PEOPLE_MUTE_EVERYTHING))
                                .on_click(cx.listener(|this, &muted: &bool, _, cx| {
                                    this.mute_everything(muted, cx);
                                })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(tr(keys::Q_PEOPLE_MUTE_EVERYTHING_ABOUT)),
                        ),
                );
                // One row, whether it says what the boxes mean or that they
                // are still loading.
                let caption = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_h_5()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground);
                let caption = if ready {
                    caption
                        .child(tr(keys::Q_PEOPLE_ALLOWED_WHILE_RESTRICTED))
                        .into_any_element()
                } else {
                    caption
                        .id("g1-restrict-loading")
                        .child(gpui_kit::component::spinner::Spinner::new().xsmall())
                        .child(tr(keys::Q_PEOPLE_LOADING_PERMISSIONS))
                        .into_any_element()
                };
                body = body
                    .child(caption)
                    .child(this.restrict_permission_checkboxes(
                        &dialog_state.permissions,
                        !ready,
                        cx,
                    ));
            }
            let until = dialog_state.until;
            let selected_until = match until {
                RestrictUntil::Forever => 0,
                RestrictUntil::Day => 1,
                RestrictUntil::Week => 2,
                RestrictUntil::Month => 3,
                RestrictUntil::Custom(_) => 4,
            };
            let until_weak = cx.weak_entity();
            let mut until_bar = TabBar::new("g1-restrict-until").segmented();
            for preset in RestrictUntil::PRESETS {
                until_bar = until_bar.child(Tab::new().label(preset.label()).disabled(!editable));
            }
            until_bar = until_bar.child(
                Tab::new()
                    .label(RestrictUntil::Custom(0).label())
                    .disabled(!editable),
            );
            // The same choices where five tabs do not fit: they wrap.
            let wrapped_weak = cx.weak_entity();
            let mut until_wrapped = RadioGroup::horizontal("g1-restrict-until-wrapped")
                .selected_index(Some(selected_until))
                .disabled(!editable)
                .on_click(move |ix: &usize, window, cx| {
                    let _ = wrapped_weak.update(cx, |this, cx| {
                        this.pick_restrict_until(until_choice(*ix), cx);
                        this.close_kit_dialog_if_done(DialogKind::Restrict, window, cx);
                    });
                });
            for (index, choice) in RestrictUntil::PRESETS
                .into_iter()
                .chain([RestrictUntil::Custom(0)])
                .enumerate()
            {
                until_wrapped = until_wrapped
                    .child(Radio::new(("g1-restrict-until-choice", index)).label(choice.label()));
            }
            body = body
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(if dialog_state.ban {
                            tr(keys::Q_PEOPLE_BANNED_UNTIL)
                        } else {
                            tr(keys::Q_PEOPLE_RESTRICTED_UNTIL)
                        }),
                )
                .child(ByWidth {
                    wide: until_bar
                        .selected_index(selected_until)
                        .on_click(move |ix, window, cx| {
                            let _ = until_weak.update(cx, |this, cx| {
                                this.pick_restrict_until(until_choice(*ix), cx);
                                this.close_kit_dialog_if_done(DialogKind::Restrict, window, cx);
                            });
                        })
                        .into_any_element(),
                    narrow: until_wrapped.into_any_element(),
                });
            if matches!(until, RestrictUntil::Custom(_)) {
                body = body.child(
                    DatePicker::new(&dialog_state.custom.state)
                        .disabled(!editable)
                        .accessibility_label(tr(keys::Q_PEOPLE_PICK_A_DATE_AND_TIME))
                        .placeholder(tr(keys::Q_PEOPLE_PICK_A_DATE_AND_TIME)),
                );
            }
            if !dialog_state.ban
                && let Some(line) =
                    this.restricted_by_line(dialog_state.chat_id, dialog_state.user_id)
            {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(line),
                );
            }
            let error = match dialog_state.error {
                Some(RestrictRefusal::Time(refusal))
                    if refusal.picked
                        == picked_unix(&dialog_state.custom, MIN_RESTRICT_SECS, cx) =>
                {
                    Some(refusal.reason)
                }
                Some(RestrictRefusal::NothingSwitchedOff)
                    if !restriction_takes_away(
                        &this.group_permissions(dialog_state.chat_id),
                        &dialog_state.permissions,
                    ) =>
                {
                    Some(tr(keys::Q_PEOPLE_SWITCH_A_PERMISSION_OFF_FIRST))
                }
                _ => None,
            };
            if let Some(error) = error {
                body = body.child(
                    div()
                        .id("g1-restrict-error")
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(error),
                );
            }
            if let quill::state::Submit::Failed(reason) = &dialog_state.submit {
                body = body.child(
                    div()
                        .id("g1-restrict-refused")
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(tr_with(
                            keys::Q_PEOPLE_COULDNT_SAVE_REASON,
                            &[("reason", reason)],
                        )),
                );
            }
            let sending = dialog_state
                .submit
                .is_sending(this.session().map(|session| &session.requests));
            let footer = div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("g1-restrict-cancel")
                        .label(tr(keys::CANCEL))
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_restrict_dialog(cx);
                            this.close_kit_dialog_if_done(DialogKind::Restrict, window, cx);
                        })),
                )
                .child(
                    Button::new("g1-restrict-submit")
                        .label(if dialog_state.ban {
                            tr(keys::Q_PEOPLE_BAN)
                        } else {
                            tr(keys::Q_PEOPLE_RESTRICT)
                        })
                        .loading(sending)
                        .disabled(sending || !ready)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit_restrict_dialog(cx);
                            this.close_kit_dialog_if_done(DialogKind::Restrict, window, cx);
                        })),
                );
            let body = body.into_any_element();
            let scroll = dialog_state.scroll.clone();
            dialog
                .title(crate::ui::shell::dialog_title(title))
                .content(tracked_content(body.into_any_element(), scroll))
                .footer(footer)
                .on_close(on_close)
        })
    }

    /// Slice G1: permission checkboxes for the restrict dialog (same
    /// labels, separate toggle handler).
    pub(super) fn restrict_permission_checkboxes(
        &self,
        permissions: &ChatPermissions,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let one = |index: usize, label: quill::lang::Key| {
            let enabled = chat_permission_get(permissions, index);
            // Phase 6: kit Checkbox (was: ghost button with ☑/☐ label).
            Checkbox::new(format!("g1-restrict-permission-{index}"))
                .disabled(disabled)
                .checked(enabled)
                .label(tr(label))
                .on_click(cx.listener(move |this, &on, _, cx| {
                    if on != enabled {
                        this.toggle_restrict_permission(index, cx);
                    }
                }))
        };
        let mut pairs = div().flex().flex_col().gap_1();
        let mut row = div().flex().gap_2();
        let mut column = div().flex().flex_col().gap_2();
        for (index, label) in CHAT_PERMISSION_LABELS.iter().enumerate() {
            row = row.child(div().flex_1().child(one(index, *label)));
            column = column.child(one(index, *label));
            if index % 2 == 1 {
                pairs = pairs.child(row);
                row = div().flex().gap_2();
            }
        }
        ByWidth {
            wide: pairs.into_any_element(),
            narrow: column.into_any_element(),
        }
        .into_any_element()
    }
}
