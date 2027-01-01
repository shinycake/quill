# Speech samples

Mono, 16 kHz, 16-bit, 6.5 s each, cut from LibriVox readings. LibriVox puts its
recordings in the public domain (Public Domain Mark 1.0 on the archive.org
pages below), and both books are out of copyright.

| File | Heard | From |
|---|---|---|
| `en.wav` | "Another method of preventing crimes is to reward virtue. Upon this subject..." | Beccaria, *An Essay on Crimes and Punishments*, section 46, 19.6 s to 26.1 s of the mp3, `archive.org/details/essay_on_crimes_and_punishments_1409_librivox` |
| `it.wav` | "...Gloriavasi la gente nel vedere un tanto ardire, ma un leon..." | La Fontaine, *Favole*, book 3, fable 10, 20.0 s to 26.5 s, `archive.org/details/favole_di_la_fontaine_03_pf_librivox` |

`src/dictation/speech_tests.rs` reads them. The models it needs are not in the
repository: `scripts/fetch-speech-test-models.sh` downloads them.
