//! Files you sent. TDLib reports the original you picked as their local
//! copy, wherever it is: it shows from there while it exists, and once it
//! is gone or changed the file is treated as not downloaded, so it loads
//! from Telegram like anyone else's (tdesktop `Core::FileLocation::check`).

use super::Session;
use crate::ids::{ChatId, FileId};
use crate::telegram::envelope::{LocalFileState, MessageSender, ParsedFile, ParsedMessage};

/// What Quill last saw of the local copy of a file you sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginalFile {
    /// TDLib's answer about it stands.
    Kept,
    /// The copy TDLib names is gone. TDLib finds that out when asked to
    /// download, and its report that it dropped the copy does not end
    /// that request.
    Gone,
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
                .or_insert(OriginalFile::Kept);
        }
    }

    /// Look at the disk for a file you sent, as `file` arrives: allow the
    /// copy TDLib names to be shown, or, when it is no longer there, take
    /// it out of `file`. `true` in the second case.
    pub(crate) fn check_original(&mut self, file: &mut ParsedFile) -> bool {
        let Some(state) = self.media.originals.get_mut(&file.id.0) else {
            return false;
        };
        let Some(path) = file.usable_path() else {
            if file.local.is_downloading_active() {
                *state = OriginalFile::Kept;
            }
            return false;
        };
        crate::local_path::allow_own_original(path);
        if file.local.is_uploading() || copy_on_disk(path, file.size) {
            *state = OriginalFile::Kept;
            return false;
        }
        *state = OriginalFile::Gone;
        forget_copy(file);
        true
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

/// The copy is a file of the size TDLib knows (0: unknown). TDLib also
/// compares the modification time, when asked about the file.
fn copy_on_disk(path: &str, size: i64) -> bool {
    if cfg!(target_arch = "wasm32") {
        return true;
    }
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && (size <= 0 || meta.len() == size.unsigned_abs()))
}
