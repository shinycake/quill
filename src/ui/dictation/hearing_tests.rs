//! Received voice messages turned into text here, in the real window over a
//! stubbed TDLib. Files are not decoded and no model is loaded: each test
//! says what was heard, and when.
use super::Shelf;
use super::demo::installed;
use super::languages::LanguageOf;
use super::tests::{Rig, english};
use crate::ui::task_rig_tests::{CHANNEL, GROUP, frames};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::TestAppContext;
use quill::dictation::catalog::Kind;
use quill::dictation::transcript::{NoText, Transcript};
use quill::dictation::worker::{Choice, KnownBy, Output, Stage};
use quill::ids::{ChatId, ChatMessage, FileId, MessageId};
use quill::settings_catalog::Page;
use serde_json::{Value, json};
use std::sync::Arc;

/// A file that is there; nobody reads it.
const VOICE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/tone-440hz.opus.ogg"
);
const FIRST: i64 = 1_048_576;
const SECOND: i64 = 2_097_152;
const THIRD: i64 = 3_145_728;

fn at(chat: ChatId, id: i64) -> ChatMessage {
    ChatMessage::new(chat, MessageId(id))
}

/// The file of message `id`.
fn file_of(id: i64) -> i32 {
    900 + i32::try_from(id / FIRST).expect("a small number")
}

fn content(file: i32, duration: i32, result: Value) -> Value {
    json!({"@type": "messageVoiceNote", "is_listened": true,
        "caption": {"@type": "formattedText", "text": "", "entities": []},
        "voice_note": {"@type": "voiceNote", "duration": duration, "waveform": "",
            "mime_type": "audio/ogg", "speech_recognition_result": result,
            "voice": {"@type": "file", "id": file, "size": 1000, "expected_size": 1000,
                "local": {"@type": "localFile", "path": "", "can_be_downloaded": true,
                    "is_downloading_active": false, "is_downloading_completed": false},
                "remote": {"@type": "remoteFile", "id": "", "unique_id": "v"}}}})
}

fn text(text: &str) -> Value {
    json!({"@type": "speechRecognitionResultText", "text": text})
}

impl Rig {
    fn arrives(&mut self, chat: ChatId, id: i64, content: Value, more: Value) {
        let mut message = json!({"@type": "message", "id": id, "chat_id": chat.0,
            "is_outgoing": false, "date": 1_790_000_000,
            "sender_id": {"@type": "messageSenderUser", "user_id": 81}, "content": content});
        for (key, value) in more.as_object().into_iter().flatten() {
            message[key] = value.clone();
        }
        self.live
            .take(json!({"@type": "updateNewMessage", "message": message}));
    }

    /// Voice messages in the open group, their files downloaded.
    fn voices(&mut self, ids: &[i64]) {
        for id in ids {
            self.arrives(
                GROUP,
                *id,
                content(file_of(*id), 3, Value::Null),
                Value::Null,
            );
            self.file(file_of(*id), true, VOICE);
        }
    }

    /// The open chat holds nothing older.
    fn no_history(&mut self) {
        self.live.answer(
            "getChatHistory",
            json!({"@type": "messages", "total_count": 0, "messages": []}),
        );
    }

    fn press_transcribe(&mut self, id: i64) {
        self.act(|app, _, cx| app.request_transcription(GROUP, MessageId(id), cx));
    }

    fn transcript(&mut self, id: i64) -> Option<Transcript> {
        self.look(|app| {
            let all = &app.main_session()?.media.transcripts;
            all.get(at(GROUP, id), FileId(file_of(id))).cloned()
        })
    }

    fn in_line(&mut self) -> usize {
        self.look(|app| app.preferences.dictation.hearing.in_line())
    }

    /// The message being heard sounds like this so far.
    fn sounds(&mut self, text: &str, language: &str, stage: Stage) {
        let output = Output::of(text, language, KnownBy::Speech, stage);
        self.sounds_as(output);
    }

    fn sounds_as(&mut self, output: Output) {
        self.act(|app, _, _| {
            let hearing = &app.preferences.dictation.hearing;
            let Some(recognizer) = hearing.recognizer() else {
                let all = app.main_session().map(|session| &session.media.transcripts);
                panic!("none is heard: {all:?}");
            };
            recognizer.say(output);
        });
        frames(&mut self.live.vcx);
    }

