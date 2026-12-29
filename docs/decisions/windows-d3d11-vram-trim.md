# Windows D3D11 VRAM trimming and ClearType glyph budget

## Context

On macOS, Quill's vendored Metal backend releases transient GPU allocations when a
window hides, occludes, or stays idle for 3 seconds (`MetalRenderer::release_idle_drawables`
and commit `4978409a6`), and packs color emoji into 512² (1 MiB) slabs instead of
1024² (4 MiB) slabs. On Windows (`gpui_renderer_d3d11` + `gpui_platform_windows`),
five persistent VRAM leaks remained:

1. **Eager full-window `DXGI_FORMAT_D32_FLOAT` depth buffer (8–17 MiB/window):**
   `DirectXResources::new` and `recreate_resources` always allocated a window-sized
   depth texture and `pre_draw` always cleared it, even when `depth_scale == 0.0`
   (Floating mode with backdrop glass lenses, where the opaque pre-pass is skipped
   and `OMSetRenderTargets` binds `None` for the DSV), and it was never released on
   idle or minimize.
2. **High-water-mark dynamic `StructuredBuffer`s and `LensAtlas`:**
   The 9 pipeline `StructuredBuffer`s grew monotonically on bursts (for example,
   7,000-quad vanish effects growing `quad_pipeline` to ~1.8 MiB) and never shrank.
   `LensAtlas` (5-level mip chain, up to 11–22 MiB in SDR/scRGB) was only freed on a
   frame with zero lenses, staying at peak size indefinitely during active Floating
   mode and across idle/minimize periods.
3. **No `IDXGIDevice3::Trim()` call:**
   DXGI never received a residency-trim hint when windows parked, hid, or minimized.
4. **4 MiB color emoji slabs (`DirectXAtlas`):**
   Unlike macOS (`4978409a6`), Windows still placed non-image `Polychrome` emoji
   glyphs in 1024×1024 (4 MiB) slabs rather than 512×512 (1 MiB).
5. **4× larger text glyph budget on ClearType (`src/ui/glyph_sweep.rs`):**
   Windows ClearType subpixel glyphs occupy 4 B/px (`R8G8B8A8_UNORM`) instead of
   1 B/px (`R8_UNORM`) on macOS/Linux, so `KEEP_TEXT = 8192` retained 12–20 MiB of
   text atlas VRAM on Windows versus 3–5 MiB elsewhere.

## Decision

1. **Lazy `D32_FLOAT` depth buffer + active-mode release (`gpui_renderer_d3d11`):**
   - `DirectXResources` stores `depth: Option<DepthBuffer>`, initialized to `None` on
     window creation, resize, and HDR format switches.
   - `depth_scale_for_scene(scene)` returns `0.0` whenever `!scene.lenses.is_empty()`
     or `scene.quads.is_empty()`. When `depth_scale == 0.0`, neither `render` nor
     `pre_draw` allocates or clears depth (same for `snapshots.rs`).
   - Switching from normal mode to a persistent depth-free mode (such as Floating
     mode) releases any previously allocated depth buffer after 60 consecutive
     depth-free frames (`DepthUnusedTracker`), avoiding thrash from transient glass
     overlays while preventing leaks during active scrolling.
2. **Shrinkable `StructuredBuffer`s, active & idle `LensAtlas` release, and `IDXGIDevice3::Trim()`:**
   - Pure policies live in `third_party/gpui-renderer-d3d11/src/idle_trim.rs`.
   - `StructuredBuffer<T>` (all 9 pipeline buffers) and `backdrop_glass::SlotBuffer`
     hold `Option<ID3D11Buffer>` plus `baseline_capacity`. On idle, any buffer
     exceeding `256 KiB` or (`>= 64 KiB` and `> 4× baseline`) is dropped and rebuilt
     lazily on the next upload at `max(len, baseline).next_power_of_two()`.
   - During active glass frames, `LensAtlasShrinkTracker` shrinks `LensAtlas` after
     30 consecutive frames where allocated area is ≥ 4× the rounded target atlas area.
   - `D3D11Renderer::release_idle_resources(&mut self)` unbinds RTV/DSV and SRV
     slots 0..4, drops main and snapshot depth attachments, releases `LensState` and
     cached HDR/NV12 surface textures, trims overgrown structured buffers, calls
     `device_context.Flush()`, and invokes `IDXGIDevice3::Trim()` (queried from
     `ID3D11Device`, so it works both with and without DirectComposition).
