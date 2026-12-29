//! Bounded memory for the message histories of chats nobody is looking at.
//!
//! `Session::histories` and `ThreadsState::topic_histories` used to keep
//! every chat's loaded window for the whole session, trimmed only per chat.
//! Telegram Desktop keeps rows for the chats on screen and lets the rest go
//! (`Data::Histories`, `History::clear`, `HistoryBlock` unloading); a chat
//! opened again is shown from what is cached and then loads what is
//! missing. This module does the same from state transitions, never from
//! a timer:
//!
//! - a chat (or forum topic) that stops being shown keeps only its newest
//!   [`CLOSED_TAIL_KEEP`] messages, enough to show at once on reopen;
//! - such tails are kept for the [`CLOSED_CHATS_MAX`] most recently used
//!   chats ([`CLOSED_TOPICS_MAX`] topics); the least recently used one is
//!   dropped whole;
//! - a chat that was left or deleted is dropped as soon as nothing shows it;
//! - live messages landing in a chat nobody shows keep that tail bounded
//!   ([`CLOSED_TAIL_CAP`]) and count as use of the chat;
//! - what is kept beside a chat's rows goes once nothing of the chat is
//!   kept: the replied-to messages fetched for its rows, their
//!   translations, its pinned list and sponsored messages (fetched again
//!   whenever the chat opens; the ads the user reported stay hidden), the
//!   index of its poll rows, and what its info panel loaded.
//!
//! A history is never pruned while any view shows it (the main window, a
//! chat window, a topic or comment thread of it) or while the UI holds it
//! ([`Session::set_history_holds`]: the source of a pending forward, the
//! chat a reply bar points at, the chat of the playing track, the chat an
//! open management box reads the member lists of), and an entry
//! with an unsent or failed local message is never dropped whole.
//!
//! A chat or topic that stops being shown is not trimmed in that same
//! event: it joins a release queue that [`Session::set_history_holds`]
//! settles once the UI's claims are in, so a claim made and a chat switched
//! in one event cannot trim the source. A release that finds the history
//! held stays queued until the hold lifts. Every history entry, however it
//! is created ([`Session::history_entry`]), joins the LRU unless a view,
//! the queue or a hold covers it, so the bound covers all of them.
use super::history_retention::Retained;
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// Newest messages a chat or topic keeps once it is no longer shown.
pub const CLOSED_TAIL_KEEP: usize = 60;
/// A closed chat's tail may grow to this many live messages before it is
/// trimmed back to [`CLOSED_TAIL_KEEP`].
pub const CLOSED_TAIL_CAP: usize = 100;
/// Closed chats that keep a tail; one more drops the least recently used.
pub const CLOSED_CHATS_MAX: usize = 16;
/// Closed forum topics that keep a tail.
pub const CLOSED_TOPICS_MAX: usize = 16;
/// Dropped chats whose deleted-message ids are remembered.
pub const DROPPED_MEMOS_MAX: usize = 64;
/// Deleted-message ids remembered per dropped chat (the newest ones).
pub const DROPPED_TOMBSTONES_MAX: usize = 256;
/// User-directory size above which [`Session::sweep_users`] drops unreferenced
/// user records from `Session::users`.
pub const USERS_SWEEP_THRESHOLD: usize = 8192;
/// Extra headroom above the post-sweep count when the active working set itself
/// exceeds [`USERS_SWEEP_THRESHOLD`], avoiding a full sweep on every `updateUser`.
const USERS_SWEEP_HYSTERESIS: usize = 1024;

/// What a dropped history entry still knows that cannot be reloaded:
/// which messages were deleted and the newest server id ever seen.
#[derive(Debug, Default, Clone)]
struct DroppedHistory {
    tombstones: BTreeSet<i64>,
    latest_seen: i64,
}

/// The memos of dropped histories, oldest evicted first: each memo carries
/// the tick it was last written, so the order is part of the entry and not
/// a second list kept in step with the map.
#[derive(Debug, Default)]
struct DroppedMemos {
    memos: BTreeMap<i64, (u64, DroppedHistory)>,
    tick: u64,
}

impl DroppedMemos {
    fn get(&self, chat_id: i64) -> Option<&DroppedHistory> {
        self.memos.get(&chat_id).map(|(_, memo)| memo)
    }

