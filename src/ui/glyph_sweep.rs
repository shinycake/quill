//! Glyphs a window no longer draws leave the GPU once Quill goes idle: color
//! emoji first, text glyphs only when many have piled up.
//!
//! GPUI rasterizes each emoji once per size and keeps the tile in the
//! window's sprite atlas until the window closes. Color emoji are 4 bytes a
//! pixel and often 64 px or more at 2x, so the emoji panel alone kept 8 MB
//! after one look and more with every row scrolled past, as did chats full
//! of emoji.
//!
//! A sweep runs in two steps, because a cached slice (`app_slice`) replays
//! glyphs from an earlier frame without asking the atlas for them:
//! [`begin`] (from the idle trim, between frames) starts a new use mark and
//! redraws every view, cached ones too, so each emoji on screen is asked
//! for under it; once that frame is drawn, [`start_frame`] (which saw it
//! start, from the main and chat windows' `render`) drops the emoji glyphs
//! nothing asked for since. The redraw is one ordinary frame, and the emoji on
//! screen keep their tiles.
//! New emoji glyphs count as activity, so the idle trim comes after
//! scrolling through emoji too.
//!
//! Text tiles are about a kilobyte on monochrome atlases (1 B/px `R8_UNORM`),
//! or four times larger on Windows ClearType subpixel atlases (4 B/px
//! `R8G8B8A8_UNORM`), so a sweep costs more in glyphs drawn again than a few of
//! them are worth, and going to the background leaves them alone. Past
//! [`KEEP_TEXT`], which only many scripts, sizes or a long session reach, they
//! go the same way, and their space goes back to the atlas.

