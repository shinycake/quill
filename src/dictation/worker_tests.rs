//! The worker's rules over a fake engine, run on the test's own thread: the
//! work returns when there is nothing left to do, so nothing waits.
use super::*;
use crate::dictation::engine::{CheckedFile, Session};
use crate::dictation::words::Word;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Pushes after which the stand-in makes its words final: 32 s.
const CUT: usize = 100;

/// Hears one word per 320 ms, named after its language and place, and can
/// act on the recognition while it is at work.
#[derive(Default)]
struct Fake {
    loads: AtomicUsize,
    /// The language told from so many samples of speech, and how surely.
    told: Vec<(usize, &'static str, f32)>,
    damaged: Option<&'static str>,
    /// Nobody speaks after this push of the first session.
    quiet_after: Option<usize>,
    /// What was said before that is never confirmed, and is reported again
    /// with every push.
    never_settles: bool,
    /// It goes on writing and makes nothing final.
    never_cuts: bool,
    sessions: AtomicUsize,
    during: Mutex<Option<During>>,
}

/// Run once, before the push with this number.
struct During {
    push: usize,
    act: Box<dyn FnOnce() + Send>,
}

struct FakeModel(Arc<Fake>);
struct FakeSession {
    fake: Arc<Fake>,
    code: String,
    pushes: usize,
}
struct FakeEar(Arc<Fake>);
struct FakeEngine(Arc<Fake>);

impl Engine for FakeEngine {
    fn load(&self, files: &ModelFiles) -> Result<Box<dyn Model>, LoadError> {
        self.0.loads.fetch_add(1, Ordering::SeqCst);
        if self.0.damaged == Some(files.code.as_str()) {
            return Err(LoadError::Damaged(files.speech.path.clone()));
        }
        Ok(Box::new(FakeModel(self.0.clone())))
    }

    fn load_identifier(&self, _: &IdentifierFiles) -> Result<Box<dyn Identifier>, LoadError> {
        Ok(Box::new(FakeEar(self.0.clone())))
    }
}

impl Model for FakeModel {
    fn listen<'m>(&'m self, code: &str) -> Option<Box<dyn Session + 'm>> {
        self.0.sessions.fetch_add(1, Ordering::SeqCst);
        Some(Box::new(FakeSession {
            fake: self.0.clone(),
            code: code.to_owned(),
            pushes: 0,
        }))
    }
}

impl Session for FakeSession {
    fn push(&mut self, _: &[f32]) -> Vec<Heard> {
        self.pushes += 1;
        let due = {
            let mut during = self.fake.during.lock().unwrap();
            during.take_if(|during| during.push == self.pushes)
        };
        if let Some(During { act, .. }) = due {
            act();
        }
        if let Some(last) = self.fake.quiet_after {
            let first = self.fake.sessions.load(Ordering::SeqCst) == 1;
            return match self.pushes.cmp(&last) {
                _ if !first => Vec::new(),
                _ if self.fake.never_settles => {
                    vec![Heard::Partial(vec![Word::new("hel", false)])]
                }
                std::cmp::Ordering::Less => vec![Heard::Partial(vec![Word::new("hel", false)])],
                std::cmp::Ordering::Equal => vec![Heard::Commit(vec![Word::new("Hello.", false)])],
                std::cmp::Ordering::Greater => Vec::new(),
            };
        }
        // As the library does, it makes what is long enough final.
        let settles = !self.fake.never_cuts && self.pushes.is_multiple_of(CUT);
        let first = if self.fake.never_cuts {
            1
        } else {
            (self.pushes - 1) / CUT * CUT + 1
        };
        let words = (first..=self.pushes)
            .map(|at| Word::new(format!("{}{at}", self.code), false))
            .collect();
        vec![if settles {
            Heard::Commit(words)
        } else {
            Heard::Partial(words)
        }]
    }

    fn finish(&mut self) -> Vec<Heard> {
        vec![Heard::Commit(vec![Word::new(
            format!("{}:{}.", self.code, self.pushes),
            false,
        )])]
    }
}

impl Identifier for FakeEar {
    fn speech(&self, pcm: &[f32]) -> Vec<f32> {
        pcm.to_vec()
    }

    fn pick(&self, speech: &[f32], candidates: &[String]) -> Option<(String, f32)> {
        self.0
            .told
            .iter()
            .rfind(|(from, language, _)| {
                speech.len() >= *from && candidates.iter().any(|one| one == language)
            })
            .map(|(_, language, sure)| ((*language).to_owned(), *sure))
    }
}

fn file(name: &str) -> CheckedFile {
    CheckedFile {
        path: name.into(),
        size: 1,
        sha256: String::new(),
    }
}

