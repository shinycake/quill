//! The recognition of one recording, on a thread of its own.
//!
//! [`Recognizer`] is the owner's end: the recording holds it, and dropping
//! it ends the thread and frees the models. The owner says what it wants
//! ([`Inputs`]: the audio, the stretch of speech being recorded, the
//! language choice, the installed models) and reads what came of it
//! ([`Output`]); each change pokes [`crate::wake::DICTATION`]. Nothing waits
//! for the thread: the microphone's encoder only copies samples in, and the
//! window only reads the last output.
//!
//! tinyasr has unwraps and asserts inside. They unwind here, under
//! `spawn_guarded`, with no lock held, so a fault ends this thread and
//! leaves [`Stage::Failed`]. What a guard cannot catch (running out of
//! memory, a stack overflow, a fault in its vector code) is listed in
//! docs/decisions/dictation.md.
#![deny(clippy::indexing_slicing)]

use super::SAMPLE_RATE;
use super::engine::{Engine, Identifier, IdentifierFiles, LoadError, Model, ModelFiles};
use super::language::{Detector, Guess, base_of};
use super::words::{Heard, Transcript, Word};
use crate::locks::{LockExt, lock_or_recover};
use crate::resample::Resampler;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Ten minutes of speech are recognized (tdesktop `kMaxSamples`); the voice
/// message itself has no such limit.
pub const MAX_SAMPLES: usize = 600 * SAMPLE_RATE as usize;
/// Samples handed over at once: a change of mind is noticed in between.
const STEP: usize = SAMPLE_RATE as usize * 320 / 1_000;
/// Speech that waits longer than this was heard before, and is heard again.
const BEHIND: usize = 2 * SAMPLE_RATE as usize;
/// The library keeps all audio it hears while nobody speaks. After this much
/// without a word it starts anew, and nothing is lost.
const QUIET: usize = 60 * SAMPLE_RATE as usize;
/// Nothing became final for this long: the library cuts speech well before, at
/// a sentence's end or after 20 s, but one it finds no cut in is decoded again
/// as a whole every time, with a table that grows with its square. The worker
/// then makes the cut.
pub(super) const LONGEST_OPEN: usize = 90 * SAMPLE_RATE as usize;
/// It then hears the last moment again: a word may just have begun.
const ONCE_MORE: usize = 2 * SAMPLE_RATE as usize;
/// The language is told from the first 30 s of speech; a minute of audio
/// holds enough of it.
const IDENTIFY_WITHIN: usize = 60 * SAMPLE_RATE as usize;

/// The language to recognize.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// One of `candidates` (the likeliest first), beginning with `start`.
    Auto {
        candidates: Vec<String>,
        start: String,
    },
    /// The language the person picked.
    Picked(String),
}

/// The installed models, by language.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Library {
    pub models: BTreeMap<String, ModelFiles>,
    pub identifier: Option<IdentifierFiles>,
}

/// One stretch of speech: from Record or Resume to Pause or Send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stretch(u32);

/// Where the owner is in the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Feed {
    /// Speech goes on.
    Open,
    /// The stretch ended: recognize what is left of it.
    Ended,
    /// As `Ended`, but something more urgent is heard first.
    Held,
    /// The recording is gone.
    Closed,
}

struct Inputs {
    samples: Vec<i16>,
    stretch: Stretch,
    /// Where the stretch begins in `samples`.
    from: usize,
    feed: Feed,
    choice: Choice,
    library: Arc<Library>,
    /// Moves with every change but new audio.
    revision: u64,
}

/// How far the recognition of a stretch is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// The language has no installed model; the audio is kept for it.
    NoModel,
    Listening,
    /// The speech so far is recognized once more, in another language or with
    /// a model that just came: the words are behind what was said.
    CatchingUp,
    /// The stretch ended and its text is final.
    Settled,
    Failed(Fault),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// This file has to be downloaded again.
    Damaged(PathBuf),
    /// The model could not be read or does not know its own language.
    Unreadable,
    /// The library failed; the recording goes on without text.
    Crashed,
}