    fn rests(&mut self) -> Option<bool> {
        self.look(|app| {
            let hearing = &app.preferences.dictation.hearing;
            Some(hearing.recognizer()?.is_held())
        })
    }

    fn choice(&mut self) -> Option<Choice> {
        self.look(|app| Some(app.preferences.dictation.hearing.recognizer()?.choice()))
    }

    fn premium(&mut self, on: bool) {
        self.live
            .take(json!({"@type": "updateOption", "name": "is_premium",
            "value": {"@type": "optionValueBoolean", "value": on}}));
    }

    fn row_drawn(&mut self, selector: &'static str) -> bool {
        frames(&mut self.live.vcx);
        let rows = self.live.vcx.debug_bounds("waveform-1048576").is_some()
            || self.live.vcx.debug_bounds("waveform-2097152").is_some();
        assert!(rows, "the voice messages are on screen");
        self.live.vcx.debug_bounds(selector).is_some()
    }
}

fn rig(cx: &mut TestAppContext) -> Rig {
    let mut rig = Rig::new(cx, english());
    rig.act(|app, _, _| {
        app.preferences.dictation.hearing.decode = Arc::new(|_, _| Ok(vec![0; 1_600]));
    });
    rig.no_history();
    rig
}

fn heard(text: &str) -> Option<Transcript> {
    Some(Transcript::Heard {
        text: text.into(),
        language: "en".into(),
        missing: None,
    })
}

fn failed(why: NoText) -> Option<Transcript> {
    Some(Transcript::Failed {
        why,
        language: None,
    })
}

#[gpui_kit::test]
fn a_press_hears_the_message_here_and_shows_the_text_as_it_comes(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    assert_eq!(rig.transcript(FIRST), None, "nothing starts by itself");
    assert_eq!(rig.in_line(), 0);
    rig.press_transcribe(FIRST);
    rig.sounds("see you", "en", Stage::CatchingUp);
    assert!(matches!(
        rig.transcript(FIRST),
        Some(Transcript::Hearing { text, .. }) if text == "see you"
    ));
    rig.sounds("see you at ten", "en", Stage::Settled);
    assert_eq!(rig.transcript(FIRST), heard("see you at ten"));
    assert_eq!(rig.in_line(), 0, "the models are let go");
    assert!(
        rig.row_drawn("transcript-ai-fix-1048576"),
        "the text is there"
    );
    rig.press_transcribe(FIRST);
    assert!(!rig.row_drawn("transcript-ai-fix-1048576"), "closed");
    rig.press_transcribe(FIRST);
    assert!(rig.row_drawn("transcript-ai-fix-1048576"), "and open again");
    assert!(rig.live.sent("recognizeSpeech").is_empty());
}

#[gpui_kit::test]
fn the_file_is_fetched_first_and_one_that_does_not_come_says_so(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let note = content(file_of(FIRST), 3, Value::Null);
    rig.arrives(GROUP, FIRST, note, Value::Null);
    let asks = |rig: &mut Rig| {
        let plain = rig.live.sent("downloadFile").into_iter();
        let asks = plain.chain(rig.live.sent("addFileToDownloads"));
        asks.filter(|ask| ask["file_id"] == file_of(FIRST)).count()
    };
    let before = asks(&mut rig);
    rig.press_transcribe(FIRST);
    assert!(matches!(
        rig.transcript(FIRST),
        Some(Transcript::InLine { .. })
    ));
    assert_eq!(asks(&mut rig), before + 1, "as a press on Play");
    rig.file(file_of(FIRST), false, "");
    assert_eq!(rig.rests(), None, "still coming");
    rig.file(file_of(FIRST), true, VOICE);
    rig.sounds("here", "en", Stage::Settled);
    assert_eq!(rig.transcript(FIRST), heard("here"));

    rig.voices(&[SECOND]);
    rig.act(|app, _, _| {
        app.preferences.dictation.hearing.decode = Arc::new(|_, _| Err(NoText::NoFile));
    });
    rig.press_transcribe(SECOND);
    assert_eq!(rig.transcript(SECOND), failed(NoText::NoFile));
    assert!(rig.row_drawn("transcribe-retry-2097152"));
    rig.act(|app, _, _| {
        app.preferences.dictation.hearing.decode = Arc::new(|_, _| Ok(vec![0; 1_600]));
    });
    rig.press_transcribe(SECOND);
    rig.sounds("again", "en", Stage::Settled);
    assert_eq!(rig.transcript(SECOND), heard("again"));
}

