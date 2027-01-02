//! The microphone of a dictation: what it hears goes to the recognizer and
//! nowhere else. No file is written.
#![deny(clippy::indexing_slicing)]

use super::worker::AudioTap;
use crate::locks::LockExt;
use crate::voice::MicFault;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Why the microphone stopped by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicEnd {
    /// Unplugged, or taken away.
    Lost,
    /// The computer slept meanwhile.
    Slept,
}

/// How the microphone is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MicState {
    /// It delivers, or has just been opened.
    #[default]
    Open,
    /// Nothing came for a while. It stays open: a headset may take its time.
    Silent,
    Ended(MicEnd),
}

#[derive(Default)]
struct Heard {
    /// Loudness of the last samples, 0 to 255.
    level: AtomicU8,
    state: Mutex<MicState>,
}

impl Heard {
    /// Tell the dictation, if this is news.
    fn set(&self, state: MicState) {
        let before = std::mem::replace(&mut *self.state.lock_or_recover(), state);
        if before != state {
            crate::wake::DICTATION.poke();
        }
    }
}

/// How often the microphone's thread looks up while nothing comes.
#[cfg_attr(any(not(feature = "ui"), target_arch = "wasm32"), allow(dead_code))]
const LOOK: Duration = Duration::from_secs(1);
/// Samples this far apart were not heard by a computer that was awake.
const SLEPT: Duration = Duration::from_secs(5);
/// A microphone that was let go can deliver nothing instead of an error, and
/// a wireless one takes some seconds to begin.
const SILENT: Duration = Duration::from_secs(8);

/// What one wait for samples ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(any(not(feature = "ui"), target_arch = "wasm32"), allow(dead_code))]
enum Came {
    Samples,
    Nothing,
    Error,
}

/// How long nothing has come.
#[derive(Default)]
struct Patience {
    waited: Duration,
}

#[cfg_attr(any(not(feature = "ui"), target_arch = "wasm32"), allow(dead_code))]
impl Patience {
    /// The state after a wait of `gap`.
    fn after(&mut self, came: Came, gap: Duration) -> MicState {
        if came == Came::Error {
            return MicState::Ended(MicEnd::Lost);
        }
        if gap > SLEPT {
            return MicState::Ended(MicEnd::Slept);
        }
        if came == Came::Samples {
            self.waited = Duration::ZERO;
            return MicState::Open;
        }
        self.waited += gap;
        if self.waited >= SILENT {
            MicState::Silent
        } else {
            MicState::Open
        }
    }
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

        let heard = Arc::new(Heard::default());
        let (sender, receiver) = std::sync::mpsc::channel::<Vec<f32>>();
        let stream = crate::voice_input::open_default(sender)?;
        let (shared, error) = (heard.clone(), stream.error.clone());
        // Ends when the stream, the only sender, is dropped.
        crate::thread_guard::spawn_guarded("quill-dictation-mic", move || {
            let (mut last, mut patience) = (SystemTime::now(), Patience::default());
            loop {
                let chunk = receiver.recv_timeout(LOOK);
                let gap = last.elapsed().unwrap_or_default();
                last = SystemTime::now();
                let came = match &chunk {
                    Err(RecvTimeoutError::Disconnected) => break,
                    _ if error.lock_or_recover().is_some() => Came::Error,
                    Err(RecvTimeoutError::Timeout) => Came::Nothing,
                    Ok(_) => Came::Samples,
                };
                let state = patience.after(came, gap);
                shared.set(state);
                if matches!(state, MicState::Ended(_)) {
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
            state: Mutex::default(),
        };
        Self {
            heard: Arc::new(heard),
            _source: Source::Fixture,
        }
    }

    /// What a fixture is told happened to its microphone.
    pub fn set_fixture(&self, state: MicState) {
        self.heard.set(state);
    }

    /// Loudness now, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from(self.heard.level.load(Ordering::Relaxed)) / 255.0
    }

    pub fn state(&self) -> MicState {
        *self.heard.state.lock_or_recover()
    }
}

/// The loudness of `pcm` on a scale where ordinary speech fills most of it.
#[cfg_attr(any(not(feature = "ui"), target_arch = "wasm32"), allow(dead_code))]
fn loudness(pcm: &[f32]) -> u8 {
    let sum: f32 = pcm.iter().map(|sample| sample * sample).sum();
    let level = (sum / pcm.len().max(1) as f32).sqrt();
    ((level * 6.0).clamp(0.0, 1.0) * 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_may_take_its_time_and_come_back() {
        let mut patience = Patience::default();
        for _ in 0..7 {
            assert_eq!(patience.after(Came::Nothing, LOOK), MicState::Open);
        }
        assert_eq!(patience.after(Came::Nothing, LOOK), MicState::Silent);
        assert_eq!(patience.after(Came::Nothing, LOOK), MicState::Silent);
        let short = Duration::from_millis(20);
        assert_eq!(patience.after(Came::Samples, short), MicState::Open);
        assert_eq!(
            patience.after(Came::Nothing, LOOK),
            MicState::Open,
            "the wait begins anew"
        );
    }

    #[test]
    fn an_error_and_a_sleep_end_it() {
        let mut patience = Patience::default();
        let long = SLEPT + LOOK;
        assert_eq!(
            patience.after(Came::Error, LOOK),
            MicState::Ended(MicEnd::Lost)
        );
        for came in [Came::Samples, Came::Nothing] {
            assert_eq!(patience.after(came, long), MicState::Ended(MicEnd::Slept));
        }
    }
}
