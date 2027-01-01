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
use quill::dictation::catalog::{RowState, installed_bases, rows};
use quill::dictation::prefs::{Options, detect, starting_choice};
use quill::dictation::worker::{AudioTap, Choice, Fault, KnownBy, Output, Recognizer, Stage};
use quill::ids::{AccountId, ChatId, RequestId};
use quill::lang::{keys, tr};
use quill::send_rights::SendKind;
use std::time::Duration;

/// The recorder hands over samples at this rate.
const RECORDER_RATE: u32 = quill::voice_opus::RATE;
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
    /// The models this recording asked for by itself. Each once: what the
    /// person cancels or deletes meanwhile stays so.
    fetched: Vec<String>,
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
    /// The language's code and whether it has variants; empty while the
    /// speech has not told it.
    pub(super) language: Option<String>,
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
            fetched: Vec::new(),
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
            Stage::Listening => !paused,
            Stage::NoModel | Stage::Settled | Stage::Failed(_) => false,
        };
        if !has_text(&text) && !listening && self.body == Body::Heard {
            return None;
        }
        let mode = match (&self.polish, paused) {
            (Polish::Asked { .. }, _) => Mode::Polishing,
            (Polish::Idle, true) => Mode::Paused {
                ai: self.ai_chat.is_some(),
                restorable: matches!(self.body, Body::Polished { .. }),
            },
            (Polish::Idle, false) => Mode::Speaking,
        };
        let told = self.output.known != KnownBy::Start || has_text(&text);
        Some(Shown {
            text,
            mode,
            language: told.then(|| self.output.language.clone()),
        })
    }

    #[cfg(test)]
    #[cfg(feature = "demo-capture")]
    pub(super) fn recognizer(&self) -> &Recognizer {
        &self.recognizer
    }

    pub(super) fn field(&self) -> Option<&Entity<TextareaState>> {
        self.field.as_ref().map(|field| &field.state)
    }
}

impl QuillApp {
    /// The account whose window is in place, if dictation is on, offered to
    /// it, and there is a model or one may come by itself.
    fn dictation_choice(&self, account: AccountId) -> Option<Choice> {
        let dictation = &self.preferences.dictation;
        let allowed = self
            .account(account)
            .is_some_and(|session| session.media.speech.allowed());
        if !dictation.prefs.live_text || !allowed {
            return None;
        }
        self.with_language_options(account, starting_choice)
    }

    /// Run `choose` over what the language is chosen from now.
    pub(super) fn with_language_options<R>(
        &self,
        account: AccountId,
        choose: impl FnOnce(&Options) -> R,
    ) -> R {
        let dictation = &self.preferences.dictation;
        let offered = self
            .speech_catalog(account)
            .map(|catalog| catalog.bases())
            .unwrap_or_default();
        choose(&Options {
            prefs: &dictation.prefs,
            installed: &installed_bases(dictation.installed()),
            offered: &offered,
            own: &self.own_languages(),
            may_download: self.speech_may_download(account),
        })
    }

    /// The interface language, then the system's.
    fn own_languages(&self) -> Vec<String> {
        let system = quill::emoji::system_locale();
        let mut own = Vec::new();
        for tag in std::iter::once(self.translate_ui_language()).chain(system) {
            let tag = tag.split(['.', '@']).next().unwrap_or_default();
            let base = quill::dictation::language::base_of(tag);
            if !matches!(base.as_str(), "" | "c" | "posix") && !own.contains(&base) {
                own.push(base);
            }
        }
        own
    }

    /// The other person takes no voice messages, but text may be sent and a
    /// model is there: the recording is made for its text (tdesktop
    /// `VoiceRecordError`).
    pub(in crate::ui) fn records_for_text_only(&self) -> bool {
        let Some(rights) = self.open_send_rights() else {
            return false;
        };
        rights.voice_refused_by.is_some()
            && self.send_denial(SendKind::Message).is_none()
            && self.dictation_ready()
    }

