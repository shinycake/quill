//! Files you sent. TDLib reports the original you picked as their local
//! copy, wherever it is: it shows from there while it exists, and once it
//! is gone or changed the file is treated as not downloaded, so it loads
//! from Telegram like anyone else's (tdesktop `Core::FileLocation::check`).

use super::Session;
use crate::ids::{ChatId, FileId};
use crate::telegram::envelope::{LocalFileState, MessageSender, ParsedFile, ParsedMessage};

/// What Quill last saw of the local copy of a file you sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginalFile {
    /// Not looked at on disk yet.
    Unseen,
    /// The copy TDLib names, as it was on disk.
    Seen(Stamp),
    /// The copy TDLib names is gone or changed. TDLib finds that out when
    /// asked to download, and its report that it dropped the copy does not
    /// end that request.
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
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl Stamp {
    /// `path` now, or `None` when no file is there.
    fn of(path: &str) -> Option<Self> {
        let (len, modified) = if cfg!(target_arch = "wasm32") {
            (0, None)
        } else {
            let meta = std::fs::metadata(path).ok().filter(|meta| meta.is_file())?;
            (meta.len(), meta.modified().ok())
        };
        Some(Self {
            path: path.to_owned(),
            len,
            modified,
        })
    }
}

impl Session {
    /// [`Self::remember_files`] for the files of a message, noting the ones
    /// you sent.
    pub(crate) fn remember_message_files(&mut self, message: &ParsedMessage) {
        if self.sent_by_me(message.chat_id, message.is_outgoing, message.sender) {
            self.claim_originals(&message.files);
        }
        self.remember_files(&message.files);
    }

    /// Whether you sent a message: an outgoing one, one under your own name
    /// (a forward in Saved Messages is not "outgoing"), or a post of a
    /// channel you post in.
    pub(crate) fn sent_by_me(
        &self,
        chat_id: ChatId,
        is_outgoing: bool,
        sender: Option<MessageSender>,
    ) -> bool {
        if is_outgoing {
            return true;
        }
        match sender {
            Some(MessageSender::User { user_id }) => self.my_user_id == Some(user_id),
            Some(MessageSender::Chat { chat_id: sender }) => {
                sender == chat_id.0
                    && self
                        .chats
                        .get(&chat_id.0)
                        .is_some_and(|chat| chat.is_channel() && chat.channel_admin_can_post())
            }
            None => false,
        }
    }

    /// Note that `files` are yours.
    pub(crate) fn claim_originals(&mut self, files: &[ParsedFile]) {
        for file in files {
            self.media
                .originals
                .entry(file.id.0)
                .or_insert(OriginalFile::Unseen);
        }
    }

    /// Look at the disk for a file you sent, as `file` arrives: allow the
    /// copy TDLib names to be shown, or, when it is no longer the file that
    /// was there, take it out of `file`. `true` in the second case. A copy
    /// changed while Quill was closed is TDLib's to find: it compares size
    /// and time when the message is viewed.
    pub(crate) fn check_original(&mut self, file: &mut ParsedFile) -> bool {
        let Some(state) = self.media.originals.get_mut(&file.id.0) else {
            return false;
        };
        let Some(path) = file.usable_path() else {
            if file.local.is_downloading_active() {
                *state = OriginalFile::Unseen;
            }
            return false;
        };
        crate::local_path::allow_own_original(path);
        let seen = state.stamp().filter(|seen| seen.path == path).cloned();
        match Stamp::of(path) {
            Some(now) if seen.as_ref().is_none_or(|seen| *seen == now) => {
                *state = OriginalFile::Seen(now);
                false
            }
            // Being sent: TDLib answers for the file it reads.
            _ if file.local.is_uploading() => false,
            _ => {
                *state = OriginalFile::Gone(seen);
                forget_copy(file);
                true
            }
        }
    }

    /// Before an explicit click uses `file_id`: the original may have been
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

fn forget_copy(file: &mut ParsedFile) {
    file.local = LocalFileState::Absent {
        can_download: file.local.can_be_downloaded(),
    };
}
