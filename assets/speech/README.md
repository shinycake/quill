# Speech helpers shipped with Quill

Every dictation needs these three, whatever its language, so they are part of
the program and work offline. The speech model of each language comes from
Telegram on first use. `src/dictation/bundled.rs` unpacks them into the app's
`speech` folder and checks each by its SHA-256.

| File | What it does | From | Licence |
|---|---|---|---|
| `voice.gz` | tells speech from silence | [Silero VAD](https://github.com/snakers4/silero-vad), as in tinyasr | MIT |
| `language.gz` | tells the language | tinylid, in [tinyasr](https://github.com/dkaraush/tinyasr) | Apache-2.0 |
| `paragraphs.gz` | puts paragraph breaks | tinypar, in tinyasr | Apache-2.0 |

They are the files of tinyasr's `models` folder at the commit vendored in
`third_party/tinyasr`, packed again with `gzip -9n`.
