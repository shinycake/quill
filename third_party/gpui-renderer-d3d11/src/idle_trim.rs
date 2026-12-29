// Added by the Quill project (2026) to gpui_renderer_d3d11 0.3.0 (Apache-2.0).
// See third_party/gpui-renderer-d3d11/QUILL-CHANGES.md.
//! Pure-Rust policies and thresholds for trimming transient D3D11 VRAM on idle
//! and during active rendering.
//!
//! Kept free of Win32/D3D11 types so every threshold and state transition can
//! be unit-tested deterministically without a GPU.

/// Allocated byte size above which a grown dynamic `StructuredBuffer` is always
/// dropped on idle (e.g. a 7,000-quad vanish effect burst).
pub(crate) const BUFFER_SHRINK_MIN_BYTES: usize = 256 * 1024;

/// Minimum allocated byte size before the baseline-multiplier rule applies, so
/// tiny buffers (a few KiB) are not churned on every idle pause.
pub(crate) const BUFFER_SHRINK_FLOOR_BYTES: usize = 64 * 1024;

/// Capacity multiplier over a buffer's initial baseline that triggers idle
/// release once the buffer is at least [`BUFFER_SHRINK_FLOOR_BYTES`].
pub(crate) const BUFFER_SHRINK_BASELINE_FACTOR: usize = 4;

/// Consecutive active depth-free frames (e.g. after switching into Floating
/// mode with backdrop glass lenses) before a previously allocated `D32_FLOAT`
/// depth buffer is released without waiting for idle.
pub(crate) const DEPTH_UNUSED_RELEASE_FRAMES: u32 = 60;

/// Area ratio (`allocated / target`) at or above which an active `LensAtlas`
/// counts as oversized and becomes eligible to shrink.
pub(crate) const LENS_ATLAS_SHRINK_AREA_RATIO: u64 = 4;

/// Consecutive active frames an oversized `LensAtlas` must stay ≥ 4× larger
/// than needed before shrinking, avoiding thrash during transient animations.
pub(crate) const LENS_ATLAS_SHRINK_FRAMES: u32 = 30;

/// Whether a dynamic structured buffer of `capacity` elements (each
/// `element_size` bytes, initialized with `baseline_capacity`) should be
/// released on idle so burst spikes do not permanently pin VRAM.
pub(crate) fn should_shrink_buffer(
    capacity: usize,
    baseline_capacity: usize,
    element_size: usize,
) -> bool {
    if capacity <= baseline_capacity || element_size == 0 {
        return false;
    }
    let bytes = capacity.saturating_mul(element_size);
    bytes > BUFFER_SHRINK_MIN_BYTES
        || (bytes >= BUFFER_SHRINK_FLOOR_BYTES
            && capacity > baseline_capacity.saturating_mul(BUFFER_SHRINK_BASELINE_FACTOR))
}

/// Rounds a requested lens atlas dimension up to a multiple of `step`,
/// clamped to `[step.min(max_side), max_side]`.
pub(crate) fn rounded_atlas_side(value: u32, step: u32, max_side: u32) -> u32 {
    if step == 0 {
        return value.min(max_side);
    }
    value
        .min(max_side)
        .next_multiple_of(step)
        .max(step)
        .min(max_side)
}

/// Tracks consecutive frames rendered without a depth attachment (`depth_scale == 0.0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DepthUnusedTracker {
    unused_frames: u32,
}

impl DepthUnusedTracker {
    /// Resets the streak because this frame used depth testing.
    pub(crate) fn note_used(&mut self) {
        self.unused_frames = 0;
    }

    /// Records one depth-free frame while a depth texture is currently allocated.
    /// Returns `true` once [`DEPTH_UNUSED_RELEASE_FRAMES`] consecutive frames
    /// have skipped depth, resetting the counter.
    pub(crate) fn note_unused(&mut self) -> bool {
        self.unused_frames = self.unused_frames.saturating_add(1);
        if self.unused_frames >= DEPTH_UNUSED_RELEASE_FRAMES {
            self.unused_frames = 0;
            true
        } else {
            false
        }
    }

