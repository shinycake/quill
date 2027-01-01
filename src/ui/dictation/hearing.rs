//! Received voice messages turned into text on this device (tdesktop
//! `Api::Transcribes`, `Speech::Transcriber`).
//!
//! Pressing Transcribe puts an [`Ask`] in line. One message is heard at a
//! time, in the order of the presses, and speech that is being dictated goes
//! first: meanwhile none begins and the one begun rests. What comes of it is
//! one value per message in its account's session
//! (`quill::dictation::transcript`), which every window reads; an answer is
//! taken only while that value still waits for this very press. A message
//! that was deleted, got another file, whose chat no window shows or whose
//! account left is not heard any further.
#![deny(clippy::indexing_slicing)]

use super::Shelf;
use super::languages::LanguageOf;
use super::models::RowProgress;
use crate::ui::app::QuillApp;
use crate::ui::message_media::bubble_accent;
use gpui_kit::*;
use quill::dictation::catalog::{RowState, installed_bases, rows};
use quill::dictation::prefs::starting_choice;
use quill::dictation::transcript::{AskId, NoText, Transcript};
use quill::dictation::worker::{Choice, Fault, Output, Recognizer, Stage};
use quill::ids::{AccountId, ChatId, ChatMessage, FileId, MessageId};
use quill::state::{DownloadStatusView, HistoryMessage, Session};
use quill::telegram::envelope::{MessageContent, SpeechRecognition};
use quill::thread_guard::run_guarded;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Reads a sound file as 16 kHz mono; gives up once the flag is set.
pub(super) type Decode = dyn Fn(&Path, &AtomicBool) -> Result<Vec<i16>, NoText> + Send + Sync;

/// Silence before speech that starts with the file: the models miss a word
/// that begins with the first sample (tdesktop `kLeadSamples`).
const LEAD: usize = 2_560;
/// Speech this loud in the first 20 ms needs it (`kOnsetSamples`,
/// `kOnsetLevel`).
const ONSET: usize = 320;
const ONSET_LEVEL: u16 = 400;

/// One press of Transcribe.
#[derive(Clone)]
struct Ask {
    id: AskId,
    account: AccountId,
    message: ChatMessage,
    file: FileId,
    /// The language the person says it is in.
    picked: Option<String>,
}

/// The message that is being heard.
struct Turn {
    ask: Ask,
    work: Work,
}

enum Work {
    /// TDLib is getting its file; the file's own state says how far.
    File,
    /// The file is being read.
    Sound {
        _task: Task<()>,
        _stop: Stop,
    },
    Speech(Recognizer),
}

/// Ends the reading of a file nobody waits for any more.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(super) struct Hearing {
    line: VecDeque<Ask>,
    turn: Option<Turn>,
    asked: u64,
    pub(super) decode: Arc<Decode>,
    /// Looks again whenever some recognizer got further, while there is
    /// anything to hear.
    watch: Option<Task<()>>,
}

impl Default for Hearing {
    fn default() -> Self {
        Self {
            line: VecDeque::new(),
            turn: None,
            asked: 0,
            decode: Arc::new(crate::ui::audio::speech_samples),
            watch: None,
        }
    }
}

impl Hearing {
    fn is_idle(&self) -> bool {
        self.line.is_empty() && self.turn.is_none()
    }

    #[cfg(test)]
    #[cfg(feature = "demo-capture")]
    pub(super) fn recognizer(&self) -> Option<&Recognizer> {
        match &self.turn.as_ref()?.work {
            Work::Speech(recognizer) => Some(recognizer),
            Work::File | Work::Sound { .. } => None,
        }
    }

    #[cfg(test)]
    #[cfg(feature = "demo-capture")]
    pub(super) fn in_line(&self) -> usize {
        self.line.len() + usize::from(self.turn.is_some())
    }
}

/// How far the text of a message is, for its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum TranscriptView {
    /// Nothing was asked for, or the text is there.
    Still,
    /// In line or being heard: the button stops it.
    Working,
    Failed(NoText),
}

/// What the row of a voice message shows of a recognition on this device.
pub(in crate::ui) struct DeviceRow {
    pub(in crate::ui) so_far: TranscriptView,
    /// The language it was heard in, to change with one click.
    pub(in crate::ui) language: Option<AnyElement>,
}

