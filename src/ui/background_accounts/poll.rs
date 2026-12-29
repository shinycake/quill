//! Shared poll budget, round-robin client rotation, per-account unread memo,
//! and UI redraw gating for [`super::BackgroundAccounts`].
use super::{AccountUnread, BackgroundClient, total_unread_of};
use quill::ids::AccountKey;
use quill::notify_accounts::{UnreadMemo, set_other_accounts_unread};
use std::collections::HashMap;
use std::time::Duration;

/// Shared time budget one background poll pass spends across ALL background
/// accounts combined. Round-robin rotation (`next_client_index`) gives busy
/// accounts fair turns without stalling the UI thread.
pub(super) const BACKGROUND_POLL_BUDGET: Duration = Duration::from_millis(4);

/// What changed during one background poll pass, deciding whether the main
/// window (and observing secondary chat windows) need a GPUI redraw
/// (`cx.notify()`) vs a lightweight `wake::CHROME.poke()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PollChanges {
    /// A client's status, set membership, or export note changed.
    pub(super) ui_changed: bool,
    /// At least one background account's unread count or mute state changed.
    pub(super) unread_changed: bool,
    /// The combined unread count across background accounts changed, updating
    /// the `"Quill (N)"` title on main and secondary chat windows.
    pub(super) unread_total_changed: bool,
    /// The `(count > 0, muted)` dot on the main-menu button flipped.
    pub(super) dot_flipped: bool,
    /// The Accounts dialog or main-menu grid is currently open.
    pub(super) accounts_ui_open: bool,
}

impl PollChanges {
    /// Whether the main window (and observing secondary chat windows) must
    /// repaint (`cx.notify()`).
    pub(super) fn needs_redraw(self) -> bool {
        self.ui_changed
            || self.dot_flipped
            || self.unread_total_changed
            || (self.unread_changed && self.accounts_ui_open)
    }
}

/// The main-menu unread dot's visible state: `(has_unread, all_muted)`.
pub(super) fn unread_dot(unread: AccountUnread) -> (bool, bool) {
    (unread.count > 0, unread.muted)
}

/// Next round-robin starting index after a poll pass over `len` clients that
/// started at `start` and optionally stopped early after exhausting the shared
/// budget at `stopped_at` (either `Some(idx)` when `idx` was deferred untouched
/// or `Some((idx + 1) % len)` when `idx` hit the budget mid-queue).
pub(super) fn next_round_robin_cursor(
    len: usize,
    start: usize,
    stopped_at: Option<usize>,
) -> usize {
    if len == 0 {
        return 0;
    }
    match stopped_at {
        Some(next) => next % len,
        None => (start + 1) % len,
    }
}

/// Container for background clients, their shared poll round-robin cursor, and
/// per-account [`UnreadMemo`] caches. Kept inside `BackgroundAccounts::clients`
/// so `ClientsMut` remains the single publisher of `set_other_accounts_unread`
/// and `BackgroundClient` keeps its exact fields for external callers.
#[derive(Default)]
pub(super) struct BackgroundClients {
    pub(super) list: Vec<BackgroundClient>,
    pub(super) next_client_index: usize,
    pub(super) unread_memos: HashMap<AccountKey, UnreadMemo>,
}

impl BackgroundClients {
    pub(super) fn start_index(&self) -> usize {
        if self.list.is_empty() {
            0
        } else {
            self.next_client_index % self.list.len()
        }
    }

    pub(super) fn set_next_index(&mut self, next: usize) {
        if self.list.is_empty() {
            self.next_client_index = 0;
        } else {
            self.next_client_index = next % self.list.len();
        }
    }

