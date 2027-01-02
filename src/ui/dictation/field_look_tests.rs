//! How the message field looks around a dictation: its buttons in a narrow
//! window, the hint of the AI button, the spelling marks, and the words
//! written while another program is in front.
use super::tests::{Rig, english};
use crate::ui::task_rig_tests::frames;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::{Bounds, Pixels, TestAppContext, px, size};
use quill::ai_compose::prefs;
use quill::layout_style::LayoutStyle;
use quill::spellcheck::Misspelling;

const BUTTONS: [&str; 2] = ["composer-dictate", "composer-buttons-row"];

impl Rig {
    fn bounds(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.live.vcx.debug_bounds(selector)
    }

    fn narrow(&mut self) {
        self.live.vcx.simulate_resize(size(px(400.), px(700.)));
        frames(&mut self.live.vcx);
    }

    fn holds(&mut self, text: &str) {
        self.set_field(text, text.len()..text.len());
        frames(&mut self.live.vcx);
    }

    /// The ranges of the field with a spelling mark.
    fn marked(&mut self, word: &str) -> usize {
        self.act(|app, _, cx| {
            app.chat_prefs.spellcheck_enabled = true;
            let text = app.composer.read(cx).value().to_string();
            let start = text.find(word).expect("the word is in the field");
            let found = Misspelling {
                word: word.into(),
                start,
                end: start + word.len(),
            };
            app.composer_ui.spelling.underlines.text = text;
            app.composer_ui.spelling.underlines.found = vec![found];
            app.sync_spellcheck_decorations(cx);
            app.composer.read(cx).decorations().len()
        })
    }
}

fn rig(cx: &mut TestAppContext) -> Rig {
    prefs::set_tools(true);
    let mut rig = Rig::new(cx, english());
    rig.holds("");
    rig
}

#[gpui_kit::test]
fn a_narrow_window_gives_the_field_its_own_line_and_nothing_moves(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    assert_eq!(rig.bounds("composer-buttons-row"), None, "room enough");
    rig.narrow();
    let before = BUTTONS.map(|one| rig.bounds(one));
    assert!(before.iter().all(Option::is_some), "{before:?}");
    rig.holds("a");
    assert_eq!(BUTTONS.map(|one| rig.bounds(one)), before);
    for selector in ["composer-ai", "composer-dictate", "composer-send"] {
        let Some(button) = rig.bounds(selector) else {
            assert_eq!(selector, "composer-send", "{selector} is out of reach");
            continue;
        };
        assert!(button.left() >= px(0.) && button.right() <= px(400.));
    }
}

#[gpui_kit::test]
fn no_place_is_kept_for_the_ai_button_while_dictating(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    assert!(rig.bounds("composer-ai-place").is_some());
    rig.dictate();
    rig.hear("words");
    assert_eq!(rig.bounds("composer-ai-place"), None);
}

#[gpui_kit::test]
fn the_ai_hint_stands_above_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    prefs::update(|prefs| prefs.tooltip_hidden = false);
    for narrow in [false, true] {
        if narrow {
            rig.narrow();
        }
        rig.holds("a\nb\nc");
        let hint = rig.bounds("composer-ai-hint").expect("the hint");
        let field = rig.bounds("composer-input-row").expect("the field");
        assert!(hint.bottom() <= field.top(), "{hint:?} over {field:?}");
    }
    prefs::update(|prefs| prefs.tooltip_hidden = true);
}

#[gpui_kit::test]
fn words_are_spell_checked_once_they_settled(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.holds("teh");
    assert_eq!(rig.marked("teh"), 1);
    rig.dictate();
    rig.hear("speling");
    assert_eq!(rig.marked("speling"), 0, "it may still change");
    assert_eq!(rig.marked("teh"), 1, "what was typed is marked");
    rig.dictate();
    rig.settle("speling");
    assert_eq!(rig.marked("speling"), 1);
}

#[gpui_kit::test]
fn the_recognized_text_has_its_own_send(cx: &mut TestAppContext) {
    use quill::dictation::worker::{KnownBy, Output, Stage};
    let mut rig = rig(cx);
    rig.record();
    rig.act(|app, _, _| {
        let live = app.recording.live_text().expect("a live text");
        let words = Output::of("see you", "en", KnownBy::Speech, Stage::Listening);
        live.recognizer().say(words);
    });
    frames(&mut rig.live.vcx);
    assert!(rig.bounds("live-text-send").is_some(), "while speaking");
    rig.act(|app, _, cx| app.toggle_record_pause(cx));
    assert!(rig.bounds("live-text-send").is_some(), "and while paused");
}

#[gpui_kit::test]
fn in_the_background_the_rows_follow_a_growing_field_at_once(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.act(|app, _, cx| {
        app.set_appearance(cx, |appearance| appearance.layout = LayoutStyle::Floating);
    });
    let glide = |rig: &mut Rig| {
        let app = rig.live.app.clone();
        app.peek(&rig.live.vcx, |app, cx| app.composer_glide_ms(cx))
    };
    assert!(glide(&mut rig) > 0);
    rig.live.vcx.deactivate_window();
    frames(&mut rig.live.vcx);
    assert_eq!(glide(&mut rig), 0, "nothing ticks there");
}

#[gpui_kit::test]
fn the_field_keeps_the_room_the_notes_promise(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let text = "Hey! Running ten minutes late, see you at the cafe near the station.";
    rig.act(|app, _, cx| {
        app.set_appearance(cx, |appearance| appearance.layout = LayoutStyle::Classic);
    });
    rig.holds(text);
    // The size the field was squeezed at, and some around it.
    for width in [760., 640., 700., 800., 900., 1000.] {
        rig.live.vcx.simulate_resize(size(px(width), px(720.)));
        frames(&mut rig.live.vcx);
        let field = rig.bounds("composer-field").expect("the field");
        assert!(field.size.width >= px(220.), "{width}: {field:?}");
        if width == 760. {
            assert!(rig.bounds("composer-buttons-row").is_some());
            assert!(field.size.width >= px(400.), "a line of its own: {field:?}");
        }
    }
}

#[gpui_kit::test]
fn arabic_starts_at_the_right_while_it_comes(cx: &mut TestAppContext) {
    use quill::dictation::worker::{KnownBy, Output, Stage};
    let mut rig = rig(cx);
    rig.record();
    let mut at = Vec::new();
    for text in ["see", "\u{645}\u{631}\u{62d}\u{628}\u{627}"] {
        rig.act(|app, _, _| {
            let live = app.recording.live_text().expect("a live text");
            let words = Output::of(text, "ar", KnownBy::Speech, Stage::Listening);
            live.recognizer().say(words);
        });
        frames(&mut rig.live.vcx);
        let rtl = rig.look(|app| app.live_text_shown().map(|one| one.rtl()));
        at.push(rtl);
    }
    assert_eq!(at, [Some(false), Some(true)]);
}