/// `samples` with silence before them where speech starts at once.
fn with_lead(samples: Vec<i16>) -> Vec<i16> {
    let at_once = samples
        .iter()
        .take(ONSET)
        .any(|sample| sample.unsigned_abs() >= ONSET_LEVEL);
    if !at_once {
        return samples;
    }
    let mut out = vec![0; LEAD];
    out.extend(samples);
    out
}

/// What `output` means for the press `ask`; the damaged file, if one was.
fn heard(ask: AskId, output: Output) -> Transcript {
    let text = output.words.text();
    let language = output.language;
    match output.stage {
        Stage::Listening | Stage::CatchingUp => Transcript::Hearing {
            ask,
            text,
            language,
        },
        Stage::Settled if text.trim().is_empty() => Transcript::Failed {
            why: NoText::NoWords,
            language: Some(language),
        },
        Stage::Settled => Transcript::Heard {
            text,
            language,
            missing: output.missing,
        },
        // Its model was deleted meanwhile, or is not usable.
        Stage::NoModel | Stage::Failed(_) => Transcript::Failed {
            why: NoText::Broken,
            language: Some(language),
        },
    }
}

/// The voice note of `message` that can be heard: one that was sent.
/// Telegram Desktop has no transcription where a message destroys itself.
fn voice_of(message: &HistoryMessage) -> Option<(FileId, Option<&SpeechRecognition>, i32)> {
    let MessageContent::VoiceNote(note) = &message.content else {
        return None;
    };
    (!message.pending() && message.self_destruct.is_none()).then_some((
        note.file_id,
        note.transcription.as_ref(),
        note.duration,
    ))
}

impl QuillApp {
    /// Whether this account's voice messages are heard on this device: it is
    /// offered the models, and has no Premium or chose so (tdesktop
    /// `Speech::VoiceOnDevice`).
    pub(in crate::ui) fn hears_on_device(&self, session: &Session) -> bool {
        session.media.speech.allowed() && !self.voice_cloud_in_effect(session)
    }

    /// Telegram Desktop's `VoiceCloudInEffect`.
    pub(super) fn voice_cloud_in_effect(&self, session: &Session) -> bool {
        session.my_is_premium() && self.preferences.dictation.prefs.voice_cloud
    }

    /// Transcribe was pressed. `false` leaves it to the server.
    pub(in crate::ui) fn press_device_transcript(
        &mut self,
        chat: ChatId,
        message: MessageId,
        cx: &mut Context<Self>,
    ) -> bool {
        let at = ChatMessage::new(chat, message);
        let Some(session) = self
            .window_session()
            .filter(|session| self.hears_on_device(session))
        else {
            return false;
        };
        let Some(loaded) = session.loaded_message(chat, message) else {
            return false;
        };
        if !matches!(loaded.content, MessageContent::VoiceNote(_)) {
            return false;
        }
        let Some((file, server, _)) = voice_of(loaded) else {
            return true;
        };
        match server {
            Some(SpeechRecognition::Text { .. }) => return false,
            // The server works on it already.
            Some(SpeechRecognition::Pending { .. }) => return true,
            Some(SpeechRecognition::Error { .. }) | None => {}
        }
        // The server never gets a secret chat's sound, and Telegram Desktop
        // has no button there.
        if self.chat_is_secret(chat.0) {
            return true;
        }
        let account = session.id;
        match session.media.transcripts.get(at, file) {
            Some(Transcript::InLine { .. } | Transcript::Hearing { .. }) => {
                if let Some(session) = self.account_session_mut(account) {
                    session.media.transcripts.forget(at);
                }
                self.pump_transcripts(cx);
                cx.notify();
            }
            Some(Transcript::Heard { .. }) => {
                if let Some(session) = self.account_session_mut(account) {
                    session.messages.ai_compose.toggle_transcript(chat, message);
                }
                cx.notify();
            }
            Some(Transcript::Failed { .. }) | None => self.ask_transcript(at, None, cx),
        }
        true
    }

