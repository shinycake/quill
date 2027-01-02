//! Dictation into the real message field. The recognizer and the microphone
//! are stand-ins: each test says what was heard and when.
use super::languages::LanguageOf;
use super::tests::{Rig, english};
use super::words::WordsShown;
use crate::ui::mic_notice::MicNotice;
use crate::ui::recording_state::CaptureFor;
use crate::ui::task_rig_tests::{CHANNEL, GROUP, frames};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{EntityInputHandler as _, TestAppContext};
use quill::dictation::mic::{MicEnd, MicState};
use quill::dictation::worker::{Choice, KnownBy, Output, Stage};
use serde_json::json;
use std::ops::Range;
use std::time::Duration;

impl Rig {
    /// The dictation button.
    pub(in crate::ui) fn dictate(&mut self) {
        self.act(|app, _, cx| app.toggle_dictation(cx));
    }

    pub(in crate::ui) fn hear_in(&mut self, text: &str, language: &str, stage: Stage) {
        self.hear_output(Output::of(text, language, KnownBy::Speech, stage));
    }

    pub(super) fn hear_output(&mut self, output: Output) {
        self.act(|app, _, _| {
            let words = app.words().expect("a dictation");
            words.recognizer.say(output);
        });
        // What is heard is written in the field's own window.
        frames(&mut self.live.vcx);
    }

    pub(in crate::ui) fn hear(&mut self, text: &str) {
        self.hear_in(text, "en", Stage::Listening);
    }

    /// The last words came.
    pub(in crate::ui) fn settle(&mut self, text: &str) {
        self.hear_in(text, "en", Stage::Settled);
    }

    pub(in crate::ui) fn set_field(&mut self, text: &str, selection: Range<usize>) {
        self.act(|app, window, cx| {
            app.composer.update(cx, |input, cx| {
                input.set_value(text.to_owned(), window, cx);
                input.set_selected_range(selection, cx);
                input.focus(window, cx);
            });
        });
    }

    fn select(&mut self, selection: Range<usize>) {
        self.act(|app, _, cx| {
            app.composer
                .update(cx, |input, cx| input.set_selected_range(selection, cx));
        });
    }

    fn selection(&mut self) -> Range<usize> {
        self.live.app.peek(&self.live.vcx, |app, cx| {
            app.composer.read(cx).selected_range()
        })
    }

    fn unsettled(&mut self) -> usize {
        self.live.app.peek(&self.live.vcx, |app, cx| {
            app.composer.read(cx).unsettled().len()
        })
    }

    pub(in crate::ui) fn type_in(&mut self, text: &str) {
        self.live.vcx.simulate_input(text);
        frames(&mut self.live.vcx);
    }

    pub(in crate::ui) fn press(&mut self, keys: &str) {
        self.live.vcx.update(|window, cx| window.press(keys, cx));
        frames(&mut self.live.vcx);
    }

    fn state(&mut self) -> Option<WordsShown> {
        self.look(|app| app.words_shown())
    }

    fn pass(&mut self, time: Duration) {
        self.live.vcx.executor().advance_clock(time);
        frames(&mut self.live.vcx);
    }
}

fn rig(cx: &mut TestAppContext) -> Rig {
    Rig::new(cx, english())
}

#[gpui_kit::test]
fn words_appear_in_the_field_as_they_are_spoken_and_settle(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("Dear all,", 9..9);
    rig.dictate();
    assert_eq!(rig.state(), Some(WordsShown::Listening));
    rig.hear("see you");
    assert_eq!(rig.composer(), "Dear all, see you");
    assert!(rig.unsettled() > 0, "they may still change");
    rig.hear("see you at ten");
    assert_eq!(rig.composer(), "Dear all, see you at ten");
    rig.dictate();
    assert_eq!(rig.state(), Some(WordsShown::Finishing));
    rig.settle("see you at ten.");
    assert_eq!(rig.composer(), "Dear all, see you at ten.");
    assert_eq!(rig.unsettled(), 0);
    assert_eq!(rig.state(), Some(WordsShown::Done));
    assert_eq!(rig.selection(), 25..25, "the caret is after the words");
}

#[gpui_kit::test]
fn a_selection_stays_until_the_first_words_and_when_none_come(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("I am very late", 5..14);
    rig.dictate();
    assert_eq!(rig.composer(), "I am very late");
    assert_eq!(rig.selection(), 5..14, "the click did not take it");
    rig.dictate();
    rig.settle("");
    assert_eq!(rig.composer(), "I am very late");
    assert_eq!(rig.selection(), 5..14, "nothing was heard");
    assert_eq!(rig.state(), None);
    rig.dictate();
    rig.hear("almost there");
    assert_eq!(rig.composer(), "I am almost there");
}

