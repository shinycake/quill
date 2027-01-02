# Changes made by the Quill project

This directory is tinyasr (Apache-2.0, github.com/dkaraush/tinyasr) at commit
`ded454fb883c967cbb970a866170ada4b7f85fc9`: `src/`, `Cargo.toml`, `LICENSE`
and `README.md`. The models, the web demo and the C headers of that
repository are not copied. Commit `0b9d59e` added the files as published, so
`git diff 0b9d59e -- third_party/tinyasr` shows every change. Why this commit:
`docs/decisions/dictation.md`.

## Changes

`rustfmt.toml` is new: it keeps `cargo fmt --all` off the sources. `Cargo.toml`
names this commit as its `repository` in a line of our own instead of the
contributed one, no longer asks for a static library or sets a
release profile (Cargo ignores a dependency's profile and warns about it), is marked
`publish = false`, allows the one unused field, and keeps clippy's style,
complexity, suspicious and perf lints off the sources; its correctness lints
apply. The sources are unmodified.

## Updating

Copy the same four entries from a newer commit, check that `tinyasr::version()`
still equals `LIBRARY_VERSION` in `src/dictation/mod.rs` (raise it together,
it decides which models Telegram offers), and run the tests in
`src/dictation/speech_tests.rs`.
