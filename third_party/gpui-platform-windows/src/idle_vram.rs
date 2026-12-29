// Added by the Quill project (2026) to gpui_platform_windows 0.3.0 (Apache-2.0).
// See third_party/gpui-platform-windows/QUILL-CHANGES.md.
//! Explicit state machine governing when a Windows window trims transient D3D11
//! GPU resources on idle, hide, or minimize (mirroring macOS
//! `MetalRenderer::release_idle_drawables` / `DRAWABLE_RELEASE_AFTER`).
//!
//! Kept std-only so every state transition can be unit-tested deterministically
//! on any host without a Win32 message loop.

use std::time::{Duration, Instant};

/// How long a parked window stays idle before releasing transient D3D11 VRAM
/// (matches macOS `DRAWABLE_RELEASE_AFTER`).
pub(crate) const IDLE_TRIM_AFTER: Duration = Duration::from_secs(3);

/// Win32 `SetTimer` identifier owned by this state machine on each window HWND.
pub(crate) const IDLE_VRAM_TRIM_TIMER_ID: usize = 3;

/// Explicit lifecycle of a window's idle VRAM trim state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum IdleVramState {
    /// Window is active or has drawn since the last trim; no trim timer is set.
    #[default]
    Active,
    /// Window is parked and a single Win32 timer is armed to fire at `due`.
    Armed { due: Instant },
    /// Transient GPU resources have been released; no timer is running.
    Trimmed,
}

/// Side effect the Win32 window must perform after a state transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IdleVramAction {
    /// Leave the Win32 timer and renderer untouched.
    None,
    /// Arm or re-arm `IDLE_VRAM_TRIM_TIMER_ID` for this remaining delay.
    SetTimer(Duration),
    /// Cancel `IDLE_VRAM_TRIM_TIMER_ID`.
    KillTimer,
    /// Cancel `IDLE_VRAM_TRIM_TIMER_ID` (if `kill_timer`) and call
    /// `renderer.release_idle_resources()`.
    TrimNow { kill_timer: bool },
}

/// Clamps a timer delay to Win32 `SetTimer` bounds (`[min_ms, max_ms]`).
pub(crate) fn timer_delay_ms(duration: Duration, min_ms: u32, max_ms: u32) -> u32 {
    let millis = duration.as_millis();
    let clamped = u32::try_from(millis).unwrap_or(max_ms);
    clamped.clamp(min_ms, max_ms)
}

impl IdleVramState {
    /// Records that the window rendered on the GPU at `now`.
    ///
    /// While already `Armed`, pushes `due` forward without re-calling `SetTimer`
    /// so a blinking caret does not reset a Win32 timer every 500 ms.
    pub(crate) fn note_draw(&mut self, now: Instant) {
        let due = now.checked_add(IDLE_TRIM_AFTER).unwrap_or(now);
        match self {
            Self::Active => {}
            Self::Armed { due: existing } => *existing = due,
            Self::Trimmed => *self = Self::Active,
        }
    }

    /// The window is parked after `frames_after_draw`. Arms a single one-shot
    /// timer only when moving from `Active` to `Armed`.
    pub(crate) fn on_parked(&mut self, now: Instant) -> IdleVramAction {
        match self {
            Self::Active => {
                let due = now.checked_add(IDLE_TRIM_AFTER).unwrap_or(now);
                *self = Self::Armed { due };
                IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
            }
            Self::Armed { .. } | Self::Trimmed => IdleVramAction::None,
        }
    }

    /// The window resumed active frames, recovered from device loss, or is
    /// being destroyed: cancel any armed timer. A `Trimmed` window stays
    /// `Trimmed` until a draw actually allocates fresh GPU resources.
    pub(crate) fn on_resume(&mut self) -> IdleVramAction {
        match self {
            Self::Armed { .. } => {
                *self = Self::Active;
                IdleVramAction::KillTimer
            }
            Self::Active | Self::Trimmed => IdleVramAction::None,
        }
    }

    /// `WM_TIMER` fired for `IDLE_VRAM_TRIM_TIMER_ID`.
    pub(crate) fn on_timer(&mut self, now: Instant, parked: bool) -> IdleVramAction {
        if !parked {
            if matches!(self, Self::Armed { .. }) {
                *self = Self::Active;
            }
            return IdleVramAction::KillTimer;
        }
        match *self {
            Self::Armed { due } => {
                let remaining = due.saturating_duration_since(now);
                if remaining.is_zero() {
                    *self = Self::Trimmed;
                    IdleVramAction::TrimNow { kill_timer: true }
                } else {
                    IdleVramAction::SetTimer(remaining)
                }
            }
            Self::Active | Self::Trimmed => IdleVramAction::KillTimer,
        }
    }

