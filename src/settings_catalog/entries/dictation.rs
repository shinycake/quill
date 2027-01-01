//! Dictation page entries.

use crate::lang::keys;
use crate::settings_catalog::{Entry, Page};

const P: Page = Page::Dictation;

pub(super) const ENTRIES: &[Entry] = &[
    Entry::new("dictation.live_text", P, keys::DICTATION_LIVE_TEXT).keywords(&[
        "speech",
        "voice to text",
        "transcription",
        "speech recognition",
    ]),
    Entry::new("dictation.languages", P, keys::Q_DICTATION_MY_LANGUAGES).keywords(&[
        "speech model",
        "offline",
        "on device",
    ]),
    Entry::new("dictation.voice", P, keys::DICTATION_VOICE_TITLE).keywords(&[
        "voice to text",
        "cloud",
        "premium",
        "on device",
        "transcript",
    ]),
];
