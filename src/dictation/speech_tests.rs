//! Real speech through the real library.
//!
//! The models are some 40 MB and are not in the repository, so these tests
//! are `#[ignore]`d and the normal run stays offline. To run them:
//!
//! ```text
//! bash scripts/fetch-speech-test-models.sh
//! cargo test --no-default-features --lib dictation::speech -- --ignored
//! ```
#![cfg(not(target_arch = "wasm32"))]

use super::engine::{CheckedFile, IdentifierFiles, ModelFiles, TinyAsr, sha256_of};
use super::worker::{Choice, KnownBy, Library, Output, Recognizer, Stage};
use crate::wake::DICTATION;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn models_dir() -> PathBuf {
    std::env::var_os("QUILL_SPEECH_MODELS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("target/speech-models"),
        PathBuf::from,
    )
}

fn checked(name: &str) -> CheckedFile {
    let path = models_dir().join(name);
    let mut file = std::fs::File::open(&path)
        .unwrap_or_else(|_| panic!("no {name}: run scripts/fetch-speech-test-models.sh first"));
    CheckedFile {
        size: file.metadata().unwrap().len(),
        sha256: sha256_of(&mut file).unwrap(),
        path,
    }
}

fn library() -> Arc<Library> {
    let voice = checked("silero_vad.onnx");
    let speech = checked("en-es-it-pt.tzf");
    let paragraphs = Some(checked("tinypar.tpar"));
    Arc::new(Library {
        models: ["en", "es", "it", "pt"]
            .into_iter()
            .map(|base| {
                let files = ModelFiles {
                    code: base.into(),
                    speech: speech.clone(),
                    voice: voice.clone(),
                    paragraphs: paragraphs.clone(),
                };
                (base.to_owned(), files)
            })
            .collect(),
        identifier: Some(IdentifierFiles {
            language: checked("tinylid.bin"),
            voice,
        }),
    })
}

/// 48 kHz, as the recorder hands it over.
fn speech(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/speech");
    let wav = std::fs::read(path.join(name)).unwrap();
    let data = wav.windows(4).position(|tag| tag == b"data").unwrap() + 8;
    let pcm: Vec<f32> = wav[data..]
        .as_chunks()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.0)
        .collect();
    let mut out = Vec::new();
    crate::resample::Resampler::new(16_000, 48_000).process(&pcm, &mut out);
    out
}

/// Recognize `name` on the real thread; returns once the text settled.
fn recognize(name: &str) -> Output {
    recognize_pcm(&speech(name))
}

fn recognize_pcm(pcm: &[f32]) -> Output {
    let choice = Choice::Auto {
        candidates: vec!["en".into(), "it".into(), "es".into()],
        start: "en".into(),
    };
    let recognizer = Recognizer::start(Arc::new(TinyAsr), choice, library(), || {}).unwrap();
    let mut tap = recognizer.tap(48_000);
    for chunk in pcm.chunks(480) {
        tap.push(chunk);
    }
    recognizer.end_stretch();
    futures_lite::future::block_on(async {
        loop {
            let seen = DICTATION.epoch();
            let output = recognizer.output();
            if !matches!(output.stage, Stage::Listening | Stage::CatchingUp) {
                return output;
            }
            DICTATION.wait_since(seen).await;
        }
    })
}

#[test]
#[ignore = "needs the speech models: scripts/fetch-speech-test-models.sh"]
fn english_speech_is_recognized() {
    let output = recognize("en.wav");
    assert_eq!(output.stage, Stage::Settled);
    assert_eq!(output.language, "en");
    let text = output.words.text().to_lowercase();
    assert!(
        text.contains("another method of preventing crimes is to reward virtue"),
        "{text}"
    );
}

#[test]
#[ignore = "needs the speech models: scripts/fetch-speech-test-models.sh"]
fn italian_speech_is_told_from_english_and_recognized() {
    let output = recognize("it.wav");
    assert_eq!(output.stage, Stage::Settled);
    assert_eq!(output.language, "it");
    assert_eq!(output.known, KnownBy::Speech);
    let text = output.words.text().to_lowercase();
    assert!(
        text.contains("la gente nel vedere un tanto ardire"),
        "{text}"
    );
}

#[test]
#[ignore = "needs the speech models: scripts/fetch-speech-test-models.sh"]
fn speech_on_both_sides_of_a_long_silence_is_recognized() {
    let sentence = speech("en.wav");
    let mut pcm = sentence.clone();
    pcm.extend(std::iter::repeat_n(0.0, 150 * 48_000));
    pcm.extend(&sentence);
    let text = recognize_pcm(&pcm).words.text().to_lowercase();
    let said = "another method of preventing crimes is to reward virtue";
    assert_eq!(text.matches(said).count(), 2, "{text}");
}

#[test]
fn the_library_reads_the_version_asked_for() {
    assert_eq!(
        u32::try_from(super::LIBRARY_VERSION),
        Ok(tinyasr::version())
    );
}
