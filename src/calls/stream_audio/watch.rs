//! The self-healing rule: a stream that plays through Quill but sends no
//! sound within 5 s of going live gets its output reopened, once; one whose
//! output stops gets it reopened every time (a new default device ends the
//! stream on Windows, any number of times in a call). A reopen that fails
//! (the device is not back yet), or whose output stops within
//! [`REOPEN_RETRY`], is tried again a few times, [`REOPEN_RETRY`] apart.
#![deny(clippy::indexing_slicing)]

use crate::calls::engine::StreamState;
use crate::clock::Instant;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

pub const NO_SOUND_LIMIT: Duration = Duration::from_secs(5);
/// How long after a failed reopen the next one is tried.
pub const REOPEN_RETRY: Duration = Duration::from_secs(5);
/// Failed reopens before the watch gives up.
const MAX_REOPEN_ATTEMPTS: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlaybackHealth {
    pub frames: u64,
    /// The loudest sample so far (absolute), so silent frames show.
    pub peak: u16,
    pub output: OutputState,
}

/// Whether the sound output still runs, as the last sample saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputState {
    #[default]
    Open,
    /// The stream ended (the device went away); it needs a reopen.
    Failed,
}

/// An [`OutputState`] the audio thread and the poll loop share. It only
/// ever moves from `Open` to `Failed`.
#[derive(Default)]
pub struct OutputCell(AtomicU8);

impl OutputCell {
    const OPEN: u8 = 0;
    const FAILED: u8 = 1;

    pub fn get(&self) -> OutputState {
        match self.0.load(Ordering::Relaxed) {
            Self::OPEN => OutputState::Open,
            _ => OutputState::Failed,
        }
    }

