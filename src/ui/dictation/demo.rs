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
use quill::dictation::mic::FieldMic;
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

/// Hebrew with English words in it.
const SPOKEN_HEBREW: &str = "אני מגיע בעוד עשר דקות, תזמין לי espresso ליד ה-station בבקשה.";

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
            model(7_008, "he", &["he"], 30_402_116),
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
            installed("he", Kind::Speech, &["he"]),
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

/// Words in the field of the open chat: `settled` of them are final.
fn in_field(
    app: &mut QuillApp,
    text: &str,
    language: &str,
    stage: Stage,
    window: &mut Window,
    cx: &mut Context<QuillApp>,
) {
    app.seed_dictation();
    app.preferences.dictation.ask_keyboards = || vec!["en-GB".into(), "he".into(), "ru".into()];
    app.preferences.dictation.start =
        std::sync::Arc::new(|choice, library| Ok(Recognizer::idle(choice, library)));
    app.recording.open_words = std::sync::Arc::new(|_| Ok(FieldMic::fixture(150)));
    app.composer.update(cx, |input, cx| input.focus(window, cx));
    app.toggle_dictation(cx);
    let output = Output::of(text, language, KnownBy::Speech, stage);
    // Said once the microphone is open.
    app.spawn_scoped(cx, async move |app, cx| {
        for _ in 0..40 {
            let said = app.update(cx, |app, _| {
                let words = app.words()?;
                words.recognizer.say(output.clone());
                Some(())
            });
            if !matches!(said, Ok(None)) {
                break;
            }
            cx.background_executor()
                .timer(std::time::Duration::from_millis(50))
                .await;
        }
    })
    .detach();
}

fn field_listening(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    app.composer.update(cx, |input, cx| {
        input.set_value("Hi Ann! ", window, cx);
        input.set_selected_range(8..8, cx);
    });
    in_field(app, SPOKEN, "en", Stage::Listening, window, cx);
}

fn field_selection(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    app.composer.update(cx, |input, cx| {
        input.set_value("See you at the old café tomorrow.", window, cx);
        input.set_selected_range(11..25, cx);
    });
    in_field(app, "", "en", Stage::Listening, window, cx);
}

fn field_mixed(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    in_field(app, SPOKEN_HEBREW, "he", Stage::Listening, window, cx);
}

fn field_missing(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    in_field(app, "Nos vemos", "en", Stage::Listening, window, cx);
    let mut output = Output::of("Nose vay moss", "en", KnownBy::Start, Stage::Listening);
    output.missing = Some("es".into());
    app.spawn_scoped(cx, async move |this, cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(400))
            .await;
        let _ = this.update(cx, |app, _| {
            if let Some(words) = app.words() {
                words.recognizer.say(output);
            }
        });
    })
    .detach();
}

fn field_enhanced(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    in_field(
        app,
        "um running ten minutes late see you their",
        "en",
        Stage::Settled,
        window,
        cx,
    );
    app.spawn_scoped_in(window, cx, async move |this, cx| {
        for step in 0..2 {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if step == 0 {
                    app.stop_dictation(cx);
                    return;
                }
                app.touch_up(quill::ai_compose::TouchUp::Enhance, window, cx);
                app.demo_touch_answer("Running ten minutes late. See you there.", window, cx);
            });
        }
    })
    .detach();
}

fn first_use(app: &mut QuillApp, _: &mut Window, cx: &mut Context<QuillApp>) {
    app.seed_dictation();
    app.preferences.dictation.ask_keyboards = || vec!["en-GB".into(), "ar".into(), "ru".into()];
    app.preferences.dictation.shelf = Shelf::Read(Vec::new());
    app.toggle_dictation(cx);
}

fn field_refused(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    use crate::ui::capture_access::{Access, System};
    app.recording.device_os.system = System::Mac;
    app.recording.device_os.access = std::sync::Arc::new(|_| Access::Denied);
    in_field(app, "", "en", Stage::Listening, window, cx);
}

/// Written by hand: the AI button and the dictation button side by side.
fn typed(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    app.seed_dictation();
    quill::ai_compose::prefs::update(|prefs| prefs.tooltip_hidden = true);
    app.composer.update(cx, |input, cx| {
        input.set_value(SPOKEN, window, cx);
        input.focus(window, cx);
    });
}

register_demos! {
    DemoSpec::chats(
        "ready-dictation-typed",
        "screenshot demo — a message with the AI and the dictation button",
    )
    .setup(typed),
    DemoSpec::chats(
        "ready-dictation-field",
        "screenshot demo — dictation into the message field",
    )
    .setup(field_listening),
    DemoSpec::chats(
        "ready-dictation-field-selection",
        "screenshot demo — dictation with a selection about to be replaced",
    )
    .setup(field_selection),
    DemoSpec::chats(
        "ready-dictation-field-mixed",
        "screenshot demo — dictated Hebrew with English words",
    )
    .setup(field_mixed),
    DemoSpec::chats(
        "ready-dictation-field-missing",
        "screenshot demo — dictation heard a language without a model",
    )
    .setup(field_missing),
    DemoSpec::chats(
        "ready-dictation-field-enhanced",
        "screenshot demo — dictated text after Enhance",
    )
    .setup(field_enhanced),
    DemoSpec::chats(
        "ready-dictation-first-use",
        "screenshot demo — the first step of dictation",
    )
    .setup(first_use),
    DemoSpec::chats(
        "ready-mic-refused-dictation",
        "screenshot demo — dictation without microphone access",
    )
    .setup(field_refused),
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
