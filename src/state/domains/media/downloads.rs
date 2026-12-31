//! What the user (or an automatic path) asked to download, and the status
//! every row shows. TDLib's file state (`ParsedFile::local`) says whether a
//! transfer is active or finished; this module only stores what TDLib
//! cannot know: who asked, whether the user paused it, and how a request
//! ended. Status is computed from both, never stored.
use std::collections::{HashMap, HashSet, VecDeque};

use super::{ChangedFiles, FileMap, SaveTarget};
use crate::ids::ChatId;

const RECENT_CAP: usize = 50;
/// Bounded log of download-intent revisions kept for targeted view invalidation.
pub const CHANGED_DOWNLOADS_CAP: usize = 256;

/// Who asked for the download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadOrigin {
    /// Thumbnails, avatars, sounds, auto-download of chat media.
    Auto,
    /// An automatic download of the media of the open chat `ChatId` (rows
    /// the chat shows): its progress redraws the rows of that chat.
    AutoChat(ChatId),
    /// A history row, the viewer or the downloads manager. Listed in the
    /// downloads manager and pausable.
    User,
    /// The story viewer warming a story next to the current one: often
    /// only a prefix of a video, at a priority below the current story's.
    /// A request for the whole file replaces it.
    Preload,
    /// An automatic download that took over a story preload: the viewer
    /// still asks for the whole file at its own priority when the story
    /// becomes current.
    AutoOverPreload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The file is wanted (the request goes out with the want, or waits
    /// for TDLib); TDLib's file state tells how far it is. The intent, not
    /// a request to match.
    Wanted,
    /// The request is out and the user paused it (a listed user download).
    Paused,
    /// The request ended without completing. User requests offer Retry;
    /// automatic ones are not re-sent on every ingest.
    Ended(EndCause),
    /// The user cancelled. Hides a stale `is_downloading_active` until
    /// TDLib confirms with an idle update.
    Cancelled,
}

/// What ended a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EndCause {
    /// The request failed: an error answer, or it never reached TDLib.
    Refused,
    /// TDLib reported the transfer idle. It can report that for a moment
    /// and go on to finish the file.
    Stalled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Intent {
    origin: DownloadOrigin,
    phase: Phase,
}

impl Phase {
    /// A request is out and not cancelled (paused ones included).
    fn is_out(self) -> bool {
        matches!(self, Self::Wanted | Self::Paused)
    }
}

/// What a row shows for a file, derived from its intent and TDLib's file
/// state on every read; never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStatusView {
    Idle,
    Downloading,
    Paused,
    Failed,
    Done,
}

/// One intent per file id plus the log of finished user downloads.
///
/// `entries` also holds every thumbnail and avatar request, so the counts
/// and id lists the UI reads each frame come from small indexes kept in
/// step by `put`, the only writer of `entries`.
#[derive(Clone, Debug, Default)]
pub struct DownloadIntents {
    entries: HashMap<i32, Intent>,
    finished: VecDeque<i32>,
    /// Requests out and not cancelled, any origin.
    requested: usize,
    /// Requested user downloads.
    user: HashSet<i32>,
    /// User downloads that ended without completing.
    failed: HashSet<i32>,
    /// Requested preloads.
    preloads: HashSet<i32>,
    /// The chat of the message a listed download came from, and the
    /// message when known (0 otherwise), noted when it starts
    /// (`note_chat`, `note_origin`): the downloads panel tags its row with
    /// the chat. Kept while the file has an intent or a place in
    /// `finished`.
    chats: HashMap<i32, (ChatId, i64)>,
    /// Where the user wants a user download copied when it finishes
    /// (`save_to`; `ui::folder_saves`). Kept while the file has a user
    /// intent that is not cancelled (an end keeps it: TDLib's idle update
    /// can come before a pause, and Retry resumes the same download);
    /// `put` drops it on a cancel, a removal, another origin or `clear`.
    targets: HashMap<i32, SaveTarget>,
    /// Monotonic revision moved on every intent change (including removals).
    revision: u64,
    /// Bounded ring of `(revision, file_id)` changes for targeted UI
    /// invalidation.
    changed: VecDeque<(u64, i32)>,
    /// Revisions `<= changed_floor` are no longer represented in `changed`;
    /// any reader at `since_rev < changed_floor` receives
    /// [`ChangedFiles::Overflow`].
    changed_floor: u64,
}

