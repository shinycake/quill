// Added by the Quill project (2026) to gpui_platform_windows 0.3.0 (Apache-2.0).
// See third_party/gpui-platform-windows/QUILL-CHANGES.md.
//! Explicit state machines governing when Windows windows trim transient D3D11
//! GPU resources on idle, hide, or minimize (mirroring macOS
//! `MetalRenderer::release_idle_drawables` / `DRAWABLE_RELEASE_AFTER`), and
//! when a shared `D3D11Session` calls device-wide `IDXGIDevice3::Trim()`.
//!
//! Kept std-only so every single-window and multi-window transition can be
//! unit-tested deterministically on any host without a Win32 message loop.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a parked window stays idle before releasing transient D3D11 VRAM
/// (matches macOS `DRAWABLE_RELEASE_AFTER`).
pub(crate) const IDLE_TRIM_AFTER: Duration = Duration::from_secs(3);

/// Win32 `SetTimer` identifier owned by this state machine on each window HWND.
pub(crate) const IDLE_VRAM_TRIM_TIMER_ID: usize = 3;

/// Scope of a per-window renderer VRAM release pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrimScope {
    /// Visible window parked for [`IDLE_TRIM_AFTER`]: releases only unused
    /// depth attachments and burst-oversized `StructuredBuffer`s, leaving
    /// `LensAtlas`, HDR, and NV12 textures resident.
    VisibleIdle,
    /// Minimized or hidden window: releases depth attachments, burst-oversized
    /// `StructuredBuffer`s, `LensAtlas`, HDR, and NV12 surfaces.
    Hidden,
}

