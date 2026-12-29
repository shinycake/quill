# Cargo compatible updates, 2026-12-28 (#1777)

Base: `origin/main` at `2d96ea27`. Only `Cargo.lock`, `THIRD_PARTY_LICENSES.md`
and one reason string in `scripts/deps-watch.py` change. No `Cargo.toml`, source,
`third_party/` or toolchain change.

## Updated

| Crate | Old | New |
| --- | --- | --- |
| base62 | 2.2.6 | 2.3.0 |
| cc | 1.15.0 | 1.16.0 |
| cipher | 0.5.2 | 0.5.3 |
| dom_query | 0.30.0 | 0.30.1 |
| fearless_simd | 1.3.0 | 1.4.0 |
| inventory | 0.3.27 | 0.3.29 |
| js-sys | 0.3.107 | 0.3.108 |
| libc | 0.2.191 | 0.2.192 |
| notify | 9.0.0 | 9.0.1 |
| notify-rust | 4.19.0 | 4.19.1 |
| ordered-stream | 0.2.0 | 0.2.1 |
| pastey | 0.2.3 | 0.2.4 |
| pxfm | 0.2.2 | 0.2.4 |
| rangemap | 1.9.0 | 1.10.0 |
| rustix | 1.1.6 | 1.1.7 |
| rusty-opus | 1.2.1 | 1.2.2 |
| siphasher | 1.0.5 | 1.0.6 |
| smallvec | 1.16.6 | 1.16.7 |
| thiserror, thiserror-impl | 2.0.21 | 2.0.24 |
| tokio | 1.54.2 | 1.55.0 |
| uuid | 1.29.3 | 1.30.0 (adds `uuid-rng-internal` 1.30.0) |
| wasm-bindgen, -macro, -macro-support, -shared | 0.2.130 | 0.2.131 |
| wasm-bindgen-futures | 0.4.80 | 0.4.81 |
| web-sys | 0.3.107 | 0.3.108 |
| zip | 9.10.0 | 9.10.1 |
| zune-core | 0.5.5 | 0.5.6 |
| zune-inflate | 0.2.55 | 0.2.56 |
| zune-jpeg | 0.5.17 | 0.5.19 |

## How the lockfile was made

The cooldown (`global-min-publish-age = "3 days"`) stayed on and was not
overridden. A bare `cargo update` was tried first and not used, because it also:

- downgraded `zbus` and `zbus_macros` 6.9.0 to 6.8.0. 6.9.0 was published
  2026-12-26 and `main` locks it for RUSTSEC-2026-0724, so it must stay.
- downgraded `field-offset` 0.3.7 (yanked 2026-12-17) to 0.3.1 from 2020, which
  pulls in `memoffset` 0.5, `rustc_version` 0.2 and `semver` 0.9.

The lockfile is therefore from a targeted `cargo update -p <crate>...` of the
crates above. That command still moved some existing dependency edges to older
versions that were already in the lockfile: `windows-sys` 0.61 to 0.52 or 0.48
(errno, gio-sys, quinn-udp, rustix, tempfile, winapi-util), `windows` 0.62 to
0.57 (gpu-allocator), `getrandom` 0.4 to 0.3 (tempfile) and `hashbrown` 0.17 to
0.16 (spellbook). Those edges were restored by hand to what `main` has, and
`cargo metadata --locked` accepts the result. Two edges do change, both because
the new release asks for it: notify 9.0.1 needs `windows-sys` 0.101 (already
locked), and tokio 1.55.0 uses `windows-link` 0.101 instead of `windows-sys`.

## Held by the cooldown

Publish times are UTC, from the crates.io index.

| Crate | Locked | Newer | Published |
| --- | --- | --- | --- |
| field-offset | 0.3.7 (yanked) | 0.3.8 | 12-27 20:13 |
| pxfm | 0.2.4 | 0.2.5 | 12-28 08:17 |
| rusty-opus | 1.2.2 | 1.2.3, 1.2.4 | 12-26 18:13, 12-27 18:14 |
| thiserror | 2.0.24 | 2.0.25 to 2.0.27 | 12-28 |
| tokio | 1.55.0 | 1.55.1 | 12-27 19:19 |

The next pass should take these:

- **field-offset 0.3.8.** It makes `FieldOffset` invariant in both type
  parameters; 0.3.7 let safe code change a lifetime through it. Only `gtk` 0.19
  depends on it, and `main` already locks 0.3.7, so it waits.
- **tokio 1.55.1.** Fixes in `ReadDir`, `copy_buf`, the runtime parker and
  broadcast drops. Quill has no direct tokio dependency.
