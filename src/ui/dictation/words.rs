//! Dictation into the message field: what is said stands in the field as if
//! it were typed.
//!
//! [`Dictation`] belongs to the chat's view (`ChatUi`), as the field's text
//! does, so it can only ever write into the chat it was started in: another
//! chat, topic, account or a closed window drops it, its microphone and the
//! audio with it, and the words already written stay in that chat's draft.
//! Which words are whose is [`FieldWords`]; here is when they are written.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use crate::ui::chat_window::WindowKey;
use crate::ui::composer_sends::SendOnce;
use crate::ui::mic_notice::MicNotice;
use crate::ui::recording_state::{CaptureFor, StartId};
use crate::ui::status_note::StatusNote;
use gpui_base::input::DictatedWrite;
use gpui_kit::*;
use quill::ai_compose::TouchUp;
use quill::dictation::field::FieldWords;
use quill::dictation::mic::{FieldMic, MicEnd, MicState};
use quill::dictation::worker::{AudioTap, Fault, KnownBy, MAX_SAMPLES, Output, Recognizer, Stage};
use quill::ids::AccountId;
use quill::lang::{keys, tr};
use quill::send_rights::SendKind;
use quill::voice::MicFault;
use std::sync::{Arc, Weak};
use std::time::Duration;

const RECORDER_RATE: u32 = quill::voice::CAPTURE_RATE;
/// Nothing was said for this long: nobody is dictating any more.
const QUIET: Duration = Duration::from_secs(30);
/// How long the last words may take after the microphone closed.
const LAST_WORDS: Duration = Duration::from_secs(5);

/// Opens the microphone of a dictation.
pub(in crate::ui) type OpenWords = dyn Fn(AudioTap) -> Result<FieldMic, MicFault> + Send + Sync;

/// A dictation into the field of one chat.
pub(in crate::ui) struct Dictation {
    pub(super) recognizer: Recognizer,
    words: FieldWords,
    pub(super) stage: Ear,
    /// What the recognizer said last, and how much of it is in the field.
    pub(super) output: Output,
    written: Option<Output>,
    reading: Reading,
    /// The field as the last write, or the person's last change, left it.
    field: String,
    author: Author,
    selection: std::ops::Range<usize>,
    /// Which undo entry the words belong to.
    step: u64,
    pub(super) account: AccountId,
    _watch: Task<()>,
}

/// The microphone of a dictation.
pub(super) enum Ear {
    Open {
        mic: FieldMic,
        /// How the microphone was doing when last asked.
        seen: MicState,
        /// Told the recorder that the microphone is taken.
        _lease: Arc<()>,
        /// Ends the dictation after a silence; every new word starts it anew.
        _quiet: Task<()>,
        /// Ends it when no more audio is kept.
        _limit: Task<()>,
    },
    /// Closed; the last words are still being recognized.
    Finishing {
        then: Then,
        _give_up: Task<()>,
    },
    Closed,
}

/// What follows the last words.
pub(in crate::ui) enum Then {
    Rest,
    /// The dictated text goes to AI, as asked.
    TouchUp(TouchUp),
    /// The message goes out, once.
    Send(SendOnce),
}

/// What the recognizer's words are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// The speech as it goes on.
    Onward,
    /// The speech so far once more, in another language.
    Again,
}

/// Who changed the field last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Author {
    Dictation,
    Hand,
}

/// The recorder's side of a dictation: it knows whose microphone is open and
/// learns by itself that it closed.
pub(in crate::ui) struct Lease {
    pub(in crate::ui) origin: WindowKey,
    open: Weak<()>,
}

impl Lease {
    pub(in crate::ui) fn is_open(&self) -> bool {
        self.open.strong_count() > 0
    }
}

/// What the dictation button and the row over the field show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum WordsShown {
    /// The microphone is being opened.
    BeforeMic,
    Listening,
    /// The microphone is closed and the last words are coming.
    Finishing,
    /// Over, with its words still in the field.
    Done,
}