/// What came of the recognition so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub stretch: Stretch,
    pub stage: Stage,
    pub words: Transcript,
    /// The language being recognized.
    pub language: String,
    /// The speech told it, or the person did.
    pub known: KnownBy,
    /// A language that was heard but has no installed model.
    pub missing: Option<String>,
}

impl Output {
    /// What a recognizer that heard `text` in `language` would say: for
    /// screenshot demos and tests.
    pub fn of(text: &str, language: &str, known: KnownBy, stage: Stage) -> Self {
        let mut words = Transcript::default();
        words.apply(Heard::Partial(
            text.split_whitespace()
                .map(|word| Word::new(word, false))
                .collect(),
        ));
        Self {
            stretch: Stretch(0),
            stage,
            words,
            language: language.to_owned(),
            known,
            missing: None,
        }
    }
}

/// Why the language is the one it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownBy {
    /// Where detection starts; the speech has not told yet.
    Start,
    Speech,
    Person,
}

struct Shared {
    inputs: Mutex<Inputs>,
    wake: Condvar,
    output: Mutex<Output>,
}

/// Where the encoder hands over what it hears.
pub struct AudioTap {
    shared: Arc<Shared>,
    resampler: Resampler,
    buffer: Vec<f32>,
}

impl AudioTap {
    /// Mono samples at the recorder's rate. Copies them and returns.
    pub fn push(&mut self, pcm: &[f32]) {
        self.buffer.clear();
        self.resampler.process(pcm, &mut self.buffer);
        let mut inputs = self.shared.inputs.lock_or_recover();
        if inputs.feed != Feed::Open {
            return;
        }
        let room = MAX_SAMPLES.saturating_sub(inputs.samples.len());
        inputs.samples.extend(
            self.buffer
                .iter()
                .take(room)
                .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16),
        );
        drop(inputs);
        self.shared.wake.notify_one();
    }
}

/// The owner's end of a recognition.
pub struct Recognizer {
    shared: Arc<Shared>,
}

impl Recognizer {
    /// Start listening. `freed` runs on the thread after the models are gone.
    pub fn start(
        engine: Arc<dyn Engine>,
        choice: Choice,
        library: Arc<Library>,
        freed: fn(),
    ) -> std::io::Result<Self> {
        let recognizer = Self::new(choice, library);
        let shared = recognizer.shared.clone();
        crate::thread_guard::spawn_guarded("quill-dictation", move || {
            {
                let _fault = ReportFault(&shared);
                run(&shared, engine.as_ref(), Idle::Wait);
            }
            freed();
        })?;
        Ok(recognizer)
    }

    /// A recognizer with no thread: it says what it is told to
    /// ([`Self::say`]). For screenshot demos and tests.
    pub fn idle(choice: Choice, library: Arc<Library>) -> Self {
        Self::new(choice, library)
    }

    /// Stand in for the thread: `output` is said for the current stretch.
    pub fn say(&self, output: Output) {
        let mut slot = self.shared.output.lock_or_recover();
        let stretch = slot.stretch;
        *slot = Output { stretch, ..output };
        drop(slot);
        crate::wake::DICTATION.poke();
    }

    /// What the owner asked for last.
    pub fn choice(&self) -> Choice {
        self.shared.inputs.lock_or_recover().choice.clone()
    }

    fn new(choice: Choice, library: Arc<Library>) -> Self {
        let output = fresh(Stretch(0), &choice, &library);
        Self {
            shared: Arc::new(Shared {
                inputs: Mutex::new(Inputs {
                    samples: Vec::new(),
                    stretch: Stretch(0),
                    from: 0,
                    feed: Feed::Open,
                    choice,
                    library,
                    revision: 0,
                }),
                wake: Condvar::new(),
                output: Mutex::new(output),
            }),
        }
    }