impl DownloadIntents {
    /// The intents of the files `ids` name only: what a view reads of one
    /// item, without copying every thumbnail and avatar request.
    pub fn only(&self, ids: &[i32]) -> DownloadIntents {
        let mut kept = DownloadIntents::default();
        for id in ids {
            if let Some(intent) = self.entries.get(id) {
                kept.put(*id, Some(*intent));
            }
            if let Some(chat) = self.chats.get(id) {
                kept.chats.insert(*id, *chat);
            }
            if self.finished.contains(id) && !kept.finished.contains(id) {
                kept.finished.push_back(*id);
            }
        }
        kept.revision = self.revision;
        kept.changed.clear();
        kept.changed_floor = self.revision;
        kept
    }

    fn note_change(&mut self, file_id: i32) {
        self.revision = self.revision.wrapping_add(1);
        if self.changed.len() >= CHANGED_DOWNLOADS_CAP
            && let Some((evicted_rev, _)) = self.changed.pop_front()
        {
            self.changed_floor = evicted_rev;
        }
        self.changed.push_back((self.revision, file_id));
    }

    /// The request is out (retry clears an earlier end).
    pub fn begin(&mut self, file_id: i32, origin: DownloadOrigin) {
        if file_id == 0 {
            return;
        }
        let paused = self
            .entries
            .get(&file_id)
            .is_some_and(|i| i.phase == Phase::Paused && origin == i.origin);
        self.put(
            file_id,
            Some(Intent {
                origin,
                phase: if paused { Phase::Paused } else { Phase::Wanted },
            }),
        );
    }

    /// The single writer of `entries`: replaces or removes one intent and
    /// keeps the indexes in step.
    fn put(&mut self, file_id: i32, intent: Option<Intent>) {
        let old = match intent {
            Some(new) => self.entries.insert(file_id, new),
            None => {
                if !self.finished.contains(&file_id) {
                    self.chats.remove(&file_id);
                }
                self.entries.remove(&file_id)
            }
        };
        let keeps_target = intent
            .is_some_and(|new| new.origin == DownloadOrigin::User && new.phase != Phase::Cancelled);
        if !keeps_target {
            self.targets.remove(&file_id);
        }
        if let Some(old) = old {
            if old.phase.is_out() {
                self.requested = self.requested.saturating_sub(1);
            }
            self.user.remove(&file_id);
            self.failed.remove(&file_id);
            self.preloads.remove(&file_id);
        }
        if let Some(new) = intent {
            match (new.phase, new.origin) {
                (Phase::Wanted | Phase::Paused, DownloadOrigin::User) => {
                    self.user.insert(file_id);
                }
                (Phase::Wanted | Phase::Paused, DownloadOrigin::Preload) => {
                    self.preloads.insert(file_id);
                }
                (Phase::Ended(_), DownloadOrigin::User) => {
                    self.failed.insert(file_id);
                }
                _ => {}
            }
            if new.phase.is_out() {
                self.requested += 1;
            }
        }
        if old != intent {
            self.note_change(file_id);
        }
    }

    /// Copy the requested user download `file_id` to `target` when it
    /// finishes. Ignored unless that download is out.
    pub fn save_to(&mut self, file_id: i32, target: SaveTarget) {
        if self.is_user(file_id) {
            self.targets.insert(file_id, target);
        }
    }