    /// The window was minimized (`SIZE_MINIMIZED`) or hidden (`WM_SHOWWINDOW`
    /// with `wparam == 0`): trim immediately and stop any armed timer.
    pub(crate) fn on_hide_or_minimize(&mut self) -> IdleVramAction {
        match self {
            Self::Active => {
                *self = Self::Trimmed;
                IdleVramAction::TrimNow { kill_timer: false }
            }
            Self::Armed { .. } => {
                *self = Self::Trimmed;
                IdleVramAction::TrimNow { kill_timer: true }
            }
            Self::Trimmed => IdleVramAction::None,
        }
    }

    /// A hide/minimize or timer callback tried to trim VRAM while a draw was
    /// in progress on the shared D3D11 device context (or while this window's
    /// renderer was borrowed). Leaves `Trimmed` alone and otherwise ensures a
    /// one-shot timer is armed so the parked/hidden window still trims once
    /// the active draw completes.
    pub(crate) fn on_trim_deferred(&mut self, now: Instant) -> IdleVramAction {
        match self {
            Self::Trimmed => IdleVramAction::None,
            Self::Active => {
                let due = now.checked_add(IDLE_TRIM_AFTER).unwrap_or(now);
                *self = Self::Armed { due };
                IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
            }
            Self::Armed { due } => {
                if due.saturating_duration_since(now).is_zero() {
                    *due = now.checked_add(IDLE_TRIM_AFTER).unwrap_or(now);
                    IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
                } else {
                    IdleVramAction::None
                }
            }
        }
    }

    /// Rollback when `SetTimer` failed or `renderer.try_borrow_mut()` was busy
    /// so the state machine never claims a timer is armed or VRAM is trimmed
    /// when it is not.
    pub(crate) fn rollback_to_active(&mut self) {
        *self = Self::Active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn active_window_arms_once_when_parked_and_trims_after_idle_delay() {
        let t0 = Instant::now();
        let mut state = IdleVramState::Active;

        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            state,
            IdleVramState::Armed {
                due: t0 + IDLE_TRIM_AFTER
            }
        );

        // Parking again while already armed does not re-arm the timer.
        assert_eq!(state.on_parked(t0 + ms(500)), IdleVramAction::None);

        // Timer firing at deadline trims once and kills the timer.
        assert_eq!(
            state.on_timer(t0 + IDLE_TRIM_AFTER, true),
            IdleVramAction::TrimNow { kill_timer: true }
        );
        assert_eq!(state, IdleVramState::Trimmed);

        // Staying parked while trimmed arms zero timers.
        assert_eq!(state.on_parked(t0 + ms(10_000)), IdleVramAction::None);
        assert_eq!(state, IdleVramState::Trimmed);
    }

    #[test]
    fn caret_blink_pushes_deadline_without_rearming_until_timer_fires() {
        let t0 = Instant::now();
        let mut state = IdleVramState::Active;

        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );

        // Caret blinks at 500 ms and 1000 ms while parked.
        state.note_draw(t0 + ms(500));
        assert_eq!(state.on_parked(t0 + ms(500)), IdleVramAction::None);
        state.note_draw(t0 + ms(1000));
        assert_eq!(state.on_parked(t0 + ms(1000)), IdleVramAction::None);

        // Original timer fires at 3000 ms -> 1000 ms remain until 4000 ms.
        assert_eq!(
            state.on_timer(t0 + ms(3000), true),
            IdleVramAction::SetTimer(ms(1000))
        );
        assert_eq!(state, IdleVramState::Armed { due: t0 + ms(4000) });