    /// A recording started now would turn into text at once.
    fn dictation_ready(&self) -> bool {
        let Some(account) = self.window_session().map(|session| session.id) else {
            return false;
        };
        let installed = installed_bases(self.preferences.dictation.installed());
        match self.dictation_choice(account) {
            Some(Choice::Picked(base) | Choice::Auto { start: base, .. }) => {
                installed.contains(&base)
            }
            None => false,
        }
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
        self.forget_failed_speech_downloads();
        // Before the list came there is nothing to choose from. The audio is
        // kept for the language detection starts with.
        let choice = self.dictation_choice(account).or_else(|| {
            let session = self.account(account)?;
            let waiting =
                session.media.speech.allowed() && session.media.speech.list().is_loading();
            let start = self.own_languages().first()?.clone();
            (waiting && self.speech_may_download(account)).then(|| Choice::Auto {
                candidates: vec![start.clone()],
                start,
            })
        })?;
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
        self.fetch_live_text_model(cx);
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
        if let Some(base) = told
            && self.preferences.dictation.prefs.last_language != base
        {
            self.change_dictation_prefs(|prefs| prefs.last_language = base, cx);
        }
        self.fetch_live_text_model(cx);
        cx.notify();
    }

    /// The language has no model, or an old one: get it where models
    /// download by themselves.
    fn fetch_live_text_model(&mut self, cx: &mut Context<Self>) {
        let Some((account, base)) = self.recording.live_text().map(|live| {
            let output = &live.output;
            let base = output.missing.as_ref().unwrap_or(&output.language);
            (live.account, base.clone())
        }) else {
            return;
        };
        if !self.speech_may_download(account) {
            return;
        }
        let installed = self.preferences.dictation.installed();
        let wanted = rows(self.speech_catalog(account), installed)
            .into_iter()
            .find(|row| row.base == base && row.state != RowState::Installed)
            .map(|row| row.id);
        let first = self.recording.live_text_mut().zip(wanted);
        if let Some((live, id)) = first.filter(|(live, id)| !live.fetched.contains(id)) {
            live.fetched.push(id.clone());
            self.download_speech_model(account, &id, cx);
        }
    }

    /// The speech is recognized with the models there are now. One that came
    /// for a language that works already waits for the next recording: the
    /// text would be made again under the person's eyes.
    pub(super) fn live_text_library_changed(&mut self) {
        let library = self.preferences.dictation.library();
        if let Some(live) = self.recording.live_text() {
            let output = &live.output;
            let works = output.missing.is_none()
                && matches!(output.stage, Stage::Listening | Stage::Settled);
            if !works {
                live.recognizer.set_library(library);
            }
        }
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
        // The list of models may have come since the recording started.
        self.adopt_language_choice();
        self.fetch_live_text_model(cx);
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

    /// A recording that started before the list of models came has no
    /// choice of languages yet.
    fn adopt_language_choice(&mut self) {
        let Some(live) = self.recording.live_text() else {
            return;
        };
        if live.output.stage != Stage::NoModel || live.output.known == KnownBy::Person {
            return;
        }
        let account = live.account;
        let choice = self.dictation_choice(account);
        if let (Some(choice), Some(live)) = (choice, self.recording.live_text()) {
            live.recognizer.choose(choice);
        }
    }

    /// The language menu: `None` is "Auto-Detect". Remembered for the next
    /// recordings (tdesktop does the same).
    pub(super) fn pick_dictation_language(&mut self, code: Option<String>, cx: &mut Context<Self>) {
        let base = code.as_deref().map(quill::dictation::language::base_of);
        self.change_dictation_prefs(
            |prefs| {
                prefs.languages = base.iter().cloned().collect();
                if let (Some(base), Some(code)) = (&base, code)
                    && code.contains('-')
                {
                    prefs.variants.insert(base.clone(), code);
                }
            },
            cx,
        );
        let Some(account) = self.recording.live_text().map(|live| live.account) else {
            return;
        };
        let library = self.preferences.dictation.library();
        let choice = match &base {
            Some(base) => Some(Choice::Picked(base.clone())),
            None => self.with_language_options(account, detect),
        };
        if let (Some(choice), Some(live)) = (choice, self.recording.live_text()) {
            live.recognizer.set_library(library);
            live.recognizer.choose(choice);
        }
        // Picked by hand, so it is downloaded whatever the automatic rule.
        let missing = base.and_then(|base| {
            let installed = self.preferences.dictation.installed();
            rows(self.speech_catalog(account), installed)
                .into_iter()
                .find(|row| row.base == base && row.state == RowState::NotInstalled)
        });
        if let Some(row) = missing {
            self.download_speech_model(account, &row.id, cx);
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