    pub fn fail(&self) {
        self.0.store(Self::FAILED, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallBack {
    NoSound,
    OutputFailed,
}

/// Where the watch is: looking, asked for a reopen (its output not seen open
/// yet: the engine opens it off this thread, which can take many seconds),
/// reopened (only an output that stops again matters now), waiting to retry
/// a reopen that failed, or out of attempts until an output opens some
/// other way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WatchStage {
    Watching {
        live_since: Option<Instant>,
    },
    ReopenAsked {
        /// Reopens in a row that failed before this one.
        attempts: u8,
        reason: FallBack,
        at: Instant,
    },
    Reopened {
        /// As in `ReopenAsked`, until the output played for a retry's time.
        attempts: u8,
        reason: FallBack,
        /// When the watch first saw the new output open.
        opened_at: Instant,
    },
    Retry {
        attempts: u8,
        at: Instant,
        reason: FallBack,
    },
    GaveUp,
}

impl Default for WatchStage {
    fn default() -> Self {
        Self::Watching { live_since: None }
    }
}

#[derive(Debug, Default)]
pub struct PlaybackWatch {
    stage: WatchStage,
}

impl PlaybackWatch {
    /// Returns a reason each time the output should be reopened: silence
    /// counts once, a stopped output every time, and a reopen that failed
    /// ([`Self::reopen_failed`], or an output that stopped right after it)
    /// when its retry is due.
    pub fn observe(
        &mut self,
        now: Instant,
        state: StreamState,
        health: PlaybackHealth,
    ) -> Option<FallBack> {
        let live_since = match &mut self.stage {
            WatchStage::GaveUp => {
                // Picking another speaker opened one after all.
                if health.output == OutputState::Open {
                    self.opened(0, FallBack::OutputFailed, now);
                }
                return None;
            }
            WatchStage::ReopenAsked {
                attempts,
                reason,
                at,
            } => {
                let (attempts, reason, at) = (*attempts, *reason, *at);
                if health.output == OutputState::Open {
                    self.opened(attempts, reason, now);
                } else {
                    // From the reopen, so quick tries stay a retry apart; an
                    // open that took longer than that waits from its failure.
                    let slow = now.saturating_duration_since(at) >= REOPEN_RETRY;
                    self.reopen_failed(if slow { now } else { at });
                }
                return None;
            }
            WatchStage::Reopened { opened_at, .. } => {
                if health.output == OutputState::Open {
                    return None;
                }
                let opened_at = *opened_at;
                if now.saturating_duration_since(opened_at) < REOPEN_RETRY {
                    self.reopen_failed(opened_at);
                    return None;
                }
                return Some(self.reopen(0, FallBack::OutputFailed, now));
            }
            WatchStage::Retry {
                attempts,
                at,
                reason,
            } => {
                let (attempts, at, reason) = (*attempts, *at, *reason);
                // Picking another speaker opened one meanwhile. After silence
                // an open output may be the old silent one: only sound tells.
                let plays = health.output == OutputState::Open
                    && (reason == FallBack::OutputFailed || health.frames > 0);
                if plays {
                    self.opened(0, reason, now);
                    return None;
                }
                if now < at {
                    return None;
                }
                return Some(self.reopen(attempts, reason, now));
            }
            WatchStage::Watching { live_since } => live_since,
        };
        let reason = if health.output == OutputState::Failed {
            Some(FallBack::OutputFailed)
        } else if health.frames > 0 || state != StreamState::Live {
            *live_since = None;
            None
        } else {
            let since = *live_since.get_or_insert(now);
            (now.saturating_duration_since(since) >= NO_SOUND_LIMIT).then_some(FallBack::NoSound)
        };
        reason.map(|reason| self.reopen(0, reason, now))
    }

    fn reopen(&mut self, attempts: u8, reason: FallBack, now: Instant) -> FallBack {
        self.stage = WatchStage::ReopenAsked {
            attempts,
            reason,
            at: now,
        };
        reason
    }

    /// An output is open at `now`, after `attempts` failed reopens.
    fn opened(&mut self, attempts: u8, reason: FallBack, now: Instant) {
        self.stage = WatchStage::Reopened {
            attempts,
            reason,
            opened_at: now,
        };
    }

    /// The reopen the last [`Self::observe`] asked for failed: try again
    /// after [`REOPEN_RETRY`], a few times, then leave the stream alone.
    pub fn reopen_failed(&mut self, now: Instant) {
        if let WatchStage::ReopenAsked {
            attempts, reason, ..
        }
        | WatchStage::Reopened {
            attempts, reason, ..
        } = self.stage
        {
            let attempts = attempts.saturating_add(1);
            self.stage = if attempts >= MAX_REOPEN_ATTEMPTS {
                WatchStage::GaveUp
            } else {
                WatchStage::Retry {
                    attempts,
                    at: now + REOPEN_RETRY,
                    reason,
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FallBack, NO_SOUND_LIMIT, OutputState, PlaybackHealth, PlaybackWatch, REOPEN_RETRY,
    };
    use crate::calls::engine::StreamState::{Joined, Live, NoStream};
    use crate::clock::Instant;
    use std::time::Duration;

    const SILENT: PlaybackHealth = PlaybackHealth {
        frames: 0,
        peak: 0,
        output: OutputState::Open,
    };

    #[test]
    fn five_silent_live_seconds_fall_back_once() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        assert_eq!(watch.observe(start, Live, SILENT), None);
        let almost = start + Duration::from_millis(4_999);
        assert_eq!(watch.observe(almost, Live, SILENT), None);
        assert_eq!(
            watch.observe(start + NO_SOUND_LIMIT, Live, SILENT),
            Some(FallBack::NoSound)
        );
        assert_eq!(
            watch.observe(start + NO_SOUND_LIMIT * 3, Live, SILENT),
            None,
            "once"
        );
    }

    #[test]
    fn the_clock_starts_when_the_stream_goes_live() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        assert_eq!(
            watch.observe(start + Duration::from_secs(10), Joined, SILENT),
            None
        );
        let live = start + Duration::from_secs(11);
        assert_eq!(watch.observe(live, Live, SILENT), None);
        assert_eq!(
            watch.observe(live + Duration::from_secs(4), Live, SILENT),
            None
        );
        assert_eq!(
            watch.observe(live + Duration::from_secs(4), NoStream, SILENT),
            None
        );
        let again = live + Duration::from_secs(6);
        assert_eq!(watch.observe(again, Live, SILENT), None);
        assert_eq!(
            watch.observe(again + NO_SOUND_LIMIT, Live, SILENT),
            Some(FallBack::NoSound)
        );
    }

    #[test]
    fn sound_keeps_the_stream_on_quills_output() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        let playing = PlaybackHealth {
            frames: 3,
            peak: 0,
            output: OutputState::Open,
        };
        assert_eq!(watch.observe(start, Live, playing), None);
        assert_eq!(
            watch.observe(start + Duration::from_secs(60), Live, playing),
            None
        );
    }

    #[test]
    fn a_reopened_output_gets_its_own_five_seconds() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        let playing = PlaybackHealth {
            frames: 40,
            peak: 0,
            output: OutputState::Open,
        };
        assert_eq!(watch.observe(start, Live, SILENT), None);
        assert_eq!(
            watch.observe(start + Duration::from_secs(1), Live, playing),
            None
        );
        let reopened = start + Duration::from_secs(60);
        assert_eq!(watch.observe(reopened, Live, SILENT), None);
        assert_eq!(
            watch.observe(reopened + Duration::from_millis(4_999), Live, SILENT),
            None
        );
        assert_eq!(
            watch.observe(reopened + NO_SOUND_LIMIT, Live, SILENT),
            Some(FallBack::NoSound)
        );
    }

    #[test]
    fn a_stopped_output_falls_back_at_once() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackHealth {
            frames: 500,
            peak: 0,
            output: OutputState::Failed,
        };
        assert_eq!(
            watch.observe(start, Live, failed),
            Some(FallBack::OutputFailed)
        );
        assert_eq!(watch.observe(start, Live, failed), None);
    }