    /// A tap for a recorder running at `rate`.
    pub fn tap(&self, rate: u32) -> AudioTap {
        AudioTap {
            shared: self.shared.clone(),
            resampler: Resampler::new(rate, SAMPLE_RATE),
            buffer: Vec::new(),
        }
    }

    /// The speech stops here for now: what is left of it is recognized and
    /// the stretch settles.
    pub fn end_stretch(&self) {
        self.change(|inputs| {
            if inputs.feed == Feed::Open {
                inputs.feed = Feed::Ended;
            }
        });
    }

    /// Hear `samples` from their start to their end, whatever their length:
    /// speech that was recorded before. `held` as [`Self::hold`] has it.
    pub fn hear_all(&self, samples: Vec<i16>, held: bool) {
        self.change(|inputs| {
            inputs.samples = samples;
            inputs.feed = if held { Feed::Held } else { Feed::Ended };
        });
    }

    /// Rest where it is, or go on: speech that is being spoken comes before
    /// speech that was recorded. What was recognized stays.
    pub fn hold(&self, held: bool) {
        if self.is_held() == held {
            return;
        }
        self.change(|inputs| {
            inputs.feed = match inputs.feed {
                Feed::Ended if held => Feed::Held,
                Feed::Held if !held => Feed::Ended,
                other => other,
            };
        });
    }

    pub fn is_held(&self) -> bool {
        self.shared.inputs.lock_or_recover().feed == Feed::Held
    }

    /// The recording goes on with a new stretch. The caller keeps the words
    /// of the one before.
    pub fn next_stretch(&self) {
        self.change(|inputs| {
            inputs.stretch = Stretch(inputs.stretch.0.wrapping_add(1));
            inputs.from = inputs.samples.len();
            inputs.feed = Feed::Open;
            *lock_or_recover(&self.shared.output) =
                fresh(inputs.stretch, &inputs.choice, &inputs.library);
        });
    }

    /// Recognize the stretch in another language, from its start.
    pub fn choose(&self, choice: Choice) {
        self.change(|inputs| {
            if inputs.choice != choice {
                inputs.choice = choice;
            }
        });
    }

    /// Models were installed or deleted.
    pub fn set_library(&self, library: Arc<Library>) {
        self.change(|inputs| inputs.library = library);
    }

    pub fn output(&self) -> Output {
        self.shared.output.lock_or_recover().clone()
    }

    fn change(&self, change: impl FnOnce(&mut Inputs)) {
        let mut inputs = self.shared.inputs.lock_or_recover();
        change(&mut inputs);
        inputs.revision = inputs.revision.wrapping_add(1);
        drop(inputs);
        self.shared.wake.notify_one();
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        self.change(|inputs| {
            inputs.feed = Feed::Closed;
            inputs.samples = Vec::new();
        });
        // A transcription may wait for this one to end.
        crate::wake::DICTATION.poke();
    }
}

/// Leaves [`Stage::Failed`] when the thread unwinds.
struct ReportFault<'a>(&'a Shared);

impl Drop for ReportFault<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.output.lock_or_recover().stage = Stage::Failed(Fault::Crashed);
            crate::wake::DICTATION.poke();
        }
    }
}

/// A stretch nothing was recognized of yet. Whether there is a model for it
/// is known at once, so nobody is told to speak into nothing.
fn fresh(stretch: Stretch, choice: &Choice, library: &Library) -> Output {
    let (language, known) = match choice {
        Choice::Auto { start, .. } => (start.clone(), KnownBy::Start),
        Choice::Picked(base) => (base.clone(), KnownBy::Person),
    };
    let heard = library.models.contains_key(&language);
    Output {
        stretch,
        stage: if heard {
            Stage::Listening
        } else {
            Stage::NoModel
        },
        words: Transcript::default(),
        missing: (!heard).then(|| language.clone()),
        language,
        known,
    }
}

/// What the thread does when there is nothing to do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Idle {
    Wait,
    /// Tests run the thread's work on their own thread.
    #[cfg(test)]
    Return,
}