    /// Merge what `history` knows into the chat's memo and make it the
    /// newest; the oldest memos beyond [`DROPPED_MEMOS_MAX`] go.
    fn remember(&mut self, chat_id: i64, history: &HistoryState) {
        self.tick += 1;
        let (tick, memo) = self.memos.entry(chat_id).or_default();
        *tick = self.tick;
        memo.tombstones.extend(history.tombstones.iter().copied());
        while memo.tombstones.len() > DROPPED_TOMBSTONES_MAX {
            memo.tombstones.pop_first();
        }
        memo.latest_seen = memo.latest_seen.max(history.latest_seen);
        while self.memos.len() > DROPPED_MEMOS_MAX {
            let oldest = self
                .memos
                .iter()
                .min_by_key(|(_, (tick, _))| *tick)
                .map(|(id, _)| *id);
            match oldest {
                Some(id) => self.memos.remove(&id),
                None => break,
            };
        }
    }

    fn take(&mut self, chat_id: i64) -> Option<DroppedHistory> {
        self.memos.remove(&chat_id).map(|(_, memo)| memo)
    }
}

/// Which closed histories are kept, most recently used first.
#[derive(Debug, Default)]
pub struct HistoryPruning {
    /// Each closed chat: waiting for the UI's claims before it is
    /// trimmed (in the order the views closed), or a kept tail ranked by
    /// use.
    chats: Retained<i64>,
    /// The same for a chat's forum topics.
    topics: Retained<(i64, i32)>,
    /// The UI's claim on chats, replaced whole at every update: an input,
    /// not a stage of a history.
    holds: BTreeSet<ChatId>,
    dropped: DroppedMemos,
    /// The histories are the only copy of the rows ([`Session::keep_all_histories`]).
    keep_all: bool,
    /// Dynamic threshold for `maybe_sweep_users` when the active working set
    /// itself exceeds [`USERS_SWEEP_THRESHOLD`].
    users_sweep_floor: usize,
}

impl HistoryPruning {
    /// The histories are the only copy of the rows: no server can load
    /// more ([`Session::keep_all_histories`]).
    pub fn is_offline_copy(&self) -> bool {
        self.keep_all
    }

    /// Closed chats with a kept tail, most recently used first.
    pub fn closed_chats(&self) -> impl Iterator<Item = ChatId> {
        self.chats.closed_newest_first().into_iter().map(ChatId)
    }

    /// Closed topics with a kept tail, most recently used first.
    pub fn closed_topics(&self) -> impl Iterator<Item = (ChatId, i32)> {
        self.topics
            .closed_newest_first()
            .into_iter()
            .map(|(chat, topic)| (ChatId(chat), topic))
    }

    /// Chats the UI holds.
    pub fn held_chats(&self) -> impl Iterator<Item = ChatId> + '_ {
        self.holds.iter().copied()
    }

    /// Whether `chat_id` closed and its trim is still waiting for the UI's
    /// claims.
    pub fn release_pending(&self, chat_id: ChatId) -> bool {
        self.chats.is_releasing(&chat_id.0)
    }

    /// Whether `message_id` was deleted in `chat_id` before its history
    /// entry was dropped.
    pub fn dropped_tombstone(&self, chat_id: ChatId, message_id: MessageId) -> bool {
        self.dropped
            .get(chat_id.0)
            .is_some_and(|memo| memo.tombstones.contains(&message_id.0))
    }

    fn remember_dropped(&mut self, chat_id: i64, history: &HistoryState) {
        if history.tombstones.is_empty() && history.latest_seen <= 0 {
            return;
        }
        self.dropped.remember(chat_id, history);
    }

    fn take_dropped(&mut self, chat_id: i64) -> Option<DroppedHistory> {
        self.dropped.take(chat_id)
    }
}

/// The ids to drop to leave `keep` messages: the oldest ones, never a
/// pending or failed local send.
fn tail_excess(messages: &HistoryMessages, keep: usize) -> Vec<i64> {
    let excess = messages.len().saturating_sub(keep);
    messages
        .iter()
        .filter(|(_, message)| !message.pending() && !message.failed())
        .map(|(id, _)| *id)
        .take(excess)
        .collect()
}

impl HistoryState {
    /// Keep the newest `keep` messages. The window no longer reaches the
    /// chat's start.
    pub(crate) fn trim_to_tail(&mut self, keep: usize) -> usize {
        let doomed = tail_excess(&self.messages, keep);
        self.drop_unread_bar_for(&doomed);
        for id in &doomed {
            self.messages.remove(id);
            self.views.forget(*id);
        }
        if !doomed.is_empty() {
            self.set_loaded_complete(false);
        }
        doomed.len()
    }