    /// The file finished: where it is to be copied, if anywhere.
    pub fn take_target(&mut self, file_id: i32) -> Option<SaveTarget> {
        self.targets.remove(&file_id)
    }

    /// The request failed. A user's cancel is not a failure: TDLib answers
    /// the cancelled request with an error.
    pub fn end(&mut self, file_id: i32) {
        match self.get(file_id) {
            Some(i) if i.phase == Phase::Cancelled => self.put(file_id, None),
            Some(i) => {
                let origin = i.origin;
                self.end_as(file_id, origin);
            }
            None => self.end_as(file_id, DownloadOrigin::Auto),
        }
    }

    /// A cancel went out and TDLib has not reported the transfer idle yet.
    pub fn is_cancelling(&self, file_id: i32) -> bool {
        self.get(file_id)
            .is_some_and(|i| i.phase == Phase::Cancelled)
    }

    /// TDLib reports the transfer idle: the cancel took effect.
    pub fn confirm_cancel(&mut self, file_id: i32) {
        if self
            .get(file_id)
            .is_some_and(|i| i.phase == Phase::Cancelled)
        {
            self.put(file_id, None);
        }
    }

    pub fn end_as(&mut self, file_id: i32, origin: DownloadOrigin) {
        self.put_end(file_id, origin, EndCause::Refused);
    }

    /// TDLib reports a requested transfer idle without completing.
    pub fn stall(&mut self, file_id: i32) {
        let origin = self.get(file_id).map_or(DownloadOrigin::Auto, |i| i.origin);
        self.put_end(file_id, origin, EndCause::Stalled);
    }

    fn put_end(&mut self, file_id: i32, origin: DownloadOrigin, cause: EndCause) {
        self.put(
            file_id,
            Some(Intent {
                origin,
                phase: Phase::Ended(cause),
            }),
        );
    }

    /// TDLib reports a stalled transfer active again: the request is out.
    pub fn resume_stalled(&mut self, file_id: i32) {
        if let Some(intent) = self.get(file_id).copied()
            && intent.phase == Phase::Ended(EndCause::Stalled)
        {
            self.put(
                file_id,
                Some(Intent {
                    phase: Phase::Wanted,
                    ..intent
                }),
            );
        }
    }

    /// The request failed (see [`Self::end`]), whatever asked.
    pub fn is_refused(&self, file_id: i32) -> bool {
        self.get(file_id)
            .is_some_and(|i| i.phase == Phase::Ended(EndCause::Refused))
    }

    /// The transfer went idle and may still resume (see [`Self::stall`]).
    pub fn is_stalled(&self, file_id: i32) -> bool {
        self.get(file_id)
            .is_some_and(|i| i.phase == Phase::Ended(EndCause::Stalled))
    }

    /// Stop tracking an in-flight request (completed, undownloadable, or
    /// the file left the list). A recorded end stays.
    pub fn settle(&mut self, file_id: i32) {
        if self
            .entries
            .get(&file_id)
            .is_some_and(|i| !matches!(i.phase, Phase::Ended(_)))
        {
            self.put(file_id, None);
        }
    }

    /// The user cancelled.
    pub fn cancel(&mut self, file_id: i32) {
        if let Some(intent) = self.get(file_id).copied()
            && intent.phase.is_out()
        {
            self.put(
                file_id,
                Some(Intent {
                    phase: Phase::Cancelled,
                    ..intent
                }),
            );
        }
    }

    /// The user cancelled a transfer TDLib runs with no request of ours
    /// (another device, a resume): the row stops showing progress at once,
    /// and TDLib's idle update clears it (`confirm_cancel`).
    pub fn cancel_untracked(&mut self, file_id: i32) {
        let origin = self.get(file_id).map_or(DownloadOrigin::Auto, |i| i.origin);
        self.put(
            file_id,
            Some(Intent {
                origin,
                phase: Phase::Cancelled,
            }),
        );
    }

