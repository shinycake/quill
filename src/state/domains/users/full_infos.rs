//! The per-user `getUserFullInfo` cache: one [`Fetch`] per user, so what was
//! answered and that the last ask failed are one value, not a map and a set
//! kept in step. Bounded by [`USER_FULL_INFOS_CAP`] with LRU eviction.
use super::state::USER_FULL_INFOS_CAP;
use crate::state::fetch::Fetch;
use crate::state::{LruMap, UserFullInfoData};

/// Full infos by user id. `get` shows the data of an answered (or, after a
/// failure, last answered) ask; a failed ask is remembered so a render's
/// `ensure_user_full_info` does not repeat it.
#[derive(Debug)]
pub struct UserFullInfos {
    by_user: LruMap<i64, Fetch<UserFullInfoData>>,
}

impl Default for UserFullInfos {
    fn default() -> Self {
        Self {
            by_user: LruMap::with_evict_guard(USER_FULL_INFOS_CAP, |fetch| {
                !fetch.is_loading() && !fetch.is_idle()
            }),
        }
    }
}

impl UserFullInfos {
    pub fn len(&self) -> usize {
        self.by_user.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_user.is_empty()
    }

    /// Whether storing a value for `user_id` will trigger eviction.
    pub fn needs_eviction_for(&self, user_id: &i64) -> bool {
        self.by_user.needs_eviction_for(user_id)
    }

    pub fn get(&self, user_id: &i64) -> Option<&UserFullInfoData> {
        self.by_user.get(user_id)?.data()
    }

    pub fn get_mut(&mut self, user_id: &i64) -> Option<&mut UserFullInfoData> {
        self.by_user.get_mut(user_id)?.data_mut()
    }

    pub fn contains_key(&self, user_id: &i64) -> bool {
        self.get(user_id).is_some()
    }

    pub fn touch(&mut self, user_id: i64) {
        self.by_user.touch(&user_id);
    }

    /// A pushed update (`updateUserFullInfo`) or a seeded value: the data,
    /// and no failure. An ask still out keeps waiting for its own answer,
    /// with this as the data shown meanwhile.
    pub fn insert(&mut self, user_id: i64, data: UserFullInfoData) {
        self.insert_protecting_with(user_id, data, || |_: &i64| false);
    }

    /// Like [`Self::insert`], building the protection predicate lazily via
    /// `build_protected` ONLY when inserting `user_id` will trigger eviction.
    pub(crate) fn insert_protecting_with<F>(
        &mut self,
        user_id: i64,
        data: UserFullInfoData,
        build_protected: impl FnOnce() -> F,
    ) where
        F: Fn(&i64) -> bool,
    {
        if let Some(Fetch::Loading { stale, .. }) = self.by_user.get_mut(&user_id) {
            *stale = Some(data);
            self.by_user.touch(&user_id);
            return;
        }
        self.by_user
            .insert_protecting_with(user_id, Fetch::Ready(data), build_protected);
    }

    /// The answer of `request` (`None`: it names none). The ask that waits
    /// for it is done; one that waits for another request, started since,
    /// is not, and shows this meanwhile.
    pub fn answered(
        &mut self,
        user_id: i64,
        request: Option<crate::ids::RequestId>,
        data: UserFullInfoData,
    ) {
        self.answered_protecting_with(user_id, request, data, || |_: &i64| false);
    }

    /// Like [`Self::answered`], building the protection predicate lazily via
    /// `build_protected` ONLY when inserting `user_id` will trigger eviction.
    pub(crate) fn answered_protecting_with<F>(
        &mut self,
        user_id: i64,
        request: Option<crate::ids::RequestId>,
        data: UserFullInfoData,
        build_protected: impl FnOnce() -> F,
    ) where
        F: Fn(&i64) -> bool,
    {
        if let Some(entry) = self.by_user.get_mut(&user_id)
            && entry.is_loading()
            && !request.is_some_and(|r| entry.waits_for(r))
        {
            if let Fetch::Loading { stale, .. } = entry {
                *stale = Some(data);
            }
            self.by_user.touch(&user_id);
            return;
        }
        self.by_user
            .insert_protecting_with(user_id, Fetch::Ready(data), build_protected);
    }

    /// Evict oldest non-loading, non-protected entries past [`USER_FULL_INFOS_CAP`].
    pub(crate) fn prune_protecting(&mut self, is_protected: impl Fn(&i64) -> bool) -> usize {
        self.by_user.evict_excess(|id, _| !is_protected(id))
    }

