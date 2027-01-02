//! AI on the text in the real message field, over a stubbed TDLib, and what
//! "AI tools" switched off leaves of it.
use crate::ui::dictation::tests::{Rig, english};
use crate::ui::dictation::words::WordsShown;
use crate::ui::status_note::NoteClick;
use crate::ui::task_rig_tests::{CHANNEL, GROUP, frames};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::TestAppContext;
use quill::ai_compose::{TouchUp, prefs};
use serde_json::{Value, json};
use std::time::Duration;

const ASKS: [&str; 3] = [
    "fixTextWithAi",
    "fixRecognizedTextWithAi",
    "composeTextWithAi",
];

fn style(name: &str) -> TouchUp {
    TouchUp::Style(name.into())
}

impl Rig {
    fn touch(&mut self, touch: TouchUp) {
        self.act(|app, window, cx| app.touch_up(touch, window, cx));
    }

    fn rewritten(&mut self, text: &str) {
        self.live.answer(
            "composeTextWithAi",
            json!({"@type": "formattedText", "text": text, "entities": []}),
        );
    }

    fn fixed(&mut self, text: &str) {
        self.live.answer(
            "fixTextWithAi",
            json!({"@type": "fixedText",
            "text": {"@type": "formattedText", "text": text, "entities": []},
            "diff_text": {"@type": "diffText", "text": text, "entities": []}}),
        );
    }

    fn asked(&mut self) -> Vec<Value> {
        ASKS.iter().flat_map(|kind| self.live.sent(kind)).collect()
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.live.vcx.debug_bounds(selector).is_some()
    }

    fn write(&mut self, text: &str) {
        let end = text.len();
        self.set_field(text, end..end);
        frames(&mut self.live.vcx);
    }

    fn styles(&mut self) {
        self.live
            .take(json!({"@type": "updateTextCompositionStyles", "styles": [
            {"@type": "textCompositionStyle", "name": "formal", "title": "Formal",
                "custom_emoji_id": "0"},
            {"@type": "textCompositionStyle", "name": "poem", "title": "Poem",
                "custom_emoji_id": "0"}]}));
    }
}

fn rig(cx: &mut TestAppContext) -> Rig {
    prefs::set_tools(true);
    Rig::new(cx, english())
}

#[gpui_kit::test]
fn the_button_is_there_from_the_first_letter_and_moves_nothing(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("");
    assert!(!rig.drawn("composer-ai"));
    let field = rig.live.vcx.debug_bounds("composer-dictate");
    rig.write("   ");
    assert!(!rig.drawn("composer-ai"), "blanks");
    rig.write("a");
    assert!(rig.drawn("composer-ai"), "no styles have come yet either");
    assert_eq!(rig.live.vcx.debug_bounds("composer-dictate"), field);
    // A dictation's "Enhance" stands in for it.
    rig.dictate();
    rig.hear("words");
    assert!(!rig.drawn("composer-ai"));
    assert!(rig.drawn("dictation-row"));
}

#[gpui_kit::test]
fn a_secret_chat_has_no_ai(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.open_secret_chat();
    rig.write("between us");
    assert!(!rig.drawn("composer-ai-place"));
    rig.touch(TouchUp::Fix);
    rig.touch(style("formal"));
    rig.dictate();
    rig.hear("also between us");
    rig.touch(TouchUp::Enhance);
    assert!(rig.asked().is_empty());
}

#[gpui_kit::test]
fn each_entry_rewrites_the_whole_field_or_the_selection(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("helo wrld");
    rig.touch(TouchUp::Fix);
    assert_eq!(
        rig.live.sent("fixTextWithAi")[0]["text"]["text"],
        "helo wrld"
    );
    rig.fixed("Hello world");
    assert_eq!(rig.composer(), "Hello world");

    rig.set_field("keep this, change that", 11..22);
    rig.touch(TouchUp::Translate("es".into()));
    let ask = rig.live.sent("composeTextWithAi").pop().unwrap();
    assert_eq!(ask["text"]["text"], "change that");
    assert_eq!(ask["translate_to_language_code"], "es");
    rig.rewritten("cambia eso");
    assert_eq!(rig.composer(), "keep this, cambia eso");

    rig.write("yo");
    rig.touch(style("formal"));
    let ask = rig.live.sent("composeTextWithAi").pop().unwrap();
    assert_eq!(ask["style_name"], "formal");
    rig.rewritten("Good day");
    assert_eq!(rig.composer(), "Good day");
    assert!(rig.sent_texts().is_empty(), "nothing is sent by it");
}

