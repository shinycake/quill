//! Connect driver: the list and the files of the on-device speech models.
use super::*;
use crate::clock::Instant;
use crate::dictation::LIBRARY_VERSION;
use crate::ids::{FileId, RequestId};
use crate::state::{MediaPurpose, RequestPurpose};
use crate::telegram::requests::get_speech_recognition_models;

/// Above thumbnails, below what the person opened.
const MODEL_DOWNLOAD_PRIORITY: i32 = 16;

impl<S: JsonSender> ConnectDriver<S> {
    /// Ask for the models if this account may use them and the list is
    /// missing or a day old. TDLib wants it asked before the first
    /// recognition and from Settings; `None` when it was not due.
    pub fn refresh_speech_models(&mut self) -> Result<Option<RequestId>, ConnectSendError> {
        let now = Instant::now();
        if !self.chats_path_active() || !self.session.media.speech.is_due(now) {
            return Ok(None);
        }
        let extra = self
            .session
            .request(RequestPurpose::Media(MediaPurpose::GetSpeechModels), None);
        if let Err(err) = self
            .sender
            .send_json(&get_speech_recognition_models(extra, LIBRARY_VERSION))
        {
            self.session.requests.take(extra);
            return Err(err);
        }
        self.session.media.speech.asked(extra, now);
        Ok(Some(extra))
    }

    /// Download a model's file. An earlier try that ended is forgotten, so
    /// Retry asks again.
    pub fn download_speech_model(&mut self, file: FileId) -> Result<(), ConnectSendError> {
        if !self.session.media.downloads.is_requested(file.0) {
            self.session.media.downloads.forget(file.0);
        }
        self.download_file(file, MODEL_DOWNLOAD_PRIORITY).map(drop)
    }
}
