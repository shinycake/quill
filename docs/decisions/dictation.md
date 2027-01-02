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

## Into the message field

Not in Telegram Desktop, which dictates only into a voice message. The button
beside the field (and Cmd/Ctrl+Shift+J) starts and stops it. What is said stands
in the field as if it were typed: at the caret or in place of the selection, one
undo step per dictation, in the draft like any text.

- **Whose words.** `FieldWords` (`src/dictation/field.rs`) knows which bytes are
  this dictation's. Words may still change until they settle and are drawn
  paler; what the person edited by hand is never rewritten. Typing goes on
  meanwhile, and the next words follow the caret.
- **Where it belongs.** `Dictation` is held by the chat's view. Another chat,
  topic or account, a closed window, or a call ends it, and the words stay in
  that chat's draft. One microphone is open in the whole app; a dictation and a
  recording never run together.
- **When it stops.** The button, Escape, Send (which waits up to five seconds
  for the last words and sends once), 30 seconds without a new word, ten
  minutes of audio, or the computer waking from sleep (a gap of more than five
  seconds in the samples). Closing the main window to the tray and Quill's own
  Minimize stop it. Neither GPUI nor the systems tell Quill of a window
  minimized from outside (the title bar of macOS, the taskbar): there the 30
  quiet seconds end it.
- **The audio** is kept in memory, at most ten minutes (19 MB), so that the
  language can be changed afterwards. It is never written to disk and goes with
  the message, the chat or the next dictation.

Not offered where there is no such field: a caption in the send box (its field
belongs to a dialog with its own state, so it needs a `Dictation` of its own and
that dialog in the list of places that end it), the rich text editor, replies to
stories.

## Languages

Only the person's own: those of their keyboards (the current one first), of
Quill and of the system, and what they added in Settings, less what they
removed. Detection runs among these, because among all of Telegram's it took the
wrong one for about a quarter of 75 recordings after two seconds, and for three
of 75 against English alone (the owner's measurements). It starts with the
language last spoken in that chat. The language shown is a button: picking
another recognizes the whole dictation again in it, and no detection changes it
after that. A language that is heard and has no model is offered for download
while the dictation goes on. Linux has no common way to ask for the keyboards'
languages, so there it is Quill's and the system's.

There is no "Auto-Detect" switch as in Telegram Desktop: one language is that.

## Models

Silero VAD, tinylid and tinypar are shipped in the program
(`assets/speech`, 6.5 MB packed), so that only the speech model of a language is
downloaded, about 30 MB. They are unpacked once there is a speech model. A helper
in Telegram's list of exactly the shipped one's download size is the shipped one;
any other size is a newer one, is downloaded and takes its place once it is
checked. This assumes Telegram serves the files of tinyasr's repository.

The first press of the button shows the languages and their size, each of which
can be left out, and one button that downloads them.

## The microphone

Before recording, dictating or calling, Quill asks the system whether it may use
the microphone. A refusal is said at the field with a button to the system's
setting, and is checked again when the window comes back. "No microphone" and
"another program uses it" have their own words. Calls gain the better errors;
round video and calls keep their own place for the notice.

## Cost

On an Intel Xeon at 2.3 GHz, release build: a model loads in 0.15 to 0.27 s,
takes 60 to 76 MB once loaded and up to 126 MB at its peak. Live speech takes 33
to 57% of one core with AVX and about 106% with SSE2 alone: a processor without
AVX may fall behind, and the words then come later. Telling the language takes
0.05 to 0.6 s. The models are let go while nobody speaks.

## What covers the rules

| Rule | Tests |
| --- | --- |
| Words as typed, selection, one undo, hand edits kept | `dictation::field`, `ui::dictation::words_tests`, `gpui-base` `input::base` |
| Ends with its chat, window, account; never in another chat | `ui::dictation::words_tests` |
| The person's languages, memory per chat, change afterwards | `dictation::prefs`, `dictation::worker`, `words_tests` |
| Models: download, damage, no space, shipped helpers | `dictation::store`, `dictation::catalog`, `dictation::bundled`, `ui::dictation::tests` |
| A fault ends the recognition, not the app | `dictation::worker`, `ui::dictation::tests` |
| Microphone refused, missing, taken | `ui::mic_notice_tests` |
| AI only when pressed, never in secret chats, nothing while off | `ui::ai_compose::touch_up_tests`, `connect::tests::ai_tools` (secret chats) |
| Received voice messages | `dictation::transcript`, `ui::dictation::hearing_tests` |
| Real speech in two languages | `dictation::speech_tests`, `ui::dictation::speech_field_tests` (ignored: they need models) |
