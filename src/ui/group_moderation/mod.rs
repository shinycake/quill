//! restrict/permissions/promote/demote/rights-editor dialogs.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::groups::admin_rights_summary;
use super::groups::{ADMIN_RIGHT_LABELS, admin_right_get, admin_right_set};
use super::*;
use crate::ui::status_note::StatusNote;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::*;
use gpui_kit::*;
use quill::ids::ChatId;
use quill::lang::{keys, tr};
use quill::state::{
    AdminListFetch, AdminRightsFetch, MemberListFilter, SubmitView, SupergroupMembersFetch,
};
use quill::telegram::envelope::{ChatAdminRights, ChatKind, MessageSender};
/// A member change that went out and waits for its answer: the note and
/// the box that follow it say what TDLib answered, not what was queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) struct MemberChange {
    pub(in crate::ui) request: quill::ids::RequestId,
    pub(in crate::ui) kind: MemberChangeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum MemberChangeKind {
    /// A restriction or ban lifted from the member dialog.
    Unban,
    /// "Remove user" from the Add exception / Remove user picker: the
    /// picker that sent it (its stage waits for this request) closes when
    /// the ban is answered, and no other (another group's, or another kind
    /// opened since).
    Kick,
}

/// What the admin dialog's Submit sends.
enum AdminAction {
    Promote(i64, ChatAdminRights),
    EditRights(i64, ChatAdminRights),
    Demote(i64),
}

impl QuillApp {
    /// Phase D3b: open the promote member picker for a chat. Fetches the
    /// first page of supergroup members; the rights checkboxes start
    /// with every right enabled.
    pub(super) fn open_promote_picker(
        &mut self,
        chat_id: ChatId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A new administrator starts with every right the viewer may give.
        let rights = self
            .rights_viewer_may_give(chat_id)
            .unwrap_or_else(ChatAdminRights::all);
        self.admin.admin_dialog = Some(AdminDialog::promote(window, cx, chat_id, rights));
        let basic = self.chat_is_basic_group(chat_id);
        if let Some(live) = self.live.as_mut()
            && if basic {
                // A basic group's members come with its full info.
                live.driver.fetch_basic_group_members(chat_id).is_err()
            } else {
                live.driver
                    .fetch_supergroup_members(chat_id, MemberListFilter::Recent, "")
                    .is_err()
            }
        {
            self.set_note(StatusNote::error(tr(keys::Q_PEOPLE_COULD_NOT_LOAD_MEMBERS)));
        }
        cx.notify();
    }

    /// Phase D3b: re-run the promote picker's member search with the
    /// current query text.
    pub(super) fn search_promote_members(&mut self, cx: &mut Context<Self>) {
        let (chat_id, query) = match self.admin.admin_dialog.as_ref() {
            Some(dialog) => match &dialog.kind {
                AdminDialogKind::Promote { search_input, .. } => {
                    (dialog.chat_id, search_input.read(cx).value().to_string())
                }
                _ => return,
            },
            None => return,
        };
        if self.chat_is_basic_group(chat_id) {
            // All members are held: narrowed by the text, asked again only
            // while there is no list (its Retry).
            if let Some(live) = self.live.as_mut() {
                let _ = live.driver.fetch_basic_group_members(chat_id);
            }
            if let Some(AdminDialogKind::Promote { searched, .. }) = self
                .admin
                .admin_dialog
                .as_mut()
                .map(|dialog| &mut dialog.kind)
            {
                query.trim().clone_into(searched);
            }
        } else if let Some(live) = self.live.as_mut() {
            let filter = if query.trim().is_empty() {
                MemberListFilter::Recent
            } else {
                MemberListFilter::Search
            };
            let query = query.trim();
            let sent = live
                .driver
                .refresh_supergroup_members(chat_id, filter, query);
            // The page shown is the one asked with this query: `searched`
            // follows what the session recorded as asked, so a search the
            // driver refused leaves the old page under the old text.
            let asked = sent.is_ok()
                && live.driver.session.groups.member_query((chat_id.0, filter)) == query;
            if !asked {
                self.set_note(StatusNote::error(tr(
                    keys::Q_PEOPLE_COULD_NOT_SEARCH_MEMBERS,
                )));
            } else if let Some(AdminDialogKind::Promote { searched, .. }) = self
                .admin
                .admin_dialog
                .as_mut()
                .map(|dialog| &mut dialog.kind)
            {
                // The picked person stays picked: the panel lists them even
                // when the new page does not hold them.
                query.clone_into(searched);
            }
        } else {
            self.set_note(StatusNote::info(tr(
                keys::Q_PEOPLE_MEMBER_SEARCH_NEEDS_A_LIVE,
            )));
        }
        cx.notify();
    }

