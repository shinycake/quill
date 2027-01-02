//! Dictation in the real window over a stubbed TDLib. The recognizer has no
//! thread: each test says what was heard, on the test's own thread.
use super::demo::{installed, listed, offer_models};
use super::languages::LanguageOf;
use super::live::Mode;
use super::models::{JobStage, RowProgress, Trouble};
use super::{Jobs, Shelf, models_folder};
use crate::ui::app::QuillApp;
use crate::ui::recording_state::CaptureFor;
use crate::ui::task_rig_tests::{GROUP, Live, frames};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::TestAppContext;
use quill::dictation::catalog::{Installed, Kind, LanguageRow, RowState};
use quill::dictation::mic::FieldMic;
use quill::dictation::worker::{Choice, KnownBy, Output, Recognizer, Stage};
use quill::ids::ChatId;
use quill::voice::VoiceCapture;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const ALICE: ChatId = ChatId(81);

pub(in crate::ui) struct Rig {
    pub(in crate::ui) live: Live,
    /// Recordings that asked for a recognizer.
    starts: Arc<AtomicUsize>,
}

pub(in crate::ui) fn english() -> Vec<Installed> {
    vec![
        installed("vad", Kind::Voice, &[]),
        installed("lid", Kind::Language, &[]),
        installed("par", Kind::Paragraphs, &[]),
        installed("en-ru-uk", Kind::Speech, &["en", "ru", "uk"]),
    ]
}

impl Rig {
    /// Signed in, dictation offered, `shelf` installed, a group open.
    pub(in crate::ui) fn new(cx: &mut TestAppContext, shelf: Vec<Installed>) -> Self {
        let mut live = Live::new(cx);
        let starts = Arc::new(AtomicUsize::new(0));
        let counted = starts.clone();
        live.app.act(&mut live.vcx, |app, _| {
            offer_models(app.main_session_mut().expect("signed in"));
            let dictation = &mut app.preferences.dictation;
            dictation.prefs = Default::default();
            dictation.shelf = Shelf::Read(shelf);
            dictation.jobs = Jobs::default();
            dictation.start = Arc::new(move |choice, library| {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok(Recognizer::idle(choice, library))
            });
            dictation.ask_keyboards = || vec!["en-GB".into(), "ru".into()];
            app.recording.open_words = Arc::new(|_| Ok(FieldMic::fixture(128)));
            app.recording.open_voice = Arc::new(|_| {
                let path = std::env::temp_dir().join("quill-dictation-test.ogg");
                Ok(VoiceCapture::preview(path, 3, vec![4, 8, 12]))
            });
        });
        live.open(GROUP);
        Self { live, starts }
    }

    pub(in crate::ui) fn act<R>(
        &mut self,
        f: impl FnOnce(&mut QuillApp, &mut gpui_kit::Window, &mut gpui_kit::Context<QuillApp>) -> R,
    ) -> R {
        let out = self.live.app.act_in(&mut self.live.vcx, f);
        frames(&mut self.live.vcx);
        out
    }

    /// A secret chat with Alice, open.
    pub(in crate::ui) fn open_secret_chat(&mut self) {
        self.live.take(
            json!({"@type": "updateSecretChat", "secret_chat": {"@type": "secretChat", "id": 5,
            "user_id": 81, "state": {"@type": "secretChatStateReady"}, "is_outbound": true,
            "key_hash": "", "layer": 144}}),
        );
        self.live.take(private_chat(
            -5,
            json!({"@type": "chatTypeSecret", "secret_chat_id": 5, "user_id": 81}),
        ));
        self.live.open(ChatId(-5));
    }

    pub(in crate::ui) fn record(&mut self) {
        self.act(|app, _, cx| app.start_voice_capture(CaptureFor::Message, cx));
        self.look(|app| assert!(app.recording_active(), "the voice message records"));
    }

    fn say(&mut self, text: &str, stage: Stage) {
        self.act(|app, _, _| {
            let live = app.recording.live_text().expect("a live text");
            live.recognizer()
                .say(Output::of(text, "en", KnownBy::Speech, stage));
        });
    }

    fn pause(&mut self) {
        self.act(|app, _, cx| app.toggle_record_pause(cx));
    }

    pub(in crate::ui) fn look<R>(&mut self, f: impl FnOnce(&QuillApp) -> R) -> R {
        self.live.app.peek(&self.live.vcx, |app, _| f(app))
    }

