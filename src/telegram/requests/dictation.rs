//! On-device speech recognition models.
use crate::ids::RequestId;
use serde_json::json;

/// `getSpeechRecognitionModels` for the library version built in. Response
/// is `speechRecognitionModels`.
pub fn get_speech_recognition_models(extra: RequestId, version: i32) -> String {
    json!({
        "@type": "getSpeechRecognitionModels",
        "@extra": extra.as_extra(),
        "version": version,
    })
    .to_string()
}