#[gpui_kit::test]
fn what_gives_no_text_says_why(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST, SECOND]);
    rig.press_transcribe(FIRST);
    rig.sounds("", "en", Stage::Settled);
    assert_eq!(
        rig.transcript(FIRST),
        Some(Transcript::Failed {
            why: NoText::NoWords,
            language: Some("en".into())
        })
    );
    assert!(
        !rig.row_drawn("transcribe-retry-1048576"),
        "it would be the same"
    );

    rig.press_transcribe(SECOND);
    rig.sounds(
        "",
        "en",
        Stage::Failed(quill::dictation::worker::Fault::Crashed),
    );
    assert!(matches!(
        rig.transcript(SECOND),
        Some(Transcript::Failed {
            why: NoText::Broken,
            ..
        })
    ));
    assert!(rig.row_drawn("transcribe-retry-2097152"));

    // Ninety minutes: not even read.
    let note = content(file_of(THIRD), 90 * 60, Value::Null);
    rig.arrives(GROUP, THIRD, note, Value::Null);
    rig.press_transcribe(THIRD);
    assert_eq!(rig.transcript(THIRD), failed(NoText::TooLong));
    assert!(!rig.row_drawn("transcribe-retry-3145728"));
}

#[gpui_kit::test]
fn one_is_heard_at_a_time_and_any_can_be_cancelled(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST, SECOND, THIRD]);
    for id in [FIRST, SECOND, THIRD] {
        rig.press_transcribe(id);
    }
    assert_eq!(rig.in_line(), 3);
    // The second is pressed again: it is not wanted any more.
    rig.press_transcribe(SECOND);
    assert_eq!(rig.transcript(SECOND), None);
    rig.sounds("one", "en", Stage::Settled);
    assert_eq!(rig.transcript(FIRST), heard("one"));
    rig.sounds("three", "en", Stage::CatchingUp);
    assert!(matches!(
        rig.transcript(THIRD),
        Some(Transcript::Hearing { text, .. }) if text == "three"
    ));
    // So is the one being heard.
    rig.press_transcribe(THIRD);
    assert_eq!(rig.transcript(THIRD), None);
    assert_eq!(rig.in_line(), 0);
    assert_eq!(rig.rests(), None, "its recognition ended");
}

#[gpui_kit::test]
fn dictation_goes_first(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST, SECOND]);
    rig.press_transcribe(FIRST);
    rig.sounds("half", "en", Stage::CatchingUp);
    assert_eq!(rig.rests(), Some(false));
    rig.dictate();
    rig.hear("my own words");
    assert_eq!(rig.rests(), Some(true));
    assert!(matches!(
        rig.transcript(FIRST),
        Some(Transcript::Hearing { text, .. }) if text == "half"
    ));
    rig.dictate();
    rig.settle("my own words.");
    assert_eq!(rig.rests(), Some(false), "it goes on");
    rig.sounds("half and half", "en", Stage::Settled);
    assert_eq!(rig.transcript(FIRST), heard("half and half"));

    // While a voice message is recorded with its text, none begins.
    rig.record();
    rig.press_transcribe(SECOND);
    assert_eq!(rig.rests(), None);
    assert_eq!(rig.in_line(), 1);
    rig.act(|app, _, cx| app.cancel_recording(cx));
    frames(&mut rig.live.vcx);
    assert_eq!(rig.rests(), Some(false));
}