    pub(crate) fn reset(&mut self) {
        self.unused_frames = 0;
    }
}

/// Tracks consecutive active glass frames where the pooled `LensAtlas` is at
/// least [`LENS_ATLAS_SHRINK_AREA_RATIO`]× larger in area than needed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LensAtlasShrinkTracker {
    oversized_frames: u32,
}

impl LensAtlasShrinkTracker {
    /// Observes an active frame where `allocated` already fits `needed`.
    /// Returns `true` when the atlas should be reallocated down to the rounded
    /// size for `needed`, resetting the streak.
    pub(crate) fn observe(
        &mut self,
        allocated: (u32, u32),
        needed: (u32, u32),
        step: u32,
        max_side: u32,
    ) -> bool {
        let target_w = rounded_atlas_side(needed.0, step, max_side);
        let target_h = rounded_atlas_side(needed.1, step, max_side);
        let allocated_area = u64::from(allocated.0).saturating_mul(u64::from(allocated.1));
        let target_area = u64::from(target_w).saturating_mul(u64::from(target_h));
        let oversized = target_area > 0
            && allocated_area >= target_area.saturating_mul(LENS_ATLAS_SHRINK_AREA_RATIO);
        if oversized {
            self.oversized_frames = self.oversized_frames.saturating_add(1);
            if self.oversized_frames >= LENS_ATLAS_SHRINK_FRAMES {
                self.oversized_frames = 0;
                return true;
            }
        } else {
            self.oversized_frames = 0;
        }
        false
    }

    pub(crate) fn reset(&mut self) {
        self.oversized_frames = 0;
    }
}