        // No further blinks: fires at 4000 ms and trims.
        assert_eq!(
            state.on_timer(t0 + ms(4000), true),
            IdleVramAction::TrimNow { kill_timer: true }
        );
        assert_eq!(state, IdleVramState::Trimmed);
    }

    #[test]
    fn draw_after_trim_returns_to_active_and_rearms_when_parked() {
        let t0 = Instant::now();
        let mut state = IdleVramState::Trimmed;

        // Resuming without drawing stays Trimmed (no wasted timer).
        assert_eq!(state.on_resume(), IdleVramAction::None);
        assert_eq!(state, IdleVramState::Trimmed);

        // Drawing wakes state to Active, and next park arms a fresh timer.
        state.note_draw(t0);
        assert_eq!(state, IdleVramState::Active);
        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
    }

    #[test]
    fn resume_or_unparked_timer_cancels_armed_timer() {
        let t0 = Instant::now();
        let mut state = IdleVramState::Active;
        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );

        assert_eq!(state.on_resume(), IdleVramAction::KillTimer);
        assert_eq!(state, IdleVramState::Active);
        assert_eq!(state.on_resume(), IdleVramAction::None);

        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        // If window unparked before timer callback ran, kill timer and stay Active.
        assert_eq!(
            state.on_timer(t0 + IDLE_TRIM_AFTER, false),
            IdleVramAction::KillTimer
        );
        assert_eq!(state, IdleVramState::Active);
    }

    #[test]
    fn hide_or_minimize_trims_immediately_and_is_idempotent() {
        let t0 = Instant::now();

        let mut active = IdleVramState::Active;
        assert_eq!(
            active.on_hide_or_minimize(),
            IdleVramAction::TrimNow { kill_timer: false }
        );
        assert_eq!(active, IdleVramState::Trimmed);
        assert_eq!(active.on_hide_or_minimize(), IdleVramAction::None);

        let mut armed = IdleVramState::Active;
        assert_eq!(
            armed.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            armed.on_hide_or_minimize(),
            IdleVramAction::TrimNow { kill_timer: true }
        );
        assert_eq!(armed, IdleVramState::Trimmed);
        assert_eq!(armed.on_hide_or_minimize(), IdleVramAction::None);
    }

    #[test]
    fn deferred_trim_on_busy_draw_coordinator_arms_or_keeps_timer_until_free() {
        let t0 = Instant::now();

        // Active window hiding while another window draws defers via timer.
        let mut active = IdleVramState::Active;
        assert_eq!(
            active.on_trim_deferred(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            active,
            IdleVramState::Armed {
                due: t0 + IDLE_TRIM_AFTER
            }
        );

        // Already armed with time remaining keeps the existing timer.
        assert_eq!(active.on_trim_deferred(t0 + ms(500)), IdleVramAction::None);

        // Timer fired at deadline while draw coordinator was busy -> re-arms.
        assert_eq!(
            active.on_trim_deferred(t0 + IDLE_TRIM_AFTER),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            active,
            IdleVramState::Armed {
                due: t0 + IDLE_TRIM_AFTER + IDLE_TRIM_AFTER
            }
        );

        // Once the draw finishes and the deferred timer fires, it trims cleanly.
        assert_eq!(
            active.on_timer(t0 + IDLE_TRIM_AFTER + IDLE_TRIM_AFTER, true),
            IdleVramAction::TrimNow { kill_timer: true }
        );
        assert_eq!(active, IdleVramState::Trimmed);

        // Already trimmed stays trimmed with zero timers.
        assert_eq!(
            active.on_trim_deferred(t0 + ms(10_000)),
            IdleVramAction::None
        );
        assert_eq!(active, IdleVramState::Trimmed);
    }

    #[test]
    fn rollback_then_arm_retries_after_busy_renderer() {
        let t0 = Instant::now();
        let mut state = IdleVramState::Active;
        assert_eq!(
            state.on_hide_or_minimize(),
            IdleVramAction::TrimNow { kill_timer: false }
        );
        assert_eq!(state, IdleVramState::Trimmed);

        // Busy `renderer.try_borrow_mut()` rolls back and arms a retry timer.
        state.rollback_to_active();
        assert_eq!(state, IdleVramState::Active);
        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            state.on_timer(t0 + IDLE_TRIM_AFTER, true),
            IdleVramAction::TrimNow { kill_timer: true }
        );
        assert_eq!(state, IdleVramState::Trimmed);
    }

    #[test]
    fn timer_delay_ms_clamps_to_win32_bounds() {
        assert_eq!(timer_delay_ms(Duration::ZERO, 10, 0x7FFF_FFFF), 10);
        assert_eq!(
            timer_delay_ms(Duration::from_micros(500), 10, 0x7FFF_FFFF),
            10
        );
        assert_eq!(timer_delay_ms(IDLE_TRIM_AFTER, 10, 0x7FFF_FFFF), 3000);
        assert_eq!(timer_delay_ms(Duration::MAX, 10, 0x7FFF_FFFF), 0x7FFF_FFFF);
    }
}
