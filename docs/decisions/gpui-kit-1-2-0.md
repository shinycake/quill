# gpui-kit 1.2.0

`gpui-kit`, `gpui-base` and `gpui-component` move from `=1.1.0` to `=1.2.0`
(issue #1776). The standalone `gpui` 0.3.0 family (`gpui`,
`gpui_platform_{apple,macos,linux,windows,web}`,
`gpui_renderer_{wgpu,d3d11}`) is still the newest on crates.io and is what
`gpui-kit 1.2.0` pins, so only `third_party/gpui-base` and
`third_party/gpui-component` are re-vendored.

## Crate versions

`Cargo.lock` changes 17 packages and adds or removes none.

| Crate | From | To |
|---|---|---|
| `gpui-kit`, `gpui-base`, `gpui-component`, `gpui-component-macros`, `gpui-kit-assets` | 1.1.0 | 1.2.0 |
| `gpui-fast` and its 11 platform crates (locked, not compiled: Quill does not enable `gpui-fast`) | 0.1.24 | 0.1.25 |
| `gpui`, `gpui_platform_*`, `gpui_renderer_*`, `gpui_shared_string` | 0.3.0 | unchanged |

The kit was published on 2026-12-28, inside the three-day cooldown of
`.cargo/config.toml`, so the lockfile was made with
`CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p gpui-kit`.

SHA-256 of the vendored tarballs, equal to the crates.io index:

- `gpui-base-1.2.0.crate`: `96bcda5abf2e0b2489220531f5b7be364809393f5a32f2303facb7fd036c02c2`
- `gpui-component-1.2.0.crate`: `7017d5385745fa2ba3650b64a986dd20dba8a403294d9e2a23e115bbb30a9a48`

The kit's agent skills are the same files at tags `v1.1.0` and `v1.2.0`, so in
`.claude/skills/gpui-kit` only the version note changes.

## What tdesktop does

Nothing relevant for the bump itself.

## Vendored crates

Each has two commits: the unmodified registry copy, then Quill's patch. Each
crate's `QUILL-CHANGES.md` has a 1.2.0 note with the details.