    /// An explicit request after a stall: let the automatic path try again.
    pub fn clear_stalled(&mut self, file_id: i32) {
        if self.is_stalled_auto(file_id) {
            self.put(file_id, None);
        }
    }

    /// Forget any record of the file (it left the downloads list, or it
    /// finished and nothing needs remembering).
    pub fn forget(&mut self, file_id: i32) {
        self.put(file_id, None);
    }

    /// Pause state from the downloads list; only a requested user download
    /// can be paused.
    pub fn set_paused(&mut self, file_id: i32, paused: bool) {
        if let Some(intent) = self.get(file_id).copied()
            && intent.origin == DownloadOrigin::User
            && intent.phase.is_out()
        {
            let phase = if paused { Phase::Paused } else { Phase::Wanted };
            self.put(file_id, Some(Intent { phase, ..intent }));
        }
    }

    /// A user download the list API reports, possibly started elsewhere.
    pub fn adopt(&mut self, file_id: i32, paused: bool) {
        self.begin(file_id, DownloadOrigin::User);
        self.set_paused(file_id, paused);
    }

    /// A finished user download enters the recent list (deduped, capped).
    pub fn record_finished(&mut self, file_id: i32) {
        self.finished.retain(|id| *id != file_id);
        self.finished.push_back(file_id);
        while self.finished.len() > RECENT_CAP {
            if let Some(old) = self.finished.pop_front() {
                self.drop_chat_unless_tracked(old);
            }
        }
    }

    pub fn drop_finished(&mut self, file_id: i32) {
        self.finished.retain(|id| *id != file_id);
        self.drop_chat_unless_tracked(file_id);
    }

    fn drop_chat_unless_tracked(&mut self, file_id: i32) {
        if !self.entries.contains_key(&file_id) && !self.finished.contains(&file_id) {
            self.chats.remove(&file_id);
        }
    }

    /// The download of `file_id` came from a message in `chat_id`.
    pub fn note_chat(&mut self, file_id: i32, chat_id: ChatId) {
        if file_id != 0 && chat_id.0 != 0 {
            let message = self.chats.get(&file_id).map_or(0, |(_, message)| *message);
            self.chats.insert(file_id, (chat_id, message));
        }
    }

    /// The download of `file_id` came from message `message_id` in
    /// `chat_id`.
    pub fn note_origin(&mut self, file_id: i32, chat_id: ChatId, message_id: i64) {
        if file_id != 0 && chat_id.0 != 0 {
            self.chats.insert(file_id, (chat_id, message_id));
        }
    }

    /// The chat a download came from, when it was noted at its start.
    pub fn chat_of(&self, file_id: i32) -> Option<ChatId> {
        self.chats.get(&file_id).map(|(chat, _)| *chat)
    }

    /// The message a download came from, when it was noted: the key that
    /// finds it again in another TDLib instance, whose file ids differ.
    pub fn origin_of(&self, file_id: i32) -> Option<(ChatId, i64)> {
        self.chats
            .get(&file_id)
            .copied()
            .filter(|(_, message)| *message > 0)
    }

    /// Everything goes (the session closed).
    pub fn clear(&mut self) {
        let had_entries = !self.entries.is_empty();
        self.entries.clear();
        self.user.clear();
        self.failed.clear();
        self.preloads.clear();
        self.requested = 0;
        self.finished.clear();
        self.chats.clear();
        self.targets.clear();
        if had_entries {
            self.revision = self.revision.wrapping_add(1);
        }
        self.changed.clear();
        self.changed_floor = self.revision;
    }