    /// The text over the recording bar.
    fn text(&mut self) -> Option<String> {
        self.look(|app| app.live_text_shown().map(|shown| shown.text))
    }

    fn mode(&mut self) -> Option<Mode> {
        self.look(|app| app.live_text_shown().map(|shown| shown.mode))
    }

    /// Type `text` over the field of the paused recording.
    fn retype(&mut self, text: &str) {
        self.act(|app, window, cx| {
            let field = app.recording.live_text().and_then(|live| live.field());
            let field = field.expect("the paused text has its field").clone();
            field.update(cx, |field, cx| {
                field.focus(window, cx);
                field.set_selected_range(0..field.value().len(), cx);
            });
        });
        self.live.vcx.simulate_input(text);
        frames(&mut self.live.vcx);
    }

    pub(in crate::ui) fn sent_texts(&mut self) -> Vec<String> {
        self.live
            .sent("sendMessage")
            .iter()
            .filter_map(|ask| ask["input_message_content"]["text"]["text"].as_str())
            .map(str::to_owned)
            .collect()
    }

    pub(in crate::ui) fn composer(&mut self) -> String {
        self.live.app.peek(&self.live.vcx, |app, cx| {
            app.composer.read(cx).value().to_string()
        })
    }

    pub(super) fn file(&mut self, id: i32, done: bool, path: &str) {
        self.live.take(
            json!({"@type": "updateFile", "file": {"@type": "file", "id": id,
            "size": 1000, "expected_size": 1000,
            "local": {"@type": "localFile", "path": path, "can_be_downloaded": true,
                "is_downloading_active": !done, "is_downloading_completed": done,
                "downloaded_size": if done { 1000 } else { 400 }},
            "remote": {"@type": "remoteFile", "unique_id": ""}}}),
        );
    }
}

fn private_chat(id: i64, kind: Value) -> Value {
    json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": id, "title": "Alice",
        "unread_count": 0, "type": kind,
        "permissions": {"@type": "chatPermissions", "can_send_basic_messages": true,
            "can_send_voice_notes": true},
        "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
            "order": "99", "is_pinned": false}]}})
}

#[gpui_kit::test]
fn the_words_show_while_speaking_and_go_out_as_text(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    assert_eq!(rig.text().as_deref(), Some(""), "Listening…");
    rig.say("See you at", Stage::Listening);
    rig.say("See you at the station.", Stage::Listening);
    assert_eq!(rig.text().as_deref(), Some("See you at the station."));
    assert_eq!(rig.mode(), Some(Mode::Speaking));
    rig.act(|app, window, cx| app.send_live_text(window, cx));
    assert_eq!(rig.sent_texts(), ["See you at the station."]);
    assert!(
        rig.look(|app| !app.recording_active()),
        "the recording ended"
    );
    assert_eq!(rig.composer(), "", "nothing is left behind");
}

#[gpui_kit::test]
fn a_paused_text_is_edited_and_the_next_words_follow_it(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    rig.say("Too morrow", Stage::Listening);
    rig.pause();
    // The last words settle after the pause, still before any edit.
    rig.say("Too morrow at nine.", Stage::Settled);
    assert_eq!(rig.text().as_deref(), Some("Too morrow at nine."));
    rig.retype("Tomorrow at nine.");
    assert_eq!(rig.text().as_deref(), Some("Tomorrow at nine."));
    rig.pause();
    assert_eq!(rig.mode(), Some(Mode::Speaking));
    rig.say("Or at ten?", Stage::Listening);
    assert_eq!(rig.text().as_deref(), Some("Tomorrow at nine. Or at ten?"));
    rig.act(|app, window, cx| app.send_live_text(window, cx));
    assert_eq!(rig.sent_texts(), ["Tomorrow at nine. Or at ten?"]);
}

#[gpui_kit::test]
fn a_draft_in_the_composer_is_neither_replaced_nor_sent(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.act(|app, window, cx| {
        app.composer.update(cx, |input, cx| {
            input.set_value("half a thought", window, cx)
        });
    });
    rig.record();
    rig.say("Something else.", Stage::Listening);
    rig.act(|app, window, cx| app.send_live_text(window, cx));
    assert!(rig.sent_texts().is_empty());
    assert_eq!(rig.composer(), "half a thought");
    assert_eq!(rig.text().as_deref(), Some("Something else."), "both stay");
}