/// What the worker goes by, copied out of [`Inputs`].
#[derive(Clone)]
struct Plan {
    stretch: Stretch,
    from: usize,
    choice: Choice,
    library: Arc<Library>,
    revision: u64,
}

impl Plan {
    fn of(inputs: &Inputs) -> Self {
        Self {
            stretch: inputs.stretch,
            from: inputs.from,
            choice: inputs.choice.clone(),
            library: inputs.library.clone(),
            revision: inputs.revision,
        }
    }
}

/// What the session does next.
enum Next {
    Audio(Vec<f32>),
    /// The stretch ended and every sample was heard.
    End,
    /// The owner changed something.
    Changed(Plan),
    Closed,
}

impl Shared {
    fn wait<'a>(&self, inputs: MutexGuard<'a, Inputs>) -> MutexGuard<'a, Inputs> {
        self.wake
            .wait(inputs)
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The plan now, unless the recording is gone.
    fn plan(&self) -> Option<Plan> {
        let inputs = self.inputs.lock_or_recover();
        (inputs.feed != Feed::Closed).then(|| Plan::of(&inputs))
    }

    /// The plan after `seen`, once there is one.
    fn plan_after(&self, seen: u64, idle: Idle) -> Option<Plan> {
        let mut inputs = self.inputs.lock_or_recover();
        loop {
            if inputs.feed == Feed::Closed {
                return None;
            }
            if inputs.revision != seen {
                return Some(Plan::of(&inputs));
            }
            if idle != Idle::Wait {
                return None;
            }
            inputs = self.wait(inputs);
        }
    }

    /// Whether more speech waits after `cursor` than one that keeps up
    /// leaves behind.
    fn behind(&self, cursor: usize) -> bool {
        let inputs = self.inputs.lock_or_recover();
        inputs.samples.len().saturating_sub(cursor) > BEHIND
    }

    fn next(&self, cursor: usize, seen: u64, idle: Idle) -> Next {
        let mut inputs = self.inputs.lock_or_recover();
        loop {
            if inputs.feed == Feed::Closed {
                return Next::Closed;
            }
            if inputs.revision != seen {
                return Next::Changed(Plan::of(&inputs));
            }
            if inputs.feed == Feed::Held {
                if idle != Idle::Wait {
                    return Next::Closed;
                }
                inputs = self.wait(inputs);
                continue;
            }
            let fresh = inputs.samples.get(cursor..).unwrap_or_default();
            if !fresh.is_empty() {
                return Next::Audio(floats(fresh.iter().take(STEP)));
            }
            if inputs.feed == Feed::Ended {
                return Next::End;
            }
            if idle != Idle::Wait {
                return Next::Closed;
            }
            inputs = self.wait(inputs);
        }
    }

    /// The first `IDENTIFY_WITHIN` samples of the stretch up to `cursor`.
    fn heard(&self, from: usize, cursor: usize) -> Vec<f32> {
        let inputs = self.inputs.lock_or_recover();
        let end = cursor.min(from + IDENTIFY_WITHIN);
        floats(inputs.samples.get(from..end).unwrap_or_default().iter())
    }

    /// Change the output of `stretch`, if it is still the current one.
    fn publish(&self, stretch: Stretch, change: impl FnOnce(&mut Output)) {
        let mut output = self.output.lock_or_recover();
        if output.stretch != stretch {
            return;
        }
        let before = output.clone();
        change(&mut output);
        let moved = *output != before;
        drop(output);
        if moved {
            crate::wake::DICTATION.poke();
        }
    }
}

fn floats<'a>(samples: impl Iterator<Item = &'a i16>) -> Vec<f32> {
    samples
        .map(|sample| f32::from(*sample) / 32_768.0)
        .collect()
}

/// The language model, loaded when first asked for.
enum Ear {
    Unloaded,
    Loaded(Box<dyn Identifier>),
    /// It did not load, or nothing is left to ask it.
    Done,
}