    /// Monotonic revision bumped whenever any download intent changes or is
    /// removed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// File ids whose download intent changed or was removed after `since_rev`,
    /// sorted and deduplicated, or [`ChangedFiles::Overflow`] when the bounded
    /// ring can no longer answer for `since_rev`.
    pub fn changed_since(&self, since_rev: u64) -> ChangedFiles {
        if since_rev == self.revision {
            return ChangedFiles::None;
        }
        if since_rev > self.revision || since_rev < self.changed_floor {
            return ChangedFiles::Overflow;
        }
        let mut ids: Vec<i32> = self
            .changed
            .iter()
            .filter(|(rev, _)| *rev > since_rev)
            .map(|(_, id)| *id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ChangedFiles::Ids(ids)
    }

    fn get(&self, file_id: i32) -> Option<&Intent> {
        self.entries.get(&file_id)
    }

    /// Any request or end is recorded for the file.
    pub fn has_record(&self, file_id: i32) -> bool {
        self.entries.contains_key(&file_id)
    }

    /// A request is out and not cancelled (paused ones included).
    pub fn is_requested(&self, file_id: i32) -> bool {
        self.get(file_id).is_some_and(|i| i.phase.is_out())
    }

    pub fn is_user(&self, file_id: i32) -> bool {
        self.get(file_id)
            .is_some_and(|i| i.phase.is_out() && i.origin == DownloadOrigin::User)
    }

    pub fn is_paused(&self, file_id: i32) -> bool {
        self.get(file_id).is_some_and(|i| i.phase == Phase::Paused)
    }

    /// The open chat whose media rows asked for this download, while it is
    /// out.
    pub fn asked_by_chat(&self, file_id: i32) -> Option<ChatId> {
        match self.get(file_id) {
            Some(Intent {
                origin: DownloadOrigin::AutoChat(chat),
                phase,
            }) if phase.is_out() => Some(*chat),
            _ => None,
        }
    }

    /// The automatic download of `file_id` that is out was asked by the rows
    /// of the open chat `chat_id`. Another origin keeps its own.
    pub fn note_open_chat(&mut self, file_id: i32, chat_id: ChatId) {
        if let Some(intent) = self.get(file_id).copied()
            && intent.origin == DownloadOrigin::Auto
            && intent.phase.is_out()
        {
            self.put(
                file_id,
                Some(Intent {
                    origin: DownloadOrigin::AutoChat(chat_id),
                    ..intent
                }),
            );
        }
    }

    /// The Downloads panel lists the file: a finished or failed user
    /// download.
    pub fn is_listed(&self, file_id: i32) -> bool {
        self.finished.contains(&file_id) || self.failed.contains(&file_id)
    }

    /// A user download that ended without completing.
    pub fn is_failed(&self, file_id: i32) -> bool {
        self.get(file_id)
            .is_some_and(|i| matches!(i.phase, Phase::Ended(_)) && i.origin == DownloadOrigin::User)
    }

    /// An automatic download or a preload that ended (a preloaded prefix
    /// ends there); the automatic path skips it.
    pub fn is_stalled_auto(&self, file_id: i32) -> bool {
        self.get(file_id)
            .is_some_and(|i| matches!(i.phase, Phase::Ended(_)) && i.origin != DownloadOrigin::User)
    }

    /// The file's last request was a preload, running or ended, so a
    /// request for the whole file must still go out.
    pub fn is_preload(&self, file_id: i32) -> bool {
        self.get(file_id)
            .is_some_and(|i| i.origin == DownloadOrigin::Preload)
    }

    /// The file's last request was a story preload, or an automatic
    /// download that took one over, so the story viewer's request for the
    /// whole file at its priority must still go out.
    pub fn is_story_preloaded(&self, file_id: i32) -> bool {
        self.get(file_id).is_some_and(|i| {
            matches!(
                i.origin,
                DownloadOrigin::Preload | DownloadOrigin::AutoOverPreload
            )
        })
    }

    /// Preloads still running.
    pub fn preload_ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.preloads.iter().copied()
    }

    pub fn requested_count(&self) -> usize {
        self.requested
    }