use gpui_kit::{AnyWindowHandle, App, Window, WindowId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem;

/// Emoji glyphs kept without a sweep: about a screen of them.
const KEEP: usize = 128;
/// Text glyphs kept without a sweep: several screens of them.
///
/// Windows ClearType subpixel glyphs occupy 4 B/px (`R8G8B8A8_UNORM`) instead
/// of 1 B/px (`R8_UNORM`) on macOS and Linux, so 2,048 glyphs match the same
/// VRAM budget as 8,192 monochrome glyphs.
#[cfg(target_os = "windows")]
const KEEP_TEXT: usize = 2048;
/// Text glyphs kept without a sweep: several screens of them.
#[cfg(not(target_os = "windows"))]
const KEEP_TEXT: usize = 8192;

#[derive(Clone, Copy)]
struct PendingSweep {
    mark: u64,
    text: bool,
    /// Idle trims that found the mark still waiting for its frame.
    waited: u8,
    /// The window left the foreground while the mark waited: the stage
    /// after the mark is `Left`, so the next trim still sweeps any emoji.
    left: bool,
}

/// Idle trims a mark waits for its frame. A minimized or covered window
/// draws none, so the mark is dropped after this many and the next trim
/// begins afresh.
const MARK_PATIENCE: u8 = 2;

/// Where a window's sweep stands. `Marked` leaves when the frame after the
/// mark starts (`finish_pending_sweep`), after [`MARK_PATIENCE`] trims
/// without one, or with the window (`forget_closed_windows`).
#[derive(Clone, Copy, Default)]
enum Sweep {
    #[default]
    Idle,
    /// The window left the foreground since the last sweep began: any
    /// emoji are then worth a sweep. The next `begin` takes this.
    Left,
    /// The use mark is taken; the next frame to start drops what it did not
    /// ask for.
    Marked(PendingSweep),
}

impl Sweep {
    /// An idle trim found a mark still waiting for its frame: a hidden
    /// window draws none, so the mark is given up after [`MARK_PATIENCE`]
    /// trims and the next trim begins afresh.
    fn wait_for_frame(&mut self) {
        if let Sweep::Marked(pending) = self {
            if pending.waited >= MARK_PATIENCE {
                *self = Sweep::after_mark(*pending);
            } else {
                pending.waited += 1;
            }
        }
    }

    /// The window left the foreground. A mark that waits keeps that with
    /// it, so it outlives the mark however the mark ends.
    fn leave_foreground(&mut self) {
        match self {
            Sweep::Idle => *self = Sweep::Left,
            Sweep::Left => {}
            Sweep::Marked(pending) => pending.left = true,
        }
    }

    /// The stage after `pending`'s mark ended (its frame came, or it was
    /// given up).
    fn after_mark(pending: PendingSweep) -> Self {
        if pending.left {
            Sweep::Left
        } else {
            Sweep::Idle
        }
    }

    /// The frame after the mark started: the mark to sweep by, if one
    /// waited.
    fn take_mark(&mut self) -> Option<PendingSweep> {
        match *self {
            Sweep::Marked(pending) => {
                *self = Sweep::after_mark(pending);
                Some(pending)
            }
            Sweep::Idle | Sweep::Left => None,
        }
    }
}

/// Emoji and text glyph counts of one moment.
#[derive(Clone, Copy, Default)]
struct GlyphCounts {
    emoji: usize,
    text: usize,
}

#[derive(Default)]
struct WindowSweep {
    sweep: Sweep,
    /// What the last sweep kept (what was on screen then).
    kept: GlyphCounts,
    /// What the atlas held at the start of the last frame.
    seen: GlyphCounts,
}

thread_local! {
    static WINDOWS: RefCell<HashMap<WindowId, WindowSweep>> = RefCell::default();
}

/// Runs `action` on the window's sweep; `None` if the map is already in use
/// (nothing here re-enters it, but a panic would take the UI down).
fn with_sweep<R>(id: WindowId, action: impl FnOnce(&mut WindowSweep) -> R) -> Option<R> {
    WINDOWS.with(|windows| {
        let mut windows = windows.try_borrow_mut().ok()?;
        Some(action(windows.entry(id).or_default()))
    })
}

/// Sweep when the atlas holds more emoji than a screen's worth and twice
/// what the last sweep kept, so a screen full of emoji is not redrawn
/// after every scroll; or when the window went to the background.
fn worth_a_sweep(count: usize, kept: usize, left: bool) -> bool {
    count > KEEP.max(kept * 2) || left && count > 0
}

fn text_worth_a_sweep(count: usize, kept: usize) -> bool {
    count > KEEP_TEXT.max(kept * 2)
}

pub(super) fn window_activation(id: WindowId, active: bool) {
    if !active {
        with_sweep(id, |sweep| sweep.sweep.leave_foreground());
        super::image_budget::note_activity();
    }
}

pub(super) fn begin_for(open: &[AnyWindowHandle], cx: &mut App) {
    forget_closed_windows(open);
    for handle in open {
        let _ = handle.update(cx, |_, window, _| begin(window));
    }
}

fn forget_closed_windows(open: &[AnyWindowHandle]) {
    WINDOWS.with(|windows| {
        if let Ok(mut windows) = windows.try_borrow_mut() {
            windows.retain(|id, _| open.iter().any(|handle| handle.window_id() == *id));
        }
    });
}

fn begin(window: &mut Window) {
    let id = window.window_handle().window_id();
    let count = window.emoji_glyph_count();
    let text_count = window.text_glyph_count();
    let (emoji, text) = with_sweep(id, |sweep| {
        let left = match sweep.sweep {
            Sweep::Marked(_) => {
                sweep.sweep.wait_for_frame();
                return (false, false);
            }
            Sweep::Left => true,
            Sweep::Idle => false,
        };
        (
            worth_a_sweep(count, sweep.kept.emoji, left),
            text_worth_a_sweep(text_count, sweep.kept.text),
        )
    })
    .unwrap_or((false, false));
    if emoji || text {
        let mark = window.begin_emoji_glyph_sweep();
        with_sweep(id, |sweep| {
            sweep.sweep = Sweep::Marked(PendingSweep {
                mark,
                text,
                waited: 0,
                left: false,
            });
        });
    } else {
        // Nothing worth sweeping: the leaving-foreground mark is spent.
        with_sweep(id, |sweep| {
            if matches!(sweep.sweep, Sweep::Left) {
                sweep.sweep = Sweep::Idle;
            }
        });
    }
}

pub(super) fn start_frame(window: &mut Window, cx: &mut App) {
    finish_pending_sweep(window, cx);
    note_new_glyphs(window);
}

fn finish_pending_sweep(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let marked = with_sweep(handle.window_id(), |sweep| sweep.sweep.take_mark()).flatten();
    if let Some(pending) = marked {
        // Deferred work runs once this frame is drawn.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| sweep(window, pending));
        });
    }
}

fn should_note_glyph_activity(counts: GlyphCounts, seen: GlyphCounts, kept_text: usize) -> bool {
    counts.emoji > seen.emoji || (counts.text > seen.text && counts.text > KEEP_TEXT.max(kept_text))
}

