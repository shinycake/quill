//! The text of the recording in progress.
//!
//! [`LiveText`] is a part of the recording (`recording_state::Capture`): it
//! goes wherever the recording goes and ends with it. What is shown is made
//! from it alone, so a late word of an older recording has nowhere to land.
//!
//! The text has two sources. While speaking it is what was recognized: the
//! words of the stretches before the last pause (`before`) and the current
//! one's. While paused the person, or the AI rewrite they asked for, may
//! replace it; resuming takes that as the new `before`.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use crate::ui::composer_sends::SendOnce;
use crate::ui::recording_state::CaptureFor;
use crate::ui::status_note::StatusNote;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use quill::ai_compose::AiBoxError;
use quill::composer::{enter_event_from_kit, send_text_on_enter, should_send_on_enter};
use quill::dictation::worker::{AudioTap, Fault, KnownBy, Output, Recognizer, Stage};
use quill::ids::{AccountId, ChatId, RequestId};
use quill::lang::{keys, tr};
use quill::send_rights::SendKind;
use std::time::Duration;

/// The recorder hands over samples at this rate.
const RECORDER_RATE: u32 = quill::voice::CAPTURE_RATE;
/// The rewrite is given up after this long (tdesktop `kStyleTimeout`).
const POLISH_TIMEOUT: Duration = Duration::from_secs(25);

pub(in crate::ui) struct LiveText {
    recognizer: Recognizer,
    /// What the recognizer said last.
    output: Output,
    /// The text of the stretches before this one.
    before: String,
    body: Body,
    polish: Polish,
    field: Option<Field>,
    /// The account of the recording, whose lists and downloads it uses.
    account: AccountId,
    /// The chat, unless it is secret: what Enhance may send goes there.
    ai_chat: Option<ChatId>,
    /// Reads the output whenever the recognizer got further.
    _watch: Task<()>,
}

/// What the shown text is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Body {
    /// The recognized words.
    Heard,
    /// The person changed it.
    Edited { text: String },
    /// An AI rewrite, maybe changed since, with what it was made from.
    Polished { text: String, from: Source },
}

/// What "Restore Original" brings back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    text: String,
    /// It was the recognized text, which may still be growing its last words.
    heard: bool,
}

/// The AI rewrite that was asked for.
enum Polish {
    Idle,
    Asked {
        request: RequestId,
        from: Source,
        _give_up: Task<()>,
    },
}

/// The text field of a paused recording.
struct Field {
    state: Entity<TextareaState>,
    _changes: Subscription,
}

/// What the panel over the recording bar shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shown {
    pub(super) text: String,
    pub(super) mode: Mode,
    /// The language being recognized.
    pub(super) language: String,
    /// One that was heard and has no model.
    pub(super) missing: Option<String>,
}