    /// Whether dropping this entry would lose a local send in flight.
    fn has_unsent(&self) -> bool {
        self.messages
            .values()
            .any(|message| message.pending() || message.failed())
    }
}

impl TopicHistory {
    /// [`HistoryState::trim_to_tail`] for a topic: the paging cursor moves
    /// to the oldest kept message so older pages continue from there. A
    /// window short of the latest has no tail worth keeping: it goes, and
    /// the topic opens at its latest page again.
    pub(crate) fn trim_to_tail(&mut self, keep: usize) -> usize {
        if self.has_newer() {
            let before = self.messages.len();
            self.reset_window();
            return before - self.messages.len();
        }
        let doomed = tail_excess(&self.messages, keep);
        for id in &doomed {
            self.messages.remove(id);
        }
        if !doomed.is_empty() {
            self.reopen_oldest();
            if let Some(oldest) = self.messages.keys().next() {
                self.next_from_message_id = MessageId(*oldest);
            }
        }
        doomed.len()
    }
}

impl Session {
    /// This session has no server to load rows back from: the screenshot
    /// demos seed every message in memory and answer no `getChatHistory`.
    /// A trimmed tail or a dropped entry would be lost for good, and a
    /// saved scroll position could never load around its row again, so
    /// nothing is trimmed on close or dropped by the LRU. Live messages in
    /// a chat nobody shows keep the page cap, as before pruning.
    pub fn keep_all_histories(&mut self) {
        self.history_pruning.keep_all = true;
        self.history_pruning.chats.clear();
        self.history_pruning.topics.clear();
    }

    /// The UI's claim on histories that are read while their chat is not
    /// shown: the source chat of a pending forward, the chat a reply bar
    /// points at, the chat of the playing track, the chat whose member
    /// lists an open management box reads. Replaces the previous
    /// claim, then settles the release queue: held chats are never pruned,
    /// and a chat whose hold just lifted is released.
    pub fn set_history_holds(&mut self, chats: impl IntoIterator<Item = ChatId>) {
        let holds: BTreeSet<ChatId> = chats.into_iter().collect();
        if holds != self.history_pruning.holds {
            let lifted: Vec<ChatId> = self
                .history_pruning
                .holds
                .difference(&holds)
                .copied()
                .collect();
            self.history_pruning.holds = holds;
            for chat_id in lifted {
                self.release_chat_history(chat_id);
            }
        }
        self.settle_history_releases();
    }

    /// A view (main window, chat window, topic or comment thread) shows
    /// `chat_id`.
    fn chat_shown_by_view(&self, chat_id: ChatId) -> bool {
        self.chat_is_shown(chat_id)
            || self
                .views_shown()
                .any(|view| view.thread.is_some_and(|thread| thread.chat_id == chat_id))
    }

    /// Whether some view shows `chat_id` or the UI holds it: its history
    /// must stay whole.
    pub fn chat_history_in_use(&self, chat_id: ChatId) -> bool {
        self.chat_shown_by_view(chat_id) || self.history_pruning.holds.contains(&chat_id)
    }

    fn topic_shown_by_view(&self, chat_id: ChatId, topic: i32) -> bool {
        self.views_shown()
            .any(|view| view.open_chat == Some(chat_id) && view.open_topic == Some(topic))
    }

    fn topic_history_in_use(&self, chat_id: ChatId, topic: i32) -> bool {
        self.history_pruning.holds.contains(&chat_id) || self.topic_shown_by_view(chat_id, topic)
    }

    /// The chat was left and is in no list: its history has no use.
    fn chat_is_gone(&self, chat_id: ChatId) -> bool {
        self.chats.get(&chat_id.0).is_some_and(|chat| {
            chat.member_status() == Some(ChannelMemberStatus::Left)
                && !chat.in_main_list()
                && !chat.in_archive()
        })
    }

    /// A chat is shown again: it is no longer a closed tail.
    pub(crate) fn reclaim_chat_history(&mut self, chat_id: ChatId) {
        self.history_pruning.chats.reclaim(&chat_id.0);
    }

    /// A topic is shown again: it is no longer a closed tail.
    pub(crate) fn reclaim_topic_history(&mut self, chat_id: ChatId, topic: i32) {
        self.history_pruning.topics.reclaim(&(chat_id.0, topic));
    }

