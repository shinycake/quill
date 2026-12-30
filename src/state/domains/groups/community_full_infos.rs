//! The `communityFullInfo` pack of every community, one `Fetch` per
//! community: the fetch's stage, its request and its answer live in the
//! one value, so "fetched", "in flight" and "failed" cannot disagree.
use std::collections::HashMap;

use crate::ids::RequestId;
use crate::state::fetch::Fetch;
use crate::telegram::envelope::{ChatNotificationSettings, ParsedCommunityFullInfo};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommunityFullInfos {
    entries: HashMap<i64, Fetch<ParsedCommunityFullInfo>>,
    /// Reverse index from member `chat_id` to `community_id`, kept in step
    /// with `entries` so per-chat community lookups are O(1).
    chat_to_community: HashMap<i64, i64>,
}

impl CommunityFullInfos {
    /// The newest pack held for `community_id`.
    pub fn get(&self, community_id: &i64) -> Option<&ParsedCommunityFullInfo> {
        self.entries.get(community_id).and_then(Fetch::data)
    }

    fn get_mut(&mut self, community_id: &i64) -> Option<&mut ParsedCommunityFullInfo> {
        self.entries.get_mut(community_id).and_then(Fetch::data_mut)
    }

    /// Updates a cached community's notification settings without exposing
    /// mutable access to its member chat list (which would bypass
    /// `chat_to_community`).
    pub fn set_notification_settings(
        &mut self,
        community_id: i64,
        settings: ChatNotificationSettings,
    ) {
        if let Some(info) = self.get_mut(&community_id) {
            info.notification_settings = settings;
        }
    }

    /// O(1) lookup of the community full info that lists `chat_id`.
    pub fn for_chat(&self, chat_id: i64) -> Option<(i64, &ParsedCommunityFullInfo)> {
        let &community_id = self.chat_to_community.get(&chat_id)?;
        let info = self.get(&community_id)?;
        Some((community_id, info))
    }

    /// Whether a pack is held (a refetch in flight keeps the old one).
    pub fn contains_key(&self, community_id: &i64) -> bool {
        self.get(community_id).is_some()
    }

    /// Every pack held, with its community id.
    pub fn iter(&self) -> impl Iterator<Item = (&i64, &ParsedCommunityFullInfo)> {
        self.entries
            .iter()
            .filter_map(|(id, fetch)| fetch.data().map(|info| (id, info)))
    }

    pub fn values(&self) -> impl Iterator<Item = &ParsedCommunityFullInfo> {
        self.iter().map(|(_, info)| info)
    }

    /// Where the fetch for `community_id` stands.
    pub fn fetch(&self, community_id: i64) -> Option<&Fetch<ParsedCommunityFullInfo>> {
        self.entries.get(&community_id)
    }

    fn unindex_community(&mut self, community_id: i64) {
        if let Some(info) = self.entries.get(&community_id).and_then(Fetch::data) {
            for chat in &info.chats {
                if self.chat_to_community.get(&chat.chat_id) == Some(&community_id) {
                    self.chat_to_community.remove(&chat.chat_id);
                }
            }
        }
    }

    fn index_community(&mut self, community_id: i64) {
        if let Some(info) = self.entries.get(&community_id).and_then(Fetch::data) {
            for chat in &info.chats {
                self.chat_to_community.insert(chat.chat_id, community_id);
            }
        }
    }

    /// TDLib pushed the pack (`updateCommunityFullInfo`): it replaces the
    /// held one, and a request in flight is no longer waited for.
    pub fn insert(&mut self, community_id: i64, info: ParsedCommunityFullInfo) {
        self.unindex_community(community_id);
        self.entries.insert(community_id, Fetch::Ready(info));
        self.index_community(community_id);
    }

    /// The community is gone (deleted, left): its pack and fetch go.
    pub fn remove(&mut self, community_id: &i64) {
        self.unindex_community(*community_id);
        self.entries.remove(community_id);
    }

    /// Drops `chat_id` from a cached community's member list and reverse index.
    pub fn remove_chat(&mut self, community_id: i64, chat_id: i64) {
        if let Some(info) = self.get_mut(&community_id) {
            info.chats.retain(|chat| chat.chat_id != chat_id);
        }
        if self.chat_to_community.get(&chat_id) == Some(&community_id) {
            self.chat_to_community.remove(&chat_id);
        }
    }

    /// The pack is out of date (a change landed): the old one stays until
    /// the refetch replaces it, and an ask in flight is dropped.
    pub fn outdate(&mut self, community_id: i64) {
        if let Some(fetch) = self.entries.get_mut(&community_id) {
            fetch.outdate();
        }
    }

    /// A refetch is owed and nothing is in flight: never asked, or out of
    /// date. The background asks (a collapsed row, the moderation ban) go
    /// out on this, so a failure waits for a change.
    pub fn wants_fetch(&self, community_id: i64) -> bool {
        self.entries
            .get(&community_id)
            .is_none_or(Fetch::wants_fetch)
    }

    /// A person's own ask (opening the info panel, entering the mode): it
    /// also retries after a failure.
    pub fn may_ask(&self, community_id: i64) -> bool {
        self.entries
            .get(&community_id)
            .is_none_or(|fetch| fetch.wants_fetch() || matches!(fetch, Fetch::Failed { .. }))
    }

    /// The ask for `community_id` goes out as `request`.
    pub fn begin_with(&mut self, community_id: i64, request: RequestId) {
        self.entries
            .entry(community_id)
            .or_default()
            .begin_with(request);
    }

    /// The send was refused (the request never left): back to before it.
    pub fn cancel(&mut self, community_id: i64) {
        if let Some(fetch) = self.entries.get_mut(&community_id) {
            fetch.cancel();
        }
    }

    /// `request` answered with the pack; only the ask that waits for it
    /// takes it.
    pub fn answered(
        &mut self,
        community_id: i64,
        request: Option<RequestId>,
        info: ParsedCommunityFullInfo,
    ) -> bool {
        let old_chats: Vec<i64> = self
            .entries
            .get(&community_id)
            .and_then(Fetch::data)
            .map(|old| old.chats.iter().map(|chat| chat.chat_id).collect())
            .unwrap_or_default();
        let accepted = self
            .entries
            .get_mut(&community_id)
            .is_some_and(|fetch| fetch.answered(request, info));
        if accepted {
            for chat_id in old_chats {
                if self.chat_to_community.get(&chat_id) == Some(&community_id) {
                    self.chat_to_community.remove(&chat_id);
                }
            }
            self.index_community(community_id);
        }
        accepted
    }

    /// `request` failed: the background asks wait for a change.
    pub fn failed(&mut self, community_id: i64, request: Option<RequestId>, error: &str) -> bool {
        self.entries
            .get_mut(&community_id)
            .is_some_and(|fetch| fetch.failed(request, error, false))
    }

    /// TDLib sent something new about the community (`updateCommunity`):
    /// a failed fetch may be asked again.
    pub fn forget_failure(&mut self, community_id: i64) {
        if let Some(fetch) = self.entries.get_mut(&community_id) {
            fetch.clear_error();
        }
    }
}

#[cfg(test)]
impl std::ops::Index<&i64> for CommunityFullInfos {
    type Output = ParsedCommunityFullInfo;

    fn index(&self, community_id: &i64) -> &Self::Output {
        self.get(community_id).expect("no community full info")
    }
}