- **rusty-opus 1.2.3 and 1.2.4.** Decoder fixes and a stereo SILK encoder fix.
  Quill's voice notes encode mono (`src/voice_opus.rs`), and Quill uses the
  decoder only in tests.

Other releases `cargo update` also reported as too new (not part of #1777):
async-trait, bitstream-io, flate2 1.2.0, gpui-component-macros and
gpui-kit-assets 1.2.0 and gpui-fast* (GPUI Kit branch), num_enum, proc-macro2,
syn, ureq, ureq-proto, zbus_macros 5.19.1, zocket.

## Capabilities: checked, none adopted

Quill has no direct dependency on tokio, uuid, base62, fearless_simd, rangemap,
notify or notify-rust (`cargo tree -i`). They arrive through GPUI, GPUI Kit,
the network stack and text layout.

| Release | What it brings | Result |
| --- | --- | --- |
| tokio 1.55.0 | `cfg` on `select!` branches, `TcpListener::take_error`, `Interval::deadline`, more; `full` no longer enables `parking_lot` | Transitive only |
| uuid 1.30.0 | RNG backends moved to `uuid-rng-internal`, new `js` feature, `fast-rng` deprecated (source diff) | Transitive only |
| base62 2.3.0 | A reusable `Buffer` formatter (source diff) | Transitive only (rust-i18n) |
| fearless_simd 1.4.0 | Saturating neg and abs; works without `std` and `libm` | Transitive only (filtra_kernels) |
| rangemap 1.10.0 | Empty ranges are ignored instead of panicking | Transitive only (cosmic-text), taken automatically |
| cc 1.16.0 | x86 target features inherited with MSVC and clang-cl; compiler output that is not UTF-8 is kept | Direct build dependency; nothing to change in `build.rs` |
| notify 9.0.1 | Watcher fixes on macOS, inotify and kqueue | Transitive only (gpui-component) |
| notify-rust 4.19.1 | No lost D-Bus signals while waiting for an action | Transitive only (gpui_platform_linux) |
| rusty-opus 1.2.2 | Fewer instructions, byte-identical output; no `unwrap` on pulse decode | Direct; no API to adopt |
| zip 9.10.1 | CP437 name comparison without allocating | Direct; no API to adopt |

## Held majors

Checked with `cargo tree -i` and the crates.io index. The task named five;
`HELD_MAJORS` also lists `zbus`. None of the holds has cleared.

| Major | State |
| --- | --- |
| moxcms 0.9 | Locked 0.8.2. The newest `image` (0.25.10) and `jxl-oxide` (0.12.6) still require 0.8 |
| x11rb 0.14 | Locked 0.13.2. The vendored `gpui_platform_linux` and `zed-xim` use 0.13 |
| windows 0.101 | Quill and the GPUI Windows backend are on 0.62.2 |
| windows-future 0.101 | Locked 0.3.2, paired with `windows` 0.62 |
| windows-sys 0.101 | Quill, mio, muda, socket2 and tray-icon still link 0.61. tokio no longer does, so it is removed from the reason string |
| zbus 6 (direct) | ksni 0.3.9, accesskit_unix 0.22.1 and ashpd 0.13 still use the vendored zbus 5.19.0 |

## Checks (Linux cloud)

- `cargo metadata --locked`: pass.
- Guard scripts: the 18 that take no argument pass. `check-bundle-dlopen.py`,
  `check-bundle-elf.sh`, `check-bundle-macho.sh` and `check-ffmpeg-tools.sh`
  need a built package and were not run.
- `cargo fmt --check`: pass.
- `cargo clippy -D warnings`, `--all-targets`: `--no-default-features` pass,
  `--features demo-capture` pass. `--features ui` **fails the same way on
  unchanged `main`** (test code needs `gpui-kit/test-support`, which only
  `demo-capture` enables); CI does not run that combination.
- `cargo test --no-default-features`: 9791 passed, 0 failed, 23 ignored.
- UI tests (`cargo nextest run --features demo-capture --bin quill`, Xvfb and
  Lavapipe, four partitions): 5678 passed, 0 failed, 3 skipped.
- UI library and Linux backend tests (the CI filter): 88 passed.
- `quill-text-conformance` and `gpui-base` library tests: 2313 passed, 1 ignored.
- `scripts/test_deps_watch.py`: 18 passed.
- `cargo deny check licenses` and `advisories` (0.20.2): pass.
- `THIRD_PARTY_LICENSES.md` regenerated with cargo-about 0.9.2; `--check` passes.

Not checked here: the Windows and macOS builds and tests, and the wasm demo.