#[gpui_kit::test]
fn a_message_that_changed_or_left_is_heard_no_further(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST, SECOND, THIRD]);
    rig.press_transcribe(FIRST);
    rig.press_transcribe(SECOND);
    rig.press_transcribe(THIRD);
    rig.live.take(
        json!({"@type": "updateDeleteMessages", "chat_id": GROUP.0, "message_ids": [FIRST],
        "is_permanent": true, "from_cache": false}),
    );
    assert_eq!(rig.transcript(FIRST), None);
    assert_eq!(rig.in_line(), 2);
    // Another sound in the same message.
    rig.live.take(
        json!({"@type": "updateMessageContent", "chat_id": GROUP.0, "message_id": SECOND,
        "new_content": content(950, 3, Value::Null)}),
    );
    assert_eq!(rig.in_line(), 1);
    assert_eq!(rig.transcript(SECOND), None);
    // Another chat: nobody looks at it any more.
    rig.live.open(CHANNEL);
    rig.live.take(json!({"@type": "updateUnreadMessageCount"}));
    assert_eq!(rig.in_line(), 0);
    assert_eq!(rig.transcript(THIRD), None);
}

#[gpui_kit::test]
fn signing_out_ends_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    rig.press_transcribe(FIRST);
    assert_eq!(rig.in_line(), 1);
    rig.act(|app, _, cx| {
        app.clients.take_main();
        app.pump_transcripts(cx);
    });
    assert_eq!(rig.in_line(), 0);
}

#[gpui_kit::test]
fn a_log_out_forgets_the_languages_spoken(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let (account, key) = rig.look(|app| {
        let session = app.main_session().expect("signed in");
        (session.id, session.account.clone())
    });
    rig.act(|app, _, _| app.remember_dictation_language(account, GROUP, "uk"));
    rig.act(|app, _, _| app.forget_account_sends(&key));
    let spoken = rig.act(|app, _, _| {
        app.spoken_by(account);
        app.spoken_in(account, GROUP)
    });
    assert_eq!(spoken, None);
}

#[gpui_kit::test]
fn the_servers_answer_is_never_written_over(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    rig.press_transcribe(FIRST);
    rig.sounds("mine", "en", Stage::CatchingUp);
    rig.live.take(
        json!({"@type": "updateMessageContent", "chat_id": GROUP.0, "message_id": FIRST,
        "new_content": content(file_of(FIRST), 3, text("the server's"))}),
    );
    assert_eq!(rig.in_line(), 0);
    assert_eq!(rig.transcript(FIRST), None);
    // It has its text: the press closes it.
    rig.press_transcribe(FIRST);
    assert_eq!(rig.in_line(), 0);
}

#[gpui_kit::test]
fn premium_hears_on_the_server_unless_chosen_otherwise(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST, SECOND]);
    rig.press_transcribe(FIRST);
    rig.sounds("mine", "en", Stage::Settled);
    rig.press_transcribe(SECOND);
    rig.premium(true);
    assert_eq!(rig.transcript(FIRST), None, "the other way: it goes");
    assert_eq!(rig.in_line(), 0);
    rig.press_transcribe(FIRST);
    assert_eq!(rig.live.sent("recognizeSpeech").len(), 1);
    assert_eq!(rig.in_line(), 0);

    rig.act(|app, _, cx| app.choose_voice_way(false, cx));
    rig.press_transcribe(SECOND);
    rig.sounds("here", "en", Stage::Settled);
    assert_eq!(rig.transcript(SECOND), heard("here"));
    assert_eq!(rig.live.sent("recognizeSpeech").len(), 1);
    rig.act(|app, _, cx| app.choose_voice_way(true, cx));
    assert_eq!(rig.transcript(SECOND), None);

    // Premium ended: this device does it, and the choice is Premium's.
    rig.premium(false);
    rig.press_transcribe(SECOND);
    rig.sounds("here", "en", Stage::Settled);
    rig.act(|app, _, cx| app.choose_voice_way(false, cx));
    assert!(rig.live.sent("getPremiumFeatures").is_empty());
    rig.act(|app, _, cx| app.choose_voice_way(true, cx));
    assert!(
        !rig.live.sent("getPremiumFeatures").is_empty(),
        "its preview"
    );
    assert!(rig.look(|app| !app.preferences.dictation.prefs.voice_cloud));
    assert_eq!(rig.transcript(SECOND), heard("here"));
}

#[gpui_kit::test]
fn where_this_device_may_not_it_is_as_before(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    rig.live.take(
        json!({"@type": "updateOption", "name": "can_recognize_speech",
        "value": {"@type": "optionValueBoolean", "value": false}}),
    );
    rig.press_transcribe(FIRST);
    assert_eq!(rig.live.sent("recognizeSpeech").len(), 1);
    assert_eq!(rig.in_line(), 0);
}