impl Dictation {
    /// The bytes of the field that are this dictation's.
    pub(super) fn region(&self) -> Option<std::ops::Range<usize>> {
        self.words.region(&self.field)
    }

    pub(super) fn is_listening(&self) -> bool {
        matches!(self.stage, Ear::Open { .. })
    }

    pub(super) fn level(&self) -> f32 {
        match &self.stage {
            Ear::Open { mic, .. } => mic.level(),
            Ear::Finishing { .. } | Ear::Closed => 0.,
        }
    }

    #[cfg(test)]
    #[cfg(feature = "demo-capture")]
    pub(super) fn mic(&self) -> Option<&FieldMic> {
        match &self.stage {
            Ear::Open { mic, .. } => Some(mic),
            Ear::Finishing { .. } | Ear::Closed => None,
        }
    }

    /// The person's change of the field, if there was one.
    fn follow_hand(&mut self, text: &str, selection: &std::ops::Range<usize>) {
        if text != self.field {
            self.words.typed(&self.field, text, selection.end);
            self.field = text.to_owned();
            self.author = Author::Hand;
        } else if *selection != self.selection {
            self.words.caret_moved();
        }
        self.selection = selection.clone();
    }
}

impl QuillApp {
    /// The dictation of the field in place.
    pub(super) fn words(&self) -> Option<&Dictation> {
        self.chat_ui.words.as_deref()
    }

    pub(in crate::ui) fn words_shown(&self) -> Option<WordsShown> {
        let starting = self.recording.opening_for(CaptureFor::Words)
            && self.recording.opening_origin() == Some(self.windows.here());
        if starting {
            return Some(WordsShown::BeforeMic);
        }
        let words = self.words()?;
        match words.stage {
            Ear::Open { .. } => Some(WordsShown::Listening),
            Ear::Finishing { .. } => Some(WordsShown::Finishing),
            Ear::Closed => words.region().map(|_| WordsShown::Done),
        }
    }

    /// Whether the microphone of this field is open or opening.
    pub(in crate::ui) fn dictating_here(&self) -> bool {
        matches!(
            self.words_shown(),
            Some(WordsShown::BeforeMic | WordsShown::Listening)
        )
    }

    /// Whether this field can be dictated into: text may be sent here, and
    /// Telegram offers this account the models.
    pub(in crate::ui) fn dictation_offered_here(&self) -> bool {
        self.window_session()
            .is_some_and(|session| session.media.speech.allowed())
            && self.composer_restriction().is_none()
            && self.send_denial(SendKind::Message).is_none()
            && self.writable_open_chat().is_some()
            && !self.chat_ui.rich.editor_open()
            && self.shown_rich_draft().is_none()
            && !self.recording_message_here()
    }

    /// The button and the shortcut: start, or stop and keep the text.
    pub(in crate::ui) fn toggle_dictation(&mut self, cx: &mut Context<Self>) {
        if quill::agent::ui_driver::guard::refuse_if_injecting("dictate a message") {
            return;
        }
        match self.words_shown() {
            Some(WordsShown::BeforeMic | WordsShown::Listening) => self.stop_dictation(cx),
            Some(WordsShown::Finishing) => {}
            Some(WordsShown::Done) | None => self.start_dictation(cx),
        }
    }

    fn start_dictation(&mut self, cx: &mut Context<Self>) {
        if !self.dictation_offered_here() || self.refused_while_locked() {
            return;
        }
        if self.recording_busy() {
            self.set_note(StatusNote::silent(tr(
                keys::Q_MISC_FINISH_THE_RECORDING_FIRST,
            )));
            cx.notify();
            return;
        }
        let Some(account) = self.window_session().map(|session| session.id) else {
            return;
        };
        self.read_keyboards();
        self.refresh_speech_catalog(account);
        self.read_speech_shelf(cx);
        if !self.dictation_ready() {
            self.offer_dictation_setup(cx);
            return;
        }
        self.chat_ui.dictation_setup = None;
        self.with_field_microphone(Self::open_words, cx);
    }