#[gpui_kit::test]
fn turned_off_or_not_offered_the_recording_is_as_before(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.act(|app, _, cx| app.change_dictation_prefs(|prefs| prefs.live_text = false, cx));
    rig.record();
    assert_eq!(rig.text(), None);
    rig.act(|app, _, cx| app.cancel_recording(cx));
    rig.act(|app, _, cx| app.change_dictation_prefs(|prefs| prefs.live_text = true, cx));
    rig.live.take(
        json!({"@type": "updateOption", "name": "can_recognize_speech",
        "value": {"@type": "optionValueBoolean", "value": false}}),
    );
    rig.record();
    assert_eq!(rig.text(), None);
    assert_eq!(rig.starts.load(Ordering::SeqCst), 0, "nothing listened");
}

#[gpui_kit::test]
fn a_recognizer_that_fails_leaves_the_voice_message_alone(cx: &mut TestAppContext) {
    use quill::dictation::worker::Fault;
    let mut rig = Rig::new(cx, english());
    rig.record();
    rig.say("", Stage::Failed(Fault::Crashed));
    assert_eq!(rig.text(), None, "no panel about a text that will not come");
    rig.look(|app| assert!(app.recording_active()));
    rig.act(|app, window, cx| app.send_recording(window, cx));
    rig.look(|app| assert!(!app.recording_active(), "the voice message was taken"));
}

#[gpui_kit::test]
fn a_discarded_recordings_text_never_shows_in_the_next(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    rig.say("An old secret.", Stage::Listening);
    rig.act(|app, _, cx| app.cancel_recording(cx));
    assert_eq!(rig.text(), None);
    rig.record();
    quill::wake::DICTATION.poke();
    frames(&mut rig.live.vcx);
    assert_eq!(rig.text().as_deref(), Some(""));
    assert_eq!(rig.starts.load(Ordering::SeqCst), 2);
}

#[gpui_kit::test]
fn a_story_reply_is_not_dictated(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.act(|app, _, cx| app.start_voice_capture(CaptureFor::StoryReply, cx));
    assert_eq!(rig.starts.load(Ordering::SeqCst), 0);
}

#[gpui_kit::test]
fn enhance_sends_the_text_only_when_pressed(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    rig.say("um see you their", Stage::Listening);
    rig.act(|app, _, cx| app.polish_live_text(None, cx));
    assert!(
        rig.live.sent("fixRecognizedTextWithAi").is_empty(),
        "not while speaking"
    );
    rig.pause();
    assert!(rig.live.sent("fixRecognizedTextWithAi").is_empty());
    assert_eq!(
        rig.mode(),
        Some(Mode::Paused {
            ai: true,
            restorable: false
        })
    );
    rig.act(|app, _, cx| app.polish_live_text(None, cx));
    rig.act(|app, _, cx| app.polish_live_text(None, cx));
    let asked = rig.live.sent("fixRecognizedTextWithAi");
    assert_eq!(asked.len(), 1, "one at a time");
    assert_eq!(rig.mode(), Some(Mode::Polishing));
    rig.act(|app, window, cx| app.send_live_text(window, cx));
    assert!(rig.sent_texts().is_empty(), "Send waits for the rewrite");
    rig.live.answer(
        "fixRecognizedTextWithAi",
        json!({"@type": "formattedText", "text": "See you there.", "entities": []}),
    );
    assert_eq!(rig.text().as_deref(), Some("See you there."));
    rig.act(|app, _, cx| app.restore_live_text(cx));
    assert_eq!(rig.text().as_deref(), Some("um see you their"));
}

#[gpui_kit::test]
fn a_style_starts_from_the_original_and_a_refusal_keeps_the_text(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    rig.say("hello", Stage::Listening);
    rig.pause();
    rig.act(|app, _, cx| app.polish_live_text(Some("formal".into()), cx));
    rig.live.answer(
        "composeTextWithAi",
        json!({"@type": "formattedText", "text": "Good day.", "entities": []}),
    );
    rig.act(|app, _, cx| app.polish_live_text(Some("pirate".into()), cx));
    let asked = rig.live.sent("composeTextWithAi");
    assert_eq!(asked[1]["text"]["text"], "hello", "not the first rewrite");
    rig.live.answer(
        "composeTextWithAi",
        json!({"@type": "error", "code": 400, "message": "AICOMPOSE_FLOOD_PREMIUM"}),
    );
    assert_eq!(rig.text().as_deref(), Some("Good day."));
    assert!(matches!(
        rig.mode(),
        Some(Mode::Paused {
            restorable: true,
            ..
        })
    ));
}

