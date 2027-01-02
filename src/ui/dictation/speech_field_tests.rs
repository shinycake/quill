//! Real speech through the real models into the real message field, and a
//! real voice message file turned into text.
//!
//! The models are some 40 MB and not in the repository, so these tests are
//! `#[ignore]`d and the normal run stays offline:
//!
//! ```text
//! bash scripts/fetch-speech-test-models.sh
//! cargo test --features demo-capture --bin quill speech_field -- --ignored
//! ```
use super::tests::{Rig, english};
use gpui_kit::TestAppContext;
use quill::dictation::engine::{CheckedFile, IdentifierFiles, ModelFiles, TinyAsr, sha256_of};
use quill::dictation::worker::{Choice, Library, Output, Recognizer, Stage};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// One at a time: a recognition thread wakes every window of the process,
/// and a test's scheduler takes no wake-up from another test's thread.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn checked(name: &str) -> CheckedFile {
    let folder = std::env::var_os("QUILL_SPEECH_MODELS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("target/speech-models"),
        PathBuf::from,
    );
    let path = folder.join(name);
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
    let files = |base: &str| ModelFiles {
        code: base.into(),
        speech: speech.clone(),
        voice: voice.clone(),
        paragraphs: paragraphs.clone(),
    };
    Arc::new(Library {
        models: ["en", "it"]
            .map(|base| (base.to_owned(), files(base)))
            .into(),
        identifier: Some(IdentifierFiles {
            language: checked("tinylid.bin"),
            voice,
        }),
    })
}

/// All that the recognizer said about `name`, in order. The file is read as
/// a voice message's is; the recognition runs on its own thread, and the
/// window is told afterwards, on the test's.
fn said(name: &str) -> Vec<Output> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/speech");
    let samples =
        crate::ui::audio::speech_samples(&path.join(name), &AtomicBool::new(false)).unwrap();
    let choice = Choice::Auto {
        candidates: vec!["en".into(), "it".into()],
        start: "en".into(),
    };
    let recognizer = Recognizer::start(Arc::new(TinyAsr), choice, library(), || {}).unwrap();
    recognizer.hear_all(samples, false);
    let mut said: Vec<Output> = Vec::new();
    loop {
        let output = recognizer.output();
        let over = !matches!(output.stage, Stage::Listening | Stage::CatchingUp);
        if said.last() != Some(&output) {
            said.push(output);
        }
        if over {
            return said;
        }
        std::thread::yield_now();
    }
}

fn dictated(cx: &mut TestAppContext, name: &str) -> (String, String) {
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let said = said(name);
    let last = said.last().cloned().expect("something was said");
    assert_eq!(last.stage, Stage::Settled);
    let mut rig = Rig::new(cx, english());
    rig.set_field("First: ", 7..7);
    rig.dictate();
    for output in said {
        rig.hear_output(output);
    }
    (rig.composer().to_lowercase(), last.language)
}

#[gpui_kit::test]
#[ignore = "needs the speech models: scripts/fetch-speech-test-models.sh"]
fn english_speech_ends_in_the_message_field(cx: &mut TestAppContext) {
    let (field, language) = dictated(cx, "en.wav");
    assert_eq!(language, "en");
    assert!(field.starts_with("first: "), "{field}");
    assert!(
        field.contains("another method of preventing crimes is to reward virtue"),
        "{field}"
    );
}

#[gpui_kit::test]
#[ignore = "needs the speech models: scripts/fetch-speech-test-models.sh"]
fn italian_speech_ends_in_the_message_field(cx: &mut TestAppContext) {
    let (field, language) = dictated(cx, "it.wav");
    assert_eq!(language, "it");
    assert!(field.starts_with("first: "), "{field}");
    assert!(
        field.contains("la gente nel vedere un tanto ardire"),
        "{field}"
    );
}