#[gpui_kit::test]
fn the_original_comes_back_and_a_second_style_starts_from_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("yo");
    rig.touch(style("formal"));
    rig.rewritten("Good day");
    rig.touch(style("poem"));
    let ask = rig.live.sent("composeTextWithAi").pop().unwrap();
    assert_eq!(ask["text"]["text"], "yo", "not the first rewrite");
    rig.rewritten("O day");
    assert_eq!(rig.composer(), "O day");
    rig.act(|app, window, cx| app.restore_touched(window, cx));
    assert_eq!(rig.composer(), "yo");
    rig.look(|app| assert!(app.touch_shown().is_none()));
}

#[gpui_kit::test]
fn typing_after_a_rewrite_is_typing(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("yo");
    rig.touch(style("formal"));
    rig.rewritten("Good day @al");
    let menu = |rig: &mut Rig| {
        let app = rig.live.app.clone();
        app.peek(&rig.live.vcx, |app, cx| app.mention_trigger(cx))
    };
    assert_eq!(menu(&mut rig), None, "nobody typed this one");
    rig.type_in("i");
    assert_eq!(menu(&mut rig).map(|(_, name)| name).as_deref(), Some("ali"));
    rig.look(|app| assert!(app.touch_shown().is_some(), "the original can come back"));
    rig.type_in(" **bold** ");
    assert_eq!(
        rig.composer(),
        "Good day @ali bold ",
        "the markers became a format"
    );
    rig.type_in("@bo");
    assert_eq!(menu(&mut rig).map(|(_, name)| name).as_deref(), Some("bo"));
}

#[gpui_kit::test]
fn an_edit_ends_what_the_field_held_before(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.live.take(
        json!({"@type": "updateNewMessage", "message": {"@type": "message",
        "id": 1_048_576, "chat_id": GROUP.0, "is_outgoing": true, "date": 1,
        "sender_id": {"@type": "messageSenderUser", "user_id": 1},
        "content": {"@type": "messageText",
            "text": {"@type": "formattedText", "text": "Old text", "entities": []}}}}),
    );
    rig.write("yo");
    rig.touch(style("formal"));
    rig.rewritten("Good day");
    rig.act(|app, window, cx| {
        let edit = app
            .main_session()
            .and_then(|s| s.last_editable_message(GROUP));
        app.begin_edit(edit.expect("editable"), window, cx);
    });
    assert_eq!(rig.composer(), "Old text");
    rig.look(|app| assert_eq!(app.touch_shown(), None, "nothing to restore into"));
    rig.touch(style("formal"));
    rig.rewritten("New text");
    rig.look(|app| assert!(app.touch_shown().is_some()));
    rig.act(|app, window, cx| app.clear_edit(window, cx));
    assert_eq!(rig.composer(), "Good day");
    rig.look(|app| assert_eq!(app.touch_shown(), None));
}

#[gpui_kit::test]
fn a_rewrite_is_one_undo_step(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("yo");
    rig.touch(style("formal"));
    rig.rewritten("Good day");
    rig.press("secondary-z");
    assert_eq!(rig.composer(), "yo");
    rig.look(|app| assert!(app.touch_shown().is_none(), "nothing to restore"));
    rig.press("secondary-shift-z");
    assert_eq!(rig.composer(), "Good day");
}

#[gpui_kit::test]
fn a_late_answer_to_changed_text_or_another_chat_is_dropped(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("yo");
    rig.touch(style("formal"));
    rig.type_in("u");
    rig.rewritten("Good day");
    assert_eq!(rig.composer(), "you");

    rig.touch(style("formal"));
    rig.live.open(CHANNEL);
    rig.rewritten("Good day");
    assert_eq!(rig.composer(), "");
    rig.live.open(GROUP);
    assert_eq!(rig.composer(), "you");
}

#[gpui_kit::test]
fn send_goes_out_with_what_is_visible(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("yo");
    rig.touch(style("formal"));
    rig.press("enter");
    assert_eq!(rig.sent_texts(), ["yo"]);
    rig.rewritten("Good day");
    assert_eq!(rig.composer(), "");
    assert_eq!(rig.sent_texts().len(), 1);
}