#[gpui_kit::test]
fn some_messages_are_not_heard_here(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    // One that destroys itself: no button, as in Telegram Desktop.
    let note = content(file_of(FIRST), 3, Value::Null);
    let once = json!({"self_destruct_type":
        {"@type": "messageSelfDestructTypeImmediately"}});
    rig.arrives(GROUP, FIRST, note, once);
    assert!(!rig.row_drawn("transcribe-1048576"));
    rig.press_transcribe(FIRST);
    assert_eq!(rig.in_line(), 0);
    // A secret chat: nothing here, and above all nothing to the server.
    rig.open_secret_chat();
    rig.no_history();
    let secret = ChatId(-5);
    let note = content(file_of(SECOND), 3, Value::Null);
    rig.arrives(secret, SECOND, note, Value::Null);
    assert!(!rig.row_drawn("transcribe-2097152"));
    rig.act(|app, _, cx| app.request_transcription(secret, MessageId(SECOND), cx));
    assert_eq!(rig.in_line(), 0);
    assert!(rig.live.sent("recognizeSpeech").is_empty());
}

#[gpui_kit::test]
fn a_round_video_goes_to_the_server(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let note = json!({"@type": "messageVideoNote", "is_viewed": true, "is_secret": false,
        "video_note": {"@type": "videoNote", "duration": 3, "waveform": "", "length": 240,
            "video": {"@type": "file", "id": 977, "size": 1, "expected_size": 1,
                "local": {"@type": "localFile", "path": "", "can_be_downloaded": true,
                    "is_downloading_active": false, "is_downloading_completed": false},
                "remote": {"@type": "remoteFile", "id": "", "unique_id": "r"}}}});
    rig.arrives(GROUP, FIRST, note, Value::Null);
    rig.press_transcribe(FIRST);
    assert_eq!(rig.live.sent("recognizeSpeech").len(), 1);
    assert_eq!(rig.in_line(), 0);
}

#[gpui_kit::test]
fn the_language_is_looked_for_among_the_downloaded_ones(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    let account = rig.look(|app| app.main_session().expect("signed in").id);
    // Ukrainian was dictated in this chat: the likeliest one.
    rig.act(|app, _, _| app.remember_dictation_language(account, GROUP, "uk"));
    rig.press_transcribe(FIRST);
    let Some(Choice::Auto { candidates, start }) = rig.choice() else {
        panic!("the speech tells the language");
    };
    assert_eq!(start, "uk");
    assert_eq!(candidates, ["uk", "en", "ru"]);
    let spoken = rig.look(|app| app.spoken_in(account, GROUP));
    rig.sounds("привіт", "ru", Stage::Settled);
    assert_eq!(
        rig.look(|app| app.spoken_in(account, GROUP)),
        spoken,
        "another person's language is not mine"
    );
}

#[gpui_kit::test]
fn another_language_is_one_click_and_is_fetched_if_needed(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST, SECOND]);
    rig.press_transcribe(FIRST);
    rig.sounds("pry vit", "en", Stage::Settled);
    let of = LanguageOf::Message(at(GROUP, FIRST));
    rig.act(|app, _, cx| app.pick_dictation_language(of, "uk", cx));
    assert_eq!(rig.choice(), Some(Choice::Picked("uk".into())));
    rig.sounds("привіт", "uk", Stage::Settled);

    // Hebrew is not here: it is downloaded, and others need not wait.
    rig.act(|app, _, cx| app.pick_dictation_language(of, "he", cx));
    assert!(matches!(
        rig.transcript(FIRST),
        Some(Transcript::InLine { .. })
    ));
    rig.press_transcribe(SECOND);
    rig.sounds("two", "en", Stage::Settled);
    assert_eq!(rig.transcript(SECOND), heard("two"));
    assert_eq!(rig.in_line(), 1);
    rig.act(|app, _, cx| {
        if let Shelf::Read(shelf) = &mut app.preferences.dictation.shelf {
            shelf.push(installed("he", Kind::Speech, &["he"]));
        }
        app.pump_transcripts(cx);
    });
    frames(&mut rig.live.vcx);
    assert_eq!(rig.choice(), Some(Choice::Picked("he".into())));
}