    /// `chat_id` stopped being shown by one view (the main window moved on
    /// or a chat window closed). It joins the release queue; once the UI's
    /// claims are in ([`Self::set_history_holds`]) and no view or hold uses
    /// it, its history and its topics shrink to a tail, or go whole for a
    /// chat that is gone.
    pub(crate) fn release_chat_history(&mut self, chat_id: ChatId) {
        if self.history_pruning.keep_all || self.chat_shown_by_view(chat_id) {
            return;
        }
        self.history_pruning.chats.queue(chat_id.0);
    }

    /// `topic` of `chat_id` stopped being shown; settled like
    /// [`Self::release_chat_history`].
    pub(crate) fn release_topic_history(&mut self, chat_id: ChatId, topic: i32) {
        if self.history_pruning.keep_all || self.topic_shown_by_view(chat_id, topic) {
            return;
        }
        self.history_pruning.topics.queue((chat_id.0, topic));
    }

    /// Trim what the release queue holds, in the order the views closed.
    /// An entry the UI still holds stays queued until its hold lifts.
    pub(crate) fn settle_history_releases(&mut self) {
        let chats = self.history_pruning.chats.take_releasing();
        for id in chats {
            let chat_id = ChatId(id);
            if self.chat_shown_by_view(chat_id) {
                continue;
            }
            if self.history_pruning.holds.contains(&chat_id) {
                self.history_pruning.chats.queue(id);
                continue;
            }
            self.release_chat_history_now(chat_id);
        }
        let topics = self.history_pruning.topics.take_releasing();
        for (chat, topic) in topics {
            let chat_id = ChatId(chat);
            if self.topic_shown_by_view(chat_id, topic) {
                continue;
            }
            if self.history_pruning.holds.contains(&chat_id) {
                self.history_pruning.topics.queue((chat, topic));
                continue;
            }
            self.release_topic_history_now(chat_id, topic);
        }
        self.prune_bounded_caches();
    }

    fn release_chat_history_now(&mut self, chat_id: ChatId) {
        if self.chat_history_in_use(chat_id) {
            return;
        }
        if self.chat_is_gone(chat_id) {
            self.forget_chat_history(chat_id);
            return;
        }
        if let Some(history) = self.histories.get_mut(&chat_id.0) {
            history.trim_to_tail(CLOSED_TAIL_KEEP);
            self.prune_reply_targets(chat_id);
            self.prune_message_translations(chat_id);
            self.history_pruning.chats.touch(chat_id.0);
        }
        // Sorted, so the LRU order (and with it the eviction victim) does
        // not depend on the hash map's iteration order.
        let mut topics: Vec<i32> = self
            .threads
            .topic_histories
            .keys()
            .filter(|(chat, _)| *chat == chat_id.0)
            .map(|(_, topic)| *topic)
            .collect();
        topics.sort_unstable();
        for topic in topics {
            self.release_topic_history_now(chat_id, topic);
        }
        self.enforce_closed_bounds(None);
    }

    fn release_topic_history_now(&mut self, chat_id: ChatId, topic: i32) {
        if self.topic_history_in_use(chat_id, topic) {
            return;
        }
        if let Some(history) = self.threads.topic_histories.get_mut(&(chat_id.0, topic)) {
            let moved = history.has_newer() | (history.trim_to_tail(CLOSED_TAIL_KEEP) > 0);
            self.history_pruning.topics.touch((chat_id.0, topic));
            // Pages asked for from the window that went would land across
            // a gap.
            if moved {
                self.drop_topic_pages_past(chat_id, topic, &[WindowEnd::Oldest, WindowEnd::Newest]);
            }
        }
        self.enforce_closed_bounds(None);
    }

    /// The history entry of `chat_id`, created when missing. An entry made
    /// for a chat no view, queue or hold covers joins the closed-chat LRU,
    /// so the number of kept histories stays bounded however they come to
    /// exist (a send answer, a delete, a read marker, a late page).
    pub(crate) fn history_entry(&mut self, chat_id: ChatId) -> &mut HistoryState {
        if !self.histories.contains_key(&chat_id.0) {
            let mut fresh = HistoryState::default();
            if let Some(memo) = self.history_pruning.take_dropped(chat_id.0) {
                fresh.tombstones.extend(memo.tombstones);
                fresh.latest_seen = memo.latest_seen;
            }
            self.histories.insert(chat_id.0, fresh);
            if !self.history_pruning.keep_all
                && !self.chat_history_in_use(chat_id)
                && !self.history_pruning.release_pending(chat_id)
            {
                self.history_pruning.chats.touch(chat_id.0);
                self.enforce_closed_bounds(Some(chat_id.0));
            }
        }
        self.histories.entry(chat_id.0).or_default()
    }