#[gpui_kit::test]
fn an_answer_for_a_resumed_recording_is_dropped(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    rig.say("hello", Stage::Listening);
    rig.pause();
    rig.act(|app, _, cx| app.polish_live_text(None, cx));
    rig.pause();
    rig.live.answer(
        "fixRecognizedTextWithAi",
        json!({"@type": "formattedText", "text": "Hello!", "entities": []}),
    );
    assert_eq!(rig.text().as_deref(), Some("hello"));
    assert_eq!(rig.mode(), Some(Mode::Speaking));
}

#[gpui_kit::test]
fn a_secret_chats_text_never_goes_to_ai(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.open_secret_chat();
    rig.record();
    rig.say("between us", Stage::Listening);
    rig.pause();
    assert_eq!(rig.text().as_deref(), Some("between us"), "heard here");
    assert!(matches!(rig.mode(), Some(Mode::Paused { ai: false, .. })));
    rig.act(|app, _, cx| app.polish_live_text(None, cx));
    rig.act(|app, _, cx| app.polish_live_text(Some("formal".into()), cx));
    assert!(rig.live.sent("fixRecognizedTextWithAi").is_empty());
    assert!(rig.live.sent("composeTextWithAi").is_empty());
}

#[gpui_kit::test]
fn a_chat_that_takes_no_text_keeps_the_recording(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    rig.say("hello", Stage::Listening);
    rig.live
        .take(json!({"@type": "updateChatPermissions", "chat_id": GROUP.0,
        "permissions": {"@type": "chatPermissions", "can_send_basic_messages": false,
            "can_send_voice_notes": true}}));
    rig.act(|app, window, cx| app.send_live_text(window, cx));
    assert!(rig.sent_texts().is_empty());
    assert_eq!(rig.text().as_deref(), Some("hello"));
}

#[gpui_kit::test]
fn who_takes_no_voice_messages_still_gets_the_text(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.live.take(private_chat(
        ALICE.0,
        json!({"@type": "chatTypePrivate", "user_id": 81}),
    ));
    rig.live.open(ALICE);
    rig.live.take(
        json!({"@type": "updateUserFullInfo", "user_id": 81, "user_full_info":
        {"@type": "userFullInfo", "has_restricted_voice_and_video_note_messages": true}}),
    );
    rig.look(|app| assert!(app.records_for_text_only()));
    rig.record();
    rig.say("only words", Stage::Listening);
    rig.act(|app, window, cx| app.send_recording(window, cx));
    assert!(
        rig.look(|app| app.recording_active()),
        "the voice message itself is refused"
    );
    rig.act(|app, window, cx| app.send_live_text(window, cx));
    assert_eq!(rig.sent_texts(), ["only words"]);
    // Without a model there would be nothing to send.
    rig.act(|app, _, _| app.preferences.dictation.shelf = Shelf::Read(Vec::new()));
    rig.look(|app| assert!(!app.records_for_text_only()));
}

#[gpui_kit::test]
fn a_picked_language_hears_the_recording_again(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.record();
    let choice =
        |rig: &mut Rig| rig.look(|app| app.recording.live_text().unwrap().recognizer().choice());
    assert_eq!(
        choice(&mut rig),
        Choice::Auto {
            candidates: vec!["en".into(), "ru".into()],
            start: "en".into()
        },
        "only the person's languages"
    );
    rig.act(|app, _, cx| app.pick_dictation_language(LanguageOf::Recording, "ru", cx));
    assert_eq!(choice(&mut rig), Choice::Picked("ru".into()));
}

#[gpui_kit::test]
fn without_a_model_a_recording_downloads_nothing_by_itself(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Vec::new());
    rig.record();
    assert_eq!(rig.text(), None);
    assert_eq!(rig.starts.load(Ordering::SeqCst), 0);
    assert!(rig.live.sent("downloadFile").is_empty());
}

#[gpui_kit::test]
fn a_damaged_download_says_so_and_can_be_given_up(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Vec::new());
    let account = rig.look(|app| app.main_session().unwrap().id);
    rig.act(|app, _, cx| app.add_dictation_language(account, "en", cx));
    assert_eq!(
        rig.live.sent("downloadFile").len(),
        1,
        "the helpers are shipped with Quill"
    );
    let dir = quill::scratch::unique_dir("quill-dictation-downloads");
    let bad = dir.join("bad");
    std::fs::write(&bad, b"not a model").unwrap();
    rig.file(7_001, true, &bad.to_string_lossy());
    rig.look(|app| {
        assert_eq!(
            app.speech_fetching("en-ru-uk"),
            RowProgress::Broken(Trouble::Damaged)
        );
    });
    assert_eq!(
        rig.live.sent("deleteFile").len(),
        1,
        "TDLib's copy goes too"
    );
    rig.act(|app, _, cx| app.remove_dictation_language(account, "en", cx));
    rig.look(|app| assert!(app.preferences.dictation.jobs.is_empty()));
}

