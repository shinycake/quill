//! The on-device speech models TDLib lists for this account
//! (`getSpeechRecognitionModels`, `schema/td_api.tl`). What was downloaded
//! belongs to the app, not to the account: `crate::dictation::store`.
use crate::clock::Instant;
use crate::dictation::catalog::{Catalog, ListedModels};
use crate::state::fetch::Fetch;
use crate::telegram::envelope::OptionValue;
use std::time::Duration;

/// A list this old is asked for again (tdesktop `kListRefresh`).
const REFRESH: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub struct SpeechList {
    /// Option `can_recognize_speech`: whether this account may use
    /// on-device recognition at all.
    allowed: bool,
    list: Fetch<Catalog>,
    /// When the list last went out, for [`REFRESH`].
    asked_at: Option<Instant>,
}

impl SpeechList {
    pub(crate) fn apply_option(&mut self, name: &str, value: &OptionValue) {
        if name == "can_recognize_speech" {
            self.allowed = matches!(value, OptionValue::Boolean(true));
        }
    }

    pub fn allowed(&self) -> bool {
        self.allowed
    }

    pub fn list(&self) -> &Fetch<Catalog> {
        &self.list
    }

    /// What is offered: nothing before the answer, or when the account may
    /// not use it.
    pub fn catalog(&self) -> Option<&Catalog> {
        self.list
            .data()
            .filter(|catalog| self.allowed && !catalog.is_empty())
    }

    /// Whether the list should be asked for at `now`.
    pub fn is_due(&self, now: Instant) -> bool {
        self.allowed
            && !self.list.is_loading()
            && (self.list.can_ask()
                || self
                    .asked_at
                    .is_none_or(|asked| now.saturating_duration_since(asked) >= REFRESH))
    }

    pub(crate) fn asked(&mut self, request: crate::ids::RequestId, now: Instant) {
        self.asked_at = Some(now);
        self.list.begin_with(request);
    }

    pub(crate) fn answered(
        &mut self,
        request: Option<crate::ids::RequestId>,
        listed: &ListedModels,
    ) {
        self.list.answered(request, Catalog::of(listed));
    }

    pub(crate) fn failed(&mut self, request: crate::ids::RequestId) {
        self.list
            .failed(Some(request), "the list did not come", false);
    }
}

impl SpeechList {
    /// Screenshot demos and tests: the list as TDLib would have sent it.
    pub fn set_demo(&mut self, listed: &ListedModels) {
        self.allowed = true;
        self.list = Fetch::Ready(Catalog::of(listed));
        self.asked_at = Some(Instant::now());
    }
}