    /// [`Self::history_entry`] for a forum topic: a page that lands for a
    /// topic that was closed meanwhile recreates the entry inside the topic
    /// LRU, so [`CLOSED_TOPICS_MAX`] bounds it too.
    pub(crate) fn topic_history_entry(&mut self, chat_id: ChatId, topic: i32) -> &mut TopicHistory {
        let key = (chat_id.0, topic);
        let missing = !self.threads.topic_histories.contains_key(&key);
        if missing {
            self.threads.topic_histories.entry(key).or_default();
            if !self.history_pruning.keep_all
                && !self.topic_history_in_use(chat_id, topic)
                && !self.history_pruning.topics.is_releasing(&key)
            {
                self.history_pruning.topics.touch(key);
                self.enforce_closed_bounds(None);
            }
        }
        self.threads.topic_histories.entry(key).or_default()
    }

    /// Drop a chat's history entry whole, keeping the deleted-message ids
    /// and the newest id seen in a small bounded side table.
    fn drop_history_entry(&mut self, chat_id: i64) {
        if let Some(history) = self.histories.remove(&chat_id) {
            self.history_pruning.remember_dropped(chat_id, &history);
        }
        self.history_pruning.chats.forget(&chat_id);
        self.forget_side_tables_once_unloaded(ChatId(chat_id));
    }

    fn forget_side_tables_once_unloaded(&mut self, chat_id: ChatId) {
        let kept = self.histories.contains_key(&chat_id.0)
            || self
                .threads
                .topic_histories
                .keys()
                .any(|(chat, _)| *chat == chat_id.0);
        if kept {
            return;
        }
        self.messages
            .pinned_messages
            .retain(|(chat, _), _| *chat != chat_id.0);
        self.messages
            .reply_targets
            .retain(|&(chat, _), _| chat != chat_id.0);
        let translate = &mut self.messages.translate;
        // An answer still on its way finds no entry, so it brings none back.
        translate
            .messages
            .retain(|(chat, _, _), _| *chat != chat_id.0);
        self.forget_sponsored_messages(chat_id);
        self.messages.poll_messages.retain(|_, rows| {
            rows.retain(|&(chat, _)| chat != chat_id.0);
            !rows.is_empty()
        });
        self.messages.forget_chat_poll_voters(chat_id.0);
        self.messages.summaries.forget_chat(chat_id);
        self.forget_info_panel_data(chat_id);
    }

    /// What the info panel of `chat_id` loaded: its media counts and member
    /// lists. The info panel and the boxes that read member lists hold
    /// their chat (`ui::history_holds`), and a gallery shows its view's open
    /// chat, so none of them reaches here. A reader that opens later finds
    /// no list and asks.
    fn forget_info_panel_data(&mut self, chat_id: ChatId) {
        // A count answer only fills the entry its fetch opened, so one
        // still on its way cannot bring this back.
        self.media
            .chat_media_counts
            .retain(|(chat, _), _| *chat != chat_id.0);
        // A first page still on its way would; its answer is dropped.
        let first_pages = self.requests.ids_for_chat_where(chat_id, |purpose| {
            matches!(
                purpose,
                RequestPurpose::Groups(GroupsPurpose::GetSupergroupMembers { .. })
                    | RequestPurpose::GetBasicGroupFullInfo
            )
        });
        for extra in first_pages {
            self.requests.take(extra);
        }
        let groups = &mut self.groups;
        groups
            .supergroup_members
            .retain(|(chat, _), _| *chat != chat_id.0);
        groups.basic_group_members.remove(&chat_id.0);
        groups.forget_chat_admin_caches(chat_id.0);
    }

    /// A chat that was left or deleted: its histories go when no view
    /// shows it (a local send still in flight keeps its entry).
    pub(crate) fn forget_chat_history(&mut self, chat_id: ChatId) {
        if self.chat_history_in_use(chat_id) {
            return;
        }
        if self
            .histories
            .get(&chat_id.0)
            .is_some_and(|history| !history.has_unsent())
        {
            self.drop_history_entry(chat_id.0);
        }
        let topics: Vec<(i64, i32)> = (self.threads.topic_histories.keys())
            .filter(|(chat, _)| *chat == chat_id.0)
            .copied()
            .collect();
        for key in topics {
            self.drop_topic_pages_in_flight(key);
            self.threads.topic_histories.remove(&key);
        }
        self.history_pruning
            .topics
            .retain(|(chat, _)| *chat != chat_id.0);
        self.forget_side_tables_once_unloaded(chat_id);
    }