    fn open_words(&mut self, cx: &mut Context<Self>) {
        if self.recording_busy() || self.refused_while_locked() {
            return;
        }
        let Some(account) = self.window_session().map(|session| session.id) else {
            return;
        };
        let Some(choice) = self.dictation_choice(account) else {
            return;
        };
        let dictation = &self.preferences.dictation;
        let started = (dictation.start)(choice, dictation.library())
            .inspect_err(|error| log::warn!("dictation: no thread to recognize on: {error}"));
        let Ok(recognizer) = started else {
            self.set_note(StatusNote::error(tr(keys::Q_DICTATION_BROKE)));
            cx.notify();
            return;
        };
        // A new dictation: the audio of the one before is gone.
        self.chat_ui.words = None;
        let tap = recognizer.tap(RECORDER_RATE);
        let start = self.recording.next_start_id();
        let open = self.recording.open_words.clone();
        let task = self.spawn_scoped(cx, async move |this, cx| {
            let mut recognizer = Some(recognizer);
            let mut mic = Some(cx.background_spawn(async move { open(tap) }).await);
            let held = this.update(cx, |this, cx| {
                if let Some((mic, recognizer)) = mic.take().zip(recognizer.take()) {
                    this.hold_words(mic, recognizer, start, account, cx);
                }
            });
            if held.is_err() {
                let _ = this.main().update(cx, |this, _| {
                    this.recording.finish_start(start);
                });
            }
        });
        self.begin_capture_start(start, false, CaptureFor::Words, task);
        cx.notify();
    }

    /// The microphone answered.
    fn hold_words(
        &mut self,
        mic: Result<FieldMic, MicFault>,
        recognizer: Recognizer,
        start: StartId,
        account: AccountId,
        cx: &mut Context<Self>,
    ) {
        if !self.recording.finish_start(start) {
            return;
        }
        let mic = match mic {
            Ok(mic) => mic,
            Err(fault) => {
                self.tell_mic_fault(CaptureFor::Words, fault, cx);
                return;
            }
        };
        let lease = Arc::new(());
        self.recording.words = Some(Lease {
            origin: self.windows.here(),
            open: Arc::downgrade(&lease),
        });
        let (field, selection) = {
            let input = self.composer.read(cx);
            (input.value().to_string(), input.selected_range())
        };
        let limit = cx.background_executor().timer(Duration::from_secs(
            MAX_SAMPLES as u64 / u64::from(quill::dictation::SAMPLE_RATE),
        ));
        let limit = self.spawn_scoped(cx, async move |this, cx| {
            limit.await;
            let _ = this.update(cx, |this, cx| {
                this.stop_dictation(cx);
                this.set_note(StatusNote::info(tr(keys::Q_DICTATION_LIMIT)));
            });
        });
        let mut words = FieldWords::default();
        let output = recognizer.output();
        words.set_language(&output.language);
        self.chat_ui.words = Some(Box::new(Dictation {
            output,
            recognizer,
            words,
            stage: Ear::Open {
                mic,
                seen: MicState::Open,
                _lease: lease,
                _quiet: self.quiet_timer(cx),
                _limit: limit,
            },
            written: None,
            reading: Reading::Onward,
            field,
            author: Author::Hand,
            selection,
            step: self.recording.next_step(),
            account,
            _watch: self.watch_words(cx),
        }));
        cx.notify();
    }

    /// Reads the recognizer whenever it got further. It ends with the
    /// dictation that holds it.
    fn watch_words(&self, cx: &mut Context<Self>) -> Task<()> {
        self.spawn_scoped(cx, async move |this, cx| {
            loop {
                let seen = quill::wake::DICTATION.epoch();
                if this.update(cx, |this, cx| this.read_words(cx)).is_err() {
                    return;
                }
                quill::wake::DICTATION.wait_since(seen).await;
            }
        })
    }

