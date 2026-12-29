# Build the UI tests once in CI

`linux-ui-tests` was the slowest part of the required check: four shards of
10 to 18 minutes each. In seven runs from 2026-12-28 and 29, about half of
each shard went to compiling the same test binary (4 to 7.5 minutes, with every
cache hit) and the other half to running a quarter of the tests (4 to 9
minutes).

## What the time went to

- **Compiling.** `rust-cache` keeps registry crates but drops everything built
  from this repository. So every job rebuilt the vendored GPUI crates and ran
  `build.rs`, which compiles ThorVG, QuickJS and litehtml. The `quill` crate
  waits for `build.rs`, about 95 seconds on four cores.
- **Tests.** The UI tests lay out real windows with GPUI at `opt-level = 0`.
  They use CPU, not waits: the slowest took 110 seconds.
- **Not the partition.** `--partition count:N/4` is even. Scheduling the median
  test times gives 327 to 380 seconds a shard, against 347 for a perfect split.
  The minutes between shards come from the runners: the same suite cost 4,800
  to 7,800 CPU slot-seconds from one run to the next.

## What changed

- `linux-ui-build` compiles the test binary and uploads it as a
  `cargo nextest archive`. The four shards download it and only run tests, so
  they need no Rust toolchain. The archive is about 140 MB.
- That build optimizes dependencies (`opt-level=1`, set on the command line).
  Debug assertions and overflow checks stay on, except in the icon crates
  (below). Local builds are unchanged.
- `.github/actions/rust-sccache` compiles through sccache in `linux-ui-build`,
  `linux-ui-clippy`, `windows-widgets` and `windows-core-text`. It looks up
  results by content, so changing one vendored crate rebuilds only that crate
  and what depends on it. Clippy still checks Quill's own crates on every run.
- nextest is 0.9.154. Version 0.9.95 cannot archive the build directory of
  Cargo 1.101.

A failed build skips the shards. The required check counts a skipped shard as
a failure unless the pull request changed no code
(`scripts/test_ci_workflow.py`).

Artifacts and cache reads need no secret, so fork pull requests work the same.
Only `main` writes the caches. Each sccache store is at most 300 MB.

## Measured

On one 4-core Linux machine, one run per side unless noted. Hosted runners
differ, so read the ratios.

| | Before | After |
|---|---|---|
| Build the test binary, registry crates cached, `quill` edited | 417 s | 308 s |
| 1 in 12 of the UI tests (484 tests) | 107 s | 47 s |
| UI clippy, registry crates cached | 251 s | 149 s |
| Build the test binary with no cache at all | 458 s | 941 s |

The last row is the cost: with an empty cache, optimizing every dependency
doubles the build. That is the first run after this merges, until `main` has
saved its caches, and in part a change to `Cargo.lock`.

What remains is one `rustc` process compiling the `quill` test binary, mostly
on one core (about 220 seconds). More shards or cores do not shorten it.
Splitting the crate would.

## A test that needed slow code

`a_new_interface_scale_places_the_windows_at_once` failed on every optimized
run. The notification windows animate on the real clock, the test advances
GPUI's test clock, and the animation only finished in time because the
unoptimized test was slow. The test now ends the animation itself. Its
assertions are the same.

`widgets_run_only_after_the_warning_is_accepted` crashed about once in 200
optimized runs, after it had passed. It left a widget thread running, and the
process exit freed litehtml's static tables while that thread parsed CSS. The
optimized test reached the exit sooner. It now accepts and turns off widgets in
one update, so no widget starts: no crash in 1,500 runs.

The same can happen in the app when it quits while a widget starts. That was so
before this change, and is not fixed here.

## Icons are embedded, not read from ~/.cargo

On the first hosted run three `filled_icon_tests` found no icons.
`gpui-kit-assets` includes them with `rust-embed`, which in a build with debug
assertions reads them at run time from the Cargo registry of the machine that
compiled it. The shards have no registry. The build turns debug assertions off
for `gpui-kit-assets` and `rust-embed` alone, so the icons are in the binary as
they are in a release. `scripts/test_ci_workflow.py` fails when another crate
starts to use `rust-embed`.

To check an archive as a shard sees it, hide the registry. A run with
`~/.cargo` in place proves nothing:

```bash
# $HOME expands before sudo; cargo-nextest must be outside ~/.cargo.
sudo unshare -m bash -c "mount --make-rprivate / && mount -t tmpfs none $HOME/.cargo &&
  cargo-nextest nextest run --archive-file ui-tests.tar.zst --workspace-remap ."
```
