//! A Send pressed during a dictation waits for the last words
//! (`Then::Send`). This is for the field that is left, or filled with
//! something else, before they came: what is visible then goes to where it
//! was meant, once. What cannot go stays in that chat's draft, and the person
//! is told.
#![deny(clippy::indexing_slicing)]

use super::words::{Dictation, Ear, Then, WordsShown};
use crate::ui::app::{PaneMode, QuillApp};
use crate::ui::composer_sends::{RewritePolicy, SendOnce};
use crate::ui::send_prep::SendOrigin;
use crate::ui::status_note::StatusNote;
use gpui_kit::*;
use quill::composer::{ComposerScheduling, ComposerSnapshot};
use quill::ids::ChatId;
use quill::lang::{keys, tr_with};
use quill::send_rights::SendKind;

impl Dictation {
    /// The Send that waits for this dictation's last words.
    fn waiting_send(&self) -> Option<SendOnce> {
        match &self.stage {
            Ear::Finishing {
                then: Then::Send(once),
                ..
            } => Some(*once),
            Ear::Finishing { .. } | Ear::Open { .. } | Ear::Closed => None,
        }
    }
}

impl QuillApp {
    /// A Send is waiting for the last words of this field.
    pub(in crate::ui) fn send_is_waiting(&self) -> bool {
        self.words().and_then(Dictation::waiting_send).is_some()
    }

    /// Somebody dictates here, and no Send has ended that.
    pub(in crate::ui) fn is_dictating_on(&self) -> bool {
        self.dictating_here()
            || self.words_shown() == Some(WordsShown::Finishing) && !self.send_is_waiting()
    }

    /// The field is about to hold another text: a dictation into the one
    /// before, the Send that waited for it and AI's rewrite of it end.
    pub(in crate::ui) fn leave_field_pieces(&mut self) {
        self.chat_ui.words = None;
        self.chat_ui.touched = None;
    }

    /// Take the waiting Send; the dictation ends with it. An automatic AI
    /// style would answer into a field that is gone, so the text goes as it
    /// is written.
    fn take_waiting_send(&mut self, cx: &mut Context<Self>) -> Option<SendOnce> {
        let once = self.words().and_then(Dictation::waiting_send)?;
        let words = self.chat_ui.words.take()?;
        self.composer
            .update(cx, |input, cx| input.settle_dictated(cx));
        self.update_speech_models(words.account, cx);
        Some(SendOnce {
            rewrite: RewritePolicy::Bypass,
            ..once
        })
    }

    /// The chat, topic, account or window is being left. `true` when the
    /// field's text went out, so it is no draft any more.
    pub(in crate::ui) fn send_waiting_words(&mut self, cx: &mut Context<Self>) -> bool {
        let current = self.chat_ui_is_current();
        let Some(once) = self.take_waiting_send(cx) else {
            return false;
        };
        if current && self.chat_ui.is_editing() {
            if !self.save_edit_before_leaving(cx) {
                self.tell_words_kept(self.chat_ui.made_for(), cx);
            }
            return false;
        }
        let sent = current && self.send_visible_text(once, cx);
        if !sent {
            self.tell_words_kept(self.chat_ui.made_for(), cx);
        }
        sent
    }

    /// An edit, another reply target or another draft takes the field: the
    /// waiting Send goes first, on its ordinary way, which says itself what
    /// stops it. `false` when one waited and did not go: its text is still in
    /// the field, and what would replace it stays away.
    pub(in crate::ui) fn send_waiting_words_in(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.drop_sent_leftover(window, cx);
        let current = self.chat_ui_is_current();
        let Some(once) = self.take_waiting_send(cx) else {
            return true;
        };
        if !current || self.send_would_ask() {
            self.tell_words_kept(self.chat_ui.made_for(), cx);
            return false;
        }
        let (editing, before) = (self.chat_ui.is_editing(), self.composer_markup(cx));
        // Whoever brings the other text: the Send was pressed in this window.
        let here = self.windows.here();
        self.as_asked_by(here, |this| this.submit_from_send_button(once, window, cx));
        if editing {
            // Saved, or saved as soon as its file is read.
            return !self.chat_ui.is_editing()
                || self.chat_ui.edit_sending().is_some()
                || self.chat_ui.save_waits_for().is_some();
        }
        before.trim().is_empty() || self.composer_markup(cx) != before
    }

