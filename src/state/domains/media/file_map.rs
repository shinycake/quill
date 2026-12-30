//! `media.files`: TDLib `file.id` → the latest `file` snapshot, bounded.
//!
//! Every `file` object TDLib sends (history pages, avatars, stickers,
//! thumbnails) used to stay for the whole session. The map now keeps at
//! most [`FILES_MAX`] entries: past that, the least recently used ones go
//! until [`FILES_KEEP`] are left, the way Telegram Desktop lets images it
//! has not drawn for a while go. "Used" means read through
//! [`FileMap::get`] (every row that shows a file reads it each render) or
//! written by an update. A file the caller holds (a transfer in flight,
//! a chat-list avatar, a notification sound) is never dropped. A dropped
//! file that is needed again is asked for again: TDLib answers from its
//! own cache.
//!
//! The map also counts what views derive from it, so they need not scan
//! it: [`FileMap::paths_revision`] moves when a usable local path appears,
//! changes or goes away, and [`FileMap::quiet_updates`] counts the
//! `updateFile`s that moved no path (download progress).
use crate::telegram::envelope::ParsedFile;
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};

/// Entries past which the least recently used files are dropped.
pub const FILES_MAX: usize = 8192;
/// Entries left after a drop.
pub const FILES_KEEP: usize = 6144;
/// Bounded log of usable-path revisions kept for targeted view invalidation.
pub const CHANGED_FILES_CAP: usize = 256;

/// Files whose usable local path changed since a reader's last observed
/// [`FileMap::paths_revision`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangedFiles {
    /// `paths_revision` has not moved since the reader's revision.
    None,
    /// Sorted, deduplicated file ids whose usable path changed since the
    /// reader's revision.
    Ids(Vec<i32>),
    /// More than [`CHANGED_FILES_CAP`] usable-path changes occurred (or the map
    /// was cleared / revision moved backwards), so the reader must fall back to
    /// a full remeasure.
    Overflow,
}

#[derive(Debug, Default, Clone)]
struct ChangedFilesLog {
    entries: VecDeque<(u64, i32)>,
    /// Revisions `<= floor_rev` are no longer represented in `entries`; any
    /// reader at `since_rev < floor_rev` receives [`ChangedFiles::Overflow`].
    floor_rev: u64,
}

impl ChangedFilesLog {
    fn record(&mut self, rev: u64, file_id: i32) {
        if self.entries.len() >= CHANGED_FILES_CAP
            && let Some((evicted_rev, _)) = self.entries.pop_front()
        {
            self.floor_rev = evicted_rev;
        }
        self.entries.push_back((rev, file_id));
    }

    fn reset_at(&mut self, rev: u64) {
        self.entries.clear();
        self.floor_rev = rev;
    }
}

#[derive(Debug, Clone)]
struct FileEntry {
    file: ParsedFile,
    /// `FileMap::clock` at the last read or write.
    used: Cell<u64>,
}

#[derive(Debug, Default, Clone)]
pub struct FileMap {
    entries: HashMap<i32, FileEntry>,
    /// Moves on every write; reads stamp the entry with it.
    clock: u64,
    paths_revision: u64,
    quiet_updates: u64,
    /// `clock` before which [`Self::evict`] does not scan again after a
    /// pass that could not free enough (held files fill the map).
    retry_at: u64,
    /// The picture of a video just sent, by the sent video's file id: the
    /// server's thumbnail is a new file that still has to download, and the
    /// bubble keeps drawing this one until it has.
    sent_pictures: Vec<(i32, String)>,
    /// Files this session saw going up.
    seen_uploading: std::collections::HashSet<i32>,
    /// Bounded ring of `(paths_revision, file_id)` changes for targeted UI
    /// invalidation.
    changed: ChangedFilesLog,
}

/// Sent pictures kept; older ones have their server thumbnail by now.
const SENT_PICTURES: usize = 64;

/// Writes to wait after an eviction pass that fell short.
const EVICT_RETRY_AFTER: u64 = 512;

impl FileMap {
    /// A map holding only the files `ids` name (the ones that are here):
    /// what a view reads of one item, without copying the whole map.
    pub fn only(&self, ids: impl IntoIterator<Item = i32>) -> FileMap {
        let entries = ids
            .into_iter()
            .filter_map(|id| Some((id, self.entries.get(&id)?.clone())))
            .collect();
        FileMap {
            entries,
            clock: self.clock,
            paths_revision: self.paths_revision,
            quiet_updates: self.quiet_updates,
            retry_at: self.retry_at,
            sent_pictures: self.sent_pictures.clone(),
            seen_uploading: self.seen_uploading.clone(),
            changed: ChangedFilesLog {
                entries: VecDeque::new(),
                floor_rev: self.paths_revision,
            },
        }
    }

