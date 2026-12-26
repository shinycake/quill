//! The files of media edits still out (`editMessageMedia`): TDLib keeps the
//! old content on the message until the new file is up, so this is how the
//! bubble knows which upload is its own.
#![deny(clippy::indexing_slicing)]

use crate::composer::EditMediaKind;
use crate::ids::{ChatId, FileId, MessageId, RequestId};
use crate::state::RequestRegistry;
use crate::telegram::envelope::ParsedFile;

/// One media edit: live for as long as its `request` is unanswered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditUpload {
    pub request: RequestId,
    pub chat_id: ChatId,
    pub message_id: MessageId,
    /// The kind of media going up, which the cancelling edit must match.
    pub kind: EditMediaKind,
    /// The file handed to TDLib.
    pub path: String,
    /// TDLib's id for it, once an `updateFile` named the path.
    pub file: Option<FileId>,
    pub stage: EditUploadStage,
}

/// What Quill wants of the edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditUploadStage {
    #[default]
    Wanted,
    /// A newer edit is replacing it: TDLib's "canceled" answer to it is
    /// what was asked, not a failure to report.
    Cancelling,
}

#[derive(Debug, Default, Clone)]
pub struct EditUploads(Vec<EditUpload>);

impl EditUploads {
    /// Track `upload`, forgetting the edits `requests` no longer waits for.
    pub fn start(&mut self, upload: EditUpload, requests: &RequestRegistry) {
        self.0.retain(|held| requests.get(held.request).is_some());
        self.0.push(upload);
    }

    /// An uploading `file`: tie it to the edit that handed its path over.
    pub(crate) fn note_file(&mut self, file: &ParsedFile) {
        if !file.local.is_uploading() {
            return;
        }
        for held in &mut self.0 {
            if held.path == file.local.path() {
                held.file = Some(file.id);
            }
        }
    }

    pub(crate) fn uploads(&self, file: i32) -> bool {
        self.0.iter().any(|held| held.file == Some(FileId(file)))
    }

    /// The edit sent as `request` is being replaced to cancel it.
    pub fn cancelling(&mut self, request: RequestId) {
        for held in &mut self.0 {
            if held.request == request {
                held.stage = EditUploadStage::Cancelling;
            }
        }
    }

    pub(crate) fn is_cancelling(&self, request: RequestId) -> bool {
        self.0
            .iter()
            .any(|held| held.request == request && held.stage == EditUploadStage::Cancelling)
    }

    /// The edit of this message still out.
    pub fn of(
        &self,
        chat_id: ChatId,
        message_id: MessageId,
        requests: &RequestRegistry,
    ) -> Option<&EditUpload> {
        self.0.iter().find(|held| {
            held.chat_id == chat_id
                && held.message_id == message_id
                && requests.get(held.request).is_some()
        })
    }
}