    /// Phase D3b: open the rights editor for one administrator. The
    /// dialog reads the rights once the `getChatMember` lookup lands;
    /// checkbox toggles are staged locally until Save. Every open asks
    /// again: TDLib tells only bots when another admin changes these, so a
    /// cached answer could be stale, and Save would write it back.
    pub(super) fn open_rights_editor(
        &mut self,
        chat_id: ChatId,
        user_id: i64,
        cx: &mut Context<Self>,
    ) {
        let cached = self
            .session()
            .filter(|_| self.live.is_none())
            .and_then(|session| session.groups.admin_rights.get(&(chat_id.0, user_id)))
            .and_then(|fetch| match fetch {
                AdminRightsFetch::Loaded(rights) => Some(*rights),
                _ => None,
            });
        self.admin.admin_dialog = Some(AdminDialog::edit_rights(chat_id, user_id, cached));
        if let Some(live) = self.live.as_mut()
            && live.driver.refresh_admin_rights(chat_id, user_id).is_err()
        {
            self.set_note(StatusNote::error(tr(
                keys::Q_PEOPLE_COULD_NOT_LOAD_ADMIN_RIGHTS,
            )));
        }
        cx.notify();
    }

    /// The rights editor's Retry: ask again, keeping the box.
    pub(super) fn retry_admin_rights(
        &mut self,
        chat_id: ChatId,
        user_id: i64,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = self.live.as_mut()
            && live.driver.refresh_admin_rights(chat_id, user_id).is_err()
        {
            self.set_note(StatusNote::error(tr(
                keys::Q_PEOPLE_COULD_NOT_LOAD_ADMIN_RIGHTS,
            )));
        }
        cx.notify();
    }

    /// Phase D3b: open the demote confirmation for one administrator.
    pub(super) fn open_demote_confirm(
        &mut self,
        chat_id: ChatId,
        user_id: i64,
        cx: &mut Context<Self>,
    ) {
        self.admin.admin_dialog = Some(AdminDialog::demote_confirm(chat_id, user_id));
        cx.notify();
    }

    /// Phase D3b: close the admin-management dialog.
    pub(super) fn close_admin_dialog(&mut self, cx: &mut Context<Self>) {
        self.admin.admin_dialog = None;
        cx.notify();
    }

