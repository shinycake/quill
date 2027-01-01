//! The community ban (tdesktop `BanFromCommunityWithWarning`): the
//! member's chats in the community are asked for first; when they own
//! any, a warning lists them before the ban, otherwise (or when the ask
//! fails) the ban goes at once.
#![deny(clippy::indexing_slicing)]

use super::*;
use crate::ui::shell::QuillShell;
use quill::state::fetch::Fetch;

/// What to do with a waiting ban once its member chats answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BanStep {
    Wait,
    /// The ask is not in flight any more and left no answer (the account
    /// was reset under it): the wait ends with a note, nothing is banned.
    Cancel,
    BanNow,
    Warn(Vec<i64>),
}

/// `requestParticipantJoinedChats` answers an empty list on failure, so
/// a failed ask bans without the warning.
pub(crate) fn ban_step(fetch: &Fetch<quill::telegram::envelope::CommunityMemberChats>) -> BanStep {
    match fetch {
        Fetch::Loading { .. } => BanStep::Wait,
        Fetch::Idle => BanStep::Cancel,
        Fetch::Failed { .. } => BanStep::BanNow,
        Fetch::Outdated { .. } => BanStep::Cancel,
        Fetch::Ready(chats) if chats.owned_chat_ids.is_empty() => BanStep::BanNow,
        Fetch::Ready(chats) => BanStep::Warn(chats.owned_chat_ids.clone()),
    }
}

/// What a ban does once its `getCommunityMemberChats` ask was tried.
#[derive(Debug)]
pub(crate) enum BanStart {
    /// The ask is in flight under this request: the ban waits for it
    /// ([`ban_step`]).
    Wait(quill::ids::RequestId),
    /// Nothing went and nothing will answer: the community is gone or no
    /// longer accessible.
    Refused,
    Failed(quill::connect::ConnectSendError),
}

/// The request of the member-chats ask already in flight, if one is (the
/// same ask pressed twice is not sent twice).
pub(crate) fn answer_coming(
    session: &quill::state::Session,
    community_id: i64,
    member: CommunityMember,
) -> Option<quill::ids::RequestId> {
    match session.communities.member_chats(community_id, member) {
        Fetch::Loading { request, .. } => Some(*request),
        _ => None,
    }
}

pub(crate) fn ban_start(
    sent: Result<Option<quill::ids::RequestId>, quill::connect::ConnectSendError>,
    answer_coming: Option<quill::ids::RequestId>,
) -> BanStart {
    match sent {
        Ok(Some(request)) => BanStart::Wait(request),
        Ok(None) => answer_coming.map_or(BanStart::Refused, BanStart::Wait),
        Err(err) => BanStart::Failed(err),
    }
}

impl QuillApp {
    /// Moves a waiting ban on once its member chats answered. Any wait may
    /// settle, not only the oldest: one still out never holds up another.
    pub(super) fn drain_pending_ban(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(session) = self.window_session() else {
            return false;
        };
        let mut settled = None;
        for (index, pending) in self.admin.community.flow.ban_waits.iter().enumerate() {
            let fetch = session
                .communities
                .member_chats(pending.community_id, pending.member);
            // A newer ask for the same member took the entry over: this
            // wait follows it, since only the newest ask can answer.
            if let Fetch::Loading { request: newer, .. } = fetch
                && *newer != pending.request
            {
                settled = Some((index, Err(*newer)));
                break;
            }
            let step = ban_step(fetch);
            if step != BanStep::Wait {
                settled = Some((index, Ok(step)));
                break;
            }
        }
        let step = match settled {
            None => return false,
            Some((index, Err(newer))) => {
                if let Some(pending) = self.admin.community.flow.ban_waits.get_mut(index) {
                    pending.request = newer;
                }
                return false;
            }
            Some((index, Ok(step))) => {
                let Some(pending) = self.admin.community.flow.ban_waits.remove(index) else {
                    return false;
                };
                (pending, step)
            }
        };
        let (pending, step) = step;
        match step {
            BanStep::Wait => false,
            BanStep::Cancel => {
                self.set_note(StatusNote::error(tr(keys::Q_COMMUNITY_BAN_UNAVAILABLE)));
                true
            }
            BanStep::BanNow => {
                self.send_community_ban(pending.community_id, pending.member, cx);
                true
            }
            BanStep::Warn(owned_chat_ids) => {
                // The warning does not open over a box the person moved to
                // while the ask was out: the press that asked it belongs to
                // the box it was made from, which is gone, so the wait ends
                // here and nothing pops up for a press long forgotten. The
                // ban is not sent: it needed this warning's confirm.
                if let Some(open) = QuillShell::open_dialog_name(self)
                    && Some(open) != pending.over
                {
                    return true;
                }
                self.show_community_box(
                    CommunityBox::BanWarning {
                        community_id: pending.community_id,
                        member: pending.member,
                        name: pending.name,
                        owned_chat_ids,
                    },
                    cx,
                );
                true
            }
        }
    }

    /// The box named `name` closed: a ban pressed from it ends with it, so
    /// its answer never pops a warning for a press long forgotten.
    pub(in crate::ui) fn drop_bans_over(&mut self, name: &'static str) {
        self.admin
            .community
            .flow
            .ban_waits
            .retain(|wait| wait.over != Some(name));
    }

    /// "Ban" on the warning: the box closes and the ban goes.
    pub(super) fn confirm_community_ban(&mut self, cx: &mut Context<Self>) {
        let Some(CommunityBox::BanWarning {
            community_id,
            member,
            ..
        }) = self.admin.community.flow.open.take()
        else {
            return;
        };
        self.send_community_ban(community_id, member, cx);
    }

    fn send_community_ban(
        &mut self,
        community_id: i64,
        member: CommunityMember,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = self.window_client_mut() {
            let sent = live.driver.ban_community_member(community_id, member);
            self.community_step_went(Some(community_id), sent);
        }
        cx.notify();
    }

    /// The member's short name for the ban copy (`shortName`).
    pub(super) fn community_member_name(&self, member: CommunityMember) -> String {
        let session = self.window_session();
        match member {
            CommunityMember::User(user_id) => session
                .and_then(|s| s.user(user_id))
                .map(|user| user.first_name.clone())
                .unwrap_or_default(),
            CommunityMember::Chat(chat_id) => self.community_chat_title(chat_id),
        }
    }

    /// The community a moderated chat belongs to, when the person may ban
    /// from it (tdesktop: owner or `can_ban_members`).
    pub(in crate::ui) fn moderation_ban_community(&self, chat_id: i64) -> Option<(i64, usize)> {
        let session = self.window_session()?;
        let community_id = session.chat_community_id(chat_id)?;
        let community = session.groups.communities.get(&community_id)?;
        if !community.have_access || !community.can_ban_members {
            return None;
        }
        let chats = session
            .groups
            .community_full_infos
            .get(&community_id)
            .map_or(0, |info| info.chats.len());
        Some((community_id, chats))
    }

    /// Fetch the community full info a moderated chat's ban option needs
    /// (its chat count).
    pub(in crate::ui) fn want_community_for_moderation(&mut self, chat_id: i64) {
        let Some(community_id) = self
            .window_session()
            .and_then(|s| s.chat_community_id(chat_id))
        else {
            return;
        };
        if let Some(live) = self.window_client_mut() {
            let _ = live.driver.want_community_full_info(community_id);
        }
    }
}
