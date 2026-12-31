//! Quill-made images waiting to leave the atlas ([`retire_all`]), and the
//! sweep that drops each one once no window can show it.
//!
//! Any window may have painted a retired image, and a window that stops
//! drawing (minimized, covered, hidden) keeps its last frame, which the
//! system may show again at any time. So a sweep asks every open window
//! what its latest frame can show:
//!
//! - the main window and each chat window: what its own view drew in its
//!   latest whole frame and what the slices that frame replayed last
//!   rendered, as of that frame however long ago it was drawn, plus what
//!   its animation layers drew last (they count as slices);
//! - every window but the main one (chat windows, Picture-in-Picture,
//!   calls): its latest frame, by GPUI's count of the frames it began.
//!
//! A frame only shows images made before it was done (image ids only
//! grow), so the frames a chat window retires go after its next frame,
//! whether the main window draws or not.
//!
//! Sweeps run between frames: as the main window starts a frame, and in a
//! task woken by a retirement, a chat window's frame or a window closing
//! ([`start_sweeper`]), so retired images also go with no window drawing,
//! or none open.

use super::OsWindow;
use super::{SLICES, WHOLE, WindowDraw, frame, next_image_id, whole_of};
use futures_channel::oneshot;
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use std::thread::LocalKey;

/// Run `f` on a thread-local cell, or not at all when something already
/// holds it (a re-entrant call): a borrow here never panics.
fn with_cell<T, R>(cell: &'static LocalKey<RefCell<T>>, f: impl FnOnce(&mut T) -> R) -> Option<R> {
    cell.with(|cell| cell.try_borrow_mut().ok().map(|mut guard| f(&mut guard)))
}

thread_local! {
    /// Images waiting to leave the atlas, by image id.
    static RETIRED: RefCell<HashMap<usize, Retired>> = RefCell::new(HashMap::new());
    /// Sweeps so far.
    static SWEEPS: Cell<u64> = const { Cell::new(0) };
    /// Each other open window's latest frame, as the sweeps saw it.
    static SEEN: RefCell<HashMap<WindowId, Seen>> = RefCell::new(HashMap::new());
    /// The main window (`QuillApp`'s), once it drew.
    static MAIN: Cell<Option<WindowId>> = const { Cell::new(None) };
    /// The latest frame of any window once done, and the bound on the ids
    /// of the images it painted.
    static FRAME_DONE: Cell<Option<(u64, usize)>> = const { Cell::new(None) };
    /// Wakes the sweeper task.
    static WAKE: RefCell<Option<oneshot::Sender<()>>> = const { RefCell::new(None) };
    /// The one wake still to come for a sweep that found a window mid-draw
    /// (`retry_later`); it ends when it fires.
    static RETRY: RefCell<Option<Task<()>>> = const { RefCell::new(None) };
}

struct Retired {
    image: Arc<RenderImage>,
    /// The frame and the sweep count when it was (last) retired.
    frame: u64,
    sweep: u64,
}

/// A window's latest frame, as the sweeps saw it.
#[derive(Clone, Copy)]
struct Seen {
    /// GPUI's count of the frames the window began.
    frame: u64,
    /// The first sweep that saw it: a frame first seen two sweeps after a
    /// retirement began after it.
    sweep: u64,
    /// Every image the frame painted has an id below this.
    images_below: usize,
}

impl Seen {
    /// Whether the frame may show image `id`, retired after sweep `retired`.
    fn may_show(self, id: usize, retired: u64) -> bool {
        self.sweep <= retired + 1 && id < self.images_below
    }
}

/// What the latest frames of the main window and the chat windows show.
struct LatestFrames {
    /// Each window's latest whole frame, and the bound on the ids of the
    /// images it painted.
    whole: Vec<(u64, usize)>,
    /// Each slice those frames replayed: the frame of the slice's last
    /// render, and the bound on what that render painted.
    slices: Vec<(u64, usize)>,
}

impl LatestFrames {
    /// Between frames: every window's latest frame is done. `main` says
    /// whether the main window is open. `None` when the frame books are
    /// busy: no sweep then, nothing is dropped on a guess.
    fn now(main: bool) -> Option<Self> {
        close_frame()?;
        let counts = |window: &OsWindow| main || !window.is_main();
        let whole = WHOLE.with(|whole| {
            let whole = whole.try_borrow().ok()?;
            Some(
                whole
                    .iter()
                    .filter(|(window, _)| counts(window))
                    .map(|(_, whole)| (whole.latest, whole.images_below))
                    .collect(),
            )
        })?;
        let slices = SLICES.with(|slices| {
            let slices = slices.try_borrow().ok()?;
            let mut latest = Vec::new();
            for s in slices.values().filter(|s| counts(&s.window)) {
                if whole_of(s.window).is_some_and(|whole| s.shown >= whole.latest) {
                    latest.push((s.rendered, s.images_below.unwrap_or(usize::MAX)));
                }
            }
            Some(latest)
        })?;
        Some(Self { whole, slices })
    }