    /// Phase D3b: submit the admin dialog — promote / edit-rights /
    /// demote. In-flight duplicates are deduped by the driver. The dialog
    /// stays, sending, until TDLib answers; it closes on the answer and
    /// stays with the reason on an error (`settle_moderation_submits`).
    pub(super) fn submit_admin_dialog(&mut self, cx: &mut Context<Self>) {
        let requests = self.session().map(|session| &session.requests);
        let Some(dialog) = self.admin.admin_dialog.as_ref() else {
            return;
        };
        if dialog.submit.is_sending(requests) {
            return;
        }
        let chat_id = dialog.chat_id;
        // What to send, or why not: a validation line keeps the dialog
        // open so the selection and the checkboxes are not lost.
        let action = match &dialog.kind {
            AdminDialogKind::Promote {
                rights,
                selected_user: Some(user_id),
                ..
            } => Ok(AdminAction::Promote(*user_id, *rights)),
            AdminDialogKind::Promote {
                selected_user: None,
                ..
            } => Err(StatusNote::info(tr(keys::Q_PEOPLE_SELECT_A_MEMBER_FIRST))),
            AdminDialogKind::EditRights { user_id, rights } => {
                let fetch = self.session().and_then(|session| {
                    session
                        .groups
                        .admin_rights
                        .get(&(chat_id.0, *user_id))
                        .cloned()
                });
                // Untouched checkboxes save the rights the lookup brought
                // in after the editor opened, as the panel draws them.
                let fetched = match &fetch {
                    Some(AdminRightsFetch::Loaded(rights)) => Some(*rights),
                    _ => None,
                };
                match (*rights).or(fetched) {
                    Some(rights) => Ok(AdminAction::EditRights(*user_id, rights)),
                    None => {
                        let failed = matches!(fetch, Some(AdminRightsFetch::Failed(_)));
                        Err(StatusNote::silent(tr(if failed {
                            keys::Q_PEOPLE_COULD_NOT_LOAD_ADMIN_RIGHTS
                        } else {
                            keys::Q_PEOPLE_RIGHTS_ARE_STILL_LOADING
                        })))
                    }
                }
            }
            AdminDialogKind::DemoteConfirm { user_id } => Ok(AdminAction::Demote(*user_id)),
        };
        let sent = match (action, self.live.as_mut()) {
            (Err(note), _) => Err(note),
            (Ok(_), None) => Err(StatusNote::info(tr(
                keys::Q_PEOPLE_ADMIN_ACTIONS_NEED_A_LIVE,
            ))),
            (Ok(action), Some(live)) => {
                let (result, refused) = match action {
                    AdminAction::Promote(user_id, rights) => (
                        live.driver.promote_chat_member(chat_id, user_id, &rights),
                        keys::Q_PEOPLE_COULD_NOT_PROMOTE_MEMBER,
                    ),
                    AdminAction::EditRights(user_id, rights) => (
                        live.driver.edit_admin_rights(chat_id, user_id, &rights),
                        keys::Q_PEOPLE_COULD_NOT_UPDATE_ADMIN_RIGHTS,
                    ),
                    AdminAction::Demote(user_id) => (
                        live.driver.demote_chat_member(chat_id, user_id),
                        keys::Q_PEOPLE_COULD_NOT_DEMOTE_ADMIN,
                    ),
                };
                // `Ok(None)` is the driver refusing to send (no right, or
                // the same request still out): not a success.
                match result {
                    Ok(Some(id)) => Ok(id),
                    Ok(None) | Err(_) => Err(StatusNote::error(tr(refused))),
                }
            }
        };
        match sent {
            Ok(id) => {
                if let Some(dialog) = self.admin.admin_dialog.as_mut() {
                    dialog.submit = quill::state::Submit::sent(vec![id]);
                }
            }
            Err(note) => self.set_note(note),
        }
        cx.notify();
    }

    /// The moderation boxes that sent a request leave their Sending stage
    /// on its answer: the box closes with its note, or stays with the
    /// reason TDLib gave. Called from `poll_live`.
    pub(in crate::ui) fn settle_moderation_submits(&mut self, cx: &mut Context<Self>) {
        // The Restrict box takes its lookup's answer on the next frame.
        if self
            .session()
            .is_some_and(|s| matches!(s.groups.box_lookup, quill::state::BoxLookup::Answered(..)))
        {
            cx.notify();
        }
        let requests = self.session().map(|session| &session.requests);
        let admin = self
            .admin
            .admin_dialog
            .as_ref()
            .map(|dialog| dialog.submit.view(requests));
        let restrict = self
            .admin
            .restrict_dialog
            .as_ref()
            .map(|dialog| dialog.submit.view(requests));
        match admin {
            Some(SubmitView::Done) => {
                let key = match self.admin.admin_dialog.take().map(|dialog| dialog.kind) {
                    Some(AdminDialogKind::Promote { .. }) => keys::Q_PEOPLE_MEMBER_PROMOTED,
                    Some(AdminDialogKind::EditRights { .. }) => keys::Q_PEOPLE_ADMIN_RIGHTS_UPDATED,
                    _ => keys::Q_PEOPLE_ADMIN_DEMOTED,
                };
                self.set_note(StatusNote::info(tr(key)));
                cx.notify();
            }
            Some(SubmitView::Failed(reason)) => {
                if let Some(dialog) = self.admin.admin_dialog.as_mut()
                    && dialog.submit != quill::state::Submit::Failed(reason.clone())
                {
                    dialog.submit = quill::state::Submit::Failed(reason);
                    cx.notify();
                }
            }
            _ => {}
        }
        self.settle_restrict_box(restrict, cx);
    }