    pub fn user_ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.user.iter().copied()
    }

    pub fn user_count(&self) -> usize {
        self.user.len()
    }

    /// Failed user downloads whose file is not transferring again.
    pub fn failed_ids<'a>(&'a self, files: &'a FileMap) -> impl Iterator<Item = i32> + 'a {
        self.failed
            .iter()
            .copied()
            .filter(|id| self.status(*id, files) == DownloadStatusView::Failed)
    }

    /// Finished user downloads, oldest first, minus the ones TDLib now
    /// reports as no longer on disk (cache cleared).
    pub fn recent<'a>(&'a self, files: &'a FileMap) -> impl Iterator<Item = i32> + 'a {
        self.finished.iter().copied().filter(|id| {
            files
                .get(id)
                .is_none_or(|f| f.local.is_downloading_completed())
        })
    }

    /// Like [`Self::recent`], also keeping downloads whose TDLib cache
    /// copy was released after saving to the download folder (`saves`).
    pub fn recent_with_saves<'a>(
        &'a self,
        files: &'a FileMap,
        saves: &'a crate::state::FolderSaves,
    ) -> impl Iterator<Item = i32> + 'a {
        self.finished.iter().copied().filter(|id| {
            let file = files.get(id);
            let remote = file.map(|f| f.remote_unique_id.as_str());
            saves.copy_for(*id, remote).is_some()
                || file.is_none_or(|f| f.local.is_downloading_completed())
        })
    }

    /// The status a row shows. TDLib's file state wins: a finished file is
    /// Done whatever was asked, and a transfer TDLib reports active is
    /// Downloading unless the user cancelled it.
    pub fn status(&self, file_id: i32, files: &FileMap) -> DownloadStatusView {
        let local = files.get(&file_id).map(|f| &f.local);
        if local.is_some_and(|l| l.is_downloading_completed()) {
            return DownloadStatusView::Done;
        }
        let active = local.is_some_and(|l| l.is_downloading_active());
        match self.get(file_id) {
            Some(Intent {
                phase: Phase::Paused,
                ..
            }) => DownloadStatusView::Paused,
            Some(Intent {
                phase: Phase::Wanted,
                ..
            }) => DownloadStatusView::Downloading,
            Some(Intent {
                phase: Phase::Cancelled,
                ..
            }) => DownloadStatusView::Idle,
            Some(Intent {
                phase: Phase::Ended(_),
                origin: DownloadOrigin::User,
                ..
            }) if !active => DownloadStatusView::Failed,
            _ if active => DownloadStatusView::Downloading,
            _ => DownloadStatusView::Idle,
        }
    }

    /// The last request for the file ended without completing and nothing
    /// is transferring it again, whatever asked (an automatic download's
    /// end reads as `Idle` in `status`, which only fails user downloads).
    pub fn ended_without_file(&self, file_id: i32, files: &FileMap) -> bool {
        let local = files.get(&file_id).map(|f| &f.local);
        let running =
            local.is_some_and(|l| l.is_downloading_active() || l.is_downloading_completed());
        !running
            && self
                .get(file_id)
                .is_some_and(|i| matches!(i.phase, Phase::Ended(_)))
    }

    /// The file has no transfer under way and none will start: its last
    /// request ended without completing or was cancelled, or nothing asked
    /// for it (the intent was cleared). A waiter that started a download
    /// stops waiting on this.
    pub fn gave_up(&self, file_id: i32, files: &FileMap) -> bool {
        let local = files.get(&file_id).map(|f| &f.local);
        let running =
            local.is_some_and(|l| l.is_downloading_active() || l.is_downloading_completed());
        !running
            && self
                .get(file_id)
                .is_none_or(|i| matches!(i.phase, Phase::Ended(_) | Phase::Cancelled))
    }

    /// A transfer is under way (paused ones count: the row keeps its
    /// progress).
    pub fn is_downloading(&self, file_id: i32, files: &FileMap) -> bool {
        matches!(
            self.status(file_id, files),
            DownloadStatusView::Downloading | DownloadStatusView::Paused
        )
    }

    /// True if at least one listed user download is unfinished (`Downloading`
    /// or `Paused`) so Pause All / Resume All applies to it.
    pub fn has_pauseable(&self, files: &FileMap) -> bool {
        self.user_ids().any(|id| {
            matches!(
                self.status(id, files),
                DownloadStatusView::Downloading | DownloadStatusView::Paused
            )
        })
    }

    /// True if there is at least one unfinished user download and every one of
    /// them is paused (`Phase::Paused`).
    pub fn all_user_paused(&self, files: &FileMap) -> bool {
        let mut any = false;
        for id in self.user_ids() {
            if matches!(
                self.status(id, files),
                DownloadStatusView::Downloading | DownloadStatusView::Paused
            ) {
                any = true;
                if !self.is_paused(id) {
                    return false;
                }
            }
        }
        any
    }

    /// Flips every unfinished listed user download to `paused` (`Paused` or
    /// `Wanted`) and returns their file IDs.
    pub fn set_all_user_paused(&mut self, files: &FileMap, paused: bool) -> Vec<i32> {
        let ids: Vec<i32> = self
            .user_ids()
            .filter(|id| {
                matches!(
                    self.status(*id, files),
                    DownloadStatusView::Downloading | DownloadStatusView::Paused
                )
            })
            .collect();
        for &id in &ids {
            self.set_paused(id, paused);
        }
        ids
    }

    /// Clears listed downloads matching `scope` from local intent/recent/failed
    /// tracking and returns the cleared file IDs.
    pub fn clear_listed(&mut self, scope: DownloadClearScope) -> Vec<i32> {
        let mut ids: Vec<i32> = match scope {
            DownloadClearScope::All => self
                .user
                .iter()
                .chain(self.failed.iter())
                .chain(self.finished.iter())
                .copied()
                .collect(),
            DownloadClearScope::OnlyActive => self
                .user
                .iter()
                .chain(self.failed.iter())
                .copied()
                .collect(),
            DownloadClearScope::OnlyCompleted => self.finished.iter().copied().collect(),
        };
        ids.sort_unstable();
        ids.dedup();
        for &id in &ids {
            match scope {
                DownloadClearScope::All => {
                    self.forget(id);
                    self.drop_finished(id);
                }
                DownloadClearScope::OnlyActive => self.forget(id),
                DownloadClearScope::OnlyCompleted => self.drop_finished(id),
            }
        }
        ids
    }
}