#[gpui_kit::test]
fn one_undo_takes_back_one_dictation_and_gives_the_selection_back(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("I am very late", 5..14);
    rig.dictate();
    rig.hear("almost");
    rig.hear("almost there");
    // The caret elsewhere and back is no step.
    rig.select(0..0);
    rig.hear("almost there now");
    rig.dictate();
    rig.settle("Almost there now");
    let whole = rig.composer();
    rig.press("secondary-z");
    assert_eq!(rig.composer(), "I am very late");
    assert_eq!(rig.selection(), 5..14);
    rig.press("secondary-shift-z");
    assert_eq!(rig.composer(), whole);
}

#[gpui_kit::test]
fn what_is_typed_while_speaking_stays_and_is_a_step_of_its_own(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("hello there");
    rig.type_in(", my");
    assert_eq!(rig.composer(), "hello there, my");
    rig.hear("hello there friend");
    assert_eq!(rig.composer(), "hello there, my friend");
    rig.dictate();
    rig.settle("Hello there friend.");
    assert_eq!(rig.composer(), "Hello there, my friend.");
    rig.press("secondary-z");
    assert_eq!(rig.composer(), "hello there, my", "the words after it");
    rig.press("secondary-z");
    assert!(
        rig.composer().starts_with("hello there"),
        "{}",
        rig.composer()
    );
}

#[gpui_kit::test]
fn a_late_correction_leaves_a_changed_word_alone(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("meet jon at noon");
    rig.select(5..8);
    rig.type_in("John");
    rig.dictate();
    rig.settle("Meet Joan at noon.");
    assert_eq!(rig.composer(), "Meet John at noon.");
}

#[gpui_kit::test]
fn the_next_words_go_where_the_person_clicked(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("One. Two.", 9..9);
    rig.dictate();
    rig.hear("three");
    rig.select(4..4);
    rig.hear("three four");
    assert_eq!(rig.composer(), "One. four Two. three");
}

#[gpui_kit::test]
fn send_takes_the_last_words_along_and_sends_once(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("see you at");
    rig.press("enter");
    assert!(rig.sent_texts().is_empty(), "the last word is still coming");
    rig.press("enter");
    rig.act(|app, window, cx| {
        app.submit_from_send_button(Default::default(), window, cx);
    });
    rig.settle("See you at ten.");
    assert_eq!(rig.sent_texts(), ["See you at ten."]);
    assert_eq!(rig.composer(), "");
    assert_eq!(rig.state(), None);
    rig.pass(Duration::from_secs(10));
    assert_eq!(rig.sent_texts().len(), 1);
}

#[gpui_kit::test]
fn words_that_never_settle_are_ordinary_text_in_the_end(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("see yuo");
    assert!(rig.unsettled() > 0);
    rig.dictate();
    rig.pass(Duration::from_secs(6));
    assert_eq!(rig.composer(), "see yuo");
    assert_eq!(rig.unsettled(), 0, "spelling marks may show now");
}

#[gpui_kit::test]
fn what_is_visible_goes_when_the_last_words_never_come(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("see you");
    rig.press("enter");
    rig.pass(Duration::from_secs(6));
    assert_eq!(rig.sent_texts(), ["see you"]);
}

#[gpui_kit::test]
fn it_stops_by_itself_after_thirty_quiet_seconds(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.pass(Duration::from_secs(20));
    rig.hear("still here");
    rig.pass(Duration::from_secs(20));
    assert_eq!(rig.state(), Some(WordsShown::Listening), "words count anew");
    rig.pass(Duration::from_secs(11));
    assert_eq!(rig.state(), Some(WordsShown::Finishing));
    rig.look(|app| assert!(!app.recording_busy(), "the microphone is free"));
    rig.settle("Still here.");
    assert_eq!(rig.composer(), "Still here.");
}

#[gpui_kit::test]
fn another_chat_gets_nothing_and_the_words_stay_in_the_draft(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("for this group only");
    rig.live.open(CHANNEL);
    assert_eq!(rig.state(), None);
    rig.look(|app| assert!(!app.recording_busy(), "the microphone is free"));
    quill::wake::DICTATION.poke();
    frames(&mut rig.live.vcx);
    assert_eq!(rig.composer(), "");
    rig.live.open(GROUP);
    assert_eq!(rig.composer(), "for this group only");
}

#[gpui_kit::test]
fn another_program_in_front_does_not_stop_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.dictate();
    rig.live.vcx.deactivate_window();
    frames(&mut rig.live.vcx);
    assert_eq!(rig.state(), Some(WordsShown::Listening));
}

#[gpui_kit::test]
fn escape_only_stops_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("keep this");
    rig.press("escape");
    assert_eq!(rig.state(), Some(WordsShown::Finishing));
    assert_eq!(rig.composer(), "keep this");
    rig.look(|app| assert!(app.main_session().unwrap().open_chat_id().is_some()));
}