/// English and Italian share a model, as Telegram's do; Russian has its own.
fn library(bases: &[&str]) -> Arc<Library> {
    let files = |base: &str| ModelFiles {
        code: base.into(),
        speech: file(if base == "ru" { "ru" } else { "en-it" }),
        voice: file("vad"),
        paragraphs: None,
    };
    Arc::new(Library {
        models: bases
            .iter()
            .map(|base| ((*base).to_owned(), files(base)))
            .collect(),
        identifier: Some(IdentifierFiles {
            language: file("lid"),
            voice: file("vad"),
        }),
    })
}

fn auto(candidates: &[&str]) -> Choice {
    Choice::Auto {
        candidates: candidates.iter().map(|base| (*base).to_owned()).collect(),
        start: candidates[0].to_owned(),
    }
}

fn picked(base: &str) -> Choice {
    Choice::Picked(base.into())
}

struct Rig {
    fake: Arc<Fake>,
    recognizer: Arc<Recognizer>,
    tap: AudioTap,
}

impl Rig {
    fn new(fake: Fake, choice: Choice, library: Arc<Library>) -> Self {
        let recognizer = Arc::new(Recognizer::new(choice, library));
        let tap = recognizer.tap(SAMPLE_RATE);
        Self {
            fake: Arc::new(fake),
            recognizer,
            tap,
        }
    }

    /// So many steps of 320 ms of audio.
    fn speak(&mut self, steps: usize) {
        self.tap.push(&vec![0.5; STEP * steps]);
    }

    fn during(&self, push: usize, act: impl FnOnce(&Recognizer) + Send + 'static) {
        let recognizer = self.recognizer.clone();
        *self.fake.during.lock().unwrap() = Some(During {
            push,
            act: Box::new(move || act(&recognizer)),
        });
    }

    fn work(&self) -> Output {
        run(
            &self.recognizer.shared,
            &FakeEngine(self.fake.clone()),
            Idle::Return,
        );
        self.recognizer.output()
    }

    fn loads(&self) -> usize {
        self.fake.loads.load(Ordering::SeqCst)
    }
}

#[test]
fn words_come_while_speaking_and_settle_when_the_stretch_ends() {
    let mut rig = Rig::new(Fake::default(), picked("en"), library(&["en"]));
    rig.speak(2);
    let output = rig.work();
    assert_eq!(output.stage, Stage::Listening);
    assert_eq!(output.words.text(), "en1 en2");
    assert_eq!(output.known, KnownBy::Person);
    rig.recognizer.end_stretch();
    let output = rig.work();
    assert_eq!(output.stage, Stage::Settled);
    assert_eq!(output.words.text(), "en:2.");
}

#[test]
fn a_long_silence_is_not_kept_by_the_library() {
    let fake = Fake {
        quiet_after: Some(3),
        ..Fake::default()
    };
    let mut rig = Rig::new(fake, picked("en"), library(&["en"]));
    // Five minutes, of which one second is speech.
    let steps = 300 * SAMPLE_RATE as usize / STEP;
    rig.speak(steps);
    rig.recognizer.end_stretch();
    let output = rig.work();
    assert_eq!(output.stage, Stage::Settled);
    assert_eq!(rig.fake.sessions.load(Ordering::SeqCst), 6);
    // What a session ends with names how often it was given audio: only the
    // last one is asked, so nothing half heard stands in between.
    let text = output.words.text();
    let pushes = text
        .strip_prefix("Hello. en:")
        .and_then(|rest| rest.trim_end_matches('.').parse::<usize>().ok());
    assert!(
        pushes.is_some_and(|pushes| pushes * STEP <= QUIET + 4 * STEP),
        "{text}"
    );
}

#[test]
fn speech_nothing_becomes_final_of_is_cut_by_the_worker() {
    let fake = Fake {
        never_cuts: true,
        ..Fake::default()
    };
    let mut rig = Rig::new(fake, picked("en"), library(&["en"]));
    let cut = LONGEST_OPEN.div_ceil(STEP);
    rig.speak(2 * cut + 1);
    let output = rig.work();
    assert_eq!(rig.fake.sessions.load(Ordering::SeqCst), 3);
    assert_eq!(
        output.words.settled(),
        2 * cut,
        "every word once, and final"
    );
    assert!(output.words.text().ends_with(&format!("en{cut} en1")));
}

#[test]
fn a_word_left_open_stays_and_does_not_keep_the_silence() {
    let fake = Fake {
        quiet_after: Some(3),
        never_settles: true,
        ..Fake::default()
    };
    let mut rig = Rig::new(fake, picked("en"), library(&["en"]));
    rig.speak(130 * SAMPLE_RATE as usize / STEP);
    let output = rig.work();
    assert_eq!(rig.fake.sessions.load(Ordering::SeqCst), 3);
    assert_eq!(
        output.words.text(),
        "hel",
        "it was heard, and is there once"
    );
    assert_eq!(output.words.settled(), 1, "and no longer changes");
}