#[gpui_kit::test]
fn a_refusal_or_silence_keeps_the_text(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("yo");
    rig.touch(style("formal"));
    rig.live.answer(
        "composeTextWithAi",
        json!({"@type": "error", "code": 400, "message": "AICOMPOSE_FLOOD_PREMIUM"}),
    );
    assert_eq!(rig.composer(), "yo");
    rig.look(|app| assert!(app.touch_shown().is_none()));
    rig.touch(style("formal"));
    rig.live
        .vcx
        .executor()
        .advance_clock(Duration::from_secs(26));
    frames(&mut rig.live.vcx);
    rig.look(|app| assert!(app.touch_shown().is_none(), "it gave up"));
}

#[gpui_kit::test]
fn enhance_changes_only_the_dictated_part(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("Hi Ann.");
    rig.dictate();
    rig.hear("um see you their");
    // Pressed while speaking: the last words go along.
    rig.touch(TouchUp::Enhance);
    assert!(rig.asked().is_empty(), "the last word is still coming");
    rig.settle("Um see you their then.");
    let ask = rig.live.sent("fixRecognizedTextWithAi").pop().unwrap();
    assert_eq!(ask["text"]["text"], "Um see you their then.");
    // Typing beside it does not void the answer.
    rig.act(|app, _, cx| {
        app.composer
            .update(cx, |input, cx| input.set_selected_range(0..0, cx));
    });
    rig.type_in("- ");
    rig.live.answer(
        "fixRecognizedTextWithAi",
        json!({"@type": "formattedText", "text": "See you there then.", "entities": []}),
    );
    assert_eq!(rig.composer(), "- Hi Ann. See you there then.");
    rig.look(|app| assert_eq!(app.words_shown(), Some(WordsShown::Done)));
    // A style starts from what was dictated.
    rig.touch(style("formal"));
    let ask = rig.live.sent("composeTextWithAi").pop().unwrap();
    assert_eq!(ask["text"]["text"], "Um see you their then.");
    rig.rewritten("Until then.");
    assert_eq!(rig.composer(), "- Hi Ann. Until then.");
    rig.act(|app, window, cx| app.restore_touched(window, cx));
    assert_eq!(rig.composer(), "- Hi Ann. Um see you their then.");
}

#[gpui_kit::test]
fn a_change_of_the_dictated_part_voids_the_answer(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("");
    rig.dictate();
    rig.hear("one two");
    rig.dictate();
    rig.settle("One two.");
    rig.touch(TouchUp::Enhance);
    rig.act(|app, _, cx| {
        app.composer
            .update(cx, |input, cx| input.set_selected_range(0..3, cx));
    });
    rig.type_in("Three");
    rig.live.answer(
        "fixRecognizedTextWithAi",
        json!({"@type": "formattedText", "text": "1, 2.", "entities": []}),
    );
    assert_eq!(rig.composer(), "Three two.");
}

#[gpui_kit::test]
fn all_options_opens_the_full_window(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.styles();
    rig.write("one line");
    rig.act(|app, window, cx| app.open_ai_compose(window, cx));
    rig.look(|app| assert!(app.ai_compose.open.is_some()));
}

#[gpui_kit::test]
fn the_hint_shows_until_the_menu_was_used(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    prefs::update(|prefs| prefs.tooltip_hidden = false);
    rig.write("yo");
    rig.touch(style("formal"));
    assert!(prefs::current().tooltip_hidden, "gone for good");
}

// ------------------------------------------------------- "AI tools" off

#[gpui_kit::test]
fn hidden_tools_leave_nothing_and_undo_brings_them_back(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("a draft");
    rig.act(|app, _, cx| app.hide_ai_tools(cx));
    assert!(!rig.drawn("composer-ai-place"), "no gap either");
    assert_eq!(rig.composer(), "a draft");
    rig.look(|app| assert!(!app.send_options_state().ai_compose_available));
    rig.dictate();
    rig.hear("words");
    assert!(!rig.drawn("dictation-enhance"));
    rig.touch(TouchUp::Enhance);
    rig.act(|app, window, cx| {
        app.open_ai_compose(window, cx);
        assert!(app.ai_compose.open.is_none());
        assert!(!app.ai_compose_apply_by_key(window, cx), "the shortcut");
    });
    assert!(rig.asked().is_empty());
    let click = rig.act(|app, _, _| app.connection.note().clone());
    assert!(matches!(
        click.click(),
        NoteClick::AiToolsOn { style: None, .. }
    ));
    rig.act(|app, _, cx| app.switch_ai_tools(true, cx));
    rig.look(|app| assert!(app.send_options_state().ai_compose_available));
}