    /// The chat changed without a goodbye (its answer arrived, or it is
    /// gone): a Send still waiting in `words` was not made. The words were
    /// saved as that chat's draft as they were written.
    pub(in crate::ui) fn tell_unsent_words(
        &mut self,
        words: Option<&Dictation>,
        chat: Option<ChatId>,
        cx: &mut Context<Self>,
    ) {
        if words.and_then(Dictation::waiting_send).is_some() {
            self.tell_words_kept(chat, cx);
        }
    }

    /// The Send would open a question or wait for an answer, which by then
    /// came to another message.
    fn send_would_ask(&self) -> bool {
        let Some((session, chat)) = self
            .window_session()
            .and_then(|session| Some((session, session.open_chat_id()?)))
        else {
            return true;
        };
        if self.chat_ui.is_editing() {
            return false;
        }
        let reply = self
            .chat_ui
            .reply()
            .filter(|reply| reply.chat_id == chat)
            .map(|reply| reply.message_id);
        let stars = session.send_gate(chat).stars();
        session
            .payments
            .paid_messages
            .needs_confirmation(chat.0, stars)
            || session.send_starts_bot_thread(chat, reply)
            || self.tray_renders_an_edit()
    }

    /// Send the field's text as it stands, without the window.
    fn send_visible_text(&mut self, once: SendOnce, cx: &mut Context<Self>) -> bool {
        // What only the ordinary way can take along: files, a forward, a
        // rich message, another offer for a suggested post.
        let more = !self.pending_attachments().is_empty()
            || self.tray_preparing()
            || self.forward_bar_here()
            || self.chat_ui.rich.editor_open()
            || self.shown_rich_draft().is_some();
        if more
            || self.send_would_ask()
            || !matches!(self.pane_mode(), PaneMode::Ready)
            || quill::agent::ui_driver::guard::injecting()
            || self.send_denial(SendKind::Message).is_some()
        {
            return false;
        }
        let Some((chat, generation)) = self.window_client().and_then(|live| {
            let session = &live.driver.session;
            let chat = session.open_chat_id()?;
            let fits = !session.is_frozen()
                && session
                    .chats
                    .get(&chat.0)
                    .is_some_and(|one| one.supported())
                && session
                    .suggest_bar(chat)
                    .is_none_or(|bar| bar.edit_of().is_none());
            fits.then_some((chat, session.view_generation))
        }) else {
            return false;
        };
        let Some(slot) = self.send_slot() else {
            return false;
        };
        let markup = self.composer_markup(cx);
        let snap = ComposerSnapshot::capture_with_attachment(chat, generation, &markup, None)
            .with_reply(self.reply_for_send(cx))
            .with_send_options(self.composer_post_options(once));
        if snap.is_empty()
            || quill::text_split::units_over_limit(&snap.text, self.text_length_limit()) > 0
            || (snap.send_options.scheduling == ComposerScheduling::None
                && self.slow_mode_blocked(chat, cx))
        {
            return false;
        }
        let snaps = vec![snap];
        let origin = SendOrigin::new(slot, chat, markup.clone(), &snaps);
        if !self.deliver_live_send(origin, snaps, None, cx) {
            return false;
        }
        self.note_message_leaving(&markup);
        self.chat_ui.set_reply(None);
        self.clear_suggest_bar_after_send(chat);
        self.forget_local_draft(chat);
        // A field that stays where it is (only a story was left, or the
        // disk was full) is emptied with the next frame.
        let slot = Some((chat, self.open_draft_topic(chat)));
        self.composer_ui.draft_load.request_restore_after_send(slot);
        true
    }

    /// Say that the text was not sent and where it is, once the move is over:
    /// in the window it was typed in, or in the main one when that closed.
    fn tell_words_kept(&mut self, chat: Option<ChatId>, cx: &mut Context<Self>) {
        let name = chat
            .and_then(|chat| self.window_session()?.chats.get(&chat.0))
            .map(|chat| chat.title.clone())
            .unwrap_or_default();
        let note = StatusNote::error(tr_with(keys::Q_DICTATION_NOT_SENT, &[("chat", &name)]));
        let (here, app) = (self.windows.here(), cx.weak_entity());
        // window-scope: the note names its own window, which may be gone.
        // screen-scope: after an account switch the person reads it on the
        // screen that took over.
        cx.defer(move |cx| {
            let _ = app.update(cx, |app, cx| {
                let host = if app.windows.has(here) {
                    here
                } else {
                    app.windows.main()
                };
                app.as_asked_by(host, |app| app.set_note(note));
                cx.notify();
            });
        });
    }
}