    /// A live message landed in a chat no view shows: keep its tail
    /// bounded and mark the chat as recently used.
    pub(crate) fn note_closed_chat_update(&mut self, chat_id: ChatId) {
        if self.history_pruning.keep_all {
            self.trim_history_window(chat_id, WindowEnd::Oldest);
            return;
        }
        if let Some(history) = self.histories.get_mut(&chat_id.0) {
            let dropped =
                history.trim_window_end(WindowEnd::Oldest, CLOSED_TAIL_CAP, CLOSED_TAIL_KEEP);
            if dropped > 0 {
                self.prune_reply_targets(chat_id);
            }
            self.history_pruning.chats.touch(chat_id.0);
            self.enforce_closed_bounds(None);
        }
    }

    /// Drop the least recently used closed histories beyond the bounds.
    fn enforce_closed_bounds(&mut self, keep: Option<i64>) {
        while self.history_pruning.chats.closed_len() > CLOSED_CHATS_MAX {
            let victim = self
                .history_pruning
                .chats
                .oldest_closed(|id| Some(*id) != keep && self.chat_history_evictable(ChatId(*id)));
            let Some(id) = victim else {
                break;
            };
            self.history_pruning.chats.forget(&id);
            self.drop_history_entry(id);
        }
        while self.history_pruning.topics.closed_len() > CLOSED_TOPICS_MAX {
            let victim = self
                .history_pruning
                .topics
                .oldest_closed(|&(chat, topic)| !self.topic_history_in_use(ChatId(chat), topic));
            let Some(key) = victim else {
                break;
            };
            self.history_pruning.topics.forget(&key);
            self.drop_topic_pages_in_flight(key);
            self.threads.topic_histories.remove(&key);
            self.forget_side_tables_once_unloaded(ChatId(key.0));
        }
    }

    fn chat_history_evictable(&self, chat_id: ChatId) -> bool {
        !self.chat_history_in_use(chat_id)
            && self
                .histories
                .get(&chat_id.0)
                .is_none_or(|history| !history.has_unsent())
    }

    /// Chats currently shown in any window, held by the UI, open in an info
    /// panel, or open in a shared-media gallery.
    fn protected_chats(&self) -> HashSet<i64> {
        let mut chats: HashSet<i64> = self.chats_shown().into_iter().map(|id| id.0).collect();
        for view in self.views_shown() {
            if let Some(chat) = view.open_chat {
                chats.insert(chat.0);
            }
            if let Some(thread) = view.thread {
                chats.insert(thread.chat_id.0);
                chats.insert(thread.origin_chat_id.0);
            }
        }
        for &chat in &self.history_pruning.holds {
            chats.insert(chat.0);
        }
        if let Some(chat) = self.info_panel_chat() {
            chats.insert(chat.0);
        }
        if let Some(InfoPanelTarget::Statistics(chat_id)) = self.users_state.open_info_panel {
            chats.insert(chat_id);
        }
        for gallery in all_shared_media(&self.media, &self.window_chats) {
            if let Some(chat) = gallery.chat_id() {
                chats.insert(chat.0);
            }
        }
        chats
    }

    fn protected_supergroups(&self, protected_chats: &HashSet<i64>) -> HashSet<i64> {
        let mut ids = HashSet::new();
        for &chat_id in protected_chats {
            if let Some(chat) = self.chats.get(&chat_id)
                && let ChatKind::Supergroup { supergroup_id, .. } = chat.kind
            {
                ids.insert(supergroup_id);
            }
        }
        if let Some(InfoPanelTarget::Supergroup(sg_id)) = self.users_state.open_info_panel {
            ids.insert(sg_id);
        }
        ids
    }

    pub(crate) fn protected_users(&self) -> HashSet<i64> {
        let protected_chats = self.protected_chats();
        self.protected_users_for(&protected_chats)
    }