/// Explicit lifecycle of one window's idle VRAM trim state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum IdleVramState {
    /// Window is active or has drawn since the last trim; no trim timer is set.
    #[default]
    Active,
    /// Window is parked (or waiting to retry a deferred trim) and a single
    /// Win32 timer is armed to fire at `due`.
    Armed { due: Instant },
    /// Visible-idle resources (unused depth and burst buffers) were released;
    /// `LensAtlas`, HDR, and NV12 surfaces stay resident. No timer is running.
    VisibleTrimmed,
    /// Full hidden/minimized resources (depth, burst buffers, `LensAtlas`,
    /// HDR, and NV12 surfaces) were released. No timer is running.
    HiddenTrimmed,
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
    /// Cancel `IDLE_VRAM_TRIM_TIMER_ID` (if `kill_timer`) and release the
    /// window's per-window GPU resources for `scope`.
    TrimNow { kill_timer: bool, scope: TrimScope },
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
            Self::VisibleTrimmed | Self::HiddenTrimmed => *self = Self::Active,
        }
    }

    /// Marks a window that opened hidden as already hidden-trimmed so it does
    /// not arm a redundant trim timer before its first show/draw.
    pub(crate) fn mark_hidden_initially(&mut self) {
        *self = Self::HiddenTrimmed;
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
            Self::Armed { .. } | Self::VisibleTrimmed | Self::HiddenTrimmed => IdleVramAction::None,
        }
    }

    /// The window resumed active frames (including `WM_SIZE` restore and
    /// `WM_SHOWWINDOW` show), recovered from device loss, or is being
    /// destroyed: cancel any armed timer. An already-trimmed window stays
    /// trimmed until a draw actually allocates fresh GPU resources.
    pub(crate) fn on_resume(&mut self) -> IdleVramAction {
        match self {
            Self::Armed { .. } => {
                *self = Self::Active;
                IdleVramAction::KillTimer
            }
            Self::Active | Self::VisibleTrimmed | Self::HiddenTrimmed => IdleVramAction::None,
        }
    }

    /// `WM_TIMER` fired for `IDLE_VRAM_TRIM_TIMER_ID`.
    ///
    /// When `shown` is `true`, releases only visible-idle resources (depth +
    /// burst buffers). When `shown` is `false` (for example a hide/minimize
    /// deferred while another window drew), performs the full hidden release.
    pub(crate) fn on_timer(&mut self, now: Instant, parked: bool, shown: bool) -> IdleVramAction {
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
                    let (next_state, scope) = if shown {
                        (Self::VisibleTrimmed, TrimScope::VisibleIdle)
                    } else {
                        (Self::HiddenTrimmed, TrimScope::Hidden)
                    };
                    *self = next_state;
                    IdleVramAction::TrimNow {
                        kill_timer: true,
                        scope,
                    }
                } else {
                    IdleVramAction::SetTimer(remaining)
                }
            }
            Self::Active | Self::VisibleTrimmed | Self::HiddenTrimmed => IdleVramAction::KillTimer,
        }
    }

    /// The window was minimized (`SIZE_MINIMIZED`) or hidden (`WM_SHOWWINDOW`
    /// with `wparam == 0`): release full hidden resources immediately (including
    /// upgrading `VisibleTrimmed -> HiddenTrimmed` to drop `LensAtlas`, HDR,
    /// and NV12 surfaces) and stop any armed timer.
    pub(crate) fn on_hide_or_minimize(&mut self) -> IdleVramAction {
        match self {
            Self::Active | Self::VisibleTrimmed => {
                *self = Self::HiddenTrimmed;
                IdleVramAction::TrimNow {
                    kill_timer: false,
                    scope: TrimScope::Hidden,
                }
            }
            Self::Armed { .. } => {
                *self = Self::HiddenTrimmed;
                IdleVramAction::TrimNow {
                    kill_timer: true,
                    scope: TrimScope::Hidden,
                }
            }
            Self::HiddenTrimmed => IdleVramAction::None,
        }
    }

    /// A hide/minimize or timer callback tried to trim VRAM while a draw was
    /// in progress on the shared D3D11 device context (or while this window's
    /// renderer was borrowed). Ensures a one-shot timer is armed whenever work
    /// remains for `scope` so the parked/hidden window still trims once the
    /// active draw completes.
    pub(crate) fn on_trim_deferred(&mut self, now: Instant, scope: TrimScope) -> IdleVramAction {
        match self {
            Self::HiddenTrimmed => IdleVramAction::None,
            Self::VisibleTrimmed if scope == TrimScope::VisibleIdle => IdleVramAction::None,
            Self::Active | Self::VisibleTrimmed => {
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

/// Per-window VRAM trim status tracked across all open windows sharing one
/// `D3D11Session`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionWindowState {
    /// Window is open and active (or armed) on the shared D3D11 device.
    Active,
    /// Visible window parked for [`IDLE_TRIM_AFTER`] and trimmed its unused
    /// depth/burst buffers.
    VisibleTrimmed,
    /// Minimized or hidden window released its depth, burst buffers,
    /// `LensAtlas`, HDR, and NV12 surfaces.
    HiddenTrimmed,
}

/// Tracks every open window sharing a `D3D11Session` so device-wide
/// `IDXGIDevice3::Trim()` is called only when **every** window on the session
/// is hidden, minimized, or parked-and-trimmed, and never repeated redundantly
/// while already device-trimmed.
#[derive(Debug, Default)]
pub(crate) struct SessionVramTracker {
    windows: HashMap<isize, SessionWindowState>,
    device_trimmed: bool,
}

impl SessionVramTracker {
    /// Registers a newly opened window with its initial visibility state.
    /// Opening an active window clears `device_trimmed`; opening an initially
    /// hidden window does not disturb an existing trimmed state.
    pub(crate) fn register_window(&mut self, id: isize, state: SessionWindowState) {
        self.windows.insert(id, state);
        if state == SessionWindowState::Active {
            self.device_trimmed = false;
        }
    }

    /// Records that an already-registered window drew or resumed active work
    /// on the shared D3D11 device. Ignores unknown/closed window IDs.
    pub(crate) fn mark_window_active(&mut self, id: isize) {
        if let Some(slot) = self.windows.get_mut(&id) {
            *slot = SessionWindowState::Active;
            self.device_trimmed = false;
        }
    }

    /// Records that an already-registered window finished a per-window release
    /// pass (`scope`). Returns `true` iff the caller should now run
    /// `D3D11Session::trim_dxgi_device()` (every open window is idle/hidden
    /// and new resources were just released).
    ///
    /// Ignores unknown/unregistered IDs so a late `WM_SHOWWINDOW` on a closing
    /// window can never leak an entry back into the tracker.
    pub(crate) fn mark_window_trimmed(&mut self, id: isize, scope: TrimScope) -> bool {
        let Some(slot) = self.windows.get_mut(&id) else {
            return false;
        };
        let next = match (*slot, scope) {
            (SessionWindowState::HiddenTrimmed, _) => SessionWindowState::HiddenTrimmed,
            (_, TrimScope::VisibleIdle) => SessionWindowState::VisibleTrimmed,
            (_, TrimScope::Hidden) => SessionWindowState::HiddenTrimmed,
        };
        if *slot == next {
            return false;
        }
        *slot = next;
        // Fresh per-window resources were just released (including deepening
        // VisibleTrimmed -> HiddenTrimmed), so allow one session-wide DXGI
        // Trim once every open window is idle or hidden.
        self.device_trimmed = false;
        self.try_claim_device_trim()
    }

    /// Removes a closing/destroyed window from the session tracker. Returns
    /// `true` iff remaining open windows are all idle/hidden and the session
    /// has not yet been device-trimmed.
    pub(crate) fn unregister_window(&mut self, id: isize) -> bool {
        let removed = self.windows.remove(&id);
        if self.windows.is_empty() {
            self.device_trimmed = false;
            return false;
        }
        if removed.is_some() {
            self.try_claim_device_trim()
        } else {
            false
        }
    }

    /// Clears `device_trimmed` after device-loss recovery or when an
    /// `unregister_window` trim had to be skipped because a draw was active.
    pub(crate) fn clear_device_trimmed(&mut self) {
        self.device_trimmed = false;
    }

    /// Drops all tracked windows when the GPU session is detached or lost for
    /// good.
    pub(crate) fn clear(&mut self) {
        self.windows.clear();
        self.device_trimmed = false;
    }

    fn try_claim_device_trim(&mut self) -> bool {
        if self.device_trimmed || self.windows.is_empty() {
            return false;
        }
        if self.windows.values().all(|state| {
            matches!(
                state,
                SessionWindowState::VisibleTrimmed | SessionWindowState::HiddenTrimmed
            )
        }) {
            self.device_trimmed = true;
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.windows.len()
    }

    #[cfg(test)]
    fn is_device_trimmed(&self) -> bool {
        self.device_trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn active_window_arms_once_when_parked_and_visible_trims_after_idle_delay() {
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

        // Timer firing for a visible window trims only VisibleIdle resources.
        assert_eq!(
            state.on_timer(t0 + IDLE_TRIM_AFTER, true, true),
            IdleVramAction::TrimNow {
                kill_timer: true,
                scope: TrimScope::VisibleIdle,
            }
        );
        assert_eq!(state, IdleVramState::VisibleTrimmed);

        // Staying parked while visible-trimmed arms zero timers.
        assert_eq!(state.on_parked(t0 + ms(10_000)), IdleVramAction::None);
        assert_eq!(state, IdleVramState::VisibleTrimmed);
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
            state.on_timer(t0 + ms(3000), true, true),
            IdleVramAction::SetTimer(ms(1000))
        );
        assert_eq!(state, IdleVramState::Armed { due: t0 + ms(4000) });

        // No further blinks: fires at 4000 ms and trims visible-idle scope.
        assert_eq!(
            state.on_timer(t0 + ms(4000), true, true),
            IdleVramAction::TrimNow {
                kill_timer: true,
                scope: TrimScope::VisibleIdle,
            }
        );
        assert_eq!(state, IdleVramState::VisibleTrimmed);
    }

    #[test]
    fn draw_after_visible_or_hidden_trim_returns_to_active_and_rearms_when_parked() {
        let t0 = Instant::now();
        for initial in [IdleVramState::VisibleTrimmed, IdleVramState::HiddenTrimmed] {
            let mut state = initial;
            // Resuming without drawing stays trimmed (no wasted timer).
            assert_eq!(state.on_resume(), IdleVramAction::None);
            assert_eq!(state, initial);

            // Drawing wakes state to Active, and next park arms a fresh timer.
            state.note_draw(t0);
            assert_eq!(state, IdleVramState::Active);
            assert_eq!(
                state.on_parked(t0),
                IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
            );
        }
    }

    #[test]
    fn resume_or_unparked_timer_cancels_armed_timer() {
        let t0 = Instant::now();
        let mut state = IdleVramState::Active;
        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );

        // `resume_frames` (e.g. WM_SIZE restore or WM_SHOWWINDOW show) disarms.
        assert_eq!(state.on_resume(), IdleVramAction::KillTimer);
        assert_eq!(state, IdleVramState::Active);
        assert_eq!(state.on_resume(), IdleVramAction::None);

        assert_eq!(
            state.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        // If window unparked before timer callback ran, kill timer and stay Active.
        assert_eq!(
            state.on_timer(t0 + IDLE_TRIM_AFTER, false, true),
            IdleVramAction::KillTimer
        );
        assert_eq!(state, IdleVramState::Active);
    }

    #[test]
    fn hide_or_minimize_trims_hidden_scope_from_active_armed_or_visible_trimmed() {
        let t0 = Instant::now();

        let mut active = IdleVramState::Active;
        assert_eq!(
            active.on_hide_or_minimize(),
            IdleVramAction::TrimNow {
                kill_timer: false,
                scope: TrimScope::Hidden,
            }
        );
        assert_eq!(active, IdleVramState::HiddenTrimmed);
        assert_eq!(active.on_hide_or_minimize(), IdleVramAction::None);

        let mut armed = IdleVramState::Active;
        assert_eq!(
            armed.on_parked(t0),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            armed.on_hide_or_minimize(),
            IdleVramAction::TrimNow {
                kill_timer: true,
                scope: TrimScope::Hidden,
            }
        );
        assert_eq!(armed, IdleVramState::HiddenTrimmed);
        assert_eq!(armed.on_hide_or_minimize(), IdleVramAction::None);

        // A visible-idle window that later minimizes still runs Hidden trim
        // so LensAtlas, HDR, and NV12 surfaces are released.
        let mut visible_trimmed = IdleVramState::VisibleTrimmed;
        assert_eq!(
            visible_trimmed.on_hide_or_minimize(),
            IdleVramAction::TrimNow {
                kill_timer: false,
                scope: TrimScope::Hidden,
            }
        );
        assert_eq!(visible_trimmed, IdleVramState::HiddenTrimmed);
        assert_eq!(visible_trimmed.on_hide_or_minimize(), IdleVramAction::None);
    }

    #[test]
    fn deferred_trim_on_busy_draw_coordinator_preserves_hidden_vs_visible_scope() {
        let t0 = Instant::now();

        // Active window hiding while another window draws defers via timer.
        let mut active = IdleVramState::Active;
        assert_eq!(
            active.on_trim_deferred(t0, TrimScope::Hidden),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            active,
            IdleVramState::Armed {
                due: t0 + IDLE_TRIM_AFTER
            }
        );

        // Already armed with time remaining keeps the existing timer.
        assert_eq!(
            active.on_trim_deferred(t0 + ms(500), TrimScope::Hidden),
            IdleVramAction::None
        );

        // Timer fired at deadline while draw coordinator was busy -> re-arms.
        assert_eq!(
            active.on_trim_deferred(t0 + IDLE_TRIM_AFTER, TrimScope::Hidden),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            active,
            IdleVramState::Armed {
                due: t0 + IDLE_TRIM_AFTER + IDLE_TRIM_AFTER
            }
        );

        // Once the draw finishes and the deferred timer fires while hidden,
        // it runs the Hidden scope.
        assert_eq!(
            active.on_timer(t0 + IDLE_TRIM_AFTER + IDLE_TRIM_AFTER, true, false),
            IdleVramAction::TrimNow {
                kill_timer: true,
                scope: TrimScope::Hidden,
            }
        );
        assert_eq!(active, IdleVramState::HiddenTrimmed);

        // Already hidden-trimmed stays trimmed with zero timers.
        assert_eq!(
            active.on_trim_deferred(t0 + ms(10_000), TrimScope::Hidden),
            IdleVramAction::None
        );
        assert_eq!(active, IdleVramState::HiddenTrimmed);

        // VisibleTrimmed ignores redundant VisibleIdle deferral, but arms a
        // retry timer if a Hidden trim is deferred (so LensAtlas/HDR/NV12 still drop).
        let mut visible = IdleVramState::VisibleTrimmed;
        assert_eq!(
            visible.on_trim_deferred(t0, TrimScope::VisibleIdle),
            IdleVramAction::None
        );
        assert_eq!(
            visible.on_trim_deferred(t0, TrimScope::Hidden),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        // Restoring from minimized before the deferred timer fires disarms cleanly.
        assert_eq!(visible.on_resume(), IdleVramAction::KillTimer);
        assert_eq!(visible, IdleVramState::Active);
    }

    #[test]
    fn rollback_then_defer_retries_after_busy_renderer() {
        let t0 = Instant::now();
        let mut state = IdleVramState::Active;
        assert_eq!(
            state.on_hide_or_minimize(),
            IdleVramAction::TrimNow {
                kill_timer: false,
                scope: TrimScope::Hidden,
            }
        );
        assert_eq!(state, IdleVramState::HiddenTrimmed);

        // Busy `renderer.try_borrow_mut()` rolls back and arms a retry timer.
        state.rollback_to_active();
        assert_eq!(state, IdleVramState::Active);
        assert_eq!(
            state.on_trim_deferred(t0, TrimScope::Hidden),
            IdleVramAction::SetTimer(IDLE_TRIM_AFTER)
        );
        assert_eq!(
            state.on_timer(t0 + IDLE_TRIM_AFTER, true, false),
            IdleVramAction::TrimNow {
                kill_timer: true,
                scope: TrimScope::Hidden,
            }
        );
        assert_eq!(state, IdleVramState::HiddenTrimmed);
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

    #[test]
    fn session_does_not_trim_dxgi_when_popup_hides_or_secondary_parks_while_main_active() {
        let mut session = SessionVramTracker::default();
        let main = 1;
        let popup = 2;
        let popout = 3;

        session.register_window(main, SessionWindowState::Active);
        session.register_window(popup, SessionWindowState::Active);
        session.register_window(popout, SessionWindowState::Active);

        // Notification popup auto-hides while main window is active: NO device Trim.
        assert!(!session.mark_window_trimmed(popup, TrimScope::Hidden));
        assert!(!session.is_device_trimmed());

        // Secondary popout window parks 3 s while main window is active: NO device Trim.
        assert!(!session.mark_window_trimmed(popout, TrimScope::VisibleIdle));
        assert!(!session.is_device_trimmed());

        // Closing the hidden popup still does not trim while main is active.
        assert!(!session.unregister_window(popup));
        assert_eq!(session.len(), 2);
        assert!(!session.is_device_trimmed());
    }

    #[test]
    fn session_trims_dxgi_once_when_all_windows_idle_or_hidden_and_resets_on_draw() {
        let mut session = SessionVramTracker::default();
        let main = 1;
        let popout = 2;

        session.register_window(main, SessionWindowState::Active);
        session.register_window(popout, SessionWindowState::Active);

        // First window parks: second is still active -> no Trim.
        assert!(!session.mark_window_trimmed(popout, TrimScope::VisibleIdle));
        assert!(!session.is_device_trimmed());

        // Main window also parks: every open window is idle -> single Trim.
        assert!(session.mark_window_trimmed(main, TrimScope::VisibleIdle));
        assert!(session.is_device_trimmed());

        // Repeating VisibleIdle on an already-trimmed window does not re-trim.
        assert!(!session.mark_window_trimmed(main, TrimScope::VisibleIdle));
        assert!(!session.mark_window_trimmed(popout, TrimScope::VisibleIdle));

        // Deepening main from VisibleTrimmed -> HiddenTrimmed (newly dropping
        // LensAtlas/HDR/NV12) triggers one fresh Trim, then stays idempotent.
        assert!(session.mark_window_trimmed(main, TrimScope::Hidden));
        assert!(session.is_device_trimmed());
        assert!(!session.mark_window_trimmed(main, TrimScope::Hidden));
        // VisibleIdle never downgrades HiddenTrimmed or re-trims.
        assert!(!session.mark_window_trimmed(main, TrimScope::VisibleIdle));

        // Drawing on popout clears device_trimmed so the next park trims again.
        session.mark_window_active(popout);
        assert!(!session.is_device_trimmed());
        assert!(session.mark_window_trimmed(popout, TrimScope::VisibleIdle));
        assert!(session.is_device_trimmed());
    }

    #[test]
    fn session_unregister_cleans_up_without_leaks_and_trims_remaining_idle_windows() {
        let mut session = SessionVramTracker::default();
        let main = 1;
        let popup = 2;
        let hidden_helper = 3;

        session.register_window(main, SessionWindowState::Active);
        session.register_window(hidden_helper, SessionWindowState::HiddenTrimmed);
        session.register_window(popup, SessionWindowState::Active);

        // Main minimizes while popup is still active -> no Trim yet.
        assert!(!session.mark_window_trimmed(main, TrimScope::Hidden));
        assert!(!session.is_device_trimmed());

        // Popup is destroyed without hiding first -> remaining windows are all
        // HiddenTrimmed, so unregistering triggers one device Trim.
        assert!(session.unregister_window(popup));
        assert_eq!(session.len(), 2);
        assert!(session.is_device_trimmed());

        // Duplicate unregister (e.g. Drop + WM_DESTROY + WM_NCDESTROY) is a no-op.
        assert!(!session.unregister_window(popup));
        assert_eq!(session.len(), 2);

        // Late WM_SHOWWINDOW(0) after unregister never re-inserts the closed HWND.
        assert!(!session.mark_window_trimmed(popup, TrimScope::Hidden));
        session.mark_window_active(popup);
        assert_eq!(session.len(), 2);
        assert!(session.is_device_trimmed());

        // Closing all remaining windows leaves the tracker empty with no spurious Trim.
        assert!(!session.unregister_window(hidden_helper));
        assert_eq!(session.len(), 1);
        assert!(!session.unregister_window(main));
        assert_eq!(session.len(), 0);
        assert!(!session.is_device_trimmed());
    }

    #[test]
    fn session_opening_active_window_resets_device_trimmed_and_device_loss_resets_cleanly() {
        let mut session = SessionVramTracker::default();
        session.register_window(1, SessionWindowState::Active);
        assert!(session.mark_window_trimmed(1, TrimScope::Hidden));
        assert!(session.is_device_trimmed());

        // Opening an initially hidden window keeps device_trimmed set.
        session.register_window(2, SessionWindowState::HiddenTrimmed);
        assert!(session.is_device_trimmed());

        // Opening a visible window clears device_trimmed.
        session.register_window(3, SessionWindowState::Active);
        assert!(!session.is_device_trimmed());
        assert!(session.mark_window_trimmed(3, TrimScope::Hidden));
        assert!(session.is_device_trimmed());

        // Device-loss recovery clears device_trimmed without erasing windows.
        session.clear_device_trimmed();
        assert!(!session.is_device_trimmed());
        assert_eq!(session.len(), 3);

        // Detaching GPU clears all tracked entries.
        session.clear();
        assert_eq!(session.len(), 0);
        assert!(!session.is_device_trimmed());
    }
}