    /// Keep `path`, the picture the video `file` went out with.
    pub(crate) fn keep_sent_picture(&mut self, file: i32, path: &str) {
        self.sent_pictures.retain(|(id, _)| *id != file);
        if self.sent_pictures.len() >= SENT_PICTURES {
            self.sent_pictures.remove(0);
        }
        self.sent_pictures.push((file, path.to_string()));
    }

    /// The picture the video `file` went out with, if it was sent from here.
    pub fn sent_picture(&self, file: i32) -> Option<&str> {
        self.sent_pictures
            .iter()
            .find(|(id, _)| *id == file)
            .map(|(_, path)| path.as_str())
    }

    /// Whether `file` went up from here, as against being on the server
    /// already (sent again, or sent by id).
    pub fn was_uploading(&self, file: i32) -> bool {
        self.seen_uploading.contains(&file)
    }

    /// The send of `file` ended, confirmed or failed: sending it again
    /// uploads nothing and shows no ring.
    pub(crate) fn forget_upload(&mut self, file: i32) {
        self.seen_uploading.remove(&file);
    }

    /// The file, marking it used.
    pub fn get(&self, id: &i32) -> Option<&ParsedFile> {
        let entry = self.entries.get(id)?;
        entry.used.set(self.clock);
        Some(&entry.file)
    }