3. **Explicit idle/minimize/hide wiring (`gpui_platform_windows`):**
   - `third_party/gpui-platform-windows/src/idle_vram.rs` implements
     `IdleVramState { Active, Armed { due }, Trimmed }` with `IDLE_TRIM_AFTER = 3 s`
     and `IDLE_VRAM_TRIM_TIMER_ID = 3`.
   - Minimizing (`WM_SIZE` `SIZE_MINIMIZED`) or hiding (`WM_SHOWWINDOW` `wparam == 0`)
     acquires `DrawCoordinator::try_begin_draw()` and trims immediately via
     `try_borrow_mut()`; if another window is mid-draw on the shared
     `ID3D11DeviceContext` (or the renderer is borrowed), it defers via the
     one-shot timer so the hidden/minimized window still trims once the draw ends.
   - Parking (`frames_after_draw`) transitions `Active -> Armed` and arms a single
     Win32 `SetTimer`; caret blinks push `due` forward without re-calling `SetTimer`;
     firing at `due` kills the timer, trims once under `DrawCoordinator::try_begin_draw()`,
     and enters `Trimmed` with zero timers and zero wakeups while parked.
   - Resuming active frames, device-loss recovery (at entry before early returns),
     or `WM_DESTROY` disarms the timer.
4. **512² `Polychrome` emoji slabs (`directx_atlas.rs`):**
   - Non-image `Polychrome` slabs allocate `512×512` (1 MiB) via
     `idle_trim::atlas_slab_dimensions`, matching macOS `4978409a6`. Glyphs `> 512 px`
     continue taking dedicated exact-size textures.
5. **ClearType `KEEP_TEXT` budget (`src/ui/glyph_sweep.rs`):**
   - `KEEP_TEXT` is `2048` under `#[cfg(target_os = "windows")]` and `8192` under
     `#[cfg(not(target_os = "windows"))]`, equalizing the byte footprint across
     4 B/px ClearType and 1 B/px monochrome atlases.

## Alternatives not chosen

- **Calling `ID3D11DeviceContext::ClearState()` before `Trim()`:** rejected because
  `D3D11Session` shares one `ID3D11DeviceContext` across all windows and
  `set_rasterizer_state` sets `D3D11_CULL_NONE` once at creation. Unbinding RTV/DSV
  and SRV slots 0..4 releases dropped resources without clobbering the shared
  rasterizer state.
- **Modifying `third_party/gpui-platform-windows/src/frame_idle.rs`:** rejected
  because `scripts/test-frame-idle.sh` enforces byte-for-byte parity between the
  Linux X11 and Windows copies of `frame_idle.rs`. Keeping `IdleVramState` in its
  own std-only `idle_vram.rs` module preserves parity and clean separation.
- **Reallocating buffers back to baseline inside `release_idle_resources()`:**
  dropping overgrown buffers to `None` avoids issuing fresh D3D11 allocations right
  before `IDXGIDevice3::Trim()`, while recreating lazily on the next upload.

## Verification

- Deterministic pure-Rust unit tests in `third_party/gpui-renderer-d3d11/src/idle_trim.rs`,
  `third_party/gpui-platform-windows/src/idle_vram.rs`, and `src/ui/glyph_sweep.rs`,
  plus a WARP D3D11 atlas test in `third_party/gpui-renderer-d3d11/src/directx_atlas.rs`.
- Full Windows build, clippy, and test suite verified on Windows 11 after commit.