/// Which entries `removeAllFilesFromDownloads` removes from the download list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadClearScope {
    /// Remove both active/paused and completed downloads (`only_active: false, only_completed: false`).
    #[default]
    All,
    /// Remove only active (including paused) downloads (`only_active: true, only_completed: false`).
    OnlyActive,
    /// Remove only completed downloads (`only_active: false, only_completed: true`).
    OnlyCompleted,
}

impl DownloadClearScope {
    /// Maps the scope to TDLib's `(only_active, only_completed)` flags.
    pub const fn flags(self) -> (bool, bool) {
        match self {
            Self::All => (false, false),
            Self::OnlyActive => (true, false),
            Self::OnlyCompleted => (false, true),
        }
    }
}

#[cfg(test)]
mod revision_tests {
    use super::{CHANGED_DOWNLOADS_CAP, ChangedFiles, DownloadIntents, DownloadOrigin};

    #[test]
    fn tracks_every_mutation_including_removals_and_same_tick_start_finish() {
        let mut downloads = DownloadIntents::default();
        assert_eq!(downloads.revision(), 0);
        assert_eq!(downloads.changed_since(0), ChangedFiles::None);

        // Start two downloads.
        downloads.begin(10, DownloadOrigin::User);
        downloads.begin(20, DownloadOrigin::Auto);
        assert!(downloads.revision() >= 2);
        assert_eq!(downloads.changed_since(0), ChangedFiles::Ids(vec![10, 20]));

        // Same-tick start(30) + settle(20) keeps requested_count equal, yet
        // revision advances and reports both ids.
        let before_tick = downloads.revision();
        let count_before = downloads.requested_count();
        downloads.begin(30, DownloadOrigin::User);
        downloads.settle(20);
        assert_eq!(downloads.requested_count(), count_before);
        assert!(downloads.revision() > before_tick);
        assert_eq!(
            downloads.changed_since(before_tick),
            ChangedFiles::Ids(vec![20, 30])
        );

        // Cancel + confirm_cancel records the removal even after has_record is false.
        let before_cancel = downloads.revision();
        downloads.cancel(10);
        let after_cancel = downloads.revision();
        assert_eq!(
            downloads.changed_since(before_cancel),
            ChangedFiles::Ids(vec![10])
        );
        downloads.confirm_cancel(10);
        assert!(!downloads.has_record(10));
        assert_eq!(
            downloads.changed_since(after_cancel),
            ChangedFiles::Ids(vec![10])
        );

        // Stalled auto -> clear_stalled records removal.
        downloads.end_as(40, DownloadOrigin::Auto);
        let before_clear_stalled = downloads.revision();
        downloads.clear_stalled(40);
        assert!(!downloads.has_record(40));
        assert_eq!(
            downloads.changed_since(before_clear_stalled),
            ChangedFiles::Ids(vec![40])
        );

        // Forget records removal; forgetting an absent id is a no-op.
        let before_forget = downloads.revision();
        downloads.forget(30);
        assert!(!downloads.has_record(30));
        assert_eq!(
            downloads.changed_since(before_forget),
            ChangedFiles::Ids(vec![30])
        );
        let after_forget = downloads.revision();
        downloads.forget(30);
        assert_eq!(downloads.revision(), after_forget);
        assert_eq!(downloads.changed_since(after_forget), ChangedFiles::None);

        // Identical begin is a no-op, pause/resume moves revision.
        downloads.begin(50, DownloadOrigin::User);
        let after_50 = downloads.revision();
        downloads.begin(50, DownloadOrigin::User);
        assert_eq!(downloads.revision(), after_50);
        downloads.set_paused(50, true);
        assert_eq!(
            downloads.changed_since(after_50),
            ChangedFiles::Ids(vec![50])
        );
    }