    pub fn contains_key(&self, id: &i32) -> bool {
        self.entries.contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every file, without marking any used.
    pub fn values(&self) -> impl Iterator<Item = &ParsedFile> {
        self.entries.values().map(|entry| &entry.file)
    }

    /// Every file with its id, without marking any used.
    pub fn iter(&self) -> impl Iterator<Item = (&i32, &ParsedFile)> {
        self.entries.iter().map(|(id, entry)| (id, &entry.file))
    }

    /// Store `file` under its id, replacing the snapshot before it.
    pub fn insert(&mut self, file: ParsedFile) {
        self.clock = self.clock.wrapping_add(1);
        let id = file.id.0;
        if file.local.is_uploading() {
            self.seen_uploading.insert(id);
        }
        let before = self.entries.get(&id).map(|entry| &entry.file);
        if before.and_then(ParsedFile::usable_path) != file.usable_path() {
            self.paths_revision = self.paths_revision.wrapping_add(1);
            self.changed.record(self.paths_revision, id);
        }
        self.entries.insert(
            id,
            FileEntry {
                file,
                used: Cell::new(self.clock),
            },
        );
    }

    /// Change the stored file `id` in place, if there is one.
    pub fn update(&mut self, id: i32, change: impl FnOnce(&mut ParsedFile)) {
        let Some(mut file) = self.entries.get(&id).map(|entry| entry.file.clone()) else {
            return;
        };
        change(&mut file);
        self.insert(file);
    }

    pub fn remove(&mut self, id: &i32) -> Option<ParsedFile> {
        self.entries.remove(id).map(|entry| entry.file)
    }

    pub fn clear(&mut self) {
        let had_paths = self
            .entries
            .values()
            .any(|entry| entry.file.usable_path().is_some());
        self.sent_pictures.clear();
        self.seen_uploading.clear();
        self.entries.clear();
        if had_paths {
            self.paths_revision = self.paths_revision.wrapping_add(1);
        }
        self.changed.reset_at(self.paths_revision);
    }

    /// Moves whenever a file's usable local path appears, changes or goes
    /// away by an update (not when a file is dropped from the map).
    pub fn paths_revision(&self) -> u64 {
        self.paths_revision
    }

    /// File ids whose usable local path changed after `since_rev`, sorted and
    /// deduplicated, or [`ChangedFiles::Overflow`] when the bounded ring can no
    /// longer answer for `since_rev`.
    pub fn changed_since(&self, since_rev: u64) -> ChangedFiles {
        if since_rev == self.paths_revision {
            return ChangedFiles::None;
        }
        if since_rev > self.paths_revision || since_rev < self.changed.floor_rev {
            return ChangedFiles::Overflow;
        }
        let mut ids: Vec<i32> = self
            .changed
            .entries
            .iter()
            .filter(|(rev, _)| *rev > since_rev)
            .map(|(_, id)| *id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ChangedFiles::Ids(ids)
    }

    /// `updateFile`s that moved no usable path, so changed nothing but
    /// transfer progress.
    pub fn quiet_updates(&self) -> u64 {
        self.quiet_updates
    }

    pub(crate) fn note_quiet_update(&mut self) {
        self.quiet_updates = self.quiet_updates.wrapping_add(1);
    }

    /// Whether [`Self::evict`] would scan: past [`FILES_MAX`] and not
    /// waiting out a pass that fell short.
    pub(crate) fn evict_due(&self) -> bool {
        self.entries.len() > FILES_MAX && self.clock >= self.retry_at
    }

    /// Past [`FILES_MAX`], drop the least recently used files `held`
    /// does not keep until [`FILES_KEEP`] are left. Returns how many went.
    pub(crate) fn evict(&mut self, held: impl Fn(&ParsedFile) -> bool) -> usize {
        if !self.evict_due() {
            return 0;
        }
        let excess = self.entries.len().saturating_sub(FILES_KEEP);
        let mut candidates: Vec<(u64, i32)> = self
            .entries
            .iter()
            .filter(|(_, entry)| !held(&entry.file))
            .map(|(id, entry)| (entry.used.get(), *id))
            .collect();
        candidates.sort_unstable();
        let doomed: Vec<i32> = candidates
            .into_iter()
            .take(excess)
            .map(|(_, id)| id)
            .collect();
        for id in &doomed {
            self.entries.remove(id);
        }
        self.retry_at = if doomed.len() < excess {
            self.clock.saturating_add(EVICT_RETRY_AFTER)
        } else {
            0
        };
        doomed.len()
    }
}

impl FromIterator<ParsedFile> for FileMap {
    fn from_iter<I: IntoIterator<Item = ParsedFile>>(files: I) -> Self {
        let mut map = Self::default();
        for file in files {
            map.insert(file);
        }
        map
    }
}

#[cfg(test)]
#[path = "file_map_tests.rs"]
mod tests;

#[cfg(test)]
mod changed_log_tests {
    use super::{CHANGED_FILES_CAP, ChangedFiles, FileMap};
    use crate::ids::FileId;
    use crate::telegram::envelope::{LocalFileState, ParsedFile};

    fn test_file(id: i32, path: &str) -> ParsedFile {
        ParsedFile {
            id: FileId(id),
            size: 10,
            expected_size: 10,
            remote_unique_id: String::new(),
            local: LocalFileState::from_parts(path, true, false, !path.is_empty(), 0),
        }
    }

    #[test]
    fn tracks_sorted_deduped_file_ids_since_revision() {
        let mut files = FileMap::default();
        assert_eq!(files.changed_since(0), ChangedFiles::None);

        // Progress without usable path does not record a change.
        let mut downloading = test_file(42, "");
        downloading.local = LocalFileState::from_parts("", true, true, false, 5);
        files.insert(downloading);
        assert_eq!(files.changed_since(0), ChangedFiles::None);

        files.insert(test_file(30, "/tmp/30.jpg"));
        let after_30 = files.paths_revision();
        files.insert(test_file(10, "/tmp/10.jpg"));
        files.insert(test_file(30, "/tmp/30-v2.jpg"));
        let after_all = files.paths_revision();

        assert_eq!(files.changed_since(0), ChangedFiles::Ids(vec![10, 30]));
        assert_eq!(
            files.changed_since(after_30),
            ChangedFiles::Ids(vec![10, 30])
        );
        assert_eq!(files.changed_since(after_all), ChangedFiles::None);
    }

    #[test]
    fn bounded_ring_overflows_only_for_evicted_revisions() {
        let mut files = FileMap::default();
        for id in 1..=(CHANGED_FILES_CAP as i32) {
            files.insert(test_file(id, &format!("/tmp/{id}.jpg")));
        }
        assert_eq!(
            files.changed_since(0),
            ChangedFiles::Ids((1..=(CHANGED_FILES_CAP as i32)).collect())
        );

        let next_id = CHANGED_FILES_CAP as i32 + 1;
        files.insert(test_file(next_id, "/tmp/overflow.jpg"));
        assert_eq!(files.changed_since(0), ChangedFiles::Overflow);
        assert_eq!(
            files.changed_since(1),
            ChangedFiles::Ids((2..=next_id).collect())
        );
        assert_eq!(
            files.changed_since(CHANGED_FILES_CAP as u64),
            ChangedFiles::Ids(vec![next_id])
        );
    }

    #[test]
    fn clear_and_future_revision_trigger_overflow() {
        let mut files = FileMap::default();
        files.insert(test_file(7, "/tmp/7.jpg"));
        let before_clear = files.paths_revision();
        assert_eq!(
            files.changed_since(before_clear + 1),
            ChangedFiles::Overflow
        );

        files.clear();
        assert_eq!(files.changed_since(before_clear), ChangedFiles::Overflow);
        assert_eq!(
            files.changed_since(files.paths_revision()),
            ChangedFiles::None
        );
    }

    #[test]
    fn only_slice_returns_overflow_for_older_revisions_and_none_for_current() {
        let mut files = FileMap::default();
        files.insert(test_file(5, "/tmp/5.jpg"));
        let rev = files.paths_revision();
        let slice = files.only([5]);
        assert_eq!(slice.changed_since(rev), ChangedFiles::None);
        assert_eq!(slice.changed_since(0), ChangedFiles::Overflow);
    }
}