    #[test]
    fn a_failed_reopen_is_tried_again_a_few_times_then_dropped() {
        let start = Instant::now();
        let failed = PlaybackHealth {
            output: OutputState::Failed,
            ..SILENT
        };
        let mut watch = PlaybackWatch::default();
        assert_eq!(
            watch.observe(start, Live, failed),
            Some(FallBack::OutputFailed)
        );
        watch.reopen_failed(start);
        assert_eq!(
            watch.observe(start + (REOPEN_RETRY / 2), Live, failed),
            None,
            "not before the retry is due"
        );
        let second = start + REOPEN_RETRY;
        assert_eq!(
            watch.observe(second, Live, failed),
            Some(FallBack::OutputFailed)
        );
        watch.reopen_failed(second);
        let third = second + REOPEN_RETRY;
        assert_eq!(
            watch.observe(third, Live, failed),
            Some(FallBack::OutputFailed)
        );
        watch.reopen_failed(third);
        assert_eq!(
            watch.observe(third + REOPEN_RETRY * 10, Live, failed),
            None,
            "out of attempts"
        );
    }

    const FAILED: PlaybackHealth = PlaybackHealth {
        output: OutputState::Failed,
        ..SILENT
    };

    #[test]
    fn a_reopen_that_worked_is_not_asked_again() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        assert!(watch.observe(start, Live, FAILED).is_some());
        // The new output is open, and silence is not asked about twice.
        assert_eq!(watch.observe(start + REOPEN_RETRY * 4, Live, SILENT), None);
    }

    /// Each default-device change on Windows ends the stream, so one call
    /// can lose its output any number of times.
    #[test]
    fn an_output_lost_again_after_a_good_reopen_is_reopened_again() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        for minute in 0..10 {
            let lost = start + Duration::from_secs(60 * minute);
            assert_eq!(
                watch.observe(lost, Live, FAILED),
                Some(FallBack::OutputFailed),
                "loss {minute}"
            );
            assert_eq!(
                watch.observe(lost + Duration::from_secs(1), Live, SILENT),
                None
            );
        }
    }

    /// An output that dies as soon as it opens (or never opens) counts as a
    /// failed reopen: a few tries, spaced out, not one per poll.
    #[test]
    fn an_output_that_dies_right_after_each_reopen_is_given_up() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        let polls = (0..600).map(|poll| start + Duration::from_millis(100 * poll));
        let reopens: Vec<Duration> = polls
            .filter(|now| watch.observe(*now, Live, FAILED).is_some())
            .map(|now| now.saturating_duration_since(start))
            .collect();
        assert_eq!(
            reopens,
            vec![Duration::ZERO, REOPEN_RETRY, REOPEN_RETRY * 2]
        );

        // Another speaker, picked by hand, plays: it is looked after again.
        let picked = start + Duration::from_secs(120);
        assert_eq!(watch.observe(picked, Live, SILENT), None);
        assert_eq!(
            watch.observe(picked + REOPEN_RETRY, Live, FAILED),
            Some(FallBack::OutputFailed)
        );
    }

    /// A device can take longer than the retry to say that it won't open
    /// (Bluetooth). Nothing ever played, so it is one more failed try.
    #[test]
    fn slow_opens_that_all_fail_are_given_up() {
        let mut now = Instant::now();
        let mut watch = PlaybackWatch::default();
        let mut reopens = 0;
        for _ in 0..10 {
            // The open answers 8 s after it was asked for.
            if watch.observe(now, Live, FAILED).is_some() {
                reopens += 1;
                now += Duration::from_secs(8);
                assert_eq!(watch.observe(now, Live, FAILED), None, "not at once");
                assert_eq!(
                    watch.observe(now + REOPEN_RETRY / 2, Live, FAILED),
                    None,
                    "the retry waits from the failure"
                );
            }
            now += REOPEN_RETRY;
        }
        assert_eq!(reopens, 3);
    }

    /// The device took 8 s to open and died 1 s later: it did not work.
    #[test]
    fn a_slow_open_counts_from_when_it_opened() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let mut watch = PlaybackWatch::default();
        assert!(watch.observe(start, Live, FAILED).is_some());
        assert_eq!(watch.observe(at(8), Live, SILENT), None);
        assert_eq!(watch.observe(at(9), Live, FAILED), None);
        assert!(watch.observe(at(14), Live, FAILED).is_some());
    }

    /// Picking another speaker while a retry waits: the retry must not cut
    /// the sound that plays now.
    #[test]
    fn a_speaker_picked_during_the_wait_is_left_playing() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let playing = PlaybackHealth {
            frames: 40,
            ..SILENT
        };
        for (first, live) in [(FAILED, start), (SILENT, start + NO_SOUND_LIMIT)] {
            let mut watch = PlaybackWatch::default();
            watch.observe(start, Live, first);
            if live != start {
                assert_eq!(watch.observe(live, Live, first), Some(FallBack::NoSound));
            }
            watch.reopen_failed(live);
            assert_eq!(watch.observe(at(7), Live, playing), None);
            assert_eq!(watch.observe(at(30), Live, playing), None, "{first:?}");
            // It is looked after from here on, with all its tries.
            for loss in 0..5 {
                assert!(watch.observe(at(60 * (loss + 1)), Live, FAILED).is_some());
                assert_eq!(watch.observe(at(60 * (loss + 1) + 1), Live, playing), None);
            }
        }
    }

    /// A reopen the engine refused leaves the old, silent output open: that
    /// is not a speaker that works, so the retry stands.
    #[test]
    fn a_silent_output_still_gets_its_retry() {
        let start = Instant::now();
        let mut watch = PlaybackWatch::default();
        watch.observe(start, Live, SILENT);
        let silent = start + NO_SOUND_LIMIT;
        assert!(watch.observe(silent, Live, SILENT).is_some());
        watch.reopen_failed(silent);
        assert_eq!(
            watch.observe(silent + REOPEN_RETRY, Live, SILENT),
            Some(FallBack::NoSound)
        );
    }
}