/// What a push brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Nothing,
    /// Words that may still change.
    Open,
    /// Also final ones.
    Final,
}

/// What a session ended with.
enum Turn {
    /// Recognize the stretch again in the language now current.
    Again(Plan),
    /// Settled or stuck: wait for a change that matters to it.
    Rest(Plan),
    Closed,
}

struct Worker<'a> {
    shared: &'a Shared,
    engine: &'a dyn Engine,
    idle: Idle,
    ear: Ear,
    detector: Detector,
    /// The language detection follows now.
    language: Option<String>,
    /// A sure language with no model yet.
    missing: Option<String>,
    /// What the detection state belongs to.
    asked: Option<(Stretch, Choice)>,
}

fn run(shared: &Shared, engine: &dyn Engine, idle: Idle) {
    let mut worker = Worker {
        shared,
        engine,
        idle,
        ear: Ear::Unloaded,
        detector: Detector::default(),
        language: None,
        missing: None,
        asked: None,
    };
    let mut loaded: Option<(ModelFiles, Box<dyn Model>)> = None;
    let mut next = shared.plan();
    while let Some(plan) = next {
        let turn = match worker.prepare(&plan, &mut loaded) {
            Some((code, model)) => worker.listen(plan, &code, model),
            None => Turn::Rest(plan),
        };
        next = match turn {
            Turn::Again(plan) => Some(plan),
            Turn::Rest(plan) => {
                // Nobody speaks: a resumed or changed speech loads it again
                // in a moment.
                loaded = None;
                if matches!(worker.ear, Ear::Loaded(_)) {
                    worker.ear = Ear::Unloaded;
                }
                worker.rest(plan)
            }
            Turn::Closed => None,
        };
    }
}