#[test]
fn audio_after_a_pause_is_not_heard_and_the_next_stretch_starts_empty() {
    let mut rig = Rig::new(Fake::default(), picked("en"), library(&["en"]));
    rig.speak(3);
    rig.recognizer.end_stretch();
    // The encoder notices a pause a moment later.
    rig.speak(1);
    let first = rig.work();
    assert_eq!(first.words.text(), "en:3.");
    rig.recognizer.next_stretch();
    let empty = rig.recognizer.output();
    assert!(empty.words.is_empty(), "the old words go with the stretch");
    assert_ne!(empty.stretch, first.stretch);
    rig.speak(1);
    rig.recognizer.end_stretch();
    assert_eq!(rig.work().words.text(), "en:1.");
}

#[test]
fn speech_recorded_before_is_heard_whole_and_rests_while_held() {
    let rig = Rig::new(Fake::default(), picked("en"), library(&["en"]));
    // Longer than a dictation may be.
    let steps = MAX_SAMPLES / STEP + 2;
    rig.recognizer.hear_all(vec![1; STEP * steps], true);
    assert!(rig.recognizer.is_held());
    assert_eq!(rig.work().words.text(), "", "someone is speaking");
    rig.recognizer.hold(false);
    // Dictation began meanwhile, and ended.
    rig.during(3, |recognizer| recognizer.hold(true));
    let resting = rig.work();
    assert_eq!(resting.words.text(), "en1 en2 en3", "what was heard stays");
    assert_eq!(resting.stage, Stage::CatchingUp);
    rig.recognizer.hold(false);
    let output = rig.work();
    assert_eq!(output.stage, Stage::Settled);
    let text = output.words.text();
    assert!(text.ends_with(&format!(" en:{steps}.")), "{text}");
}

#[test]
fn a_late_result_of_the_stretch_before_changes_nothing() {
    let mut rig = Rig::new(Fake::default(), picked("en"), library(&["en"]));
    rig.speak(2);
    // Resumed while the second step is being recognized.
    rig.during(2, |recognizer| {
        recognizer.end_stretch();
        recognizer.next_stretch();
    });
    let output = rig.work();
    assert!(output.words.is_empty(), "what that step said is dropped");
    assert_eq!(output.stage, Stage::Listening);
}

#[test]
fn another_language_recognizes_the_stretch_again_from_its_start() {
    let mut rig = Rig::new(Fake::default(), picked("en"), library(&["en", "it", "ru"]));
    rig.speak(3);
    rig.during(2, |recognizer| recognizer.choose(picked("it")));
    assert_eq!(rig.work().words.text(), "it1 it2 it3");
    assert_eq!(rig.loads(), 1, "the same file holds both languages");
    rig.recognizer.choose(picked("ru"));
    assert_eq!(rig.work().words.text(), "ru1 ru2 ru3");
}

#[test]
fn the_spoken_language_is_followed_once_it_is_sure() {
    let fake = Fake {
        told: vec![(0, "it", 0.7), (2 * SAMPLE_RATE as usize, "it", 0.9)],
        ..Fake::default()
    };
    let mut rig = Rig::new(fake, auto(&["en", "it"]), library(&["en", "it"]));
    rig.speak(4);
    let output = rig.work();
    assert_eq!(output.language, "en", "0.7 is not enough after a second");
    assert_eq!(output.known, KnownBy::Start);
    rig.speak(4);
    let output = rig.work();
    assert_eq!(output.language, "it");
    assert_eq!(output.known, KnownBy::Speech);
    assert_eq!(output.words.text(), "it1 it2 it3 it4 it5 it6 it7 it8");
}

#[test]
fn a_short_message_takes_the_best_guess_at_its_end() {
    let fake = Fake {
        told: vec![(0, "it", 0.5)],
        ..Fake::default()
    };
    let mut rig = Rig::new(fake, auto(&["en", "it"]), library(&["en", "it"]));
    rig.speak(2);
    rig.recognizer.end_stretch();
    let output = rig.work();
    assert_eq!(output.words.text(), "it:2.");
    assert_eq!(output.known, KnownBy::Start, "not sure enough to remember");
}

#[test]
fn a_language_without_a_model_is_named_and_recognized_once_it_is_installed() {
    let fake = Fake {
        told: vec![(0, "ru", 0.95)],
        ..Fake::default()
    };
    let mut rig = Rig::new(fake, auto(&["en", "ru"]), library(&["en"]));
    rig.speak(4);
    let output = rig.work();
    assert_eq!(output.missing.as_deref(), Some("ru"));
    assert_eq!(output.language, "en", "the installed one goes on meanwhile");
    rig.recognizer.set_library(library(&["en", "ru"]));
    rig.recognizer.end_stretch();
    let output = rig.work();
    assert_eq!(output.words.text(), "ru:4.");
    assert_eq!(output.missing, None);
}

