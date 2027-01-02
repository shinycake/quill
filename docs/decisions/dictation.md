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
- The change of license covers code that others contributed while it was GPL.
  `git blame` at `ded454fb` shows three of them. Bruno Gonçalves wrote 211 lines
  of `src/kernels.rs` and agreed in public in the project's issue 143 on
  31 December 2026. Eduard Kuzmenko's are files of the web demo, which is not
  copied. Sergiy Miletskyi's is the `repository` line of `Cargo.toml`, which
  Quill replaced with its own.
- **What the models learned from.** YODAS v3 (ESPnet, CC BY 3.0), says its
  README; `THIRD_PARTY.md`, which the app shows, names it.

### What was read for

No network, no processes, no files but the ones it is given (and Linux's
`/proc` and `/sys` for core counts). It reads these environment variables, all
switches for its developers that only change speed, memory or how a result is
searched: `MAX_SYMBOLS`, `TINYASR_NOTRIM`, `TINYASR_LAG`, `INT8_DOT`,
`TINYASR_KERNEL`, `TINYASR_INT8`, `TINYASR_X86` and `TINYASR_INT_X86`. Quill
sets none of them; who can set them for Quill can already run anything. `unsafe` is confined to the vector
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

**What protects a model file.** Telegram gives no SHA-256 of it. A download is
checked by its length and by gzip's own checksum, which find damage and not
intent: that it is Telegram's file rests on Telegram's connection. The SHA-256
is taken when the file is unpacked and checked, with the length, before every
load, so what is loaded is what was installed. The three shipped helpers have
theirs in the program.

80 models damaged on purpose (cut short, bits flipped in the header and the
weights) were refused or ran without a panic.

### Its security report (issue 176)

A static review by an outsider, which nobody has confirmed. Compared on
2 January 2027 with what Quill calls. Limits are on Quill's side; the library's
sources are unmodified.

| Point | For Quill |
| --- | --- |
| 1. `tinylid_log_mel` writes past its buffer | In the C API, which is not compiled in (`c-api` is off). |
| 2. A panic ends the host | The library's `panic = "abort"` is a dependency's profile, which Cargo ignores. Its thread unwinds and the recognition ends, not Quill. |
| 3. A language model with a zero dimension | Refused before the library sees it (`has_dimensions`). An answer that is no number is no answer. |
| 4. Memory for a tensor before its size is checked | Speech models are read from the file, the three helpers from bytes. Either way a tensor must lie inside the file, whose real length and SHA-256 are checked before; a speech model has at most 128 MB, a helper 16 MB. |
| 5. The joiner's rows copied for every language | `model_file` adds them up from the header and refuses more than 64 million weights (256 MB as floats). The largest published model (nl-sv-no-da-is-af) has 13 million. |
| 6. Context phrases | Never passed: every session is made with `Default::default()`. |
| 7. Silence is kept | It was: 64 KB a second, 305 MB over the loaded model after 82 minutes (peak 371 MB). After a minute without a new word the worker starts a new session, which hears the last two seconds again: 18 MB after 82 minutes (peak 76 MB). It was not decoded again in one go: speech after 30 silent minutes took no longer than after one. |
| 8. `Transcription::push` has no backpressure | Not used. Quill gives a `Session` 0.32 s at a time and keeps the audio itself: ten minutes of a recording (19 MB), 82 of a received message (157 MB). |
| 9. Lifetimes in the C API | Not compiled in. |
| Samples that are no numbers | Cannot occur: all audio is 16-bit integers until it is handed over. |
| Weights that are no numbers | Refused in speech models (`model_file` reads every float and scale). |
| The stream's own state | `left_context` times the layers' inputs, at most 64 million numbers; 11 million in the largest. At most 512 frames of context and 128 of a chunk; published ones have 128 and 32. |
| Every language's letters compared with every other's | At most 64 languages (12 in the largest) and 256 KB of text settings (10 KB). |
| The paragraph model grows eightfold | 128 MB at the limit of a helper's file. |
| Beam width, number of threads | The defaults, and no pool. |
| Web downloads | Not part of Quill. |

What the worst file that passes could make the library hold, as computed from
these limits and its sources (a file like that was not made):

| Part | Limit | Largest published | At the limit |
| --- | --- | --- | --- |
| Weights, all as floats | 150 million | 76 million (zh) | 600 MB |
| The joiner's rows, copied | 64 million | 13 million (nl-sv-no-da-is-af) | 256 MB |
| A stream's state | 64 million | 11 million (en-es-it-pt) | 256 MB |
| The attention table: heads times the square of the frames decoded at once | 6 heads at full rate, 4,500 frames | 4 heads, some 1,200 frames | 490 MB |
| Rows a layer works on, several at a time | 3,072 numbers a frame | 2,048 (zh) | 55 MB each, some 500 MB |

Together about 2.1 GB. Loading itself holds three copies of one tensor, which
has at most 16 million weights (7.4 million in zh) and is over before the rest
begins. A row takes in at most 12,288 numbers (7,936 in zh). The two tensors
with a row for every word piece may have 65,536 rows (14,368 in zh); nothing
works on all of them for every frame. The numbers of published models are from
the tensor tables of all 37 in tinyasr's list (2 January 2027).

