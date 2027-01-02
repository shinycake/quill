//! The microphone of a dictation: what it hears goes to the recognizer and
//! nowhere else. No file is written.
#![deny(clippy::indexing_slicing)]

use super::worker::AudioTap;
use crate::locks::LockExt;
use crate::voice::MicFault;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

/// Why the microphone stopped by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicEnd {
    /// Unplugged, or taken away.
    Lost,
    /// The computer slept meanwhile.
    Slept,
}

#[derive(Default)]
struct Heard {
    /// Loudness of the last samples, 0 to 255.
    level: AtomicU8,
    end: Mutex<Option<MicEnd>>,
}

/// An open microphone. Dropping it closes it.
pub struct FieldMic {
    heard: Arc<Heard>,
    _source: Source,
}

enum Source {
    #[cfg(all(feature = "ui", not(target_arch = "wasm32")))]
    Live {
        _stream: crate::voice_input::MicStream,
    },
    /// Tests and demos: nothing is opened.
    Fixture,
}

impl FieldMic {
    /// Open the default microphone for `tap`. Waits for the device, so call
    /// it off the UI thread.
    #[cfg(all(feature = "ui", not(target_arch = "wasm32")))]
    pub fn open(mut tap: AudioTap) -> Result<Self, MicFault> {
        use crate::clock::SystemTime;
        use std::sync::mpsc::RecvTimeoutError;
        use std::time::Duration;

        /// Samples this far apart were not heard by a computer that was awake.
        const SLEPT: Duration = Duration::from_secs(5);
        /// A microphone that was let go can deliver nothing instead of an error.
        const SILENT: Duration = Duration::from_secs(3);

        let heard = Arc::new(Heard::default());
        let (sender, receiver) = std::sync::mpsc::channel::<Vec<f32>>();
        let stream = crate::voice_input::open_default(sender)?;
        let (shared, error) = (heard.clone(), stream.error.clone());
        // Ends when the stream, the only sender, is dropped.
        crate::thread_guard::spawn_guarded("quill-dictation-mic", move || {
            let mut last = SystemTime::now();
            loop {
                let chunk = receiver.recv_timeout(SILENT);
                let gap = last.elapsed().unwrap_or_default();
                last = SystemTime::now();
                let end = match &chunk {
                    Err(RecvTimeoutError::Disconnected) => break,
                    _ if error.lock_or_recover().is_some() => Some(MicEnd::Lost),
                    _ if gap > SLEPT => Some(MicEnd::Slept),
                    Err(RecvTimeoutError::Timeout) => Some(MicEnd::Lost),
                    Ok(_) => None,
                };
                if let Some(end) = end {
                    *shared.end.lock_or_recover() = Some(end);
                    crate::wake::DICTATION.poke();
                    break;
                }
                if let Ok(chunk) = chunk {
                    tap.push(&chunk);
                    shared.level.store(loudness(&chunk), Ordering::Relaxed);
                }
            }
        })
        .map_err(|error| MicFault::Other(error.to_string()))?;
        Ok(Self {
            heard,
            _source: Source::Live { _stream: stream },
        })
    }

    #[cfg(any(not(feature = "ui"), target_arch = "wasm32"))]
    pub fn open(_tap: AudioTap) -> Result<Self, MicFault> {
        Err(MicFault::NoDevice)
    }

    /// No microphone: for tests and screenshot demos.
    pub fn fixture(level: u8) -> Self {
        let heard = Heard {
            level: AtomicU8::new(level),
            end: Mutex::new(None),
        };
        Self {
            heard: Arc::new(heard),
            _source: Source::Fixture,
        }
    }

    /// What a fixture is told happened to its microphone.
    pub fn end_fixture(&self, end: MicEnd) {
        *self.heard.end.lock_or_recover() = Some(end);
        crate::wake::DICTATION.poke();
    }

    /// Loudness now, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from(self.heard.level.load(Ordering::Relaxed)) / 255.0
    }

    pub fn ended(&self) -> Option<MicEnd> {
        self.heard.end.lock_or_recover().clone()
    }
}

/// The loudness of `pcm` on a scale where ordinary speech fills most of it.
#[cfg_attr(any(not(feature = "ui"), target_arch = "wasm32"), allow(dead_code))]
fn loudness(pcm: &[f32]) -> u8 {
    let sum: f32 = pcm.iter().map(|sample| sample * sample).sum();
    let level = (sum / pcm.len().max(1) as f32).sqrt();
    ((level * 6.0).clamp(0.0, 1.0) * 255.0) as u8
}