fn note_new_glyphs(window: &mut Window) {
    let id = window.window_handle().window_id();
    let counts = GlyphCounts {
        emoji: window.emoji_glyph_count(),
        text: window.text_glyph_count(),
    };
    let (seen, kept_text) = with_sweep(id, |sweep| {
        (mem::replace(&mut sweep.seen, counts), sweep.kept.text)
    })
    .unwrap_or_default();
    if should_note_glyph_activity(counts, seen, kept_text) {
        super::image_budget::note_activity();
    }
}

fn sweep(window: &mut Window, pending: PendingSweep) {
    let gone = window.sweep_emoji_glyphs(pending.mark);
    let kept = window.emoji_glyph_count();
    let text_gone = pending.text.then(|| window.sweep_text_glyphs(pending.mark));
    let text_kept = window.text_glyph_count();
    with_sweep(window.window_handle().window_id(), |sweep| {
        sweep.kept.emoji = kept;
        sweep.seen = GlyphCounts {
            emoji: kept,
            text: text_kept,
        };
        if text_gone.is_some() {
            sweep.kept.text = text_kept;
        }
    });
    if super::frame_clock::trace_ticks() {
        eprintln!("glyph sweep: {gone} emoji dropped, {kept} kept; {text_gone:?} text dropped");
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "glyph_sweep_tests.rs"]
mod window_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{
        AtlasKey, DevicePixels, FontId, GlyphId, HeadlessAtlas, PlatformAtlas, RenderGlyphParams,
        size,
    };
    use std::borrow::Cow;

    fn glyph(id: u32, is_emoji: bool) -> AtlasKey {
        AtlasKey::Glyph(RenderGlyphParams {
            font_id: FontId(0),
            glyph_id: GlyphId(id),
            font_size: gpui_kit::px(32.),
            subpixel_variant: Default::default(),
            scale_factor: 2.,
            is_emoji,
            subpixel_rendering: false,
            dilation: 0,
        })
    }

    /// Ask for a glyph the way a paint does; whether it was rasterized
    /// (it was not in the atlas).
    fn ask(atlas: &HeadlessAtlas, key: AtlasKey) -> bool {
        let pixels = [0u8; 4];
        let mut built = false;
        let mut build = || {
            built = true;
            Ok(Some((
                size(DevicePixels(1), DevicePixels(1)),
                Cow::Borrowed(pixels.as_slice()),
            )))
        };
        atlas
            .get_or_insert_with(key, &mut build)
            .expect("headless atlas");
        built
    }

    fn marked() -> Sweep {
        Sweep::Marked(PendingSweep {
            mark: 1,
            text: false,
            waited: 0,
            left: false,
        })
    }

    /// The window is marked, then goes to the background before another
    /// frame starts: the mark is given up after its trims, and the leaving
    /// is still there for the next trim to sweep by.
    #[test]
    fn leaving_the_foreground_outlives_a_mark_that_is_given_up() {
        let mut sweep = marked();
        sweep.leave_foreground();
        for _ in 0..=MARK_PATIENCE {
            assert!(matches!(sweep, Sweep::Marked(_)));
            sweep.wait_for_frame();
        }
        assert!(matches!(sweep, Sweep::Left));
    }

    /// The same when the mark's frame does come: its sweep runs, and the
    /// next trim still knows the window left.
    #[test]
    fn leaving_the_foreground_outlives_a_mark_whose_frame_came() {
        let mut sweep = marked();
        sweep.leave_foreground();
        assert!(sweep.take_mark().is_some());
        assert!(matches!(sweep, Sweep::Left));
        assert!(sweep.take_mark().is_none());
        // Without a leaving, the mark ends idle.
        let mut sweep = marked();
        assert!(sweep.take_mark().is_some());
        assert!(matches!(sweep, Sweep::Idle));
    }

    #[test]
    fn a_sweep_drops_only_the_emoji_nothing_drew_since_it_began() {
        let atlas = HeadlessAtlas::default();
        for id in 0..4 {
            ask(&atlas, glyph(id, true));
        }
        ask(&atlas, glyph(10, false));
        assert_eq!(atlas.emoji_glyph_count(), 4);

        // The redraw after `begin` asks for what is on screen: emoji 1, a
        // new emoji 5, and a text glyph.
        let mark = atlas.next_use_mark();
        assert!(!ask(&atlas, glyph(1, true)));
        assert!(ask(&atlas, glyph(5, true)));
        assert!(!ask(&atlas, glyph(10, false)));

        assert_eq!(atlas.remove_emoji_glyphs_unused_since(mark), 3);
        assert_eq!(atlas.emoji_glyph_count(), 2);
        // What was on screen is still there; a swept emoji is drawn anew.
        assert!(!ask(&atlas, glyph(1, true)));
        assert!(!ask(&atlas, glyph(5, true)));
        assert!(ask(&atlas, glyph(0, true)));
    }

    #[test]
    fn a_text_sweep_drops_only_the_text_nothing_drew_since_it_began() {
        let atlas = HeadlessAtlas::default();
        ask(&atlas, glyph(1, true));
        for id in 10..14 {
            ask(&atlas, glyph(id, false));
        }
        assert_eq!(atlas.text_glyph_count(), 4);

        let mark = atlas.next_use_mark();
        assert!(!ask(&atlas, glyph(11, false)));

        assert_eq!(atlas.remove_text_glyphs_unused_since(mark), 3);
        assert_eq!(atlas.text_glyph_count(), 1);
        assert_eq!(atlas.emoji_glyph_count(), 1, "emoji have their own sweep");
        assert!(!ask(&atlas, glyph(11, false)));
        assert!(ask(&atlas, glyph(10, false)));
    }

    #[test]
    fn text_is_swept_only_past_the_limit_and_when_it_doubled() {
        assert!(!text_worth_a_sweep(KEEP_TEXT, 0));
        assert!(text_worth_a_sweep(KEEP_TEXT + 1, 0));
        assert!(!text_worth_a_sweep(KEEP_TEXT * 2, KEEP_TEXT));
        assert!(text_worth_a_sweep(KEEP_TEXT * 2 + 1, KEEP_TEXT));
    }

    #[test]
    fn keep_text_matches_platform_glyph_format_budget() {
        #[cfg(target_os = "windows")]
        assert_eq!(KEEP_TEXT, 2048);
        #[cfg(not(target_os = "windows"))]
        assert_eq!(KEEP_TEXT, 8192);
    }

    #[test]
    fn note_glyph_activity_respects_last_kept_text_floor() {
        let kept_dense = KEEP_TEXT + 500;
        // Below or equal to KEEP_TEXT does not trigger text activity.
        assert!(!should_note_glyph_activity(
            GlyphCounts {
                emoji: 0,
                text: KEEP_TEXT,
            },
            GlyphCounts {
                emoji: 0,
                text: KEEP_TEXT - 1,
            },
            0,
        ));
        // Growing past KEEP_TEXT with zero kept triggers activity.
        assert!(should_note_glyph_activity(
            GlyphCounts {
                emoji: 0,
                text: KEEP_TEXT + 1,
            },
            GlyphCounts {
                emoji: 0,
                text: KEEP_TEXT,
            },
            0,
        ));
        // Dense chat above KEEP_TEXT does not churn while at or below kept_text.
        assert!(!should_note_glyph_activity(
            GlyphCounts {
                emoji: 0,
                text: kept_dense,
            },
            GlyphCounts {
                emoji: 0,
                text: kept_dense - 10,
            },
            kept_dense,
        ));
        // Growing past kept_text triggers activity again.
        assert!(should_note_glyph_activity(
            GlyphCounts {
                emoji: 0,
                text: kept_dense + 1,
            },
            GlyphCounts {
                emoji: 0,
                text: kept_dense,
            },
            kept_dense,
        ));
        // Emoji growth still triggers regardless of text floor.
        assert!(should_note_glyph_activity(
            GlyphCounts {
                emoji: 1,
                text: kept_dense,
            },
            GlyphCounts {
                emoji: 0,
                text: kept_dense,
            },
            kept_dense,
        ));
    }

    #[test]
    fn a_screen_of_emoji_is_not_swept_again_until_it_doubles() {
        assert!(!worth_a_sweep(KEEP, 0, false));
        assert!(worth_a_sweep(KEEP + 1, 0, false));
        assert!(!worth_a_sweep(300, 200, false));
        assert!(worth_a_sweep(401, 200, false));
    }

    #[test]
    fn a_mark_whose_frame_never_starts_is_given_up() {
        let mut sweep = marked();
        for _ in 0..MARK_PATIENCE {
            sweep.wait_for_frame();
            assert!(matches!(sweep, Sweep::Marked(_)), "still waiting");
        }
        sweep.wait_for_frame();
        assert!(matches!(sweep, Sweep::Idle), "a hidden window frees it");
    }

    #[test]
    fn going_to_the_background_sweeps_any_emoji() {
        // The emoji panel closed after a sweep kept what it showed.
        assert!(worth_a_sweep(100, 100, true));
        assert!(!worth_a_sweep(0, 0, true));
    }
}
