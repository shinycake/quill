//! On-device dictation: a voice message being recorded turns into text on
//! this computer (docs/decisions/dictation.md).
//!
//! Nothing in here sends or logs audio or text. `engine` is the speech
//! library, `worker` the thread it runs on, `language` when to believe what
//! it says about the spoken language, `catalog` which model serves which
//! language, `store` the folder they are kept in, `prefs` what the person chose.
#![deny(clippy::indexing_slicing)]

pub mod bundled;
pub mod catalog;
pub mod engine;
pub mod field;
pub mod keyboards;
pub mod language;
pub mod mic;
pub mod model_file;
pub mod names;
pub mod prefs;
pub mod store;
pub mod transcript;
pub mod words;
pub mod worker;

/// Samples per second the models take.
pub const SAMPLE_RATE: u32 = 16_000;

/// The version of the speech library (`tinyasr::version`): the models it
/// reads are asked for by this number.
pub const LIBRARY_VERSION: i32 = 10;

#[cfg(test)]
mod speech_tests;
