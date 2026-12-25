//! Originals of files this account gave to TDLib. TDLib keeps one record
//! per remote file, so every message that carries such a file, whoever sent
//! it, reports your original as the local copy, wherever it is: it shows
//! from there while it exists, and once it is gone or changed the file is
//! treated as not downloaded, so it loads from Telegram like anyone else's
//! (tdesktop `Core::FileLocation::check`).
//!
//! A sender cannot choose such a path (TDLib ba53e6ae, `FileManager`):
//! server objects carry none; what TDLib downloads or generates goes into
//! its own folders under a cleaned file name (`create_from_temp`); and a
//! path elsewhere comes only from `inputFileLocal`, which only this account
//! sends.

use super::Session;
use crate::ids::FileId;
use crate::telegram::envelope::{LocalFileState, ParsedFile};
use std::path::{Path, PathBuf};

/// What Quill last saw of the local copy of a file you sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginalFile {
    /// Not looked at on disk yet.
    Unseen,
    /// The copy TDLib names, as it was on disk.
    Seen(Stamp),
    /// The copy TDLib names is gone or changed. TDLib finds that out when
    /// asked to download: it reports that it dropped the copy and answers
    /// the ask, both idle, before the transfer starts, so until it does
    /// start an idle report does not end the request.
    Gone(Option<Stamp>),
}

impl OriginalFile {
    fn stamp(&self) -> Option<&Stamp> {
        match self {
            Self::Seen(stamp) | Self::Gone(Some(stamp)) => Some(stamp),
            Self::Unseen | Self::Gone(None) => None,
        }
    }
}

/// A file as it is on disk (tdesktop `Core::FileLocation`: path, size and
/// modification time).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    path: String,
    /// The file the path leads to.
    target: PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl Stamp {
    /// `path` now, or `None` when no file is there.
    fn of(path: &str) -> Option<Self> {
        let (target, len, modified) = if cfg!(target_arch = "wasm32") {
            (PathBuf::from(path), 0, None)
        } else {
            let target = std::fs::canonicalize(path).ok()?;
            let meta = std::fs::metadata(&target)
                .ok()
                .filter(|meta| meta.is_file())?;
            (target, meta.len(), meta.modified().ok())
        };
        Some(Self {
            path: path.to_owned(),
            target,
            len,
            modified,
        })
    }
}

impl Session {
    /// The folders TDLib keeps this account's downloads in. A local copy
    /// outside them is an original.
    pub fn set_media_folders(&mut self, folders: Vec<PathBuf>) {
        let mut all: Vec<PathBuf> = folders.iter().map(|f| plain(f)).collect();
        // TDLib reports resolved paths.
        all.extend(
            folders
                .iter()
                .filter_map(|f| std::fs::canonicalize(f).ok())
                .map(|f| plain(&f)),
        );
        self.media.folders = all;
    }

    /// [`Self::remember_files`] for the files of a message.
    pub(crate) fn remember_message_files(&mut self, files: &[ParsedFile]) {
        for file in files {
            self.media
                .originals
                .entry(file.id.0)
                .or_insert(OriginalFile::Unseen);
        }
        self.remember_files(files);
    }

    /// Look at the disk for a message's file kept outside the media
    /// folders, as `file` arrives: allow the
    /// copy TDLib names to be shown, or, when it is no longer the file that
    /// was there, take it out of `file`. `true` in the second case. A copy
    /// changed while Quill was closed is TDLib's to find: it compares size
    /// and time when the message is viewed.
    pub(crate) fn check_original(&mut self, file: &mut ParsedFile) -> bool {
        let Some(state) = self.media.originals.get_mut(&file.id.0) else {
            return false;
        };
        let Some(path) = file.usable_path() else {
            match state {
                _ if file.local.is_downloading_active() => *state = OriginalFile::Unseen,
                // TDLib dropped it before Quill looked.
                OriginalFile::Seen(seen) => *state = OriginalFile::Gone(Some(seen.clone())),
                OriginalFile::Unseen | OriginalFile::Gone(_) => {}
            }
            return false;
        };
        // TDLib's own copies are the media folders' business. No folders
        // (no client): nothing is an original.
        let folders = &self.media.folders;
        let cached = plain(Path::new(path));
        if folders.is_empty() || folders.iter().any(|folder| cached.starts_with(folder)) {
            *state = OriginalFile::Unseen;
            return false;
        }
        let seen = state.stamp().filter(|seen| seen.path == path).cloned();
        match Stamp::of(path) {
            Some(now) if seen.as_ref().is_none_or(|seen| *seen == now) => {
                crate::local_path::allow_own_original(path, &now.target);
                *state = OriginalFile::Seen(now);
                false
            }
            // Being sent: TDLib answers for the file it reads.
            _ if file.local.is_uploading() => false,
            now => {
                let target = now.as_ref().map(|now| now.target.as_path());
                crate::local_path::forget_own_original(path, target);
                *state = OriginalFile::Gone(seen);
                forget_copy(file);
                true
            }
        }
    }

    /// Before an explicit click uses `file_id`: an original may have been
    /// moved or deleted since TDLib last reported it. `true` when it was,
    /// and the file now counts as not downloaded.
    pub fn drop_missing_original(&mut self, file_id: FileId) -> bool {
        if !self.media.originals.contains_key(&file_id.0) {
            return false;
        }
        let Some(mut file) = self.media.files.get(&file_id.0).cloned() else {
            return false;
        };
        let path = file.local.path().to_owned();
        if !self.check_original(&mut file) {
            return false;
        }
        crate::local_path::invalidate_display_path(&path);
        self.media.files.insert(file);
        self.revision = self.revision.saturating_add(1);
        true
    }
}

/// `path` without the `\\?\` prefix canonical Windows paths carry.
fn plain(path: &Path) -> PathBuf {
    path.to_str().map_or_else(
        || path.to_path_buf(),
        |text| crate::platform::without_verbatim_prefix(text).into(),
    )
}

fn forget_copy(file: &mut ParsedFile) {
    file.local = LocalFileState::Absent {
        can_download: file.local.can_be_downloaded(),
    };
}
