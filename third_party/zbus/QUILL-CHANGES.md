# Changes made by the Quill project

This directory is zbus 5.19.0 from crates.io (MIT), the D-Bus library that
ksni, accesskit_unix, atspi, ashpd 0.13 and Quill itself use on Linux, used
through `[patch.crates-io]` in Quill's `Cargo.toml`. Commit `13a21338a` added the
unmodified registry copy (without `.cargo_vcs_info.json` and
`Cargo.toml.orig`), so `git diff 13a21338a -- third_party/zbus` shows every
change. Changed code is marked `QUILL`. The package's sha256 is
`5db4be7c075cb421e4b7ee645541604239bd243ba7c357511f4ff3a74b555907`.

It goes away when all of these are on zbus 6, or when a fixed 5.x exists.

## Changes

RUSTSEC-2026-0724: the D-Bus specification asks that header fields and flags
which a program does not know are ignored. 5.19.0 refuses the message, and the
reader stops at the first message it cannot read, so one such message from any
peer cut the program off from the bus. The two places:

- `src/message/field_code.rs`, read in `src/message/fields.rs`: `FieldCode`
  has the codes 1 to 9 and reads any other as an error. It now has `Unknown`
  for the others, whose value is read and dropped, and `Invalid` for 0, which
  the specification rules out and which stays an error.
- `src/message/header.rs`: the flags of `PrimaryHeader` are read by
  `BitFlags`, which refuses unknown bits. They are now dropped.

The value of an unknown field (`Skip` in `fields.rs`) is checked as any other
value, so one that is cut short or malformed is still an error. The exception
is a file descriptor, whose index is not looked up: a wrong index in a field
nobody knows would else cut the connection as before. zbus 6.9.0 does the same.

What zbus writes did not change. The idea is upstream's
(https://github.com/z-galaxy/zbus/pull/2251, in zbus 6.9.0, MIT); the code is
not, as zbus 6 has another parser.

A message of an unknown type is still an error, as it is in zbus 6.9.0.

Tests: `src/dbus_header_tests.rs` in Quill, over a socket pair and without a
bus. All but the one for malformed fields fail with the unmodified crate.
