//! On-device dictation: a voice message being recorded turns into text on
//! this computer (docs/decisions/dictation.md).
//!
//! Nothing in here sends or logs audio or text. `engine` is the speech
//! library, `worker` the thread it runs on, `language` when to believe what
//! it says about the spoken language.
#![deny(clippy::indexing_slicing)]

pub mod engine;
pub mod language;
pub mod words;
pub mod worker;

/// Samples per second the models take.
pub const SAMPLE_RATE: u32 = 16_000;

/// The version of the speech library (`tinyasr::version`): the models it
/// reads are asked for by this number.
pub const LIBRARY_VERSION: i32 = 10;

#[cfg(test)]
mod speech_tests;