    fn protected_users_for(&self, protected_chats: &HashSet<i64>) -> HashSet<i64> {
        let mut users = HashSet::new();
        if let Some(me) = self.my_user_id {
            users.insert(me);
        }
        for &chat_id in protected_chats {
            if let Some(chat) = self.chats.get(&chat_id) {
                match chat.kind {
                    ChatKind::Private { user_id } | ChatKind::Secret { user_id, .. } => {
                        users.insert(user_id.0);
                    }
                    _ => {}
                }
            }
        }
        if let Some(InfoPanelTarget::User(user_id)) = self.users_state.open_info_panel {
            users.insert(user_id);
        }
        for gallery in all_shared_media(&self.media, &self.window_chats) {
            if let Some(user_id) = gallery.playlist_user() {
                users.insert(user_id);
            }
        }
        users
    }

    fn protected_gallery_stories(&self) -> HashSet<(i64, i32)> {
        let mut stories = HashSet::new();
        for gallery in all_shared_media(&self.media, &self.window_chats) {
            let Some(chat_id) = gallery.chat_id() else {
                continue;
            };
            if let Some(tab) = gallery.tab_at(SharedMediaTab::Stories) {
                for item in &tab.items {
                    if let SharedMediaAction::Story(story_id) = item.action {
                        stories.insert((chat_id.0, story_id));
                    }
                }
            }
        }
        stories
    }

    pub(crate) fn prune_group_caches(&mut self) {
        let protected_chats = self.protected_chats();
        let protected_supergroups = self.protected_supergroups(&protected_chats);
        self.groups
            .prune_caches(&protected_chats, &protected_supergroups);
    }

    pub(crate) fn prune_supergroup_full_infos(&mut self) {
        let protected_chats = self.protected_chats();
        let protected_supergroups = self.protected_supergroups(&protected_chats);
        self.groups
            .prune_supergroup_full_infos(&protected_supergroups);
    }

    pub(crate) fn prune_user_caches(&mut self) {
        let protected_chats = self.protected_chats();
        let protected_users = self.protected_users_for(&protected_chats);
        self.users_state
            .prune_caches(&protected_users, &protected_chats);
    }

    pub(crate) fn prune_story_caches(&mut self) {
        let protected_chats = self.protected_chats();
        let protected_stories = self.protected_gallery_stories();
        self.stories
            .prune_caches(&protected_stories, &protected_chats);
    }

    /// Enforce every bounded side-cache cap and run the user-directory sweep if
    /// `Session::users` crossed its threshold. Active views, held chats, open
    /// profiles/viewers and in-flight requests are preserved.
    pub fn prune_bounded_caches(&mut self) {
        let protected_chats = self.protected_chats();
        let protected_supergroups = self.protected_supergroups(&protected_chats);
        let protected_users = self.protected_users_for(&protected_chats);
        let protected_stories = self.protected_gallery_stories();
        self.chat_list.prune_chat_previews();
        self.groups
            .prune_caches(&protected_chats, &protected_supergroups);
        self.users_state
            .prune_caches(&protected_users, &protected_chats);
        self.stories
            .prune_caches(&protected_stories, &protected_chats);
        self.messages.prune_poll_voters();
        self.messages.summaries.prune_to_cap();
        enforce_shared_media_caps(&mut self.media);
        self.maybe_sweep_users();
    }

    /// Sweep `Session::users` once it crosses [`USERS_SWEEP_THRESHOLD`] (or the
    /// hysteresis floor set after the previous sweep).
    pub(crate) fn maybe_sweep_users(&mut self) {
        let trigger = USERS_SWEEP_THRESHOLD.max(self.history_pruning.users_sweep_floor);
        if self.users.len() > trigger {
            self.sweep_users();
        }
    }