/// Chooses the pixel dimensions of a new D3D11 sprite atlas slab:
/// - Dedicated tiles (`> 512 px` on either side) get exact `min_size` clamped to `max_size`.
/// - Small images (`<= 128 px`) and non-image `Polychrome` (color emoji) slabs use `512×512`
///   (1 MiB) instead of `1024×1024` (4 MiB), matching macOS `4978409a6`.
/// - All other packed slabs use `default_size` (`1024×1024`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn atlas_slab_dimensions(
    min_size: (i32, i32),
    default_size: (i32, i32),
    small_size: (i32, i32),
    max_size: (i32, i32),
    dedicated: bool,
    is_image: bool,
    small_image: bool,
    is_polychrome: bool,
) -> (i32, i32) {
    let small_slab = small_image || (!is_image && is_polychrome);
    if dedicated {
        (min_size.0.min(max_size.0), min_size.1.min(max_size.1))
    } else if small_slab {
        (min_size.0.max(small_size.0), min_size.1.max(small_size.1))
    } else {
        default_size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_shrink_ignores_baseline_empty_and_tiny_buffers() {
        assert!(!should_shrink_buffer(0, 64, 224));
        assert!(!should_shrink_buffer(64, 64, 224));
        assert!(!should_shrink_buffer(256, 64, 224)); // 4x baseline, 56 KiB
        assert!(!should_shrink_buffer(64, 4, 96)); // 16x baseline, but only 6 KiB
        assert!(!should_shrink_buffer(2048, 512, 128)); // exactly 4x and 256 KiB
        assert!(!should_shrink_buffer(8192, 64, 0));
    }

    #[test]
    fn buffer_shrink_triggers_on_burst_bytes_or_over_4x_above_floor() {
        // 7,000-quad vanish effect -> capacity 8192 * 224 B (~1.8 MiB).
        assert!(should_shrink_buffer(8192, 64, 224));
        // > 4x baseline and >= 64 KiB (512 quads * 224 B = 112 KiB).
        assert!(should_shrink_buffer(512, 64, 224));
        // > 256 KiB even if only 2x baseline (e.g. 1024 * 336 B = 336 KiB).
        assert!(should_shrink_buffer(1024, 512, 336));
        // 4096 sprites * 128 B = 512 KiB (> 256 KiB).
        assert!(should_shrink_buffer(4096, 512, 128));
    }

    #[test]
    fn depth_unused_tracker_releases_only_after_consecutive_streak() {
        let mut tracker = DepthUnusedTracker::default();
        for _ in 0..(DEPTH_UNUSED_RELEASE_FRAMES - 1) {
            assert!(!tracker.note_unused());
        }
        // Using depth resets the streak.
        tracker.note_used();
        for _ in 0..(DEPTH_UNUSED_RELEASE_FRAMES - 1) {
            assert!(!tracker.note_unused());
        }
        assert!(tracker.note_unused());
        // Counter resets after firing.
        assert!(!tracker.note_unused());
    }

    #[test]
    fn lens_atlas_shrink_triggers_after_sustained_4x_oversize() {
        let mut tracker = LensAtlasShrinkTracker::default();
        // Allocated 2048x1024; needed 400x200 -> rounded target 512x256 (16x area ratio).
        for _ in 0..(LENS_ATLAS_SHRINK_FRAMES - 1) {
            assert!(!tracker.observe((2048, 1024), (400, 200), 256, 16384));
        }
        assert!(tracker.observe((2048, 1024), (400, 200), 256, 16384));
        // Streak resets after triggering.
        assert!(!tracker.observe((2048, 1024), (400, 200), 256, 16384));
    }

    #[test]
    fn lens_atlas_shrink_resets_when_usage_grows_back_or_below_4x() {
        let mut tracker = LensAtlasShrinkTracker::default();
        for _ in 0..(LENS_ATLAS_SHRINK_FRAMES - 2) {
            assert!(!tracker.observe((1024, 1024), (256, 256), 256, 16384));
        }
        // Ratio is 2x (1024x1024 vs 1024x512): not oversized, resets streak.
        assert!(!tracker.observe((1024, 1024), (900, 400), 256, 16384));
        // Needs the full window again to shrink.
        for _ in 0..(LENS_ATLAS_SHRINK_FRAMES - 1) {
            assert!(!tracker.observe((1024, 1024), (256, 256), 256, 16384));
        }
        assert!(tracker.observe((1024, 1024), (256, 256), 256, 16384));
    }

    #[test]
    fn lens_atlas_at_minimum_size_never_shrinks() {
        let mut tracker = LensAtlasShrinkTracker::default();
        for _ in 0..(LENS_ATLAS_SHRINK_FRAMES * 2) {
            assert!(!tracker.observe((256, 256), (32, 32), 256, 16384));
        }
    }

    #[test]
    fn rounded_atlas_side_handles_zero_and_upper_bound() {
        assert_eq!(rounded_atlas_side(0, 256, 16384), 256);
        assert_eq!(rounded_atlas_side(1, 256, 16384), 256);
        assert_eq!(rounded_atlas_side(256, 256, 16384), 256);
        assert_eq!(rounded_atlas_side(257, 256, 16384), 512);
        assert_eq!(rounded_atlas_side(u32::MAX, 256, 8192), 8192);
    }

    #[test]
    fn atlas_slab_dimensions_uses_512_for_polychrome_emoji_and_dedicated_above_512() {
        let default = (1024, 1024);
        let small = (512, 512);
        let max = (16384, 16384);

        // Color emoji glyph (<= 512 px): 512x512 slab (1 MiB instead of 4 MiB).
        assert_eq!(
            atlas_slab_dimensions((64, 64), default, small, max, false, false, false, true),
            (512, 512)
        );
        // Oversized color emoji (> 512 px): dedicated exact-size texture.
        assert_eq!(
            atlas_slab_dimensions((640, 640), default, small, max, true, false, false, true),
            (640, 640)
        );
        // Small image (<= 128 px): 512x512 slab.
        assert_eq!(
            atlas_slab_dimensions((96, 96), default, small, max, false, true, true, true),
            (512, 512)
        );
        // Medium image (129..=512 px): 1024x1024 slab.
        assert_eq!(
            atlas_slab_dimensions((300, 300), default, small, max, false, true, false, true),
            (1024, 1024)
        );
        // Monochrome / subpixel text glyph: 1024x1024 slab.
        assert_eq!(
            atlas_slab_dimensions((32, 32), default, small, max, false, false, false, false),
            (1024, 1024)
        );
    }
}