    #[test]
    fn bounded_ring_overflows_only_for_evicted_revisions_and_clear() {
        let mut downloads = DownloadIntents::default();
        for id in 1..=(CHANGED_DOWNLOADS_CAP as i32) {
            downloads.begin(id, DownloadOrigin::Auto);
        }
        assert_eq!(
            downloads.changed_since(0),
            ChangedFiles::Ids((1..=(CHANGED_DOWNLOADS_CAP as i32)).collect())
        );

        let next_id = CHANGED_DOWNLOADS_CAP as i32 + 1;
        downloads.begin(next_id, DownloadOrigin::Auto);
        assert_eq!(downloads.changed_since(0), ChangedFiles::Overflow);
        assert_eq!(
            downloads.changed_since(1),
            ChangedFiles::Ids((2..=next_id).collect())
        );
        assert_eq!(
            downloads.changed_since(CHANGED_DOWNLOADS_CAP as u64),
            ChangedFiles::Ids(vec![next_id])
        );

        let before_clear = downloads.revision();
        assert_eq!(
            downloads.changed_since(before_clear + 1),
            ChangedFiles::Overflow
        );
        let slice = downloads.only(&[next_id]);
        assert_eq!(slice.changed_since(before_clear), ChangedFiles::None);
        assert_eq!(slice.changed_since(0), ChangedFiles::Overflow);

        downloads.clear();
        assert_eq!(
            downloads.changed_since(before_clear),
            ChangedFiles::Overflow
        );
        assert_eq!(
            downloads.changed_since(downloads.revision()),
            ChangedFiles::None
        );
    }
}