impl Worker<'_> {
    /// Wait until the stretch, its language or that language's model is
    /// another one. A model installed for some other language leaves a
    /// settled text alone.
    fn rest(&mut self, mut plan: Plan) -> Option<Plan> {
        let base = self.target(&plan);
        loop {
            let new = self.shared.plan_after(plan.revision, self.idle)?;
            if new.stretch != plan.stretch
                || self.target(&new) != base
                || new.library.models.get(&base) != plan.library.models.get(&base)
            {
                return Some(new);
            }
            plan = new;
        }
    }

    /// The language `plan` asks for now, with the detection state brought
    /// to its stretch and choice.
    fn target(&mut self, plan: &Plan) -> String {
        let asked = (plan.stretch, plan.choice.clone());
        if self.asked.as_ref() != Some(&asked) {
            let same_choice = self
                .asked
                .as_ref()
                .is_some_and(|(_, choice)| *choice == plan.choice);
            if same_choice {
                self.detector.restart();
            } else {
                self.detector = Detector::default();
                self.language = None;
                self.missing = None;
            }
            if matches!(self.ear, Ear::Done) {
                self.ear = Ear::Unloaded;
            }
            self.asked = Some(asked);
        }
        match &plan.choice {
            Choice::Picked(base) => base.clone(),
            Choice::Auto { start, .. } => {
                // The language that was heard got its model meanwhile.
                if let Some(base) = self
                    .missing
                    .take_if(|base| plan.library.models.contains_key(base.as_str()))
                {
                    self.language = Some(base);
                }
                self.language.clone().unwrap_or_else(|| start.clone())
            }
        }
    }

    /// The model for the plan's language, loaded; `None` after saying why
    /// there is none.
    fn prepare<'m>(
        &mut self,
        plan: &Plan,
        loaded: &'m mut Option<(ModelFiles, Box<dyn Model>)>,
    ) -> Option<(String, &'m dyn Model)> {
        let base = self.target(plan);
        let files = plan.library.models.get(&base);
        let known = self.known(&plan.choice);
        let missing = self.missing.clone();
        let stage = match files {
            Some(_) if self.shared.behind(plan.from) => Stage::CatchingUp,
            Some(_) => Stage::Listening,
            None => Stage::NoModel,
        };
        let missing = missing.or_else(|| files.is_none().then(|| base.clone()));
        self.shared.publish(plan.stretch, |output| {
            *output = Output {
                stretch: plan.stretch,
                stage,
                words: Transcript::default(),
                language: base,
                known,
                missing,
            };
        });
        let files = files?;
        if !loaded
            .as_ref()
            .is_some_and(|(have, _)| have.same_files(files))
        {
            // The old one goes first: two are never held at once.
            *loaded = None;
            match self.engine.load(files) {
                Ok(model) => *loaded = Some((files.clone(), model)),
                Err(error) => {
                    self.fail(plan.stretch, error);
                    return None;
                }
            }
        }
        loaded
            .as_ref()
            .map(|(_, model)| (files.code.clone(), model.as_ref()))
    }

    fn known(&self, choice: &Choice) -> KnownBy {
        match choice {
            Choice::Picked(_) => KnownBy::Person,
            Choice::Auto { .. } if self.detector.is_confirmed() => KnownBy::Speech,
            Choice::Auto { .. } => KnownBy::Start,
        }
    }

    fn fail(&self, stretch: Stretch, error: LoadError) {
        let fault = match error {
            LoadError::Damaged(path) => Fault::Damaged(path),
            LoadError::Unreadable(_) => Fault::Unreadable,
        };
        self.shared
            .publish(stretch, |output| output.stage = Stage::Failed(fault));
    }

    fn listen(&mut self, mut plan: Plan, code: &str, model: &dyn Model) -> Turn {
        let Some(mut session) = model.listen(code) else {
            self.shared.publish(plan.stretch, |output| {
                output.stage = Stage::Failed(Fault::Unreadable);
            });
            return Turn::Rest(plan);
        };
        let base = base_of(code);
        let mut cursor = plan.from;
        // Where the last word was reported.
        let mut spoke = cursor;
        // Where the last final word was.
        let mut settled = cursor;
        loop {
            match self.shared.next(cursor, plan.revision, self.idle) {
                Next::Closed => return Turn::Closed,
                Next::Changed(new) => {
                    let same_place = new.stretch == plan.stretch && self.target(&new) == base;
                    let same_model =
                        new.library.models.get(&base) == plan.library.models.get(&base);
                    plan = new;
                    if !same_place || !same_model {
                        return Turn::Again(plan);
                    }
                    let known = self.known(&plan.choice);
                    self.shared
                        .publish(plan.stretch, |output| output.known = known);
                }
                Next::Audio(pcm) => {
                    let heard = session.push(&pcm);
                    cursor += pcm.len();
                    match self.deliver(plan.stretch, heard) {
                        Told::Nothing => {}
                        Told::Open => spoke = cursor,
                        Told::Final => (spoke, settled) = (cursor, cursor),
                    }
                    // The old session is not asked for its last words: what
                    // it had not reported began in the last moment, and the
                    // new one hears that whole. Words it left open stay.
                    let quiet = cursor - spoke >= QUIET;
                    if (quiet || cursor - settled >= LONGEST_OPEN)
                        && let Some(fresh) = model.listen(code)
                    {
                        self.shared
                            .publish(plan.stretch, |output| output.words.seal());
                        session = fresh;
                        // Within speech the last moment has its words.
                        if quiet {
                            cursor -= ONCE_MORE;
                        }
                        (spoke, settled) = (cursor, cursor);
                    }
                    if !self.shared.behind(cursor) {
                        self.caught_up(plan.stretch);
                    }
                    if self.identify(&plan, cursor) != base {
                        return Turn::Again(plan);
                    }
                }
                Next::End => {
                    if self.identify_last(&plan, cursor) != base {
                        return Turn::Again(plan);
                    }
                    self.deliver(plan.stretch, session.finish());
                    self.shared
                        .publish(plan.stretch, |output| output.stage = Stage::Settled);
                    return Turn::Rest(plan);
                }
            }
        }
    }

    fn caught_up(&self, stretch: Stretch) {
        self.shared.publish(stretch, |output| {
            if output.stage == Stage::CatchingUp {
                output.stage = Stage::Listening;
            }
        });
    }

    fn deliver(&self, stretch: Stretch, heard: Vec<Heard>) -> Told {
        if heard.is_empty() {
            return Told::Nothing;
        }
        let mut told = Told::Nothing;
        self.shared.publish(stretch, |output| {
            let before = output.words.clone();
            for heard in heard {
                output.words.apply(heard);
            }
            told = if output.words.settled() != before.settled() {
                Told::Final
            } else if output.words != before {
                Told::Open
            } else {
                Told::Nothing
            };
        });
        told
    }

    /// The language model, if the speech decides the language at all.
    fn ear(&mut self, plan: &Plan) -> Option<&dyn Identifier> {
        let Choice::Auto { candidates, .. } = &plan.choice else {
            return None;
        };
        if candidates.len() < 2 {
            return None;
        }
        if matches!(self.ear, Ear::Unloaded) {
            let files = plan.library.identifier.as_ref()?;
            self.ear = match self.engine.load_identifier(files) {
                Ok(ear) => Ear::Loaded(ear),
                // Without it the starting language is recognized.
                Err(_) => Ear::Done,
            };
        }
        match &self.ear {
            Ear::Loaded(ear) => Some(ear.as_ref()),
            Ear::Unloaded | Ear::Done => None,
        }
    }

    /// Ask for the language once enough speech was heard. The language to
    /// go on with.
    fn identify(&mut self, plan: &Plan, cursor: usize) -> String {
        let heard = cursor - plan.from;
        if self.detector.may_be_due(heard)
            && let Choice::Auto { candidates, .. } = &plan.choice
        {
            let pcm = self.shared.heard(plan.from, cursor);
            let mut detector = self.detector.clone();
            if let Some(ear) = self.ear(plan) {
                let speech = ear.speech(&pcm);
                if detector.is_due(heard, speech.len()) {
                    let guess = guess(ear, &speech, candidates);
                    if let Some(base) = detector.answered(speech.len(), guess) {
                        self.follow(plan, base);
                    }
                }
                self.detector = detector;
                let known = self.known(&plan.choice);
                let missing = self.missing.clone();
                self.shared.publish(plan.stretch, |output| {
                    output.known = known;
                    output.missing = missing;
                });
            }
        }
        self.target(plan)
    }

    /// The stretch ended before the language was sure: take the best guess.
    fn identify_last(&mut self, plan: &Plan, cursor: usize) -> String {
        if !self.detector.is_confirmed()
            && !matches!(self.ear, Ear::Done)
            && let Choice::Auto { candidates, .. } = &plan.choice
        {
            let pcm = self.shared.heard(plan.from, cursor);
            let mut detector = self.detector.clone();
            if let Some(ear) = self.ear(plan) {
                let speech = ear.speech(&pcm);
                if Detector::final_due(speech.len())
                    && let Some((base, _)) = detector.settled(guess(ear, &speech, candidates))
                {
                    self.follow(plan, base);
                }
                self.detector = detector;
            }
            // Asked once per stretch.
            self.ear = Ear::Done;
        }
        self.target(plan)
    }

    fn follow(&mut self, plan: &Plan, base: String) {
        if plan.library.models.contains_key(&base) {
            self.language = Some(base);
            self.missing = None;
        } else {
            self.missing = Some(base);
        }
    }
}

fn guess(ear: &dyn Identifier, speech: &[f32], candidates: &[String]) -> Option<Guess> {
    ear.pick(speech, candidates)
        // A damaged model may be sure of nothing at all.
        .filter(|(_, probability)| probability.is_finite())
        .map(|(code, probability)| Guess {
            base: base_of(&code),
            probability,
        })
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
