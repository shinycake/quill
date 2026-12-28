# Tray and D-Bus crates: ksni 0.4, tray-icon 0.29, zbus 5.19.1 (issues #1776, #1777)

| Crate | From | To | Published |
|---|---|---|---|
| ksni | 0.3.9 | 0.4.0 | 2026-12-24 |
| tray-icon | 0.28.0 | 0.29.0 | 2026-12-23 |
| zbus (5.x) | 5.19.0, patched copy | 5.19.1, crates.io | 2026-12-28 |
| zbus_macros (5.x) | 5.19.0 | 5.19.1 | 2026-12-28 |

Nothing else in `Cargo.lock` changed version. ksni moved to the zbus 6.9.0 that
Quill's ashpd already brought in.

**Cooldown.** zbus 5.19.1 and zbus_macros 5.19.1 were less than a day old. They
were taken on purpose, as a security fix, with
`CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p zbus@5.19.0 --precise 5.19.1`.
The other two were past the 3 days.

## zbus: the vendored copy is gone

RUSTSEC-2026-0724: one message with a header field or flag that zbus does not
know cut the program off from the bus. The advisory lists `^5.19.1` and
`>= 6.9.0` as patched, and the 5.19.1 source has both parts:

- `src/message/fields.rs`: `QuickFields::read` skips fields with an unknown code
  (`skip_field`), and `src/connection/socket/mod.rs` uses it for the early file
  descriptors too. Code 0 is still an error.
- `src/message/header.rs`: `known_flags` drops unknown flags.

That was the only change in `third_party/zbus`, so the copy and its
`[patch.crates-io]` entry are deleted. `Cargo.toml` asks for `zbus = "5.19.1"`,
so the lockfile cannot go back to an affected 5.x. `cargo deny` now sees zbus as
a crates.io crate again and matches it with new advisories.

Upstream is more lenient than Quill's patch in one way. It does not look into
the value of a field it ignores, so a string that is not UTF-8 or a boolean of 2
there no longer ends the connection. `src/dbus_header_tests.rs` now expects
that; its other cases pass unchanged, including the limits of 32 and 64 containers.

Who uses which major:

- zbus 5: Quill, accesskit_unix 0.22, atspi, ashpd 0.13 (GPUI).
- zbus 6: ksni 0.4, ashpd 0.14 (Quill), notify-rust, oo7.

`HELD_MAJORS["zbus"]` stays, without ksni in its reason.

## ksni 0.4

Breaking changes that reach Quill:

- The `async-io` feature is now `zruntime`. ksni's service runs on zruntime's
  shared runtime. A helper thread drives it once Quill's short-lived registration
  thread has ended (checked on a real bus, below).
- Click callbacks get the XDG activation token as a parameter.
- `Handle::is_closed` is now `is_stopped`.

Adopted:

- **The activation token.** On Wayland a program may raise its own window only
  with a token from the click. Quill dropped the tray's token, so the compositor
  could refuse to bring the window up. A click on the icon and "Open Quill" now
  go through `deep_link_inbox::request_activation_with_token`, the path a second
  launch uses. It keeps the token while a window closed to the background is
  being opened again.
- Without new code: menu changes are announced per submenu and only when
  something changed.

Checked and skipped:

- `accessible_desc` on menu items: every row's label already says all there is.
- `xdg_token_timeout`: the default 20 ms is what upstream recommends.
- `menu_open`, `menu_close`, `about_to_show`: the menu is kept current by the
  tray sync. There are no submenus.
- `assume_sni_available`, `tray_available`, `tray_unavailable`: Quill retries by
  itself, and must know when no tray exists so that it does not hide its only window.
- `experimental` message API: unstable, and no gain here.
- `Handle::update` now panics inside a tray callback. Quill calls it only from its
  update thread.

## tray-icon 0.29 (macOS and Windows)

The only change is the new field `TrayIconEvent::Click::activation_token`
(`Option<String>`), besides the ksni 0.3.9 floor of a backend Quill does not
build. The macOS and Windows sources only set it to `None`, so there is nothing
to adopt. Quill matches `Click { button, button_state, .. }` and never builds
one, so no call site changes.

The other items Quill calls have the signatures they had in 0.28: the builder,
`set_icon`, `set_icon_templated`, `set_tooltip`, `rect`, `ns_status_item` (macOS)
and `with_menu_on_left_click`. `diff` of the two sources shows no other change.
muda stays at 0.22.3.

`windows-sys` is still `>=0.60, <=0.61`, so `HELD_MAJORS["windows-sys"]` does not
change.

## How verified

On Linux, in a cloud container:

- `cargo fmt --check`, every `scripts/check-*.py`, and the file-size, hotspot,
  app-name and parity-fragment checks: clean.
- `cargo clippy --all-targets -- -D warnings` with `--no-default-features` and with
  `--features demo-capture`: clean.
- The same with `--features ui` fails, and not because of this change. The UI tests
  need `gpui-kit/test-support`, which only `demo-capture` turns on, and without it
  three items in `bot_stream_demo.rs` and `video_player/mod.rs` are unused. CI does
  not run that combination.
- `cargo test --no-default-features`: the library's 9,660 tests and every
  integration test pass.
- The CI launch smoke (`scripts/ci-launch-smoke.sh`, idle limit 0.5 wakeups a second): passes.
- UI library (`demo-capture`, under Xvfb): 9,716 pass, among them the
  `dbus_header` tests and the new token test in `tray_sni.rs`.
- UI tests (`cargo nextest`, under Xvfb): 5,678 pass.
- `cargo deny check` (0.20.2): advisories, bans, licenses and sources are ok.
  `THIRD_PARTY_LICENSES.md` is regenerated with cargo-about 0.9.2.
- `test_deps_watch.py`: 18 pass.
- The tray on a real bus (`dbus-run-session`, a stand-in tray host, a throwaway
  program that drove `TrayState`). It gives up without a host, registers, and
  answers 2 seconds after its registering thread ended. The token arrives from
  the icon and from the menu, a click without one takes 22 ms, the unread count
  is published, and hiding takes the item off the bus. The real `quill` under
  Xvfb registered with that host and took its click.
- macOS and Windows: `mod backend` of `src/tray/mod.rs`, copied verbatim into a
  scratch crate with stand-ins for the rest of Quill, passes `cargo check` against
  tray-icon 0.29.0 for `aarch64-apple-darwin` and `x86_64-pc-windows-msvc`.

Not checked: a full macOS or Windows build of Quill, their trays while running,
and a real Wayland compositor accepting the token (GNOME with AppIndicator, KDE).
