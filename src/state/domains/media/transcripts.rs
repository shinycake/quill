//! A voice message recognized on this device, as its account's session keeps
//! it (`crate::dictation::transcript`), in step with what AI made of an
//! older text of the same message.
#![deny(clippy::indexing_slicing)]

use crate::dictation::transcript::{AskId, Transcript};
use crate::ids::{ChatMessage, FileId};
use crate::state::Session;

impl Session {
    /// Transcribe was pressed on `message`, whose sound is `file`: what was
    /// there before goes, and the text that comes is open.
    pub fn begin_transcript(&mut self, message: ChatMessage, file: FileId, ask: AskId) {
        let ai = &mut self.messages.ai_compose;
        ai.forget_transcript_fixes(message.chat, &[message.message]);
        if ai.transcript_closed(message.chat, message.message) {
            ai.toggle_transcript(message.chat, message.message);
        }
        let in_line = Transcript::InLine { ask };
        self.media.transcripts.set(message, file, in_line);
    }
}