    fn quiet_timer(&self, cx: &mut Context<Self>) -> Task<()> {
        let timer = cx.background_executor().timer(QUIET);
        self.spawn_scoped(cx, async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| this.stop_dictation(cx));
        })
    }

    /// The recognizer or the microphone has something new.
    fn read_words(&mut self, cx: &mut Context<Self>) {
        let Some(words) = self.chat_ui.words.as_deref_mut() else {
            return;
        };
        let (before, state) = match &mut words.stage {
            Ear::Open { mic, seen, .. } => {
                let state = mic.state();
                (std::mem::replace(seen, state), state)
            }
            Ear::Finishing { .. } | Ear::Closed => (MicState::Open, MicState::Open),
        };
        let output = words.recognizer.output();
        let moved = output != words.output;
        let (account, spoke) = (words.account, output.words != words.output.words);
        if moved {
            if output.language != words.output.language {
                words.words.set_language(&output.language);
            }
            words.output = output;
        }
        if spoke && self.words().is_some_and(Dictation::is_listening) {
            let quiet = self.quiet_timer(cx);
            if let Some(Dictation {
                stage: Ear::Open { _quiet, .. },
                ..
            }) = self.chat_ui.words.as_deref_mut()
            {
                *_quiet = quiet;
            }
        }
        if moved {
            self.after_words_output(account, cx);
        }
        match (before, state) {
            (_, MicState::Ended(end)) => {
                self.stop_dictation(cx);
                match end {
                    MicEnd::Lost => self.show_mic_notice(MicNotice::Missing, cx),
                    MicEnd::Slept => {}
                }
            }
            (MicState::Open, MicState::Silent) => self.show_mic_notice(MicNotice::Missing, cx),
            // It was only slow to begin.
            (MicState::Silent, MicState::Open) => self.take_back_mic_missing(cx),
            (MicState::Open | MicState::Silent | MicState::Ended(_), _) => {}
        }
        self.write_words_soon(cx);
    }

    fn after_words_output(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(output) = self.words().map(|words| words.output.clone()) else {
            return;
        };
        if let Stage::Failed(fault) = &output.stage {
            if let Fault::Damaged(path) = fault {
                self.drop_damaged_model(path, account, cx);
            }
            self.set_note(StatusNote::error(tr(keys::Q_DICTATION_BROKE)));
            self.stop_dictation(cx);
        }
        if output.known != KnownBy::Start
            && let Some(chat) = self.open_chat_id()
        {
            self.remember_dictation_language(account, chat, &output.language);
        }
        cx.notify();
    }

    /// The window whose state is in place.
    fn window_handle_here(&self) -> Option<AnyWindowHandle> {
        let here = self.windows.here();
        if here.is_main() {
            return self.main_window.handle;
        }
        self.windows
            .open_windows()
            .find(|(key, _)| *key == here)
            .map(|(_, handle)| handle)
    }

    /// Run `run` in the window in place, once this update is over: a task or
    /// a listener without a window has to enter it.
    pub(in crate::ui) fn in_own_window(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let handle = self.window_handle_here();
        let app = self.scoped_app(cx);
        if let Some(handle) = handle {
            // window-scope: `app` puts this window's state and screen in place.
            // screen-scope: the same.
            // window-client: the same.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = app.update(cx, |this, cx| run(this, window, cx));
                });
            });
        }
    }

    fn write_words_soon(&mut self, cx: &mut Context<Self>) {
        self.in_own_window(cx, Self::write_words);
    }

    /// Bring the field to what was heard. Waits while a composition is open
    /// or the mouse selects; every change of the field and every frame asks
    /// again.
    pub(in crate::ui) fn write_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, selection, reversed, free) = {
            let input = self.composer.read(cx);
            (
                input.value().to_string(),
                input.selected_range(),
                input.is_selection_reversed(),
                input.takes_dictation(),
            )
        };
        let Some(words) = self.chat_ui.words.as_deref_mut() else {
            return;
        };
        words.follow_hand(&text, &selection);
        if !free {
            return;
        }
        let (output, before) = (&words.output, words.written.as_ref());
        let again = match output.stage {
            Stage::CatchingUp => {
                if before.is_some() {
                    words.reading = Reading::Again;
                }
                return;
            }
            // What is there stays when a language has no model, or broke.
            Stage::NoModel | Stage::Failed(_) => {
                return self.finish_words(window, cx);
            }
            Stage::Listening if output.words.is_empty() => return,
            Stage::Listening | Stage::Settled => words.reading == Reading::Again,
        };
        if before != Some(output) {
            let (list, settled) = (output.words.words(), output.words.settled());
            let settled = if output.stage == Stage::Settled {
                list.len()
            } else {
                settled
            };
            let writing = if again {
                words.words.hear_again(&list, settled, &text, selection)
            } else {
                words.words.hear(&list, settled, &text, selection)
            };
            words.reading = Reading::Onward;
            words.written = Some(words.output.clone());
            words.field = writing.text;
            if !writing.edits.is_empty() {
                words.author = Author::Dictation;
            }
            words.selection = writing.selection.clone();
            let write = DictatedWrite {
                step: words.step,
                edits: writing.edits,
                reversed: reversed && !writing.selection.is_empty(),
                selection: writing.selection,
                unsettled: writing.unsettled,
            };
            self.composer
                .update(cx, |input, cx| input.write_dictated(write, window, cx));
        }
        self.finish_words(window, cx);
    }

    /// The last words are in: rest, or send.
    fn finish_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(words) = self.chat_ui.words.as_deref_mut() else {
            return;
        };
        let over = matches!(
            words.output.stage,
            Stage::Settled | Stage::NoModel | Stage::Failed(_)
        );
        if over && matches!(words.stage, Ear::Finishing { .. }) {
            self.end_words(window, cx);
        }
    }

    fn end_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(words) = self.chat_ui.words.as_deref_mut() else {
            return;
        };
        let then = match std::mem::replace(&mut words.stage, Ear::Closed) {
            Ear::Finishing { then, .. } => then,
            Ear::Open { .. } | Ear::Closed => Then::Rest,
        };
        let (nothing, account) = (words.region().is_none(), words.account);
        // Nothing changes them any more, however it ended.
        self.composer
            .update(cx, |input, cx| input.settle_dictated(cx));
        self.update_speech_models(account, cx);
        cx.notify();
        match then {
            Then::Send(once) => {
                // Sent: the audio has served.
                self.chat_ui.words = None;
                self.submit_from_send_button(once, window, cx);
            }
            Then::TouchUp(touch) if !nothing => self.touch_up(touch, window, cx),
            Then::Rest | Then::TouchUp(_) if nothing => {
                let heard = self
                    .words()
                    .is_some_and(|words| !words.output.words.is_empty());
                self.chat_ui.words = None;
                if !heard {
                    self.set_note(StatusNote::silent(tr(keys::Q_DICTATION_NOTHING)));
                }
            }
            Then::Rest | Then::TouchUp(_) => {}
        }
    }

    /// Close the microphone of this field and keep the text. The last words
    /// still come.
    pub(in crate::ui) fn stop_dictation(&mut self, cx: &mut Context<Self>) {
        if self.recording.opening_for(CaptureFor::Words)
            && self.recording.opening_origin() == Some(self.windows.here())
        {
            self.recording.cancel_start();
            cx.notify();
            return;
        }
        self.finish_dictation(Then::Rest, cx);
    }

    /// Close the microphone; `then` follows the last words. `false` when it
    /// is not open and no last words are coming.
    pub(in crate::ui) fn finish_dictation(&mut self, then: Then, cx: &mut Context<Self>) -> bool {
        if let Some(Ear::Finishing { then: after, .. }) = self
            .chat_ui
            .words
            .as_deref_mut()
            .map(|words| &mut words.stage)
        {
            if matches!(after, Then::Rest) {
                *after = then;
            }
            return true;
        }
        if !self.words().is_some_and(Dictation::is_listening) {
            return false;
        }
        let timer = cx.background_executor().timer(LAST_WORDS);
        let window = self.window_handle_here();
        let give_up = self.spawn_scoped(cx, async move |this, cx| {
            timer.await;
            // What is visible is what there is.
            if let Some(window) = window {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.end_words(window, cx));
                });
            }
        });
        if let Some(words) = self.chat_ui.words.as_deref_mut() {
            // The microphone closes here.
            words.stage = Ear::Finishing {
                then,
                _give_up: give_up,
            };
            words.recognizer.end_stretch();
        }
        self.write_words_soon(cx);
        cx.notify();
        true
    }

    /// The bytes of the field that were dictated.
    pub(in crate::ui) fn words_region(&self) -> Option<std::ops::Range<usize>> {
        self.words()?.region()
    }

    /// AI replaced the bytes `at` of the field by `len` others; it holds
    /// `text` now.
    pub(in crate::ui) fn words_rewritten(
        &mut self,
        at: std::ops::Range<usize>,
        len: usize,
        text: &str,
    ) {
        if let Some(words) = self.chat_ui.words.as_deref_mut() {
            if words
                .region()
                .is_some_and(|region| at.start <= region.start && region.end <= at.end)
            {
                words.words.rewritten(at, len);
                words.field = text.to_owned();
            } else {
                let end = words.selection.end;
                words.follow_hand(text, &(end..end));
            }
        }
    }

    /// Stop the dictation of whichever window has one: a call, a recording,
    /// the lock or another account needs the microphone or the screen.
    pub(in crate::ui) fn stop_dictation_anywhere(&mut self, cx: &mut Context<Self>) {
        let opening = self
            .recording
            .opening_origin()
            .filter(|_| self.recording.opening_for(CaptureFor::Words));
        let Some(origin) = opening.or_else(|| self.recording.words_origin()) else {
            return;
        };
        self.in_window_scope(origin, cx, |this, cx| this.stop_dictation(cx));
    }

    /// Send was pressed while the microphone is open or its last words are
    /// coming: they go along, and the message goes out once. `true` when the
    /// send waits.
    pub(in crate::ui) fn send_waits_for_words(
        &mut self,
        once: &SendOnce,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(Ear::Finishing { then, .. }) = self
            .chat_ui
            .words
            .as_deref_mut()
            .map(|words| &mut words.stage)
        {
            // Send counts for more than what was to follow.
            if !matches!(then, Then::Send(_)) {
                *then = Then::Send(*once);
            }
            return true;
        }
        self.finish_dictation(Then::Send(*once), cx)
    }

    /// The field holds this dictation's own writing, not something the
    /// person typed: no suggestions, replacements or menus come of it.
    pub(in crate::ui) fn words_wrote(&self, text: &str) -> bool {
        self.words()
            .is_some_and(|words| words.author == Author::Dictation && words.field == text)
    }

    /// Once per frame of the window: what waited is written, and a dictation
    /// whose words are all gone goes too.
    pub(in crate::ui) fn words_upkeep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat_ui.words.is_none() {
            return;
        }
        self.write_words(window, cx);
        let gone = self
            .words()
            .is_some_and(|words| matches!(words.stage, Ear::Closed) && words.region().is_none());
        if gone {
            self.chat_ui.words = None;
        }
    }

    /// The speech is recognized again from its beginning: one undo step of
    /// its own.
    pub(super) fn reread_words(&mut self, base: &str) {
        let step = self.recording.next_step();
        if let Some(words) = self.chat_ui.words.as_deref_mut() {
            words.step = step;
            words.reading = Reading::Again;
            words.words.set_language(base);
        }
    }
}