#[gpui_kit::test]
fn no_request_leaves_while_the_tools_are_off(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    prefs::set_tools(false);
    rig.act(|app, _, _| {
        let live = app.window_client_mut().expect("signed in");
        let driver = &mut live.driver;
        let request = quill::ai_compose::AiRequest::Fix { text: "x".into() };
        assert!(driver.ai_box_request(GROUP, &request).is_err());
        assert!(driver.ai_auto_rewrite_request(GROUP, &request).is_err());
        assert!(driver.ai_apply_in_place(GROUP, "x", "formal").is_err());
        assert!(driver.ai_touch_up(GROUP, "x", &TouchUp::Fix).is_err());
        assert!(driver.polish_dictation(GROUP, "x", None).is_err());
        assert!(driver.fix_text_with_ai(GROUP, "x").is_err());
        assert!(driver.compose_text_with_ai(GROUP, "x").is_err());
        assert!(driver.create_rich_message_with_ai(GROUP, "x").is_err());
        let message = quill::ids::MessageId(5);
        assert!(
            driver
                .fix_recognized_text_with_ai(GROUP, message, "x")
                .is_err()
        );
        assert!(driver.press_message_summary(GROUP, message).is_err());
    });
    assert!(rig.asked().is_empty());
    for kind in ["createRichMessageWithAi", "summarizeMessage"] {
        assert!(rig.live.sent(kind).is_empty());
    }
}

#[gpui_kit::test]
fn a_request_on_its_way_is_dropped_by_the_switch(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.write("yo");
    rig.touch(style("formal"));
    rig.act(|app, _, cx| app.switch_ai_tools(false, cx));
    rig.rewritten("Good day");
    assert_eq!(rig.composer(), "yo");
    // What AI wrote before is the person's text now.
    rig.act(|app, _, cx| app.switch_ai_tools(true, cx));
    rig.touch(style("formal"));
    rig.rewritten("Good day");
    rig.act(|app, _, cx| app.switch_ai_tools(false, cx));
    assert_eq!(rig.composer(), "Good day");
}

#[gpui_kit::test]
fn an_automatic_style_rests_and_a_waiting_message_goes_once(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.live
        .take(json!({"@type": "updateChatTextCompositionParameters",
        "chat_id": GROUP.0, "text_composition_parameters":
        {"@type": "textCompositionParameters", "style_name": "formal",
            "translate_to_language_code": "", "add_emojis": false}}));
    rig.write("yo");
    rig.press("enter");
    assert!(rig.sent_texts().is_empty(), "it waits for its rewrite");
    rig.act(|app, _, cx| app.switch_ai_tools(false, cx));
    assert_eq!(rig.sent_texts(), ["yo"], "as it was written");
    rig.rewritten("Good day");
    assert_eq!(rig.sent_texts().len(), 1);
    let asked = rig.asked().len();
    rig.write("again");
    rig.press("enter");
    assert_eq!(rig.sent_texts(), ["yo", "again"]);
    assert_eq!(rig.asked().len(), asked);
}

#[gpui_kit::test]
fn a_shared_style_says_the_tools_are_off_and_offers_them(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    prefs::set_tools(false);
    rig.act(|app, window, cx| app.open_ai_style_preview("pirate".into(), window, cx));
    assert!(rig.live.sent("searchTextCompositionStyle").is_empty());
    let note = rig.act(|app, _, _| app.connection.note().clone());
    assert!(matches!(
        note.click(),
        NoteClick::AiToolsOn { style: Some(style), .. } if style == "pirate"
    ));
}

#[gpui_kit::test]
fn the_switch_is_found_by_searching_for_ai(_: &mut TestAppContext) {
    let ctx = quill::settings_catalog::SearchContext {
        text: &quill::lang::tr,
        english: &quill::lang::english,
        platform: quill::settings_catalog::Platforms::current(),
        recent: &[],
        agent_access: false,
    };
    let hits = quill::settings_catalog::search("AI", &ctx);
    assert!(hits.iter().any(|hit| hit.target.id() == "chats.ai_tools"));
}