| Crate | Pristine commit | Patches |
|---|---|---|
| `gpui-base` 1.2.0 | `79b8d3748` | One dropped (macOS Ctrl+N, Ctrl+P and Ctrl+D, now upstream: #5200). The rest kept. |
| `gpui-component` 1.2.0 | `2ade95494` | All kept. |

The patches were carried over with a three-way merge (1.1.0 registry copy, 1.2.0
registry copy, Quill's 1.1.0 copy); 38 files merged with conflicts were ported
by hand.

Left out of upstream, as in 1.1.0, because `row_wrap.rs` and `LineWindow`
replace that code: wrapping over several frames after a font change (#5230) or
before a reveal (#5057), the non-ASCII width sums (#5219), and rows without line
items while soft wrap is off (#5012).

Two places in 1.2.0 would have failed after a GPU reset, which reopens a window
under a new id. `DialogId` now carries the window's id, so `close_dialog_by_id`
would have ignored a box opened before the reset; and the hook that hides a
tooltip on Escape compares window handles. Both go through
`App::replacing_window_id`.

## Behavior changes handled in Quill

- **Enter confirms again (#5104).** An alert with a cancel button now focuses OK,
  so Enter runs it, unless its OK button is not `Primary`. Quill set `Danger` on
  three alerts only. Every alert that deletes, clears, revokes, reports or
  discards now sets `ButtonVariant::Danger`: Enter still cancels there, and the
  button is red. The others (restore windows, send now,
  pin, unpin, share contact, apply) confirm on Enter.
- **Alt+Up and Alt+Down (#5026)** are bound in every input for a code editor's
  signature help. Outside a code editor nothing takes them and they reach
  Quill's own binding; `alt_arrows_in_the_composer_switch_chats` checks it.
- **Shift+F10 (#5003)** opens a field's own menu, which took the key from the
  highlighted search result. The search now handles it before the field.
- **Scrollbars (#4957)** no longer show for scrolls the app makes, such as a jump
  to a message. Quill's gliding wheel notches count as the user's.
- **Menus** answer to Home, End and typed letters, open on their checked item,
  and scroll when they are taller than the window. A menu bar item nothing
  handles is disabled.

## Adopted

- **`DatePickerState::date_formatter` (#5108).** Every date and time box showed
  `2026/12/28 21:42` in every language. One builder,
  `src/ui/date_time_field.rs`, replaces three copies of the picker's setup and
  spells the date in the app's language ("December 28, 2026 at 21:42"), on
  screen and to screen readers.
- Through the vendored crates, with no change in Quill: screen readers read the
  highlighted menu row (#5174), arrow keys reach sidebar rows out of view
  (#5006), Escape hides a tooltip (#5001), clicks on a Linux window's shadow
  reach the window below (#5068), Shift+F10 opens a field's menu at the caret
  (#5003), Ctrl+Shift+Z redoes on Windows and Linux (#5193), long placeholders
  end in an ellipsis (#5129), and the right-to-left tab indicator stays behind
  its tabs (#5169).

## Checked, not adopted

- `set_window_menu` (#4941): Quill's gpui already marks the localized Window menu
  with `MenuRole::Window`.
- Upstream's keyboard menu bar (#5239): Quill's `MenuBarStage` covers it.
- `Notification::timeout` (#5168): Quill sets no toast time of its own.
- `RadialBarChart`, `ScatterChart`, candlestick axes, `DataTable` cell ranges,
  `variable_item_height`, rename, signature help, document highlights, snippets
  and regex search: Quill has no screen that uses them.
- `ToggleGroup` as one Tab stop (#5209): Quill does not use the component.

## Held majors

gpui-kit 1.2.0 unblocks none of `HELD_MAJORS` in `scripts/deps-watch.py`: the
GPUI crates that hold them stay at 0.3.0. From `Cargo.lock`:

| Held | Still locked by |
|---|---|
| `x11rb` 0.14 | `gpui_platform_linux` 0.3.0 and `zed-xim` 0.3.0 on 0.13.2 |
| `windows` 0.101 | `gpui` 0.3.0, `gpui_platform_windows` 0.3.0, `gpui_renderer_d3d11` 0.3.0, `gpui-base` 1.2.0, `gpui-component` 1.2.0, `tao`, `wry` and `webview2-com` on 0.62.2 |
| `windows-future` 0.101 | `windows` 0.62.2 on 0.3.2 |
| `windows-sys` 0.101 | `mio`, `tokio`, `socket2`, `muda` and `tray-icon` on 0.61.2 |
| `zbus` 6 | `ksni` 0.3.9, `accesskit_unix`, `atspi` and `ashpd` 0.13.13 (through `gpui_platform_linux` 0.3.0) on 5.19.0 |
| `moxcms` 0.9 | `image` 0.25.10 and `jxl-oxide` 0.12.6 on 0.8.2 |

## How verified

Host: Linux x86_64 cloud container, Xvfb and Lavapipe.

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --no-default-features --all-targets --locked -- -D warnings` and
  `cargo clippy --features demo-capture --all-targets --locked -- -D warnings`:
  clean.
- `cargo clippy --features ui`: fails, as before the bump. Alone, that feature
  leaves three items unused (`bot_stream_demo.rs`, `video_player/mod.rs`, not
  touched here), and with `--all-targets` the UI tests need `demo-capture`
  (108 errors on `main` too). CI uses `demo-capture`.
- `cargo test --no-default-features`: 9,791 passed, 0 failed, 23 ignored.
- `cargo test --features demo-capture --bin quill`: 5,680 passed, 0 failed, 3
  ignored.
- `cargo test -p gpui-base --features test-support --lib`: 2,546 passed, 0
  failed, 1 ignored.
- `gpui-component`'s own tests, which CI does not run, in a scratch workspace
  with the upstream files they read: 1,455 passed, 8 failed. All eight expect
  behavior Quill changes on purpose: a wheel notch that jumps instead of gliding
  (6), a tooltip that stays through its grace period (1), and a tab indicator
  that slides when tabs change around it (1).
- `cargo check -p quill --features demo-capture` for `aarch64-apple-darwin` and
  `x86_64-pc-windows-msvc`, with a stub C compiler: clean. It checks types only;
  nothing was linked or run.
- `cargo check -p quill-wasm-demo --target wasm32-unknown-unknown`: clean.
- The guard scripts of AGENTS.md, and `check-click-through`, `check-window-root`,
  `check-dialog-answers`, `check-drained-notes`, `check-submit-settle`,
  `check-lang`, `check-app-name` and `check-parity-fragments`: pass.
- `test_deps_watch.py`: 18 passed. `scripts/third-party-licenses.sh`:
  regenerated.
- Visual check of 28 demo captures (not committed): Classic and Floating, glass
  on and off, Compact and Standard, narrow and wide, folder strip and rail, light
  and dark, Floating with glass, Compact and narrow together, open menus, a
  delete box, date boxes, settings, statistics and right-to-left text.

Left for a Mac: `cargo test -p gpui_platform_apple --lib --locked --
metal_renderer::tests`, captures with Metal and glass, and the native menus. Left
for Windows: the CI jobs.
