# On-device dictation

A voice message being recorded turns into text on this computer, as in
Telegram Desktop 7.5, and can be sent as that text instead.

## The library

`third_party/tinyasr`, github.com/dkaraush/tinyasr at
`ded454fb883c967cbb970a866170ada4b7f85fc9` (29 December 2026).

- **Not the commit Telegram Desktop ships.** Its pin, `bd8e5990` (11 December),
  is GPL-3.0-or-later, and so is the crates.io release 0.1.0. Quill is MIT and
  `deny.toml` allows no GPL. `ded454fb` is the commit that changed the license
  to Apache-2.0, so it is the nearest one Quill may ship. It also holds
  tinylid, which was a separate GPL project before.
- **Not a newer one.** The dozen fixes after it were merged within hours on
  1 January 2027. On the same three recordings (English, Italian, Russian)
  both gave near identical text.
- **Vendored.** The repository carries a gigabyte of models, and every Cargo
  checkout of it would fetch them. The sources are unmodified.
- The change of license covers code that a few others contributed while it was
  GPL. The maintainer made it in public; whether everyone agreed cannot be
  seen from the repository.

### What was read for

No network, no processes, no files but the ones it is given (and Linux's
`/proc` and `/sys` for core counts). `unsafe` is confined to the vector
kernels, the thread pool and the C API, which is not compiled in. It contains
`unwrap`s, an `expect` and an `unreachable!`, and indexes freely.

### A fault in it

It runs on its own thread, one per recording, under `spawn_guarded`. The
release profile sets no `panic`, so it unwinds and the guard works; tinyasr's
own `panic = "abort"` is a dependency's profile, which Cargo ignores. No lock
is held while it works, so none is poisoned. The recording goes on without
text. Its thread pool stays off: a panic there would be filed as a crash of
Quill, and four threads cut the wait by a third for half as much processor
time again.

Model files are checked by length and SHA-256 before every load. 80 models
damaged on purpose (cut short, bits flipped in the header and the weights)
were refused or ran without a panic, but a damaged size could still ask for
more memory than there is.

**Not covered:** running out of memory, a stack overflow, and a memory fault or
an illegal instruction in the vector kernels. Each of them ends the process, as
it would in any other library linked into it. Only a helper process would
contain them.

### Processors

x86-64 is chosen at run time: AVX-512, AVX2, AVX, else SSE2, which every x86-64
processor has. ARM uses NEON, with dotprod and i8mm where they are.