    /// Reclaim unreferenced entries from `Session::users` when the directory
    /// exceeds [`USERS_SWEEP_THRESHOLD`], keeping `me`, contacts, chat-list DM
    /// peers, active call/profile/story references, and senders referenced by
    /// loaded histories, topics and threads.
    pub fn sweep_users(&mut self) -> usize {
        if self.users.len() <= USERS_SWEEP_THRESHOLD {
            self.history_pruning.users_sweep_floor = 0;
            return 0;
        }
        let mut keep: HashSet<i64> = HashSet::new();
        if let Some(me) = self.my_user_id {
            keep.insert(me);
        }
        if let Some(contacts) = self.users_state.contacts.data() {
            keep.extend(contacts.iter().copied());
        }
        if let Some(InfoPanelTarget::User(user_id)) = self.users_state.open_info_panel {
            keep.insert(user_id);
        }
        match &self.users_state.new_contact {
            NewContact::Opening(_, user_id)
            | NewContact::Done(_, NewContactOutcome::Joined(user_id)) => {
                keep.insert(*user_id);
            }
            _ => {}
        }
        for gallery in all_shared_media(&self.media, &self.window_chats) {
            if let Some(user_id) = gallery.playlist_user() {
                keep.insert(user_id);
            }
        }
        for chat in self.chats.values() {
            match chat.kind {
                ChatKind::Private { user_id } | ChatKind::Secret { user_id, .. } => {
                    keep.insert(user_id.0);
                }
                _ => {}
            }
            if let Some(last) = chat.last.as_ref() {
                keep_sender(&mut keep, last.message.sender);
            }
            for action in &chat.sender_actions {
                keep_sender(&mut keep, Some(action.sender));
            }
        }
        for history in self.histories.values() {
            for message in history.messages.values() {
                keep_message_users(&mut keep, message);
            }
        }
        for topic in self.threads.topic_histories.values() {
            for message in topic.messages.values() {
                keep_message_users(&mut keep, message);
            }
        }
        for view in self.views_shown() {
            if let Some(thread) = view.thread {
                for message in thread.history.messages.values() {
                    keep_message_users(&mut keep, message);
                }
            }
            if let Some(sublist) = view.saved_sublist {
                for message in sublist.history.messages.values() {
                    keep_message_users(&mut keep, message);
                }
            }
            if let Some(search) = view.saved_tag_search {
                for message in search.history.messages.values() {
                    keep_message_users(&mut keep, message);
                }
            }
        }
        if let Some(call) = self.calls.active_call.as_ref() {
            keep.insert(call.user_id);
        }
        if let Some(summary) = self.calls.summary.as_ref() {
            keep.insert(summary.user_id);
        }
        for &(_, user_id, _) in &self.calls.busy_decline_queue {
            keep.insert(user_id);
        }
        for &(user_id, _) in &self.calls.busy_declined {
            keep.insert(user_id);
        }
        for message in self.calls.recent_calls.rows() {
            keep_sender(&mut keep, message.sender);
        }
        for group_call in [
            self.calls.active_group_call.as_ref(),
            self.calls.story_stream.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            for participant in group_call.participants.iter() {
                keep_sender(&mut keep, Some(participant.participant_id));
            }
        }
        if let Some(ids) = self.stories.close_friends.ids() {
            keep.extend(ids.iter().copied());
        }
        if let Some(viewers) = self.stories.viewers.as_ref() {
            for row in &viewers.rows {
                keep_sender(&mut keep, Some(row.actor));
            }
        }
        for target in self.messages.reply_targets.values() {
            if let ReplyTarget::Loaded(message) = target {
                keep_message_users(&mut keep, message);
            }
        }
        for fetch in self.groups.admin_lists.values() {
            if let AdminListFetch::Loaded(admins) = fetch {
                for admin in admins {
                    keep.insert(admin.user_id);
                }
            }
        }
        let before = self.users.len();
        self.users.retain(|id, _| keep.contains(id));
        let after = self.users.len();
        self.history_pruning.users_sweep_floor = if after >= USERS_SWEEP_THRESHOLD {
            after.saturating_add(USERS_SWEEP_HYSTERESIS)
        } else {
            0
        };
        before.saturating_sub(after)
    }
}

fn all_shared_media<'a>(
    media: &'a MediaState,
    window_chats: &'a WindowViews,
) -> impl Iterator<Item = &'a SharedMediaState> {
    std::iter::once(&media.shared_media)
        .chain(window_chats.stored().map(|(_, view)| &view.shared_media))
}

fn enforce_shared_media_caps(media: &mut MediaState) {
    for tab in &mut media.shared_media.tabs {
        tab.enforce_cap();
    }
}

fn keep_sender(keep: &mut HashSet<i64>, sender: Option<MessageSender>) {
    if let Some(MessageSender::User { user_id }) = sender {
        keep.insert(user_id);
    }
}

fn keep_message_users(keep: &mut HashSet<i64>, message: &HistoryMessage) {
    keep_sender(keep, message.sender);
    if let Some(forward) = message.forward_info.as_ref()
        && let MessageOrigin::User { user_id } = forward.origin
    {
        keep.insert(user_id.0);
    }
    if message.extras.via_bot_user_id > 0 {
        keep.insert(message.extras.via_bot_user_id);
    }
}
