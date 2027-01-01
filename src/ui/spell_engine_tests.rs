//! The platform spell engine is built on a background task and swapped in
//! when ready: starting a build never waits for it, and the wordlist keeps
//! answering until then.
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::spell_state::EngineBuilder;
use crate::ui::spellcheck_ui::SpellInfo;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::spell_dict::EngineKind;
use quill::spellcheck::SpellChecker;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(900.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(
                window,
                cx,
                None,
                Some(ScreenshotDemo::named("ready-privacy")),
            )
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| crate::ui::shell::QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("app built");
    (app, VisualTestContext::from_window(handle.into(), cx))
}

fn engine_for(chosen: &[String]) -> (Arc<SpellChecker>, SpellInfo) {
    (
        Arc::new(SpellChecker::wordlist()),
        SpellInfo {
            kind: EngineKind::System,
            available: vec!["xx".into()],
            active: vec!["xx".into()],
            chosen: chosen.to_vec(),
        },
    )
}

/// A backend that builds at once.
fn fast_engine(chosen: &[String]) -> (Arc<SpellChecker>, SpellInfo) {
    engine_for(chosen)
}

/// One test's gate: a build made by `builder` waits until `open` is called,
/// like a cold COM or spell-server start finishing. No clock and no shared
/// statics: every test owns its gate, so tests cannot affect each other.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
    build_finished: AtomicBool,
}

impl Gate {
    fn open(&self) {
        *self.open.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.opened.notify_all();
    }

    fn build_finished(&self) -> bool {
        self.build_finished.load(Ordering::SeqCst)
    }

    /// Blocks until the test opens the gate. The test executor runs the
    /// build only when the test drives it, after the gate is open.
    fn build(&self, chosen: &[String]) -> (Arc<SpellChecker>, SpellInfo) {
        let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let _released = self
            .opened
            .wait_while(open, |open| !*open)
            .unwrap_or_else(|e| e.into_inner());
        self.build_finished.store(true, Ordering::SeqCst);
        engine_for(chosen)
    }
}

fn gated_builder(gate: &Arc<Gate>) -> EngineBuilder {
    let gate = gate.clone();
    Arc::new(move |chosen| gate.build(chosen))
}

#[gpui_kit::test]
fn slow_engine_build_does_not_block_and_swaps_in(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let old = app.act_in(&mut vcx, |app, _, _| app.spell.checker.clone());
    let gate = Arc::new(Gate::default());
    app.act_in(&mut vcx, |app, _, cx| {
        app.spell.engine_builder = gated_builder(&gate);
        app.set_spell_languages(vec!["xx".into()], cx);
    });
    // Starting the build returned while the build is still blocked on the
    // gate, with the old engine in place.
    assert!(!gate.build_finished());
    app.act_in(&mut vcx, |app, _, _| {
        assert!(app.spell.engine_build.is_building());
        assert!(Arc::ptr_eq(&app.spell.checker, &old));
        assert_eq!(app.spell.info.chosen, vec!["xx".to_string()]);
    });
    // Releasing the build lets the swap happen, and only then.
    gate.open();
    vcx.run_until_parked();
    assert!(gate.build_finished());
    app.act_in(&mut vcx, |app, _, _| {
        assert!(!app.spell.engine_build.is_building());
        assert!(!Arc::ptr_eq(&app.spell.checker, &old));
        assert_eq!(app.spell.info.active, vec!["xx".to_string()]);
    });
}

#[gpui_kit::test]
fn words_learned_while_loading_survive_the_swap(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        app.spell.checker.set_app_words(["zorbleflux".to_string()]);
        app.spell.engine_builder = Arc::new(fast_engine);
        app.start_spell_engine(Vec::new(), cx);
    });
    vcx.run_until_parked();
    app.act_in(&mut vcx, |app, _, _| {
        assert!(app.spell.checker.is_correct("zorbleflux"));
    });
}

#[test]
fn provisional_checker_is_the_wordlist_with_no_dictionary_calls() {
    let (checker, info, _) = QuillApp::provisional_spellchecker();
    assert!(checker.is_correct("hello"));
    assert!(info.active.is_empty() && info.available.is_empty());
}

/// Judges every word wrong and counts how often it was asked.
struct CountingBackend(std::sync::atomic::AtomicUsize);

impl quill::spellcheck::SpellBackend for CountingBackend {
    fn handles(&self, _: quill::spellcheck::Script, _: &str) -> bool {
        true
    }
    fn is_correct(&self, _: &str) -> bool {
        self.0.fetch_add(1, Ordering::SeqCst);
        false
    }
    fn suggestions(&self, _: &str, _: usize) -> Vec<String> {
        Vec::new()
    }
}

/// Ignoring a word drops its underline by its text: the spell backend is
/// not asked on the UI thread (sweep 13-057).
#[gpui_kit::test]
fn ignoring_a_word_does_not_ask_the_backend_on_the_ui_thread(cx: &mut TestAppContext) {
    use crate::ui::actions::SpellingIgnore;
    use quill::spellcheck::Misspelling;
    let (app, mut vcx) = new_app(cx);
    let backend = Arc::new(CountingBackend(Default::default()));
    app.act_in(&mut vcx, |app, _, cx| {
        app.spell.checker = Arc::new(SpellChecker::new(backend.clone()));
        app.composer_ui.spelling.underlines.found = vec![
            Misspelling {
                word: "teh".into(),
                start: 0,
                end: 3,
            },
            Misspelling {
                word: "speling".into(),
                start: 4,
                end: 11,
            },
        ];
        app.on_spelling_ignore(&SpellingIgnore { word: "teh".into() }, cx);
        let left: Vec<_> = app
            .composer_ui
            .spelling
            .underlines
            .found
            .iter()
            .map(|m| m.word.as_str())
            .collect();
        assert_eq!(left, ["speling"]);
    });
    assert_eq!(backend.0.load(Ordering::SeqCst), 0);
}

/// Misspellings reach the composer as wavy text decorations over exactly
/// the misspelled words, and the Check spelling switch takes them away.
#[gpui_kit::test]
fn misspellings_are_the_composers_wavy_decorations(cx: &mut TestAppContext) {
    use quill::spellcheck::Misspelling;
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, window, cx| {
        app.chat_prefs.spellcheck_enabled = true;
        app.composer.update(cx, |state, cx| {
            state.set_value("teh good speling", window, cx)
        });
        app.composer_ui.spelling.underlines.text = "teh good speling".into();
        app.composer_ui.spelling.underlines.found = vec![
            Misspelling {
                word: "teh".into(),
                start: 0,
                end: 3,
            },
            Misspelling {
                word: "speling".into(),
                start: 9,
                end: 16,
            },
        ];
        app.sync_spellcheck_decorations(cx);
        let marked: Vec<_> = app
            .composer
            .read(cx)
            .decorations()
            .iter()
            .map(|d| {
                let wavy = d.style.underline.is_some_and(|u| u.wavy);
                (d.range.clone(), wavy)
            })
            .collect();
        assert_eq!(marked, [(0..3, true), (9..16, true)]);

        app.chat_prefs.spellcheck_enabled = false;
        app.sync_spellcheck_decorations(cx);
        assert!(app.composer.read(cx).decorations().is_empty());
    });
}