    /// Put `message` in line, to be heard in `picked` if the person says so.
    fn ask_transcript(
        &mut self,
        message: ChatMessage,
        picked: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.read_speech_shelf(cx);
        let Some(session) = self.window_session() else {
            return;
        };
        let account = session.id;
        let loaded = session.loaded_message(message.chat, message.message);
        let Some((file, _, duration)) = loaded.and_then(voice_of) else {
            return;
        };
        self.refresh_speech_catalog(account);
        // Which languages were dictated in this chat.
        self.spoken_by(account);
        if self.no_speech_model() && picked.is_none() {
            // As Telegram Desktop: where the languages are downloaded.
            self.open_settings(Some(quill::settings_catalog::Page::Dictation), cx);
            return;
        }
        let hearing = &mut self.preferences.dictation.hearing;
        hearing.asked = hearing.asked.wrapping_add(1);
        let id = AskId(hearing.asked);
        let too_long = usize::try_from(duration)
            .is_ok_and(|seconds| seconds >= crate::ui::audio::MAX_SPEECH_SECONDS);
        let Some(session) = self.account_session_mut(account) else {
            return;
        };
        session.begin_transcript(message, file, id);
        if too_long {
            let failed = Transcript::Failed {
                why: NoText::TooLong,
                language: None,
            };
            session.media.transcripts.set(message, file, failed);
        } else {
            self.preferences.dictation.hearing.line.push_back(Ask {
                id,
                account,
                message,
                file,
                picked,
            });
        }
        self.pump_transcripts(cx);
        cx.notify();
    }

    /// The folder was read and holds no model of any language.
    fn no_speech_model(&self) -> bool {
        let dictation = &self.preferences.dictation;
        matches!(dictation.shelf, Shelf::Read(_))
            && installed_bases(dictation.installed()).is_empty()
    }

    /// The person says `message` is in `base`: it is heard once more, and
    /// the language is fetched if it is not there.
    pub(super) fn pick_transcript_language(
        &mut self,
        message: ChatMessage,
        base: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = self.window_session().map(|session| session.id) else {
            return;
        };
        self.get_dictation_language(account, base, cx);
        self.ask_transcript(message, Some(base.to_owned()), cx);
    }

    /// The languages a message of `chat` may be in, the likeliest first: the
    /// one dictated there, and those that were downloaded.
    pub(super) fn heard_languages(&self, account: AccountId, chat: ChatId) -> Vec<String> {
        let installed = installed_bases(self.preferences.dictation.installed());
        let mine = self.dictation_languages(account).into_iter();
        let mine = mine
            .map(|one| one.base)
            .filter(|one| installed.contains(one));
        let mut out: Vec<String> = Vec::new();
        let here = self.spoken_in(account, chat);
        for base in here.into_iter().chain(mine).chain(installed.clone()) {
            if !out.contains(&base) {
                out.push(base);
            }
        }
        out
    }

    /// The account's messages are not heard here any more, or again: what
    /// was heard the other way goes (tdesktop `Transcribes::setOnDevice`).
    fn drop_other_way(&mut self) {
        let left: Vec<AccountId> = self
            .every_account()
            .filter(|session| !session.media.transcripts.is_empty())
            .filter(|session| !self.hears_on_device(session))
            .map(|session| session.id)
            .collect();
        for account in left {
            if let Some(session) = self.account_session_mut(account) {
                session.media.transcripts.clear();
            }
        }
    }

