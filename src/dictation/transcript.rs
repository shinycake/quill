//! What a received voice message says, recognized on this device. One value
//! per message, kept with its account's session: every window that shows the
//! message reads the same one. Nothing of it is saved, as in Telegram
//! Desktop: after a restart the message is as before.
#![deny(clippy::indexing_slicing)]

use crate::ids::{ChatMessage, FileId};
use crate::telegram::envelope::SpeechRecognition;
use std::collections::HashMap;

/// One press of Transcribe. What comes of an older press is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AskId(pub u64);

/// Why there is no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoText {
    TooLong,
    /// It was heard to the end, and nobody spoke.
    NoWords,
    /// The file did not download, or is not there any more.
    NoFile,
    /// The sound or the model could not be read, or the recognition broke.
    Broken,
}

impl NoText {
    /// Whether another try may end otherwise.
    pub fn may_retry(self) -> bool {
        match self {
            Self::NoFile | Self::Broken => true,
            Self::TooLong | Self::NoWords => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transcript {
    /// Others are before it, dictation above all, or its file is coming.
    InLine { ask: AskId },
    /// It is being heard; the text grows.
    Hearing {
        ask: AskId,
        text: String,
        language: String,
    },
    Heard {
        text: String,
        language: String,
        /// A language it seems to be in that has no model here.
        missing: Option<String>,
    },
    Failed {
        why: NoText,
        /// What it was heard in, if it was heard.
        language: Option<String>,
    },
}

impl Transcript {
    /// The press it still works for.
    pub fn ask(&self) -> Option<AskId> {
        match self {
            Self::InLine { ask } | Self::Hearing { ask, .. } => Some(*ask),
            Self::Heard { .. } | Self::Failed { .. } => None,
        }
    }

    pub fn language(&self) -> Option<&str> {
        match self {
            Self::InLine { .. } => None,
            Self::Hearing { language, .. } | Self::Heard { language, .. } => Some(language),
            Self::Failed { language, .. } => language.as_deref(),
        }
    }

    /// As the message's row shows a transcription.
    fn shown(&self) -> SpeechRecognition {
        match self {
            Self::InLine { .. } => SpeechRecognition::Pending {
                partial_text: String::new(),
            },
            Self::Hearing { text, .. } => SpeechRecognition::Pending {
                partial_text: text.clone(),
            },
            Self::Heard { text, .. } => SpeechRecognition::Text { text: text.clone() },
            Self::Failed { .. } => SpeechRecognition::Error {
                message: String::new(),
            },
        }
    }
}

/// The transcripts of one account.
#[derive(Debug, Default)]
pub struct Transcripts {
    /// With the file each was made of: an edited message has another one.
    held: HashMap<ChatMessage, (FileId, Transcript)>,
    /// Bumped with every change a row could show.
    pub revision: u64,
}

impl Transcripts {
    /// The transcript of `message` while its sound is still `file`.
    pub fn get(&self, message: ChatMessage, file: FileId) -> Option<&Transcript> {
        self.held
            .get(&message)
            .filter(|(of, _)| *of == file)
            .map(|(_, transcript)| transcript)
    }

    /// What the row of `message` shows where the server says `server`. Its
    /// answer, or that it works on one, comes first: the two never mix.
    pub fn shown(
        &self,
        message: ChatMessage,
        file: FileId,
        server: Option<&SpeechRecognition>,
    ) -> Option<SpeechRecognition> {
        match server {
            Some(SpeechRecognition::Text { .. } | SpeechRecognition::Pending { .. }) => None,
            Some(SpeechRecognition::Error { .. }) | None => {
                self.get(message, file).map(Transcript::shown)
            }
        }
    }

    /// The text of `message` that is shown, if it was heard here.
    pub fn text(&self, message: ChatMessage, file: FileId) -> Option<&str> {
        match self.get(message, file)? {
            Transcript::Heard { text, .. } => Some(text),
            Transcript::InLine { .. } | Transcript::Hearing { .. } | Transcript::Failed { .. } => {
                None
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub fn set(&mut self, message: ChatMessage, file: FileId, transcript: Transcript) {
        let new = (file, transcript);
        if self.held.get(&message) != Some(&new) {
            self.held.insert(message, new);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// [`Self::set`], for what came of the press `ask`: `false` when that
    /// press is not waited for any more.
    pub fn answer(
        &mut self,
        message: ChatMessage,
        file: FileId,
        ask: AskId,
        transcript: Transcript,
    ) -> bool {
        let waits = self
            .get(message, file)
            .is_some_and(|held| held.ask() == Some(ask));
        if waits {
            self.set(message, file, transcript);
        }
        waits
    }

    pub fn forget(&mut self, message: ChatMessage) {
        if self.held.remove(&message).is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// The way changed: what this device made goes.
    pub fn clear(&mut self) {
        if !self.held.is_empty() {
            self.held.clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ChatId, MessageId};

    const FILE: FileId = FileId(4);

    fn message(id: i64) -> ChatMessage {
        ChatMessage::new(ChatId(1), MessageId(id))
    }

    fn heard(text: &str) -> Transcript {
        Transcript::Heard {
            text: text.into(),
            language: "en".into(),
            missing: None,
        }
    }

    #[test]
    fn only_the_press_waited_for_is_answered() {
        let mut all = Transcripts::default();
        all.set(message(1), FILE, Transcript::InLine { ask: AskId(1) });
        assert!(!all.answer(message(1), FILE, AskId(2), heard("no")));
        assert!(!all.answer(message(2), FILE, AskId(1), heard("no")));
        assert!(all.answer(message(1), FILE, AskId(1), heard("yes")));
        assert!(!all.answer(message(1), FILE, AskId(1), heard("late")));
        assert_eq!(all.get(message(1), FILE), Some(&heard("yes")));
        // Cancelled: nothing is waited for.
        all.set(message(1), FILE, Transcript::InLine { ask: AskId(3) });
        all.forget(message(1));
        assert!(!all.answer(message(1), FILE, AskId(3), heard("late")));
    }

    #[test]
    fn an_edited_message_has_no_transcript_of_the_old_sound() {
        let mut all = Transcripts::default();
        all.set(message(1), FILE, heard("old"));
        assert_eq!(all.get(message(1), FileId(5)), None);
        assert_eq!(all.shown(message(1), FileId(5), None), None);
    }

    #[test]
    fn the_servers_text_comes_first() {
        let mut all = Transcripts::default();
        all.set(message(1), FILE, heard("device"));
        let text = SpeechRecognition::Text {
            text: "server".into(),
        };
        assert_eq!(all.shown(message(1), FILE, Some(&text)), None);
        let error = SpeechRecognition::Error {
            message: "X".into(),
        };
        for server in [None, Some(&error)] {
            assert_eq!(
                all.shown(message(1), FILE, server),
                Some(SpeechRecognition::Text {
                    text: "device".into()
                })
            );
        }
    }
}