    /// Whether one may show image `id`, retired in frame `retired`: a
    /// window's view drew it if it was retired no earlier than that
    /// window's frame and already existed then; a replayed slice, if it
    /// was retired no earlier than the slice's last render and existed by
    /// its end.
    fn may_show(&self, id: usize, retired: u64) -> bool {
        self.whole
            .iter()
            .chain(&self.slices)
            .any(|&(frame, below)| retired >= frame && id < below)
    }
}

/// The latest frame of any window is done: bound the ids of the images it
/// (and each slice that rendered in it) painted, once. Call between frames
/// or as the next frame starts, in any window. Returns the bound, or
/// `None` when the frame books are busy (the frame stays open, the next
/// call tries again).
pub(super) fn close_frame() -> Option<usize> {
    let frame = frame();
    if let Some((done, below)) = FRAME_DONE.get()
        && done == frame
    {
        return Some(below);
    }
    let below = next_image_id();
    WHOLE.with(|whole| {
        let mut whole = whole.try_borrow_mut().ok()?;
        for whole in whole.values_mut() {
            if whole.latest == frame {
                whole.images_below = below;
            }
        }
        Some(())
    })?;
    SLICES.with(|slices| {
        let mut slices = slices.try_borrow_mut().ok()?;
        for slice in slices.values_mut() {
            if slice.rendered == frame && slice.images_below.is_none() {
                slice.images_below = Some(below);
            }
        }
        Some(())
    })?;
    FRAME_DONE.set(Some((frame, below)));
    Some(below)
}

/// Hand images Quill made (and painted) to the atlas sweeper once their
/// cache lets go of them: each is dropped from the atlas when no window
/// can show it and nothing else holds it. Retiring an image again only
/// moves its stamps: two entries would each hold it, and it would never
/// leave.
pub(in crate::ui) fn retire_all(images: impl IntoIterator<Item = Arc<RenderImage>>) {
    let (frame, sweep) = (frame(), SWEEPS.get());
    let entries: Vec<_> = images
        .into_iter()
        .map(|image| {
            (
                image.id.0,
                Retired {
                    image,
                    frame,
                    sweep,
                },
            )
        })
        .collect();
    let any = !entries.is_empty();
    // Replaced entries are dropped here, outside the cell.
    let replaced = with_cell(&RETIRED, |retired| {
        entries
            .into_iter()
            .filter_map(|(id, entry)| retired.insert(id, entry))
            .collect::<Vec<_>>()
    });
    drop(replaced);
    // The sticker player hands over an empty list for every frame it
    // fetches: no sweep for those.
    if any {
        wake();
    }
}

/// Something may have become sweepable: wake the sweeper task, if any
/// image waits.
pub(super) fn wake() {
    if with_cell(&RETIRED, |retired| retired.is_empty()).unwrap_or(true) {
        return;
    }
    if let Some(wake) = with_cell(&WAKE, Option::take).flatten() {
        let _ = wake.send(());
    }
}

/// The main window starts a frame: its last frame is done, so sweep first
/// (dropping from `window`'s atlas too), then count the new frame.
pub(in crate::ui) fn begin_main_frame(window: &mut Window, draw: WindowDraw, cx: &mut App) -> u64 {
    MAIN.set(Some(window.window_handle().window_id()));
    sweep(Some(window), cx);
    match draw {
        WindowDraw::Whole => super::begin_frame(),
        WindowDraw::Patch => super::begin_patch_frame(),
    }
}

/// Marks an app whose sweeper runs; holds its watch on windows closing and
/// the sweeper task itself, so both end with the app.
struct Sweeper {
    _closed: Subscription,
    _task: Task<()>,
}

impl Global for Sweeper {}

