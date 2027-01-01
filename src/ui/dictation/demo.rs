//! Screenshot demos of dictation: the live text over the recording bar,
//! while speaking and paused, and the Dictation page. No model, microphone
//! or network: the recognizer says what it is told.
#![deny(clippy::indexing_slicing)]

use super::Shelf;
use super::live::LiveText;
use crate::ui::app::QuillApp;
use crate::ui::recording_state::{CaptureFor, CaptureMedia};
use crate::ui::screenshot_demo::{DemoSpec, register_demos};
use gpui_kit::{Context, Window};
use quill::dictation::catalog::{Installed, Kind, ListedModel, ListedModels};
use quill::dictation::worker::{Choice, KnownBy, Output, Recognizer, Stage};
use quill::ids::{ChatId, FileId};
use quill::settings_catalog::Page;
use quill::state::Session;
use quill::telegram::envelope::{LocalFileState, ParsedFile};
use quill::voice::VoiceCapture;

const SPOKEN: &str = "Hey! Running ten minutes late, see you at the café near the station. \
                      Could you order me an espresso and something with almonds?";
/// A right-to-left text.
const SPOKEN_ARABIC: &str = "مرحبا! سأتأخر عشر دقائق، أراك في المقهى القريب من المحطة.";

fn file(number: i32, id: &str, size: i64) -> ParsedFile {
    ParsedFile {
        id: FileId(number),
        size,
        expected_size: size,
        remote_unique_id: id.into(),
        local: LocalFileState::Absent { can_download: true },
    }
}

/// A list like Telegram's, with a few of its languages.
pub(super) fn listed() -> ListedModels {
    let model = |number, id: &str, codes: &[&str], size| ListedModel {
        file: file(number, id, size),
        language_codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        version: 7,
    };
    ListedModels {
        models: vec![
            model(7_001, "en-ru-uk", &["en", "ru", "uk"], 33_400_935),
            model(7_002, "es-it-pt", &["es", "it", "pt"], 32_201_841),
            model(7_003, "uz", &["uz-Latn", "uz-Cyrl"], 34_192_850),
            model(7_004, "ar", &["ar"], 31_288_207),
        ],
        voice_activity: Some(file(7_005, "vad", 1_936_861)),
        language_detection: Some(file(7_006, "lid", 3_873_157)),
        paragraph_splitting: Some(file(7_007, "par", 714_848)),
    }
}

pub(super) fn offer_models(session: &mut Session) {
    session.media.speech.set_demo(&listed());
}

pub(super) fn installed(id: &str, kind: Kind, codes: &[&str]) -> Installed {
    Installed {
        id: id.into(),
        kind,
        codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        version: 7,
        download_size: 33_400_935,
        name: format!("{id}.model"),
        size: 1,
        sha256: String::new(),
    }
}

impl QuillApp {
    pub(super) fn seed_dictation(&mut self) {
        if let Some(session) = self.main_demo_mut() {
            offer_models(session);
        }
        self.preferences.dictation.shelf = Shelf::Read(vec![
            installed("vad", Kind::Voice, &[]),
            installed("lid", Kind::Language, &[]),
            installed("par", Kind::Paragraphs, &[]),
            installed("en-ru-uk", Kind::Speech, &["en", "ru", "uk"]),
        ]);
    }

    fn demo_live_text(&mut self, text: &str, language: &str) {
        self.seed_dictation();
        let Some((account, chat)) = self
            .main_session()
            .and_then(|session| Some((session.id, session.open_chat_id()?)))
        else {
            return;
        };
        let bars = vec![4, 16, 28, 12, 8, 20, 6, 18, 10, 24, 8, 14, 22, 9, 17, 5];
        self.hold_capture(
            CaptureMedia::Voice(VoiceCapture::preview(
                crate::ui::demo::demo_media_allowlist().join("demo-voice.ogg"),
                7,
                bars,
            )),
            CaptureFor::Message,
        );
        self.recording
            .set_live_text(demo_text(text, language, account, chat));
    }
}

fn demo_text(text: &str, language: &str, account: quill::ids::AccountId, chat: ChatId) -> LiveText {
    let recognizer = Recognizer::idle(Choice::Picked(language.into()), Default::default());
    recognizer.say(Output::of(
        text,
        language,
        KnownBy::Speech,
        Stage::Listening,
    ));
    LiveText::of_recognizer(recognizer, account, Some(chat))
}

fn speaking(app: &mut QuillApp, _: &mut Window, _: &mut Context<QuillApp>) {
    app.demo_live_text(SPOKEN, "en");
}

fn arabic(app: &mut QuillApp, _: &mut Window, _: &mut Context<QuillApp>) {
    app.demo_live_text(SPOKEN_ARABIC, "ar");
}

fn paused(app: &mut QuillApp, _: &mut Window, cx: &mut Context<QuillApp>) {
    app.demo_live_text(SPOKEN, "en");
    app.toggle_record_pause(cx);
}

fn settings(app: &mut QuillApp, _: &mut Window, cx: &mut Context<QuillApp>) {
    app.seed_dictation();
    app.open_settings(Some(Page::Dictation), cx);
}

register_demos! {
    DemoSpec::chats(
        "ready-dictation-live",
        "screenshot demo — dictation while recording",
    )
    .setup(speaking),
    DemoSpec::chats(
        "ready-dictation-live-rtl",
        "screenshot demo — dictation of a right-to-left language",
    )
    .setup(arabic),
    DemoSpec::chats(
        "ready-dictation-paused",
        "screenshot demo — dictated text of a paused recording",
    )
    .setup(paused),
    DemoSpec::chats(
        "ready-settings-dictation",
        "screenshot demo — settings, Dictation",
    )
    .setup(settings),
}