#[gpui_kit::test]
fn a_language_that_does_not_come_ends_the_wait(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    rig.press_transcribe(FIRST);
    rig.sounds("sha lom", "en", Stage::Settled);
    let of = LanguageOf::Message(at(GROUP, FIRST));
    rig.act(|app, _, cx| app.pick_dictation_language(of, "he", cx));
    assert_eq!(rig.in_line(), 1);
    rig.act(|app, _, cx| {
        app.cancel_speech_download("he", cx);
        app.pump_transcripts(cx);
    });
    assert_eq!(rig.in_line(), 0);
    assert!(matches!(
        rig.transcript(FIRST),
        Some(Transcript::Failed {
            why: NoText::Broken,
            ..
        })
    ));
}

#[gpui_kit::test]
fn without_any_language_the_press_leads_to_the_settings(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Vec::new());
    rig.voices(&[FIRST]);
    rig.press_transcribe(FIRST);
    assert_eq!(rig.transcript(FIRST), None);
    assert!(rig.look(|app| app.settings.nav.page() == Some(Page::Dictation)));
}

#[gpui_kit::test]
fn ai_corrects_what_was_heard_here(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    rig.press_transcribe(FIRST);
    rig.sounds("see you their", "en", Stage::Settled);
    rig.act(|app, _, cx| {
        app.request_transcript_ai_fix(GROUP, MessageId(FIRST), "see you their".into(), cx);
    });
    rig.live.answer(
        "fixRecognizedTextWithAi",
        json!({"@type": "formattedText", "text": "See you there.", "entities": []}),
    );
    assert!(rig.row_drawn("transcript-ai-toggle-1048576"));
    // The message was listened to: its content comes anew, without a text.
    rig.live.take(
        json!({"@type": "updateMessageContent", "chat_id": GROUP.0, "message_id": FIRST,
        "new_content": content(file_of(FIRST), 3, Value::Null)}),
    );
    assert!(rig.row_drawn("transcript-ai-toggle-1048576"), "it stays");
    // Heard in another language: the correction was of the old text.
    let of = LanguageOf::Message(at(GROUP, FIRST));
    rig.act(|app, _, cx| app.pick_dictation_language(of, "ru", cx));
    rig.sounds("си ю зэр", "ru", Stage::Settled);
    assert!(!rig.row_drawn("transcript-ai-toggle-1048576"));
}

#[gpui_kit::test]
fn the_clean_up_and_the_language_share_a_line(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    quill::ai_compose::prefs::set_tools(true);
    rig.voices(&[FIRST]);
    rig.press_transcribe(FIRST);
    rig.sounds("see you at the station", "en", Stage::Settled);
    frames(&mut rig.live.vcx);
    let fix = rig.live.vcx.debug_bounds("transcript-ai-fix-1048576");
    let language = rig.live.vcx.debug_bounds("transcript-language-1048576");
    let (fix, language) = fix.zip(language).expect("both are drawn");
    assert!(
        fix.top() < language.bottom() && language.top() < fix.bottom(),
        "{fix:?} {language:?}"
    );
    assert!(fix.right() <= language.left());
}

#[gpui_kit::test]
fn every_window_shows_the_same_state(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.voices(&[FIRST]);
    rig.act(|app, window, cx| app.open_chat_in_new_window(GROUP, window, cx));
    rig.live.vcx.run_until_parked();
    rig.press_transcribe(FIRST);
    // The main window leaves the chat: the other one still shows it.
    rig.live.open(CHANNEL);
    rig.live.take(json!({"@type": "updateUnreadMessageCount"}));
    assert_eq!(rig.in_line(), 1);
    rig.sounds("for both", "en", Stage::Settled);
    assert_eq!(rig.transcript(FIRST), heard("for both"));
    let texts = rig.live.app.act(&mut rig.live.vcx, |app, cx| {
        let mut texts = Vec::new();
        app.in_every_window(cx, |app, _| {
            let Some(message) = app
                .window_session()
                .and_then(|session| session.loaded_message(GROUP, MessageId(FIRST)))
                .cloned()
            else {
                return;
            };
            let mut rows = [message];
            app.apply_device_transcripts(&mut rows);
            texts.push(format!("{:?}", rows[0].content).contains("for both"));
        });
        texts
    });
    assert_eq!(texts, [true, true]);
}