#[gpui_kit::test]
fn the_shortcut_starts_and_stops_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("text stays", 10..10);
    rig.press("secondary-shift-j");
    assert_eq!(rig.state(), Some(WordsShown::Listening));
    rig.press("secondary-shift-j");
    assert_eq!(rig.state(), Some(WordsShown::Finishing));
}

#[gpui_kit::test]
fn the_microphone_has_one_owner(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.record();
    rig.dictate();
    assert_eq!(rig.state(), None, "a voice message records");
    rig.act(|app, _, cx| app.cancel_recording(cx));
    rig.live.take(
        json!({"@type": "updateChatPermissions", "chat_id": GROUP.0, "permissions":
        {"@type": "chatPermissions", "can_send_basic_messages": true,
            "can_send_voice_notes": true}}),
    );
    rig.dictate();
    rig.hear("words");
    rig.act(|app, _, cx| app.start_voice_recording(cx));
    assert_eq!(rig.state(), Some(WordsShown::Finishing));
    rig.look(|app| assert_eq!(app.recording.purpose(), Some(CaptureFor::Message)));
    rig.act(|app, _, cx| app.cancel_recording(cx));
    // A call, and the lock.
    for stop in [0, 1] {
        rig.settle("words");
        rig.dictate();
        rig.hear("more");
        rig.act(|app, _, cx| match stop {
            0 => app.with_capture_access(false, |_, _| {}, cx),
            _ => app.close_for_lock(cx),
        });
        assert_eq!(rig.state(), Some(WordsShown::Finishing));
        rig.look(|app| assert!(!app.recording_busy()));
    }
}

#[gpui_kit::test]
fn an_open_composition_is_left_alone(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("one");
    rig.act(|app, window, cx| {
        app.composer.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "に", None, window, cx);
        });
    });
    rig.hear("one two");
    assert_eq!(rig.composer(), "oneに", "the words wait");
    rig.act(|app, window, cx| {
        app.composer.update(cx, |input, cx| {
            input.replace_text_in_range(None, "日", window, cx);
        });
    });
    assert!(rig.composer().contains('日'));
    assert!(rig.composer().contains("two"), "{}", rig.composer());
}

#[gpui_kit::test]
fn spoken_words_open_no_menus_and_are_not_rewritten(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    for heard in ["/start", "@ali", ":smile", "**bold**", ":-)"] {
        rig.hear(heard);
        assert_eq!(rig.composer(), heard);
        rig.live.app.peek(&rig.live.vcx, |app, cx| {
            assert!(!app.chat_ui.command_menu.is_open(), "{heard}");
            assert!(!app.composer_ui.suggest.is_showing(), "{heard}");
            assert!(app.mention_trigger(cx).is_none(), "{heard}");
        });
    }
}

#[gpui_kit::test]
fn the_other_side_sees_typing_and_the_draft_waits(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    let before = rig.live.sent("setChatDraftMessage").len();
    for heard in ["a", "a b", "a b c", "a b c d"] {
        rig.hear(heard);
    }
    assert!(!rig.live.sent("sendChatAction").is_empty());
    assert_eq!(
        rig.live.sent("setChatDraftMessage").len(),
        before,
        "no request for each word"
    );
}

#[gpui_kit::test]
fn another_language_hears_it_again_and_keeps_what_was_changed(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("Note:", 5..5);
    rig.dictate();
    rig.hear("pree vyet meer");
    rig.select(11..15);
    rig.type_in("yet!");
    rig.act(|app, _, cx| app.pick_dictation_language(LanguageOf::Words, "ru", cx));
    rig.look(|app| {
        let words = app.words().expect("it goes on");
        assert_eq!(words.recognizer.choice(), Choice::Picked("ru".into()));
    });
    rig.hear_in("При", "ru", Stage::CatchingUp);
    assert!(rig.composer().contains("pree"), "not word by word");
    rig.hear_in("Привет всем людям", "ru", Stage::Listening);
    assert_eq!(rig.composer(), "Note: Привет yet! людям");
    rig.press("secondary-z");
    assert!(rig.composer().contains("pree"), "a step of its own");
    // The next one in this chat starts with it, and another chat's does not.
    rig.hear_in("", "ru", Stage::Settled);
    rig.act(|app, _, _| {
        let account = app.main_session().unwrap().id;
        let start = |choice: Option<Choice>| match choice {
            Some(Choice::Auto { start, .. } | Choice::Picked(start)) => start,
            None => String::new(),
        };
        assert_eq!(start(app.dictation_choice(account)), "ru");
    });
}