#[gpui_kit::test]
fn a_removed_languages_file_goes_unless_another_one_needs_it(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    let account = rig.look(|app| app.main_session().unwrap().id);
    rig.act(|app, _, _| app.read_keyboards());
    let speech = |rig: &mut Rig| {
        rig.look(|app| {
            let installed = app.preferences.dictation.installed();
            installed.iter().any(|file| file.kind == Kind::Speech)
        })
    };
    rig.act(|app, _, cx| app.remove_dictation_language(account, "ru", cx));
    assert!(speech(&mut rig), "English is in the same file");
    rig.act(|app, _, cx| app.remove_dictation_language(account, "en", cx));
    assert!(!speech(&mut rig));
    rig.look(|app| assert!(app.dictation_languages(account).is_empty()));
}

#[gpui_kit::test]
fn a_download_shows_progress_fails_and_is_tried_again(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Vec::new());
    let account = rig.look(|app| app.main_session().unwrap().id);
    rig.act(|app, _, cx| app.download_speech_model(account, "es-it-pt", cx));
    rig.file(7_002, false, "");
    rig.look(|app| {
        let RowProgress::Downloaded(ready) = app.speech_fetching("es-it-pt") else {
            panic!("it downloads");
        };
        assert!(ready > 0. && ready < 0.01, "{ready}");
    });
    let asked = rig.live.sent("downloadFile");
    let model = asked
        .iter()
        .find(|ask| ask["file_id"] == 7_002)
        .expect("asked for")
        .clone();
    rig.live.take(
        json!({"@type": "error", "@extra": model["@extra"], "code": 400,
        "message": "FILE_REFERENCE_EXPIRED"}),
    );
    rig.live.take(
        json!({"@type": "updateFile", "file": {"@type": "file", "id": 7_002,
        "size": 1000, "expected_size": 1000, "local": {"@type": "localFile", "path": "",
            "can_be_downloaded": true, "is_downloading_active": false,
            "is_downloading_completed": false, "downloaded_size": 400},
        "remote": {"@type": "remoteFile", "unique_id": ""}}}),
    );
    rig.look(|app| {
        assert_eq!(
            app.speech_fetching("es-it-pt"),
            RowProgress::Broken(Trouble::Network)
        );
    });
    rig.act(|app, _, cx| app.download_speech_model(account, "es-it-pt", cx));
    let again = rig.live.sent("downloadFile");
    assert_eq!(again.len(), asked.len() + 1, "only what failed");
    rig.act(|app, _, cx| app.cancel_speech_download("es-it-pt", cx));
    rig.look(|app| {
        assert_eq!(app.speech_fetching("es-it-pt"), RowProgress::Still);
        assert!(app.preferences.dictation.jobs.is_empty());
    });
}

#[gpui_kit::test]
fn an_unpacked_model_is_found_by_every_account(cx: &mut TestAppContext) {
    use std::io::Write as _;
    let mut rig = Rig::new(cx, Vec::new());
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(b"weights").unwrap();
    let packed = encoder.finish().unwrap();
    let dir = quill::scratch::unique_dir("quill-dictation-model");
    let file = dir.join("model.gz");
    std::fs::write(&file, &packed).unwrap();
    // A list whose model has exactly this size.
    let mut list = listed();
    list.models.truncate(1);
    list.models[0].file.size = packed.len() as i64;
    list.models[0].file.expected_size = packed.len() as i64;
    let account = rig.act(|app, _, _| {
        let session = app.main_session_mut().unwrap();
        session.media.speech.set_demo(&list);
        session.id
    });
    rig.act(|app, _, cx| app.download_speech_model(account, "en-ru-uk", cx));
    rig.file(7_001, true, &file.to_string_lossy());
    let kept = rig.look(|app| app.preferences.dictation.installed().to_vec());
    assert_eq!(kept.len(), 4, "the shipped helpers came with it");
    let model = kept
        .iter()
        .find(|file| file.kind == Kind::Speech)
        .expect("the model")
        .clone();
    assert_eq!(
        std::fs::read(models_folder().join(&model.name)).unwrap(),
        b"weights"
    );
    assert!(
        models_folder().ends_with("speech"),
        "no account's folder, and not the media cache"
    );
    rig.act(|app, _, cx| app.delete_speech_models(cx));
    assert!(!models_folder().join(&model.name).exists());
}