#[test]
fn with_no_model_the_audio_waits_for_one() {
    let mut rig = Rig::new(Fake::default(), auto(&["it"]), library(&[]));
    rig.speak(2);
    let output = rig.work();
    assert_eq!(output.stage, Stage::NoModel);
    assert_eq!(output.missing.as_deref(), Some("it"));
    rig.recognizer.set_library(library(&["it"]));
    assert_eq!(rig.work().words.text(), "it1 it2");
}

#[test]
fn a_settled_text_stays_when_another_model_is_installed() {
    let mut rig = Rig::new(Fake::default(), picked("en"), library(&["en"]));
    rig.speak(1);
    rig.recognizer.end_stretch();
    let settled = rig.work();
    // The thread rests; a Russian model arrives.
    let rested = rig.recognizer.shared.plan().unwrap();
    rig.recognizer.set_library(library(&["en", "ru"]));
    let engine = FakeEngine(rig.fake.clone());
    let mut worker = Worker {
        shared: &rig.recognizer.shared,
        engine: &engine,
        idle: Idle::Return,
        ear: Ear::Unloaded,
        detector: Detector::default(),
        language: None,
        missing: None,
        asked: None,
    };
    assert!(worker.rest(rested).is_none(), "nothing to do again");
    assert_eq!(rig.recognizer.output(), settled);
}

#[test]
fn a_damaged_model_is_named_and_the_others_still_work() {
    let fake = Fake {
        damaged: Some("ru"),
        ..Fake::default()
    };
    let mut rig = Rig::new(fake, picked("ru"), library(&["en", "ru"]));
    rig.speak(1);
    assert_eq!(rig.work().stage, Stage::Failed(Fault::Damaged("ru".into())));
    rig.recognizer.choose(picked("en"));
    let output = rig.work();
    assert_eq!(output.stage, Stage::Listening);
    assert_eq!(output.words.text(), "en1");
}

#[test]
fn closing_ends_the_work_between_two_steps() {
    let mut rig = Rig::new(Fake::default(), picked("en"), library(&["en"]));
    rig.speak(50);
    rig.during(3, |recognizer| {
        recognizer.change(|inputs| inputs.feed = Feed::Closed);
    });
    assert_eq!(rig.work().words.text(), "en1 en2 en3");
}

#[test]
fn speech_past_ten_minutes_is_not_kept() {
    let mut rig = Rig::new(Fake::default(), picked("en"), library(&["en"]));
    for _ in 0..11 {
        rig.tap.push(&vec![0.1; 60 * SAMPLE_RATE as usize]);
    }
    let kept = rig.recognizer.shared.inputs.lock().unwrap().samples.len();
    assert_eq!(kept, MAX_SAMPLES);
}

/// The real thread: the library panics in the middle of its work.
#[test]
fn a_fault_in_the_library_ends_only_its_thread() {
    struct Crashes;
    impl Engine for Crashes {
        fn load(&self, _: &ModelFiles) -> Result<Box<dyn Model>, LoadError> {
            panic!("an assert inside the library");
        }
        fn load_identifier(&self, _: &IdentifierFiles) -> Result<Box<dyn Identifier>, LoadError> {
            Err(LoadError::Unreadable("lid".into()))
        }
    }
    let recognizer = Recognizer::new(picked("en"), library(&["en"]));
    let shared = recognizer.shared.clone();
    let thread = crate::thread_guard::spawn_guarded("quill-dictation", move || {
        let _fault = ReportFault(&shared);
        run(&shared, &Crashes, Idle::Wait);
    })
    .unwrap();
    assert!(thread.join().unwrap().is_none(), "it panicked");
    assert_eq!(recognizer.output().stage, Stage::Failed(Fault::Crashed));
    // The recording goes on: the encoder can still hand audio over and the
    // owner can still change its mind; no lock is poisoned.
    recognizer.tap(48_000).push(&[0.2; 4_800]);
    recognizer.end_stretch();
    recognizer.next_stretch();
    assert!(!recognizer.shared.inputs.is_poisoned());
    assert!(!recognizer.shared.output.is_poisoned());
}

/// Dropping the owner's end lets the thread go.
#[test]
fn the_thread_ends_with_its_recording() {
    let recognizer = Recognizer::new(picked("en"), library(&["en"]));
    let shared = recognizer.shared.clone();
    let fake = Arc::new(Fake::default());
    let thread = crate::thread_guard::spawn_guarded("quill-dictation", move || {
        run(&shared, &FakeEngine(fake), Idle::Wait);
    })
    .unwrap();
    drop(recognizer);
    assert_eq!(thread.join().unwrap(), Some(()));
}