impl Shown {
    /// The text starts at the right.
    pub(super) fn rtl(&self) -> bool {
        quill::text::is_rtl_text(&self.text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Speaking,
    /// Paused; whether an original can be restored, and whether AI may be
    /// used at all.
    Paused {
        ai: bool,
        restorable: bool,
    },
    /// Paused, with a rewrite on its way.
    Polishing,
}

fn has_text(text: &str) -> bool {
    !text.trim().is_empty()
}

impl LiveText {
    fn new(recognizer: Recognizer, account: AccountId, ai_chat: Option<ChatId>) -> Self {
        Self {
            output: recognizer.output(),
            recognizer,
            before: String::new(),
            body: Body::Heard,
            polish: Polish::Idle,
            field: None,
            account,
            ai_chat,
            _watch: Task::ready(()),
        }
    }

    /// A text with no recognizer behind it: for demos and tests.
    pub(super) fn of_recognizer(
        recognizer: Recognizer,
        account: AccountId,
        ai_chat: Option<ChatId>,
    ) -> Self {
        Self::new(recognizer, account, ai_chat)
    }

    pub(super) fn text(&self) -> String {
        match &self.body {
            Body::Heard => {
                let mut text = self.before.clone();
                self.output.words.append_to(&mut text);
                text
            }
            Body::Edited { text } | Body::Polished { text, .. } => text.clone(),
        }
    }

    /// The text as an AI rewrite starts from it: a second rewrite starts
    /// from the original again, not from the first one.
    fn source(&self) -> Source {
        match &self.body {
            Body::Heard => Source {
                text: self.text(),
                heard: true,
            },
            Body::Edited { text } => Source {
                text: text.clone(),
                heard: false,
            },
            Body::Polished { from, .. } => from.clone(),
        }
    }

    /// The person's text. Typing it back to what was recognized is an edit
    /// too: what they saw and left is what goes.
    fn edit(&mut self, text: String) {
        if text == self.text() {
            return;
        }
        match &mut self.body {
            Body::Polished { text: shown, .. } => *shown = text,
            Body::Heard | Body::Edited { .. } => self.body = Body::Edited { text },
        }
    }

    fn restore(&mut self) {
        if let Body::Polished { from, .. } = &self.body {
            self.body = if from.heard {
                Body::Heard
            } else {
                Body::Edited {
                    text: from.text.clone(),
                }
            };
        }
    }

    /// The next stretch is appended to what is shown now.
    fn resume(&mut self) {
        self.before = self.text();
        self.body = Body::Heard;
        self.polish = Polish::Idle;
        self.field = None;
        self.recognizer.next_stretch();
        self.output = self.recognizer.output();
    }

    /// What to draw: nothing while there is no model to hear with, and
    /// nothing once it is clear that no text came (tdesktop
    /// `VoiceLiveText::refresh`).
    pub(super) fn shown(&self, paused: bool) -> Option<Shown> {
        let text = self.text();
        let listening = match self.output.stage {
            Stage::Listening | Stage::CatchingUp => !paused,
            Stage::NoModel | Stage::Settled | Stage::Failed(_) => false,
        };
        if !has_text(&text) && !listening && self.body == Body::Heard {
            return None;
        }
        let mode = match (&self.polish, paused) {
            (Polish::Asked { .. }, _) => Mode::Polishing,
            (Polish::Idle, true) => Mode::Paused {
                ai: self.ai_chat.is_some() && quill::ai_compose::prefs::tools_on(),
                restorable: matches!(self.body, Body::Polished { .. }),
            },
            (Polish::Idle, false) => Mode::Speaking,
        };
        Some(Shown {
            text,
            mode,
            language: self.output.language.clone(),
            missing: self.output.missing.clone(),
        })
    }

    pub(super) fn account(&self) -> AccountId {
        self.account
    }

    pub(super) fn recognizer(&self) -> &Recognizer {
        &self.recognizer
    }

    pub(super) fn field(&self) -> Option<&Entity<TextareaState>> {
        self.field.as_ref().map(|field| &field.state)
    }
}

impl QuillApp {
    /// The other person takes no voice messages, but text may be sent and a
    /// model is there: the recording is made for its text (tdesktop
    /// `VoiceRecordError`).
    pub(in crate::ui) fn records_for_text_only(&self) -> bool {
        let Some(rights) = self.open_send_rights() else {
            return false;
        };
        rights.voice_refused_by.is_some()
            && self.send_denial(SendKind::Message).is_none()
            && self.preferences.dictation.prefs.live_text
            && self.dictation_ready()
    }

    /// The Send button of a recording made for its text: the voice message
    /// itself is still refused, and the recording stays.
    pub(in crate::ui) fn voice_refused_for_text(&mut self, cx: &mut Context<Self>) -> bool {
        let refused = self
            .open_send_rights()
            .is_some_and(|rights| rights.voice_refused_by.is_some());
        refused
            && self.recording.live_text().is_some()
            && self.deny_send(SendKind::VoiceMessages, cx)
    }

    /// Start recognizing the recording that is about to start, if it is a
    /// message and dictation is on. The voice message does not depend on it:
    /// `None` records as before.
    pub(in crate::ui) fn begin_live_text(
        &mut self,
        purpose: CaptureFor,
        cx: &mut Context<Self>,
    ) -> Option<(LiveText, AudioTap)> {
        if purpose != CaptureFor::Message || !self.preferences.dictation.prefs.live_text {
            return None;
        }
        let (account, chat) = {
            let session = self.window_session()?;
            (session.id, session.open_chat_id()?)
        };
        self.read_speech_shelf(cx);
        self.refresh_speech_catalog(account);
        self.read_keyboards();
        let choice = self.dictation_choice(account)?;
        let dictation = &self.preferences.dictation;
        let recognizer = (dictation.start)(choice, dictation.library())
            .inspect_err(|error| log::warn!("dictation: no thread to recognize on: {error}"))
            .ok()?;
        let tap = recognizer.tap(RECORDER_RATE);
        let ai_chat = (!self.open_chat_is_secret()).then_some(chat);
        Some((LiveText::new(recognizer, account, ai_chat), tap))
    }

    /// The recording started: its text belongs to it from here on.
    pub(in crate::ui) fn hold_live_text(&mut self, live: Option<LiveText>, cx: &mut Context<Self>) {
        let Some(live) = live else {
            return;
        };
        self.recording.set_live_text(live);
        let watch = self.spawn_scoped(cx, async move |this, cx| {
            loop {
                let seen = quill::wake::DICTATION.epoch();
                if this.update(cx, |this, cx| this.read_live_text(cx)).is_err() {
                    return;
                }
                quill::wake::DICTATION.wait_since(seen).await;
            }
        });
        if let Some(live) = self.recording.live_text_mut() {
            live._watch = watch;
        }
    }

    /// The recognizer got further.
    fn read_live_text(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.recording.live_text_mut() else {
            return;
        };
        let output = live.recognizer.output();
        if output == live.output {
            return;
        }
        let account = live.account;
        let damaged = match &output.stage {
            Stage::Failed(Fault::Damaged(path)) => Some(path.clone()),
            _ => None,
        };
        let told = (output.known != KnownBy::Start).then(|| output.language.clone());
        live.output = output;
        if let Some(path) = damaged {
            self.drop_damaged_model(&path, account, cx);
        }
        if let (Some(base), Some(chat)) = (told, self.open_chat_id()) {
            self.remember_dictation_language(account, chat, &base);
        }
        cx.notify();
    }

    /// The speech is recognized with the models there are now. One that came
    /// for a language that works already waits for the next recording: the
    /// text would be made again under the person's eyes.
    pub(super) fn live_text_library_changed(&mut self, cx: &mut Context<Self>) {
        let library = self.preferences.dictation.library();
        if let Some(live) = self.recording.live_text() {
            let output = &live.output;
            let works = output.missing.is_none()
                && matches!(
                    output.stage,
                    Stage::Listening | Stage::CatchingUp | Stage::Settled
                );
            if !works {
                live.recognizer.set_library(library.clone());
            }
        }
        let works = |output: &Output| {
            output.missing.is_none() && !matches!(output.stage, Stage::NoModel | Stage::Failed(_))
        };
        // The fields of every window, the same way.
        self.in_every_window(cx, |app, _| {
            if let Some(words) = app.words().filter(|words| !works(&words.output)) {
                words.recognizer.set_library(library.clone());
            }
        });
    }

    pub(in crate::ui) fn pause_live_text(&mut self) {
        if let Some(live) = self.recording.live_text() {
            live.recognizer.end_stretch();
        }
    }

    pub(in crate::ui) fn resume_live_text(&mut self) {
        if let Some(live) = self.recording.live_text_mut() {
            live.resume();
        }
    }

    /// The recording is paused, so its text can be edited.
    fn live_text_paused(&self) -> bool {
        self.recording
            .voice()
            .is_some_and(|capture| capture.is_paused())
    }

    /// What the panel shows now, for the window that records.
    pub(super) fn live_text_shown(&self) -> Option<Shown> {
        self.recording.live_text()?.shown(self.live_text_paused())
    }

    /// Once per frame of the window that records: the field of a paused
    /// recording follows its text, and a rewrite that came is taken.
    pub(in crate::ui) fn live_text_upkeep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_speech_shelf(cx);
        if !self.recording_here() || self.recording.live_text().is_none() {
            return;
        }
        self.take_polished_text(window, cx);
        let paused = self.live_text_paused();
        let Some(live) = self.recording.live_text_mut() else {
            return;
        };
        let text = live.text();
        if !paused || live.shown(paused).is_none() {
            live.field = None;
            return;
        }
        match &live.field {
            Some(field) => {
                let state = field.state.clone();
                if state.read(cx).value() != text {
                    state.update(cx, |state, cx| state.set_value(text, window, cx));
                }
            }
            None => {
                let state = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(1, super::panel::MAX_LINES)
                        .submit_on_enter(
                            self.chat_prefs.send_key_mode == quill::composer::SendKeyMode::Enter,
                        )
                        .default_value(text)
                });
                let changes = cx.subscribe_in(&state, window, Self::live_text_field_event);
                if let Some(live) = self.recording.live_text_mut() {
                    live.field = Some(Field {
                        state,
                        _changes: changes,
                    });
                }
            }
        }
    }

    fn live_text_field_event(
        &mut self,
        state: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = self.recording.origin() else {
            return;
        };
        match event {
            InputEvent::Change => {
                let text = state.read(cx).value().to_string();
                if let Some(live) = self.recording.live_text_mut()
                    && live.field().is_some_and(|field| field == state)
                {
                    live.edit(text);
                    cx.notify();
                }
            }
            InputEvent::PressEnter { secondary, shift } => {
                let marked = state.update(cx, |state, cx| state.marked_text_range(window, cx));
                let mode = self.chat_prefs.send_key_mode;
                if should_send_on_enter(enter_event_from_kit(*shift, *secondary, marked), mode) {
                    let text = send_text_on_enter(state.read(cx).value().to_string(), mode);
                    if let Some(live) = self.recording.live_text_mut() {
                        live.edit(text);
                    }
                    self.in_window_scope(origin, cx, |app, cx| app.send_live_text(window, cx));
                }
            }
            _ => {}
        }
    }

    /// Ask for the text to be enhanced, or rewritten in `style`. The one
    /// thing here that sends it to Telegram.
    pub(super) fn polish_live_text(&mut self, style: Option<String>, cx: &mut Context<Self>) {
        if quill::agent::ui_driver::guard::refuse_if_injecting("rewrite the dictated text") {
            return;
        }
        let paused = self.live_text_paused();
        let Some((chat, source)) = self
            .recording
            .live_text()
            .filter(|live| paused && matches!(live.polish, Polish::Idle))
            .and_then(|live| Some((live.ai_chat?, live.source())))
            .filter(|(_, source)| has_text(&source.text))
        else {
            return;
        };
        let asked = self.window_client_mut().and_then(|live| {
            live.driver
                .polish_dictation(chat, &source.text, style.as_deref())
                .ok()
        });
        let Some(request) = asked else {
            self.set_note(StatusNote::error(tr(keys::AI_COMPOSE_ERROR)));
            cx.notify();
            return;
        };
        let timer = cx.background_executor().timer(POLISH_TIMEOUT);
        let give_up = self.spawn_scoped(cx, async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| this.give_up_polish(request, cx));
        });
        if let Some(live) = self.recording.live_text_mut() {
            live.polish = Polish::Asked {
                request,
                from: source,
                _give_up: give_up,
            };
        }
        cx.notify();
    }

    /// AI tools were switched off: the rewrite is not waited for.
    pub(in crate::ui) fn drop_live_polish(&mut self) {
        if let Some(live) = self.recording.live_text_mut() {
            live.polish = Polish::Idle;
        }
    }

    fn give_up_polish(&mut self, request: RequestId, cx: &mut Context<Self>) {
        if let Some(live) = self.recording.live_text_mut()
            && let Polish::Asked { request: asked, .. } = &live.polish
            && *asked == request
        {
            // The timer is the one running this: let it end by itself.
            if let Polish::Asked {
                _give_up: timer, ..
            } = std::mem::replace(&mut live.polish, Polish::Idle)
            {
                timer.detach();
            }
            self.set_note(StatusNote::error(tr(keys::AI_COMPOSE_ERROR)));
            cx.notify();
        }
    }

    fn take_polished_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self
            .recording
            .live_text()
            .and_then(|live| match &live.polish {
                Polish::Asked { request, .. } => Some(*request),
                Polish::Idle => None,
            })
        else {
            return;
        };
        let Some(answer) = self
            .window_session_mut()
            .and_then(|session| session.messages.ai_compose.dictation_answers.take(request))
        else {
            return;
        };
        let Some(live) = self.recording.live_text_mut() else {
            return;
        };
        let Polish::Asked { from, .. } = std::mem::replace(&mut live.polish, Polish::Idle) else {
            return;
        };
        let error = match answer {
            Ok(text) if has_text(&text) => {
                live.body = Body::Polished { text, from };
                None
            }
            Ok(_) => Some(AiBoxError::Other(String::new())),
            Err(error) => Some(error),
        };
        if let Some(error) = error {
            self.ai_compose_error_toast(&error, window, cx);
        }
        cx.notify();
    }

    pub(super) fn restore_live_text(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.recording.live_text_mut() {
            live.restore();
        }
        cx.notify();
    }

    /// Send the text instead of the voice message, the way the composer
    /// sends: with its reply, its options and its checks. Everything that
    /// could refuse it is asked before the recording is let go.
    pub(super) fn send_live_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if quill::agent::ui_driver::guard::refuse_if_injecting("send the dictated text") {
            return;
        }
        let Some(text) = self
            .recording
            .live_text()
            .filter(|live| matches!(live.polish, Polish::Idle))
            .map(|live| live.text().trim().to_owned())
            .filter(|text| !text.is_empty())
        else {
            return;
        };
        let Some(chat) = self.open_chat_id() else {
            return;
        };
        let shown = self
            .recording
            .home()
            .is_none_or(|home| self.open_conversation().as_ref() == Some(&home.conversation));
        // What the person wrote or attached is not sent along or replaced
        // (tdesktop `CanSendLiveText`).
        let taken = self.chat_ui.is_editing()
            || has_text(&self.composer.read(cx).value())
            || !self.pending_attachments().is_empty()
            || self.forward_bar_here();
        if !shown || taken {
            self.set_note(StatusNote::info(tr(keys::Q_DICTATION_DRAFT_THERE)));
            cx.notify();
            return;
        }
        if self.deny_send(SendKind::Message, cx) || self.slow_mode_blocked(chat, cx) {
            return;
        }
        self.end_recording_for_text(cx);
        self.composer
            .update(cx, |input, cx| input.set_value(text.clone(), window, cx));
        self.submit_composer(text, SendOnce::default(), window, cx);
    }

    /// The voice recording has served: it goes without a word about it.
    fn end_recording_for_text(&mut self, cx: &mut Context<Self>) {
        self.stop_record_preview();
        if let Some(media) = self.recording.take() {
            cx.background_spawn(async move { media.discard() }).detach();
        }
        self.sync_voice_action();
        cx.notify();
    }
}