    /// Slice G1: lift a restriction or ban (`setChatMemberStatus` →
    /// `chatMemberStatusMember`).
    pub(super) fn unban_member(&mut self, chat_id: ChatId, user_id: i64, cx: &mut Context<Self>) {
        let note = match self.live.as_mut() {
            // `Ok(None)` is a driver refusal, not success. A sent request
            // is settled by its answer (`settle_member_changes`).
            Some(live) => match live.driver.unban_chat_member(chat_id, user_id) {
                Ok(Some(request)) => {
                    self.admin.member_changes.push(MemberChange {
                        request,
                        kind: MemberChangeKind::Unban,
                    });
                    cx.notify();
                    return;
                }
                Ok(None) | Err(_) => StatusNote::error(tr(keys::Q_PEOPLE_COULD_NOT_UNBAN_MEMBER)),
            },
            None => StatusNote::info(tr(keys::Q_PEOPLE_MEMBER_ACTIONS_NEED_A_LIVE)),
        };
        self.set_note(note);
        cx.notify();
    }

    /// Settle the member changes that were sent: a note when the request
    /// is answered (the member page, `Stale` by then, is
    /// fetched again), the error line when TDLib refused it. Called
    /// from `poll_live`.
    pub(in crate::ui) fn settle_member_changes(&mut self, cx: &mut Context<Self>) {
        if self.admin.member_changes.is_empty() {
            return;
        }
        let changes = std::mem::take(&mut self.admin.member_changes);
        let Some(requests) = self.session().map(|session| &session.requests) else {
            // No session answers for them any more.
            return;
        };
        let mut waiting = Vec::new();
        let mut settled = Vec::new();
        for change in changes {
            let view = quill::state::Submit::sent(vec![change.request]).view(Some(requests));
            if view == SubmitView::Sending {
                waiting.push(change);
            } else {
                settled.push((change, view));
            }
        }
        self.admin.member_changes = waiting;
        for (change, view) in settled {
            let failed = matches!(view, SubmitView::Failed(_));
            match change.kind {
                MemberChangeKind::Unban if failed => {
                    self.set_note(StatusNote::error(tr(keys::Q_PEOPLE_COULD_NOT_UNBAN_MEMBER)))
                }
                // TDLib's reason is the session's note (`RefusalShownIn`).
                MemberChangeKind::Kick if failed => self.reopen_special_picker(change.request),
                MemberChangeKind::Kick => self.close_special_picker_of(change.request),
                MemberChangeKind::Unban => {}
            }
            cx.notify();
        }
    }

    /// The ban `request` was answered: the "Remove user" picker that sent
    /// it closes, and no other picker does.
    pub(in crate::ui) fn close_special_picker_of(&mut self, request: quill::ids::RequestId) {
        use crate::ui::dialogs::SpecialStage;
        if self.admin.add_special.as_ref().is_some_and(|picker| {
            matches!(picker.stage, SpecialStage::Kicking { request: sent } if sent == request)
        }) {
            self.admin.add_special = None;
        }
    }

    /// The ban `request` was refused: its picker is open for a new pick.
    pub(in crate::ui) fn reopen_special_picker(&mut self, request: quill::ids::RequestId) {
        use crate::ui::dialogs::SpecialStage;
        let Some(picker) = self.admin.add_special.as_mut() else {
            return;
        };
        if matches!(picker.stage, SpecialStage::Kicking { request: sent } if sent == request) {
            picker.stage = SpecialStage::Picking;
        }
    }