/// Start sweeping between frames, once per app (`QuillApp::new_with_demo`):
/// after a retirement, a chat window's frame or a window closing. Before,
/// only the main window swept, at its own frames: while it did not draw
/// (minimized, covered, closed) a chat window playing stickers grew by
/// 25 MB a second, and with no window open what was retired stayed.
pub(in crate::ui) fn start_sweeper(cx: &mut App) {
    if cx.has_global::<Sweeper>() {
        return;
    }
    // Window ids from an earlier app on this thread (tests) mean nothing.
    MAIN.set(None);
    with_cell(&SEEN, HashMap::clear);
    let closed = cx.on_window_closed(|_, _| wake());
    // Armed now, not when the task first runs: a wake before then counts.
    let mut woken = arm();
    let task = cx.spawn(async move |cx| {
        while woken.await.is_ok() {
            cx.update(|cx| sweep(None, cx));
            woken = arm();
        }
    });
    cx.set_global(Sweeper {
        _closed: closed,
        _task: task,
    });
}

/// How long a sweep that met a window mid-draw waits before trying again.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_millis(100);

/// Wake the sweeper once more shortly, unless that is already planned.
fn retry_later(cx: &mut App) {
    if with_cell(&RETRY, |retry| retry.is_some()).unwrap_or(true) {
        return;
    }
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(RETRY_AFTER).await;
        drop(with_cell(&RETRY, Option::take));
        wake();
    });
    with_cell(&RETRY, |retry| *retry = Some(task));
}

/// A fresh wake for the sweeper task. A wake while it sweeps is not
/// needed: that sweep comes after it.
fn arm() -> oneshot::Receiver<()> {
    let (wake, woken) = oneshot::channel();
    with_cell(&WAKE, |slot| *slot = Some(wake));
    woken
}

/// Drop the retired images no window can show any more from every
/// window's atlas. Call between frames: with no window drawing, or as the
/// main window (`current`) starts a frame.
fn sweep(current: Option<&mut Window>, cx: &mut App) {
    let main = MAIN.get();
    let mut main_open = false;
    let mut windows = Vec::new();
    for handle in cx.windows() {
        let id = handle.window_id();
        if Some(id) == main {
            main_open = true;
            continue;
        }
        // A window being drawn: not between frames, no sweep. Nothing else
        // may draw to wake it again, so it is tried again shortly.
        let Ok(frame) = handle.update(cx, |_, window, _| window.frame_number()) else {
            retry_later(cx);
            return;
        };
        windows.push((id, frame));
    }
    drop_images_off_ui_thread(take_unshowable(main_open, &windows), current, cx);
}

pub(in crate::ui) fn drop_images_off_ui_thread(
    images: Vec<Arc<RenderImage>>,
    mut current: Option<&mut Window>,
    cx: &mut App,
) {
    if images.is_empty() {
        return;
    }
    for image in &images {
        cx.drop_image(image.clone(), current.as_deref_mut());
    }
    cx.background_spawn(async move { drop(images) }).detach();
}

/// The retired images no window can show any more and nothing else holds,
/// between frames: `main` says whether the main window is open, `windows`
/// lists every other open window and the frames it began.
pub(in crate::ui) fn take_unshowable(
    main: bool,
    windows: &[(WindowId, u64)],
) -> Vec<Arc<RenderImage>> {
    let sweep = SWEEPS.get() + 1;
    SWEEPS.set(sweep);
    let Some(seen) = see(windows, sweep) else {
        return Vec::new();
    };
    let Some(latest) = LatestFrames::now(main) else {
        return Vec::new();
    };
    with_cell(&RETIRED, |retired| {
        let mut gone = Vec::new();
        retired.retain(|&id, entry| {
            // Still held elsewhere (a cache that took it back, the chat
            // list's animation layer): it may be painted again.
            if Arc::strong_count(&entry.image) > 1
                || latest.may_show(id, entry.frame)
                || seen.iter().any(|window| window.may_show(id, entry.sweep))
            {
                return true;
            }
            gone.push(entry.image.clone());
            false
        });
        gone
    })
    .unwrap_or_default()
}

/// Note each window's latest frame at sweep `sweep`, and forget the
/// windows that closed. `None` when the books are busy.
fn see(windows: &[(WindowId, u64)], sweep: u64) -> Option<Vec<Seen>> {
    with_cell(&SEEN, |seen| {
        seen.retain(|id, _| windows.iter().any(|(open, _)| open == id));
        windows
            .iter()
            .map(|&(id, frame)| {
                // Seen first now: done by now, so it painted nothing newer.
                let first = || Seen {
                    frame,
                    sweep,
                    images_below: next_image_id(),
                };
                let entry = seen.entry(id).or_insert_with(first);
                if entry.frame != frame {
                    *entry = first();
                }
                *entry
            })
            .collect()
    })
}

#[cfg(test)]
#[path = "retired_tests.rs"]
mod tests;
