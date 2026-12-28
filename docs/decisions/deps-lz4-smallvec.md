# lz4_flex 1.0.1 taken, smallvec 2.0.0 held (#1777)

`lz4_flex` moves from 0.14.2 to 1.0.1. `smallvec` stays on 1.16.6 and 2.0 is
in `HELD_MAJORS` (`scripts/deps-watch.py`).

## lz4_flex 0.14.2 → 1.0.1

Quill has one user of the crate: the animated sticker frame store
(`src/sticker_playback/player/store.rs`), through three block functions,
`get_maximum_output_size`, `compress_into` and `decompress_into`.

What 1.0 breaks (upstream `CHANGELOG.md`, checked against the crate source):

| Change | Quill |
| --- | --- |
| All `unsafe` code is gone (`#![forbid(unsafe_code)]`), and with it the `safe-decode`, `safe-encode` and `checked-decode` features | `checked-decode` removed from `Cargo.toml`. Before, Quill built the unsafe decoder with checks |
| Crate-root re-exports (`lz4_flex::compress`, ...) removed | Not used; the store already calls `lz4_flex::block::*` |
| `uncompressed_size` and `decompress_size_prepended*` refuse a size prefix over 255 times the input | Not used; the store takes the length from the frame size |
| `frame::BlockSize::Max8MB` is `#[non_exhaustive]` | Not used; the `frame` feature is off |

The three signatures are the same, so no call site changed.

**Format.** Quill never writes LZ4 data to disk: a `Store` lives in the player
engine and is dropped with its clip, so no saved data depends on the version. The
block format did not change either. A throwaway program linked both versions
and unpacked each one's blocks with the other: 48 of 48 came back equal, for
zeros, noise and sparse data from 0 bytes to a 448 px frame (802,816 bytes).

**What Quill gets.** The safe decoder and encoder, with no code change.
Upstream reports faster block packing and unpacking; that was not measured
here.

New tests in `src/sticker_playback/player/tests.rs`:

- a packed frame cut short at any byte does not unpack;
- a damaged one never panics (five bit patterns at every byte, a match before
  the start, a zero offset). LZ4 blocks have no checksum, so a damaged block of
  the right length can still unpack to a wrong picture;
- frames from 0 bytes to 300 KiB, both flat and noise, come back the same, and
  unpack only into a buffer of their own size.

**Left out.**

- The frame format and the size-prefixed functions: frames have a known size
  and never leave memory.
- `compress_into_with_table`, which reuses the hash table between calls. It
  was already in 0.14, and it would save one small allocation (16 KiB for a
  typical frame) next to drawing the frame.

**Cooldown.** 1.0.1 was published on 2026-12-27 15:35 UTC, about 30 hours
before this change, inside the 3 day limit in `.cargo/config.toml`. A plain
`cargo update -p lz4_flex` picks 1.0.0. The update was made with
`CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p lz4_flex`. The
published `src/` is identical to the upstream repository's, and the crate has no
build script and no dependencies with Quill's features. The variable is not needed once
the version is in `Cargo.lock`.

## smallvec 1.16.6 → 2.0.0: held

2.0 changes the type itself: `SmallVec<[T; N]>` becomes `SmallVec<T, N>`.
`from_buf`, `from_slice`, `new_const` and the `SmallVec::from_elem` method are
gone, and the `smallvec!` macro is deprecated.

### Where Quill uses it

Only the root package's `ui` code. `crates/quill-wasm-demo` lists the crate in
its manifest but no source file there names it.

| Use | Blocks 2.0? |
| --- | --- |
| `RenderImage::new(SmallVec::from_buf([frame]))`, most of the uses | No. The parameter is `impl Into<SmallVec<[Frame; 1]>>`, so a plain array works |
| Quill's own fields and locals (`image_budget`, `sticker_player`, `render_decode`, `wallpaper_cache`, `window_frame`) | No |
| `ZoomPlatform::update_jump_list` (`src/ui/interface_zoom/mod.rs`) | **Yes** |

### The blocker

`ZoomPlatform` implements GPUI's `Platform` trait and must forward every
method, including those with default bodies. One of them has smallvec 1 in its
signature (`third_party/gpui/src/platform.rs`):

```rust
fn update_jump_list(
    &self,
    _menus: Vec<MenuItem>,
    _entries: Vec<SmallVec<[PathBuf; 2]>>,
) -> Task<Vec<SmallVec<[PathBuf; 2]>>> {
```

GPUI declares `smallvec = "1.6"` and does not re-export the crate, so an
implementation can only name that type by depending on smallvec 1 directly.

This was tried, not assumed. With `smallvec = "2"` and every other use moved to
the 2.0 API, `cargo check --features ui` on Linux fails only there:

```
src/ui/interface_zoom/mod.rs:411:18: error[E0053]: method `update_jump_list` has an incompatible type for trait: expected `SmallVec<[PathBuf; 2]>`, found `SmallVec<PathBuf, 2>`
src/ui/interface_zoom/mod.rs:413:44: error[E0308]: mismatched types: expected `Vec<SmallVec<[PathBuf; 2]>>`, found `Vec<SmallVec<PathBuf, 2>>`
src/ui/interface_zoom/mod.rs:413:9: error[E0308]: mismatched types: expected `Task<Vec<SmallVec<PathBuf, 2>>>`, found `Task<Vec<SmallVec<[PathBuf; 2]>>>`
```

### Why not both versions

Quill could depend on both, with smallvec 1 renamed for that one signature.
It would then have two direct smallvec dependencies and two types named
`SmallVec`. `cargo tree -i` in the experiment showed `quill` as the only
dependent of 2.0.0, while GPUI, wgpu, taffy, parking_lot, idna and others stay
on 1.16, so it would be an extra copy in the binary. Nothing in 2.0 that Quill
would use pays for that: its lists are short and private.

The hold ends when GPUI moves to smallvec 2 or stops naming it in `Platform`.
`Cargo.lock` stays on 1.16.6; 1.16.7 is a compatible update and belongs to the
`cargo update` batch.

## Verification

On Linux, Rust 1.100.1:

- The guard scripts that CI runs on source changes, `cargo fmt --check`,
  `test_deps_watch.py` (18 tests) and `third-party-licenses.sh --check` with
  cargo-about 0.9.2: pass.
- `cargo clippy --all-targets -- -D warnings` with `--no-default-features` and
  with `--features demo-capture`: pass.
- `cargo clippy --features ui -- -D warnings`: fails on three dead-code errors
  in `ui/bot_stream_demo.rs` and `ui/video_player/mod.rs`. `main` at `2d96ea27`
  fails with the same three. With `--all-targets` it also fails to compile tests
  that need gpui-kit's `test-support`, which only `demo-capture` turns on. CI
  runs neither command. `src/ui` is unchanged here.
- `cargo test --no-default-features`: 9,794 passed, 0 failed, 23 ignored.
- UI tests, headless under Xvfb with lavapipe (`cargo nextest run --features
  demo-capture --bin quill`): 5,678 passed, 0 failed.

Not run here: macOS and Windows builds and tests, and the wasm demo.