    /// Whether someone is speaking to Quill and waits for the words.
    fn hears_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        let live = |output: &Output| matches!(output.stage, Stage::Listening | Stage::CatchingUp);
        let mut hears = self
            .recording
            .live_text()
            .is_some_and(|text| live(&text.recognizer().output()));
        self.in_every_window(cx, |app, _| {
            hears |= app
                .words()
                .is_some_and(|words| live(&words.recognizer.output()));
        });
        hears
    }

    /// Drop what nobody waits for any more.
    fn drop_stale_asks(&mut self, cx: &mut Context<Self>) {
        let mut shown: Vec<(AccountId, ChatId)> = Vec::new();
        self.in_every_window(cx, |app, _| {
            let here = app
                .window_session()
                .and_then(|session| Some((session.id, session.open_chat_id()?)));
            shown.extend(here);
        });
        let waits = |app: &Self, ask: &Ask| {
            app.account(ask.account).is_some_and(|session| {
                let at = ask.message;
                let held = session.media.transcripts.get(at, ask.file);
                // One that is only not loaded any more is still there.
                let same = session
                    .loaded_message(at.chat, at.message)
                    .is_none_or(|message| {
                        voice_of(message).is_some_and(|(file, server, _)| {
                            file == ask.file
                                && matches!(server, None | Some(SpeechRecognition::Error { .. }))
                        })
                    });
                held.and_then(Transcript::ask) == Some(ask.id)
                    && same
                    && shown.contains(&(ask.account, at.chat))
            })
        };
        let hearing = &mut self.preferences.dictation.hearing;
        let (line, turn) = (std::mem::take(&mut hearing.line), hearing.turn.take());
        let (line, mut gone): (Vec<Ask>, Vec<Ask>) =
            line.into_iter().partition(|ask| waits(self, ask));
        let turn = match turn {
            Some(turn) if !waits(self, &turn.ask) => {
                gone.push(turn.ask);
                None
            }
            turn => turn,
        };
        let hearing = &mut self.preferences.dictation.hearing;
        hearing.line = line.into();
        hearing.turn = turn;
        for ask in gone {
            let Some(session) = self.account_session_mut(ask.account) else {
                continue;
            };
            let all = &mut session.media.transcripts;
            if all.get(ask.message, ask.file).and_then(Transcript::ask) == Some(ask.id) {
                all.forget(ask.message);
            }
        }
    }

    /// Go on with the messages in line. Called after TDLib's updates were
    /// applied, when a recognizer got further and after every press. True
    /// when a row may show something new.
    pub(in crate::ui) fn pump_transcripts(&mut self, cx: &mut Context<Self>) -> bool {
        self.drop_other_way();
        if self.preferences.dictation.hearing.is_idle() {
            return false;
        }
        self.drop_stale_asks(cx);
        let dictating = self.hears_dictation(cx);
        loop {
            let hearing = &mut self.preferences.dictation.hearing;
            let Some(turn) = hearing.turn.take() else {
                if dictating || !self.begin_next_turn(cx) {
                    break;
                }
                continue;
            };
            let ask = turn.ask.clone();
            match self.go_on(turn, dictating, cx) {
                Ok(turn) => {
                    self.preferences.dictation.hearing.turn = Some(turn);
                    break;
                }
                Err(last) => self.tell_transcript(&ask, last),
            }
        }
        self.keep_transcript_watch(cx);
        cx.notify();
        true
    }

    fn tell_transcript(&mut self, ask: &Ask, transcript: Transcript) {
        if let Some(session) = self.account_session_mut(ask.account) {
            session
                .media
                .transcripts
                .answer(ask.message, ask.file, ask.id, transcript);
        }
    }

    fn keep_transcript_watch(&mut self, cx: &mut Context<Self>) {
        let hearing = &mut self.preferences.dictation.hearing;
        if hearing.is_idle() || hearing.watch.is_some() {
            return;
        }
        // screen-scope: the messages in line name their accounts.
        hearing.watch = Some(Self::spawn_app(cx, async move |this, cx| {
            loop {
                let seen = quill::wake::DICTATION.epoch();
                let goes_on = this.update(cx, |this, cx| {
                    this.pump_transcripts(cx);
                    let hearing = &mut this.preferences.dictation.hearing;
                    let idle = hearing.is_idle();
                    // It is the one running this: let it end by itself.
                    if let Some(watch) = hearing.watch.take_if(|_| idle) {
                        watch.detach();
                    }
                    !idle
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
                quill::wake::DICTATION.wait_since(seen).await;
            }
        }));
    }

    /// Take the first message in line that can be heard now.
    fn begin_next_turn(&mut self, cx: &mut Context<Self>) -> bool {
        if !matches!(self.preferences.dictation.shelf, Shelf::Read(_)) {
            // Which languages there are is known once the folder was read.
            self.read_speech_shelf(cx);
            return false;
        }
        let mut at = 0;
        while let Some(ask) = self.preferences.dictation.hearing.line.get(at).cloned() {
            match self.language_ready(&ask) {
                LanguageReady::Yes => {
                    let hearing = &mut self.preferences.dictation.hearing;
                    hearing.line.remove(at);
                    self.fetch_voice_file(&ask);
                    self.preferences.dictation.hearing.turn = Some(Turn {
                        ask,
                        work: Work::File,
                    });
                    return true;
                }
                // The others need not wait for its download.
                LanguageReady::Coming => at += 1,
                LanguageReady::No => {
                    self.preferences.dictation.hearing.line.remove(at);
                    let failed = Transcript::Failed {
                        why: NoText::Broken,
                        language: ask.picked.clone(),
                    };
                    self.tell_transcript(&ask, failed);
                }
            }
        }
        false
    }

    /// Whether the language picked for `ask` has its model.
    fn language_ready(&self, ask: &Ask) -> LanguageReady {
        let installed = self.preferences.dictation.installed();
        let Some(base) = &ask.picked else {
            return if installed_bases(installed).is_empty() {
                LanguageReady::No
            } else {
                LanguageReady::Yes
            };
        };
        if installed_bases(installed).contains(base) {
            return LanguageReady::Yes;
        }
        let row = rows(self.speech_catalog(ask.account), installed)
            .into_iter()
            .find(|row| row.base == *base && row.state == RowState::NotInstalled);
        match row.map(|row| self.speech_fetching(&row.id)) {
            Some(RowProgress::Downloaded(_)) => LanguageReady::Coming,
            Some(RowProgress::Still | RowProgress::Broken(_)) | None => LanguageReady::No,
        }
    }

    /// Ask TDLib for the sound, as a press on Play does.
    fn fetch_voice_file(&mut self, ask: &Ask) {
        let here = self.voice_file(ask).is_some();
        if here {
            return;
        }
        if let Some(live) = self.account_client_mut(ask.account) {
            let _ = live.driver.download_file_to_play(ask.file);
        }
    }

    fn voice_file(&self, ask: &Ask) -> Option<PathBuf> {
        let files = &self.account(ask.account)?.media.files;
        let path = files.get(&ask.file.0)?.usable_path()?;
        Some(PathBuf::from(path))
    }

    /// One step of the message being heard; its last word when it is over.
    fn go_on(
        &mut self,
        turn: Turn,
        dictating: bool,
        cx: &mut Context<Self>,
    ) -> Result<Turn, Transcript> {
        let Turn { ask, work } = turn;
        let no_file = Transcript::Failed {
            why: NoText::NoFile,
            language: None,
        };
        match work {
            Work::File => {
                if let Some(path) = self.voice_file(&ask) {
                    let work = self.read_voice_file(ask.id, path, cx);
                    return Ok(Turn { ask, work });
                }
                let coming = self.account(ask.account).is_some_and(|session| {
                    let media = &session.media;
                    media.downloads.status(ask.file.0, &media.files)
                        == DownloadStatusView::Downloading
                });
                if coming {
                    Ok(Turn {
                        ask,
                        work: Work::File,
                    })
                } else {
                    Err(no_file)
                }
            }
            work @ Work::Sound { .. } => Ok(Turn { ask, work }),
            Work::Speech(recognizer) => {
                recognizer.hold(dictating);
                let output = recognizer.output();
                if let Stage::Failed(Fault::Damaged(path)) = &output.stage {
                    self.drop_damaged_model(path, ask.account, cx);
                }
                match heard(ask.id, output) {
                    last @ (Transcript::Heard { .. } | Transcript::Failed { .. }) => Err(last),
                    so_far @ (Transcript::InLine { .. } | Transcript::Hearing { .. }) => {
                        self.tell_transcript(&ask, so_far);
                        Ok(Turn {
                            ask,
                            work: Work::Speech(recognizer),
                        })
                    }
                }
            }
        }
    }

    fn read_voice_file(&mut self, ask: AskId, path: PathBuf, cx: &mut Context<Self>) -> Work {
        let stop = Arc::new(AtomicBool::new(false));
        let (decode, stopped) = (
            self.preferences.dictation.hearing.decode.clone(),
            stop.clone(),
        );
        let read = cx.background_spawn(async move {
            run_guarded(|| decode(&path, &stopped)).unwrap_or(Err(NoText::Broken))
        });
        // screen-scope: the messages in line name their accounts.
        let task = Self::spawn_app(cx, async move |this, cx| {
            let samples = read.await;
            let _ = this.update(cx, |this, cx| {
                this.voice_file_read(ask, samples, cx);
            });
        });
        Work::Sound {
            _task: task,
            _stop: Stop(stop),
        }
    }

    fn voice_file_read(
        &mut self,
        id: AskId,
        samples: Result<Vec<i16>, NoText>,
        cx: &mut Context<Self>,
    ) {
        let hearing = &mut self.preferences.dictation.hearing;
        let Some(turn) = hearing.turn.take_if(|turn| turn.ask.id == id) else {
            return;
        };
        // The task is the one running this: let it end by itself.
        if let Work::Sound { _task: task, .. } = turn.work {
            task.detach();
        }
        let ask = turn.ask;
        match samples.and_then(|samples| self.hear(&ask, samples, cx)) {
            Ok(recognizer) => {
                self.preferences.dictation.hearing.turn = Some(Turn {
                    ask,
                    work: Work::Speech(recognizer),
                });
            }
            Err(why) => {
                let failed = Transcript::Failed {
                    why,
                    language: None,
                };
                self.tell_transcript(&ask, failed);
            }
        }
        self.pump_transcripts(cx);
        cx.notify();
    }

    fn hear(
        &mut self,
        ask: &Ask,
        samples: Vec<i16>,
        cx: &mut Context<Self>,
    ) -> Result<Recognizer, NoText> {
        let choice = match &ask.picked {
            Some(base) => Choice::Picked(base.clone()),
            None => {
                let candidates = self.heard_languages(ask.account, ask.message.chat);
                let installed = installed_bases(self.preferences.dictation.installed());
                starting_choice(&candidates, &installed, &candidates).ok_or(NoText::Broken)?
            }
        };
        let held = self.hears_dictation(cx);
        let dictation = &self.preferences.dictation;
        let recognizer = (dictation.start)(choice, dictation.library()).map_err(|error| {
            log::warn!("dictation: no thread to transcribe on: {error}");
            NoText::Broken
        })?;
        recognizer.hear_all(with_lead(samples), held);
        Ok(recognizer)
    }

    /// Show what this device heard in place of no answer of the server's.
    pub(in crate::ui) fn apply_device_transcripts(&self, messages: &mut [HistoryMessage]) {
        let Some(session) = self.window_session() else {
            return;
        };
        let transcripts = &session.media.transcripts;
        if transcripts.is_empty() {
            return;
        }
        for message in messages {
            let at = ChatMessage::new(message.chat_id, message.id);
            if let MessageContent::VoiceNote(note) = &mut message.content
                && let Some(shown) =
                    transcripts.shown(at, note.file_id, note.transcription.as_ref())
            {
                note.transcription = Some(shown);
            }
        }
    }

    /// The row of a voice message heard on this device; `None` where the
    /// server does it.
    pub(in crate::ui) fn device_transcript_row(
        &self,
        message: &HistoryMessage,
        cx: &mut Context<Self>,
    ) -> Option<DeviceRow> {
        let MessageContent::VoiceNote(note) = &message.content else {
            return None;
        };
        let session = self
            .window_session()
            .filter(|session| self.hears_on_device(session))?;
        let at = ChatMessage::new(message.chat_id, message.id);
        let held = session.media.transcripts.get(at, note.file_id);
        let account = session.id;
        let closed = session
            .messages
            .ai_compose
            .transcript_closed(message.chat_id, message.id);
        let (language, missing) = match held {
            Some(Transcript::Heard {
                language, missing, ..
            }) if !closed => (Some(language), missing.as_ref()),
            Some(Transcript::Failed {
                language,
                why: NoText::NoWords,
            }) => (language.as_ref(), None),
            _ => (None, None),
        };
        let of = LanguageOf::Message(at);
        let language = language.map(|base| {
            let ink = Some(bubble_accent(message.is_outgoing, cx));
            let button = self.language_button(of, account, base, ink, cx);
            let offer =
                missing.and_then(|base| self.missing_language_offer(of, account, base, ink, cx));
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                // In line with the text, past the button's own padding.
                .ml(px(-4.))
                .children(offer)
                .child(button)
                .into_any_element()
        });
        Some(DeviceRow {
            so_far: match held {
                Some(Transcript::InLine { .. } | Transcript::Hearing { .. }) => {
                    TranscriptView::Working
                }
                Some(Transcript::Failed { why, .. }) => TranscriptView::Failed(*why),
                Some(Transcript::Heard { .. }) | None => TranscriptView::Still,
            },
            language,
        })
    }
}

/// Whether a message's language can be recognized.
enum LanguageReady {
    Yes,
    /// Its model is on its way.
    Coming,
    No,
}