#[gpui_kit::test]
fn a_language_without_a_model_is_offered_and_the_rest_goes_on(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    let mut output = Output::of("hola", "en", KnownBy::Start, Stage::Listening);
    output.missing = Some("es".into());
    rig.act(|app, _, _| app.words().unwrap().recognizer.say(output));
    frames(&mut rig.live.vcx);
    assert_eq!(rig.composer(), "hola");
    assert!(
        rig.live.sent("downloadFile").is_empty(),
        "nothing by itself"
    );
    let account = rig.look(|app| app.main_session().unwrap().id);
    rig.act(|app, _, cx| app.get_dictation_language(account, "es", cx));
    assert_eq!(
        rig.live.sent("downloadFile").len(),
        1,
        "the helpers are here"
    );
    assert_eq!(rig.state(), Some(WordsShown::Listening));
}

#[gpui_kit::test]
fn a_microphone_that_goes_away_leaves_the_words(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("half a");
    rig.act(|app, _, _| {
        let mic = app.words().and_then(|words| words.mic()).expect("open");
        mic.set_fixture(MicState::Ended(MicEnd::Lost));
    });
    frames(&mut rig.live.vcx);
    assert_eq!(rig.composer(), "half a");
    rig.look(|app| {
        assert_eq!(app.chat_ui.mic_notice, Some(MicNotice::Missing));
        assert!(!app.recording_busy());
    });
}

#[gpui_kit::test]
fn a_slow_microphone_is_missed_and_then_goes_on(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.set_field("", 0..0);
    rig.dictate();
    let tell = |rig: &mut Rig, state| {
        rig.act(|app, _, _| {
            let mic = app.words().and_then(|words| words.mic()).expect("open");
            mic.set_fixture(state);
        });
        frames(&mut rig.live.vcx);
    };
    tell(&mut rig, MicState::Silent);
    rig.look(|app| assert_eq!(app.chat_ui.mic_notice, Some(MicNotice::Missing)));
    assert_eq!(rig.state(), Some(WordsShown::Listening), "it waits on");
    tell(&mut rig, MicState::Open);
    rig.look(|app| assert_eq!(app.chat_ui.mic_notice, None, "taken back"));
    rig.hear("here I am");
    assert_eq!(rig.composer(), "here I am");
    assert_eq!(rig.state(), Some(WordsShown::Listening));
}

#[gpui_kit::test]
fn a_refused_microphone_says_so_at_the_dictation_button(cx: &mut TestAppContext) {
    use crate::ui::capture_access::Access;
    let mut rig = rig(cx);
    rig.act(|app, _, _| {
        app.recording.device_os.access = std::sync::Arc::new(|_| Access::Denied);
    });
    rig.dictate();
    assert_eq!(rig.state(), None);
    rig.look(|app| assert_eq!(app.chat_ui.mic_notice, Some(MicNotice::Refused)));
}

#[gpui_kit::test]
fn the_first_use_names_the_languages_and_opens_no_microphone(cx: &mut TestAppContext) {
    let mut rig = Rig::new(cx, Vec::new());
    rig.dictate();
    rig.look(|app| {
        assert!(app.chat_ui.dictation_setup.is_some());
        assert!(!app.recording_busy());
    });
    assert!(rig.live.vcx.debug_bounds("dictation-setup").is_some());
    assert!(
        rig.live.sent("downloadFile").is_empty(),
        "not before the click"
    );
    rig.act(|app, _, cx| app.download_dictation_setup(cx));
    // English and Russian are in one file, and the helpers are shipped.
    assert_eq!(rig.live.sent("downloadFile").len(), 1);
    rig.act(|app, _, _| app.preferences.dictation.shelf = super::Shelf::Read(english()));
    assert_eq!(rig.state(), None, "nothing listens by itself");
    rig.dictate();
    assert_eq!(rig.state(), Some(WordsShown::Listening));
    rig.look(|app| assert!(app.chat_ui.dictation_setup.is_none()));
}

#[gpui_kit::test]
fn an_edit_of_a_sent_message_is_dictated_into_too(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.live.take(
        json!({"@type": "updateNewMessage", "message": {"@type": "message",
        "id": 1_048_576, "chat_id": GROUP.0, "is_outgoing": true, "date": 1,
        "sender_id": {"@type": "messageSenderUser", "user_id": 1},
        "content": {"@type": "messageText",
            "text": {"@type": "formattedText", "text": "Old text", "entities": []}}}}),
    );
    rig.act(|app, window, cx| {
        if let Some(edit) = app
            .main_session()
            .and_then(|s| s.last_editable_message(GROUP))
        {
            app.begin_edit(edit, window, cx);
        }
    });
    rig.dictate();
    rig.hear("and more");
    assert!(rig.composer().ends_with("and more"), "{}", rig.composer());
}