    pub fn remove(&mut self, user_id: &i64) {
        self.by_user.remove(user_id);
    }

    /// This user's full info is needed and not cached: an idle entry the
    /// driver's pump turns into a `getUserFullInfo`, which an answer
    /// replaces and a failure turns into `Failed`.
    pub fn want(&mut self, user_id: i64) {
        if !self.by_user.touch(&user_id) {
            self.by_user
                .insert_keeping(user_id, Fetch::Idle, |_, fetch| {
                    !fetch.is_loading() && !fetch.is_idle()
                });
        }
    }

    /// Whether [`Self::want`] is still waiting for its answer: not asked
    /// yet, or asked and not answered.
    pub fn is_wanted(&self, user_id: &i64) -> bool {
        self.by_user
            .get(user_id)
            .is_some_and(|entry| entry.is_idle() || entry.is_loading())
    }

    /// Users that are wanted and not yet asked for or answered.
    pub fn wanted(&self) -> Vec<i64> {
        self.by_user
            .iter()
            .filter(|(_, entry)| entry.is_idle())
            .map(|(id, _)| *id)
            .collect()
    }

    /// The ask for this user could not be sent: it fails, and the
    /// entry's pump does not repeat it.
    pub fn fail_unsent(&mut self, user_id: i64, error: String) {
        if let Some(entry) = self.by_user.get_mut(&user_id) {
            entry.fail(error);
            self.by_user.touch(&user_id);
        } else {
            let mut entry = Fetch::Idle;
            entry.fail(error);
            self.by_user.insert_keeping(user_id, entry, |_, fetch| {
                !fetch.is_loading() && !fetch.is_idle()
            });
        }
    }

    /// `request` failed. Only the ask that waits for it is affected (an
    /// older request's late error leaves a newer ask waiting): a refresh
    /// of a user whose info is held goes back to showing it, and a first
    /// ask fails with the reason.
    pub fn failed_request(
        &mut self,
        user_id: i64,
        request: Option<crate::ids::RequestId>,
        error: String,
    ) {
        let Some(entry) = self.by_user.get_mut(&user_id) else {
            return;
        };
        if !request.is_some_and(|request| entry.waits_for(request)) {
            return;
        }
        if entry.data().is_some() {
            entry.cancel();
        } else {
            entry.fail(error);
        }
    }

    /// An ask for this user is out.
    pub fn is_loading(&self, user_id: &i64) -> bool {
        self.by_user.get(user_id).is_some_and(Fetch::is_loading)
    }

    /// Whether the last ask failed (and no answer has come since).
    /// The request the entry of `user_id` waits for, if one is out.
    pub fn request(&self, user_id: &i64) -> Option<crate::ids::RequestId> {
        self.by_user.get(user_id)?.request()
    }

    pub fn failed(&self, user_id: &i64) -> bool {
        matches!(self.by_user.get(user_id), Some(Fetch::Failed { .. }))
    }

    /// An ask went out as `request`: the entry waits for it, keeping any
    /// answer held, and a failure of it lands as `Failed` (never a
    /// spinner nothing ends).
    pub fn begin(&mut self, user_id: i64, request: crate::ids::RequestId) {
        if let Some(entry) = self.by_user.get_mut(&user_id) {
            entry.begin_with(request);
            self.by_user.touch(&user_id);
        } else {
            let mut entry = Fetch::Idle;
            entry.begin_with(request);
            self.by_user.insert_keeping(user_id, entry, |_, fetch| {
                !fetch.is_loading() && !fetch.is_idle()
            });
        }
    }

    /// An ask is out or due and nothing was answered: a spinner shows. An
    /// entry that was never asked, or that failed, does not load.
    pub fn shows_loading(&self, user_id: &i64) -> bool {
        self.by_user
            .get(user_id)
            .is_some_and(|entry| entry.is_idle() || entry.shows_loading())
    }

    /// Why the last ask failed, until an answer or a retry.
    pub fn error(&self, user_id: &i64) -> Option<&str> {
        self.by_user.get(user_id)?.error()
    }

    /// An explicit retry: the failure is forgotten, the data kept.
    pub fn forget_failure(&mut self, user_id: &i64) {
        let should_remove = if let Some(entry) = self.by_user.get_mut(user_id) {
            if matches!(entry, Fetch::Failed { .. }) {
                entry.clear_error();
                entry.is_idle()
            } else {
                false
            }
        } else {
            false
        };
        if should_remove {
            self.by_user.remove(user_id);
        }
    }
}