    /// Phase D3b: 18 rights checkboxes for a dialog's staged rights, bound
    /// to a toggle handler. `id_prefix` namespaces the button IDs
    /// (`{id_prefix}-{index}`).
    pub(super) fn rights_checkboxes(
        &self,
        chat_id: ChatId,
        rights: &ChatAdminRights,
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let may_give = self.rights_viewer_may_give(chat_id);
        let mut list = div().flex().flex_col().gap_1();
        let mut row = div().flex().gap_2();
        for (index, label) in ADMIN_RIGHT_LABELS.iter().enumerate() {
            let enabled = admin_right_get(rights, index);
            let prefix = id_prefix.to_string();
            row = row.child(
                div().flex_1().child(
                    // Phase 6: kit Checkbox (was: ghost button with ☑/☐ label).
                    Checkbox::new(format!("{prefix}-{index}"))
                        .checked(enabled)
                        .disabled(may_give.is_some_and(|own| !admin_right_get(&own, index)))
                        .label(tr(*label))
                        .on_click(cx.listener(move |this, &on, _, cx| {
                            if on != enabled {
                                this.toggle_admin_right(prefix.as_str(), index, cx);
                            }
                        })),
                ),
            );
            if index % 2 == 1 {
                list = list.child(row);
                row = div().flex().gap_2();
            }
        }
        list.into_any_element()
    }

    /// The rights a viewer who is not the owner may hand out: their own
    /// (tdesktop `EditAdminBox`, `filterByMyRights`). `None`: no limit.
    pub(in crate::ui) fn rights_viewer_may_give(&self, chat_id: ChatId) -> Option<ChatAdminRights> {
        let session = self.session()?;
        let ChatKind::Supergroup { supergroup_id, .. } = session.chats.get(&chat_id.0)?.kind else {
            return None;
        };
        session
            .groups
            .supergroup_own_rights
            .get(&supergroup_id)
            .copied()
    }

    /// Phase D3b: flip one rights checkbox on the open admin dialog. The
    /// promote dialog owns its staged rights; the rights editor seeds its
    /// staged copy from the cached `getChatMember` rights on the first
    /// toggle so edits never mutate the session cache.
    pub(super) fn toggle_admin_right(
        &mut self,
        prefix: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let seed = match self.admin.admin_dialog.as_ref() {
            Some(dialog) => match &dialog.kind {
                AdminDialogKind::EditRights {
                    user_id,
                    rights: None,
                } if prefix == "admin-edit-right" => {
                    let cached = self
                        .session()
                        .and_then(|session| {
                            session
                                .groups
                                .admin_rights
                                .get(&(dialog.chat_id.0, *user_id))
                        })
                        .and_then(|fetch| match fetch {
                            AdminRightsFetch::Loaded(rights) => Some(*rights),
                            _ => None,
                        });
                    Some((*user_id, cached))
                }
                _ => None,
            },
            None => None,
        };
        if let Some(dialog) = self.admin.admin_dialog.as_mut() {
            match &mut dialog.kind {
                AdminDialogKind::Promote { rights, .. } if prefix == "admin-right" => {
                    let current = admin_right_get(rights, index);
                    admin_right_set(rights, index, !current);
                }
                AdminDialogKind::EditRights {
                    user_id,
                    rights: staged,
                } if prefix == "admin-edit-right" => {
                    if staged.is_none()
                        && let Some((seed_user, seed_rights)) = seed
                        && seed_user == *user_id
                    {
                        *staged = seed_rights;
                    }
                    if let Some(staged) = staged {
                        let current = admin_right_get(staged, index);
                        admin_right_set(staged, index, !current);
                    }
                }
                _ => {}
            }
        }
        cx.notify();
    }
}

crate::ui::shell::register_dialogs! {
    Restrict => DialogSpec::new(
        4290,
        |app| app.admin.restrict_dialog.is_some(),
        QuillApp::build_restrict_dialog,
    )
    .close(|app, _, cx| app.close_restrict_dialog(cx)),
}

mod add_special;
mod permissions_box;
mod promote_dialog_panel;
mod restrict_box;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod rights_editor_tests;
mod stops_slider;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod stops_slider_tests;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod submit_tests;