    pub(super) fn prune_and_publish(&mut self) {
        let list = &self.list;
        self.unread_memos
            .retain(|key, _| list.iter().any(|client| &client.key == key));
        if list.is_empty() {
            self.next_client_index = 0;
        } else {
            self.next_client_index %= list.len();
        }
        set_other_accounts_unread(total_unread_of(list));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::background_accounts::{ClientStage, Down};
    use quill::diagnostics::{DiagnosticSink, DiscardSink};
    use quill::state::Session;
    use quill::telegram::client::copy_and_parse;
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn poll_changes_redraws_on_title_total_change_and_skips_idle_ticks() {
        let idle = PollChanges::default();
        assert!(!idle.needs_redraw());

        // Per-account shift (e.g. account A +1, account B -1) with unchanged
        // combined total and unchanged dot skips redraw while accounts UI is
        // closed, but redraws when the accounts UI is open.
        let same_total_closed = PollChanges {
            ui_changed: false,
            unread_changed: true,
            unread_total_changed: false,
            dot_flipped: false,
            accounts_ui_open: false,
        };
        assert!(!same_total_closed.needs_redraw());

        let same_total_open = PollChanges {
            accounts_ui_open: true,
            ..same_total_closed
        };
        assert!(same_total_open.needs_redraw());

        // Any change in the combined unread total (e.g. 1 -> 2) must notify so
        // main and secondary window titles ("Quill (N)") update immediately.
        let total_changed_closed = PollChanges {
            unread_total_changed: true,
            ..same_total_closed
        };
        assert!(total_changed_closed.needs_redraw());

        let dot_flipped = PollChanges {
            dot_flipped: true,
            ..same_total_closed
        };
        assert!(dot_flipped.needs_redraw());

        let status_changed = PollChanges {
            ui_changed: true,
            unread_changed: false,
            unread_total_changed: false,
            dot_flipped: false,
            accounts_ui_open: false,
        };
        assert!(status_changed.needs_redraw());
    }

    #[test]
    fn unread_dot_tracks_visibility_and_muted_edges_only() {
        assert_eq!(
            unread_dot(AccountUnread {
                count: 0,
                muted: false
            }),
            (false, false)
        );
        assert_eq!(
            unread_dot(AccountUnread {
                count: 1,
                muted: false
            }),
            (true, false)
        );
        assert_eq!(
            unread_dot(AccountUnread {
                count: 42,
                muted: false
            }),
            (true, false)
        );
        assert_eq!(
            unread_dot(AccountUnread {
                count: 42,
                muted: true
            }),
            (true, true)
        );
    }

    #[test]
    fn round_robin_cursor_rotates_and_resumes_after_budget_exhaustion() {
        assert_eq!(next_round_robin_cursor(0, 0, None), 0);
        // Full pass rotates start by 1 so no client always runs first.
        assert_eq!(next_round_robin_cursor(4, 0, None), 1);
        assert_eq!(next_round_robin_cursor(4, 3, None), 0);
        // Exhausting budget mid-pass resumes at the next client.
        assert_eq!(next_round_robin_cursor(4, 0, Some(2)), 2);
        assert_eq!(next_round_robin_cursor(4, 2, Some(4)), 0);
    }

    #[test]
    fn background_clients_memo_caches_and_prunes_removed_accounts() {
        let sink: Arc<dyn DiagnosticSink> = Arc::new(DiscardSink);
        let seq = AtomicU64::new(0);
        let key_a = AccountKey::new("account-a").unwrap();
        let key_b = AccountKey::new("account-b").unwrap();
        let mut session = Session::new(key_a.clone(), sink.clone());
        let chat = json!({
            "@type": "updateNewChat",
            "chat": {
                "id": 10,
                "title": "Alice",
                "unread_count": 3,
                "type": {"@type": "chatTypePrivate", "user_id": 10}
            }
        })
        .to_string();
        session.apply(copy_and_parse(&chat, &seq, &sink).unwrap());
        let pos = json!({
            "@type": "updateChatPosition",
            "chat_id": 10,
            "position": {
                "@type": "chatPosition",
                "list": {"@type": "chatListMain"},
                "order": "100",
                "is_pinned": false
            }
        })
        .to_string();
        session.apply(copy_and_parse(&pos, &seq, &sink).unwrap());

        let mut clients = BackgroundClients::default();
        clients.list.push(BackgroundClient {
            key: key_a.clone(),
            stage: ClientStage::Down(Down::SignedOut),
            unread: AccountUnread::default(),
        });
        clients.list.push(BackgroundClient {
            key: key_b.clone(),
            stage: ClientStage::Down(Down::SignedOut),
            unread: AccountUnread::default(),
        });
        let first = clients
            .unread_memos
            .entry(key_a.clone())
            .or_default()
            .get(&session);
        let second = clients
            .unread_memos
            .entry(key_a.clone())
            .or_default()
            .get(&session);
        assert_eq!(first, second);
        assert_eq!(first.count, 3);
        assert!(clients.unread_memos.contains_key(&key_a));

        // Removing key_a prunes its memo and clamps the round-robin cursor.
        clients.next_client_index = 1;
        clients.list.retain(|c| c.key != key_a);
        clients.prune_and_publish();
        assert!(!clients.unread_memos.contains_key(&key_a));
        assert_eq!(clients.start_index(), 0);
    }
}
