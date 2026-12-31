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
2. **Split per-window release (`VisibleIdle` vs `Hidden`) and session-wide `IDXGIDevice3::Trim()`:**
   - Pure policies live in `third_party/gpui-renderer-d3d11/src/idle_trim.rs`.
   - `StructuredBuffer<T>` (all 9 pipeline buffers) and `backdrop_glass::SlotBuffer`
     hold `Option<ID3D11Buffer>` plus `baseline_capacity`. On idle, any buffer
     exceeding `256 KiB` or (`>= 64 KiB` and `> 4× baseline`) is dropped and rebuilt
     lazily on the next upload at `max(len, baseline).next_power_of_two()`.
   - During active glass frames, `LensAtlasShrinkTracker` shrinks `LensAtlas` after
     30 consecutive frames where allocated area is ≥ 4× the rounded target atlas area.
   - `D3D11Renderer` splits per-window releases into two methods — neither calls
     `Flush()` or device-wide `IDXGIDevice3::Trim()`, because all open Quill
     windows share one `D3D11Session` / `ID3D11Device` and trimming DXGI from
     one secondary window or auto-hiding popup would ask DXGI to evict residency
     for active sibling windows:
     - `D3D11Renderer::release_visible_idle_resources(&mut self)` (3 s parked
       visible window): unbinds RTV/DSV and SRV slots 0..4 (without
       `ClearState()`, preserving the shared rasterizer state), drops unused
       main and snapshot depth attachments, and trims burst-oversized
       `StructuredBuffer`s, while keeping `LensAtlas`, `hdr_surfaces`, and
       `yuv_surfaces` resident.
     - `D3D11Renderer::release_hidden_resources(&mut self)` (minimized or hidden
       window): performs the same unbind, depth drop, and structured-buffer trim,
       and additionally drops `LensAtlas`, `hdr_surfaces`, and `yuv_surfaces`.
   - `D3D11Session::trim_dxgi_device(&self)` flushes the shared immediate context
     and calls `IDXGIDevice3::Trim()` (queried from `ID3D11Device`, working with
     and without DirectComposition).
3. **Explicit per-window & multi-window session wiring (`gpui_platform_windows`):**
   - `third_party/gpui-platform-windows/src/idle_vram.rs` implements both
     `IdleVramState { Active, Armed { due }, VisibleTrimmed, HiddenTrimmed }`
     (with `TrimScope { VisibleIdle, Hidden }`, `IDLE_TRIM_AFTER = 3 s`, and
     `IDLE_VRAM_TRIM_TIMER_ID = 3`) and `SessionVramTracker`, tracking
     `SessionWindowState { Active, VisibleTrimmed, HiddenTrimmed }` across all
     open windows sharing `WindowsPlatformState::graphics`.
   - Minimizing (`WM_SIZE` `SIZE_MINIMIZED`) or hiding (`WM_SHOWWINDOW` `wparam == 0`)
     acquires `DrawCoordinator::try_begin_draw()` and runs
     `release_hidden_resources()` via `try_borrow_mut()` (including upgrading a
     `VisibleTrimmed` window to `HiddenTrimmed` so its `LensAtlas`/HDR/NV12
     textures drop once hidden); if another window is mid-draw on the shared
     `ID3D11DeviceContext` (or the renderer is borrowed), it defers via the
     one-shot timer so the hidden/minimized window still trims once the draw ends.
   - Parking (`frames_after_draw`) transitions `Active -> Armed` and arms a single
     Win32 `SetTimer`; caret blinks push `due` forward without re-calling `SetTimer`;
     firing at `due` kills the timer, checks `is_window_shown(hwnd)`, and runs
     `release_visible_idle_resources()` (or `release_hidden_resources()` if
     hidden/minimized) under `DrawCoordinator::try_begin_draw()`, entering
     `VisibleTrimmed` or `HiddenTrimmed` with zero timers and zero wakeups while
     parked.
   - `WindowsPlatformInner` invokes `D3D11Session::trim_dxgi_device()` (under
     `DrawWindowGuard`) only when **every** open window sharing that session is
     `VisibleTrimmed` or `HiddenTrimmed`, and never repeats redundant `Trim()`
     calls while already device-trimmed until a window draws again or deepens
     from `VisibleTrimmed` to `HiddenTrimmed`. Window close (`WindowsWindow::drop`,
     `WM_DESTROY`, and `WM_NCDESTROY`) unregisters the window without leaking IDs
     and trims the session if all remaining windows are idle or hidden.
   - `WindowsWindowInner::resume_frames()` calls `disarm_idle_vram()` so both
     `WM_SHOWWINDOW` show and `WM_SIZE` restore from minimized cancel any armed
     timer immediately; device-loss recovery (at entry before early returns) and
     window teardown also disarm it.
4. **512² `Polychrome` emoji slabs (`directx_atlas.rs`):**
   - Non-image `Polychrome` slabs allocate `512×512` (1 MiB) via
     `idle_trim::atlas_slab_dimensions`, matching macOS `4978409a6`. Glyphs `> 512 px`
     continue taking dedicated exact-size textures.
5. **ClearType `KEEP_TEXT` budget (`src/ui/glyph_sweep.rs`):**
   - `KEEP_TEXT` is `2048` under `#[cfg(target_os = "windows")]` and `8192` under
     `#[cfg(not(target_os = "windows"))]`, equalizing the byte footprint across
     4 B/px ClearType and 1 B/px monochrome atlases.
   - `note_new_glyphs` compares against `KEEP_TEXT.max(sweep.kept.text)` (matching
     `text_worth_a_sweep`'s floor) so dense Windows chats holding more than 2,048
     active glyphs do not churn the idle sweep timer on every frame.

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
- **Calling `IDXGIDevice3::Trim()` from a single window's idle/hide hook:**
  rejected because all Quill windows (main window, popout chats, notification
  popups) share one `D3D11Session` / `ID3D11Device`. A notification popup
  auto-hiding or a secondary window parking for 3 s would otherwise ask DXGI to
  evict residency for active sibling windows' swap chains and glyph/sprite
  atlases. Coordinating `D3D11Session::trim_dxgi_device()` in
  `SessionVramTracker` ensures DXGI is trimmed only once every window on the
  session is idle or hidden.
- **Dropping `LensAtlas`, `hdr_surfaces`, or `yuv_surfaces` on a 3 s visible idle:**
  rejected because those textures cache live blurred backdrops and visible
  HDR/video frames across pauses on screen; dropping them only when hidden or
  minimized avoids visual/upload hiccups on visible windows while still freeing
  unused depth attachments and burst buffers after 3 s.
- **Reallocating buffers back to baseline inside per-window release helpers:**
  dropping overgrown buffers to `None` avoids issuing fresh D3D11 allocations right
  before a session-wide `IDXGIDevice3::Trim()`, while recreating lazily on the next
  upload.

## Verification

- Deterministic pure-Rust unit tests in `third_party/gpui-renderer-d3d11/src/idle_trim.rs`,
  `third_party/gpui-platform-windows/src/idle_vram.rs`, and `src/ui/glyph_sweep.rs`,
  plus a WARP D3D11 atlas test in `third_party/gpui-renderer-d3d11/src/directx_atlas.rs`.
- Full Windows build, clippy, and test suite verified on Windows 11 after commit.
