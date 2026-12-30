# Changes made by the Quill project

This directory is gpui_renderer_d3d11 0.3.0 from crates.io (Apache-2.0,
`LICENSE-APACHE`), GPUI's Direct3D 11 renderer extracted from `gpui-pre-windows` in 0.3.16, used through `[patch.crates-io]` in Quill's
`Cargo.toml`. The commit `87aaecfbf2345adac608c14fd5baa5b8f20df1d4`
("Vendor the unmodified gpui_renderer_d3d11 0.3.0 registry copy of gpui_renderer_d3d11") added the
unmodified registry copy (without the registry's `.cargo-ok`,
`.cargo_vcs_info.json`, `Cargo.toml.orig` and `Cargo.lock`), so
`git diff 87aaecfbf2345adac608c14fd5baa5b8f20df1d4 -- third_party/gpui-renderer-d3d11`
shows every change. (Carried over from `third_party/gpui-pre-windows` in
`docs/decisions/gpui-kit-0-13-0.md`, and to the official `gpui_renderer_d3d11` 0.3.0, which replaces `gpui-pre-d3d11`, in `docs/decisions/gpui-kit-1-0-0.md`.)

0.3.0 note (`docs/decisions/gpui-kit-1-0-0.md`): official
`gpui_renderer_d3d11` 0.3.0 replaces `gpui-pre-d3d11` 0.3.16 (library
`gpui_renderer_d3d11`). 117 hunks: 114 applied verbatim, 3 ported
(`DirectXAtlas` is now a struct with `state` and `glyphs_invalidated`, and
Quill's forwarders read `self.state`); none dropped. **Cross-checked for
`x86_64-pc-windows-msvc` only; runtime-tested in CI.**

Changes ported from `gpui-pre-windows` 0.3.15:

- `Cargo.toml`: makes `image` unconditional for `D3D11Renderer::render_to_image`
  and enables `windows` feature `Win32_Devices_Display` for `hdr_output`.
- `build.rs`: compiles `hdr_surface` and `yuv_surface` from `src/shaders.hlsl`
  along with `lens` and `lens_downsample` from `src/shaders_lens.hlsl` into
  `.cso` objects (or placeholders when cross-checking off Windows).
- `src/gpui_d3d11.rs`: exports `pub mod hdr_output`, `mod surface_support`,
  and adds `D3D11Session` helpers (`is_device_lost`, `is_invalidated`,
  `take_invalidated`, `same_device`, `recreate_devices`) so `gpui-pre-windows`
  keeps its device-loss retry, generation check, and handover logic.
- `src/hdr_output.rs`, `src/hdr_surfaces.rs`, `src/shaders.hlsl` (`hdr_surface`,
  `to_output`): scRGB `R16G16B16A16_FLOAT` swap chain and HDR tone-mapping for
  HDR stills (`docs/decisions/hdr-viewer-windows.md`). In 0.3.16 upstream
  inlined `alpha_correction.hlsl` into `src/shaders.hlsl`; Quill keeps
  `monochrome_sprite_fragment_impl` wrapped with `to_output`.
- `src/yuv_surfaces.rs`, `src/surface_support.rs`, `src/shaders.hlsl`
  (`yuv_surface`): NV12 video textures and `QUILL_TRACE_VIDEO` diagnostics
  (`docs/decisions/video-player-nv12.md`).
- `src/yuv_surfaces.rs`, `src/hdr_surfaces.rs`, `src/shaders.hlsl`: corner
  radii of a surface (#1818). `YuvSurface` (144 bytes) and `HdrSurface` (112
  bytes) end with `corner_mask` (`PaintSurface::corner_mask`), and
  `surface_coverage` multiplies its coverage with the content mask's. The
  sizes and offsets are asserted at compile time.
- `src/backdrop_glass.rs`, `src/shaders_lens.hlsl`, `src/directx_renderer.rs`:
  backdrop glass lens rendering and downsample passes (`docs/decisions/glass-effects.md`).
- `src/snapshots.rs`: GPU snapshot textures (`pub fn snapshot_max_side`,
  `draw_snapshot`, `take_snapshot_losses`; `docs/decisions/snapshot-transitions.md`).
- `src/directx_renderer.rs`: remembers `disable_direct_composition` across
  device-loss retries; shares compiled shaders per `ID3D11Device` via
  `shared_shaders` using 0.3.16's `shader_bytes`; makes `render_to_image`
  unconditional for `Window::capture_frame`.
- `src/directx_devices.rs`: avoids `.unwrap()` in `try_to_recover_from_device_lost`.
- `src/directx_atlas.rs`: exposes `DirectXAtlas::removals()`, glyph sweep
  forwarding (`next_use_mark`, `{emoji,text}_glyph_count`,
  `remove_{emoji,text}_glyphs_unused_since`), `QUILL_TRACE_VIDEO` upload
  timing, and `is_small_image` (`<= 128 px` packed into `512²` textures,
  `129..=512 px` in `1024²`, `> 512 px` dedicated exact textures via upstream's
  `is_image: bool` and `DEDICATED_TEXTURE_THRESHOLD`).

## Idle VRAM trim, lazy depth attachment, active lens-atlas shrinking, and 512² emoji slabs

Added by the Quill project in 2026 (`docs/decisions/windows-d3d11-vram-trim.md`),
bringing Windows D3D11 VRAM hygiene in line with macOS `MetalRenderer::release_idle_drawables`
and commit `4978409a6`:

- `src/idle_trim.rs` (new, std-only): pure policy helpers and deterministic
  headless unit tests (`should_shrink_buffer`, `DepthUnusedTracker`,
  `LensAtlasShrinkTracker`, `rounded_atlas_side`, `atlas_slab_dimensions`).
- `src/directx_renderer.rs`:
  - Lazy `DXGI_FORMAT_D32_FLOAT` depth buffer (`DirectXResources::depth: Option<DepthBuffer>`):
    never allocated at startup, resize, or HDR output switch, and skipped when
    `depth_scale == 0.0` (e.g. Floating mode with backdrop glass lenses, or
    quad-free scenes). Releases any previously allocated depth texture after
    `DEPTH_UNUSED_RELEASE_FRAMES` (60) consecutive depth-free active frames and
    immediately on resize or idle.
  - Shrinkable dynamic `StructuredBuffer<T>` (`buffer: Option<ID3D11Buffer>`,
    `baseline_capacity`, `trim_idle()`): drops overgrown buffers on idle when
    `> 256 KiB` or (`>= 64 KiB` and `> 4× baseline`), recreating lazily on next
    upload at `max(len, baseline).next_power_of_two()`.
  - `D3D11Renderer::release_visible_idle_resources(&mut self)` (3 s parked
    visible window): unbinds RTV/DSV and SRV slots 0..4 (without `ClearState()`,
    preserving the shared rasterizer state), drops unused main and snapshot
    depth attachments, and trims burst-oversized `StructuredBuffer`s, while
    keeping `LensAtlas`, `hdr_surfaces`, and `yuv_surfaces` resident and without
    calling `Flush()` or device-wide `IDXGIDevice3::Trim()`.
  - `D3D11Renderer::release_hidden_resources(&mut self)` (minimized or hidden
    window): performs the same unbind, depth drop, and structured-buffer trim,
    and additionally drops `LensAtlas`, `hdr_surfaces`, and `yuv_surfaces`, still
    without calling device-wide `IDXGIDevice3::Trim()`.
- `src/backdrop_glass.rs`: `LensState::trim_buffers()` shrinks overgrown glass
  structured buffers (`lens`, `downsample`, `slots`) while keeping `LensAtlas`
  for visible parked windows; `LensState::release_hidden()` additionally drops
  `LensAtlas` and resets reuse/shrink state when hidden or minimized;
  `SlotBuffer` is now shrinkable; active frames shrink `LensAtlas` after 30
  consecutive frames where allocated area is ≥ 4× the rounded target atlas area.
- `src/snapshots.rs`: allocates `Snapshots::depth` lazily only when
  `depth_scale > 0.0` and exposes `release_depth()` for idle trimming.
- `src/directx_atlas.rs`: non-image `Polychrome` (color emoji) slabs now use
  `512×512` (`SMALL_IMAGE_ATLAS_SIZE`, 1 MiB) instead of `1024×1024` (4 MiB),
  while glyphs `> 512 px` continue to use dedicated exact-size textures.
- `src/gpui_renderer_d3d11.rs`: declares `mod idle_trim;` and exposes
  session-wide `D3D11Session::trim_dxgi_device(&self)` (`Flush()` +
  `IDXGIDevice3::Trim()`), invoked only when every window sharing the session
  is idle or hidden.