#[gpui_kit::test]
fn a_cancelled_unpacking_is_taken_up_again(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    let account = rig.look(|app| app.main_session().unwrap().id);
    rig.act(|app, _, cx| app.download_speech_model(account, "es-it-pt", cx));
    let asked = rig.live.sent("downloadFile").len();
    rig.act(|app, _, cx| {
        let job = app.preferences.dictation.jobs.get_mut("es-it-pt");
        job.expect("on its way").stage = JobStage::Unpacking {
            _task: gpui_kit::Task::ready(()),
        };
        app.cancel_speech_download("es-it-pt", cx);
    });
    rig.look(|app| assert_eq!(app.speech_fetching("es-it-pt"), RowProgress::Still));
    rig.act(|app, _, cx| app.download_speech_model(account, "es-it-pt", cx));
    rig.look(|app| {
        assert_eq!(app.speech_fetching("es-it-pt"), RowProgress::Downloaded(1.));
        let job = app.preferences.dictation.jobs.get("es-it-pt");
        let stage = &job.expect("still there").stage;
        assert!(matches!(stage, JobStage::Unpacking { .. }), "it will stay");
    });
    assert_eq!(
        rig.live.sent("downloadFile").len(),
        asked,
        "not fetched twice"
    );
}

#[gpui_kit::test]
fn the_keyboard_picks_the_variant_until_the_person_does(cx: &mut TestAppContext) {
    let norwegian = installed("no", Kind::Speech, &["no-Bokm\u{e5}l", "no-Nynorsk"]);
    let mut shelf = english();
    shelf.push(norwegian);
    let mut rig = Rig::new(cx, shelf);
    let code = |rig: &mut Rig| {
        rig.look(|app| {
            app.preferences.dictation.library().models["no"]
                .code
                .clone()
        })
    };
    rig.act(|app, _, _| app.preferences.dictation.keyboards = vec!["nb-NO".into()]);
    assert_eq!(code(&mut rig), "no-Bokm\u{e5}l");
    rig.act(|app, _, _| app.preferences.dictation.keyboards = vec!["nn-NO".into()]);
    assert_eq!(code(&mut rig), "no-Nynorsk");
    rig.act(|app, _, _| {
        let prefs = &mut app.preferences.dictation.prefs;
        prefs.variants.insert("no".into(), "no-Bokm\u{e5}l".into());
    });
    assert_eq!(code(&mut rig), "no-Bokm\u{e5}l", "the choice counts");
}

#[test]
fn a_language_in_the_file_of_another_says_so() {
    let row = |base: &str, id: &str, size| LanguageRow {
        base: base.into(),
        codes: vec![base.into()],
        id: id.into(),
        size,
        state: RowState::NotInstalled,
    };
    let rows = [
        row("en", "en-ru-uk", 31_900_000),
        row("ar", "ar", 29_800_000),
        row("ru", "en-ru-uk", 31_900_000),
        row("uk", "en-ru-uk", 31_900_000),
    ];
    let said = |left_out: &[&str]| {
        rows.each_ref().map(|row| {
            QuillApp::language_size(row, &rows, |one| !left_out.contains(&one.base.as_str()))
        })
    };
    let (en, ar) = ("30.4 MB", "28.4 MB");
    let with_en = "Included with English";
    assert_eq!(said(&[]), [en, ar, with_en, with_en]);
    let with_ru = format!("Included with {}", super::language_label("ru", false));
    assert_eq!(said(&["en"]), [en, ar, en, &with_ru], "its own size again");
}

#[gpui_kit::test]
fn the_settings_page_draws_every_state(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, english());
    rig.act(|app, _, cx| {
        app.open_settings(Some(quill::settings_catalog::Page::Dictation), cx);
    });
    rig.look(|app| {
        assert_eq!(
            app.settings.page(),
            Some(quill::settings_catalog::Page::Dictation)
        );
    });
    let account = rig.look(|app| app.main_session().unwrap().id);
    rig.act(|app, _, cx| app.download_speech_model(account, "uz", cx));
    rig.act(|app, _, cx| app.cancel_speech_download("uz", cx));
    rig.act(|app, _, _| app.preferences.dictation.shelf = Shelf::Read(Vec::new()));
}