4,500 frames are 90 seconds. The library cuts what it decodes again at the end
of a sentence or after 20 seconds, but not where a model keeps rewriting one
word. After 90 seconds without a final word the worker makes the cut: the words
so far are final and a new session goes on.

Zeros, faint noise, or one sentence and then silence take about 1/40 of their
length, as fast at the end as at the beginning: 15 s for ten minutes, 119 s for
82. Unbroken speech takes 1/2.3 of its length on one core (120 s in 52 s) and
the recognizer does not grow with it (14 MB over the loaded model), so the
longest received message takes about 36 minutes. One is heard at a time, and it
can be cancelled. Measured with the library and the models alone (release build,
an Intel Xeon at 2.3 GHz).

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
  topic or account, a closed window, an edit that begins or ends, or a call ends
  it, and the words stay in that chat's draft. One microphone is open in the whole app; a dictation and a
  recording never run together.
- **When it stops.** The button, Escape, Send (which waits up to five seconds
  for the last words and sends once), 30 seconds without a new word, ten
  minutes of audio, or the computer waking from sleep (a gap of more than five
  seconds in the samples). Closing the main window to the tray, Quill's own
  Minimize and Cmd+H stop it. Neither GPUI nor the systems tell Quill of a window
  minimized from outside (the title bar of macOS, the taskbar): there the 30
  quiet seconds end it.
- **A Send that waits** (`src/ui/dictation/leaving.rs`). When the chat, topic,
  account or window is left, or an edit, another reply target or another draft
  takes the field, what is visible goes at that moment to where it was meant,
  once. A Save saves its own message, or is called back by closing the edit.
  Whatever sets the field's text, its reply, edit or suggestion asks
  `send_waiting_words_in` first and then `leave_field_pieces`, which ends a
  dictation and AI's rewrite; where the Send did not go, the field keeps it. An
  automatic AI style is not waited for: the text goes as it is written. What
  cannot go without a question or a wait (slow mode, a paid message, files
  beside the text, no rights) stays in that chat's draft, and a note names the
  chat. So does the rare case of a chat that is replaced by the reducer itself
  (the answer to "Message" on a person never written to).
- **In a narrow window** the field gets a line of its own, with all its buttons
  under it, once less than 220 points would be left beside them, gaps counted.
  This depends on the window and the chat, never on the text, so the first
  letter moves nothing. In a group with attach, emoji, format, AI, dictation and
  Send that is, in Classic, below 490 points of window and from 620 to 780
  (beside the chat list), or 690 to 850 with the folders at the left; in
  Floating, whose row ends at its own card, only below 490. The place kept free
  for the AI button goes while the dictation row, which has the same tools, is
  shown.
- **Spelling marks** come once words settled. **The AI button's hint** stands
  above the field and its buttons.
- **In the background** Floating's rows follow a growing field at once: their
  glide gets no frames there and stayed one step behind.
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
of 75 against English alone (our measurements). It starts with the
language last spoken in that chat. The language shown is a button: picking
another recognizes the whole dictation again in it, and no detection changes it
after that. A language that is heard and has no model is offered for download
while the dictation goes on. Linux has no common way to ask for the keyboards'
languages, so there it is Quill's and the system's.

Codes are the models' own (`no-Bokmål` with its å). A system's `nb`, `nn`, `iw`,
`in`, `ckb`, `kmr` and `cmn` are brought to them, and a language with variants
starts in that of the keyboard (Nynorsk, traditional Chinese, Cyrillic Uzbek)
until another is picked. An Arabic region is no choice of a dialect.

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
"another program uses it" have their own words. An open microphone that
delivers nothing for eight seconds is called missing but stays open: a wireless
one may take that long, and its first sound takes the message back. Calls gain the better errors;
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
| A waiting Send goes once, on each way out | `ui::dictation::leaving_tests` |
| Narrow windows, the hint, spelling marks, the background | `ui::dictation::field_look_tests` |
| Every published code is accepted, named and found | `dictation::catalog` |
| The person's languages, memory per chat, change afterwards | `dictation::prefs`, `dictation::worker`, `words_tests` |
| Models: download, damage, no space, shipped helpers | `dictation::store`, `dictation::catalog`, `dictation::bundled`, `ui::dictation::tests` |
| A fault ends the recognition, not the app | `dictation::worker`, `ui::dictation::tests` |
| Microphone refused, missing, slow, taken | `ui::mic_notice_tests`, `dictation::mic`, `words_tests` |
| AI only when pressed, never in secret chats, nothing while off | `ui::ai_compose::touch_up_tests`, `connect::tests::ai_tools` (secret chats) |
| Received voice messages | `dictation::transcript`, `ui::dictation::hearing_tests` |
| Real speech in two languages | `dictation::speech_tests`, `ui::dictation::speech_field_tests` (ignored: they need models) |
