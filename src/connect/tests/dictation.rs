//! The list of on-device speech models and its downloads.
use super::super::*;
use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::FileId;
use crate::platform::MemorySecretStore;
use crate::state::DownloadStatusView;
use crate::telegram::client::copy_and_parse;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

struct Rig {
    driver: ConnectDriver<Arc<RecordingSender>>,
    recorder: Arc<RecordingSender>,
    sink: Arc<dyn DiagnosticSink>,
    seq: AtomicU64,
}

impl Rig {
    fn new() -> Self {
        let (_, prepared) = prepared_tmp(&MemorySecretStore::new());
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let recorder = Arc::new(RecordingSender::new());
        let seq = AtomicU64::new(0);
        let driver = ready_driver(&recorder, prepared, &sink, &seq);
        Self {
            driver,
            recorder,
            sink,
            seq,
        }
    }

    fn ingest(&mut self, value: Value) {
        let owned = copy_and_parse(&value.to_string(), &self.seq, &self.sink).unwrap();
        self.driver.ingest(owned).unwrap();
    }

    fn allow(&mut self, on: bool) {
        self.ingest(
            json!({"@type": "updateOption", "name": "can_recognize_speech",
            "value": {"@type": "optionValueBoolean", "value": on}}),
        );
    }

    fn sent(&self, method: &str) -> usize {
        self.recorder
            .snapshot()
            .iter()
            .filter(|request| request.contains(&format!("\"{method}\"")))
            .count()
    }
}

fn document(id: i32, unique: &str) -> Value {
    json!({"@type": "document", "file_name": "m.gz", "mime_type": "application/gzip",
        "document": {"@type": "file", "id": id, "size": 1000, "expected_size": 1000,
            "local": {"@type": "localFile", "can_be_downloaded": true},
            "remote": {"@type": "remoteFile", "unique_id": unique}}})
}

#[test]
fn the_list_is_asked_for_only_when_allowed_and_once() {
    let mut rig = Rig::new();
    assert_eq!(rig.driver.refresh_speech_models().unwrap(), None);
    rig.allow(true);
    assert!(rig.driver.refresh_speech_models().unwrap().is_some());
    assert_eq!(
        rig.driver.refresh_speech_models().unwrap(),
        None,
        "on its way"
    );
    let request = sent_request(&rig.recorder, "getSpeechRecognitionModels");
    assert_eq!(request["version"], crate::dictation::LIBRARY_VERSION);
    rig.ingest(
        json!({"@type": "speechRecognitionModels", "@extra": request["@extra"],
        "models": [{"@type": "speechRecognitionModel", "document": document(5, "en-it"),
            "language_codes": ["en", "it"], "version": 7}],
        "voice_activity_detection_model": document(6, "vad"),
        "language_detection_model": null, "paragraph_splitting_model": null}),
    );
    assert_eq!(rig.driver.refresh_speech_models().unwrap(), None, "fresh");
    let speech = &rig.driver.session.media.speech;
    let offer = speech.catalog().unwrap().offer_for("it").unwrap();
    assert_eq!((offer.file, offer.size), (FileId(5), 1000));
    rig.allow(false);
    assert!(rig.driver.session.media.speech.catalog().is_none());
}

#[test]
fn a_refused_list_is_asked_for_again_later() {
    let mut rig = Rig::new();
    rig.allow(true);
    rig.driver.refresh_speech_models().unwrap();
    let request = sent_request(&rig.recorder, "getSpeechRecognitionModels");
    rig.ingest(
        json!({"@type": "error", "@extra": request["@extra"], "code": 500,
        "message": "INTERNAL"}),
    );
    assert!(rig.driver.session.media.speech.catalog().is_none());
    assert!(rig.driver.refresh_speech_models().unwrap().is_some());
}

#[test]
fn a_download_that_ended_is_sent_again_by_retry() {
    let mut rig = Rig::new();
    let file = FileId(5);
    rig.driver.download_speech_model(file).unwrap();
    rig.driver.download_speech_model(file).unwrap();
    assert_eq!(rig.sent("downloadFile"), 1, "one is enough");
    let request = sent_request(&rig.recorder, "downloadFile");
    rig.ingest(
        json!({"@type": "error", "@extra": request["@extra"], "code": 400,
        "message": "FILE_REFERENCE_EXPIRED"}),
    );
    let session = &rig.driver.session;
    assert!(session.media.downloads.is_stalled_auto(file.0));
    assert_ne!(
        session.media.downloads.status(file.0, &session.media.files),
        DownloadStatusView::Downloading
    );
    rig.driver.download_speech_model(file).unwrap();
    assert_eq!(rig.sent("downloadFile"), 2);
}
