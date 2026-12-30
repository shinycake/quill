#![deny(clippy::indexing_slicing)]

use super::*;
use quill::style::{OwnPost, PostLook, Shown};

pub(in crate::ui) struct ChromeInputs<'a> {
    pub(in crate::ui) session: Option<&'a Session>,
    pub(in crate::ui) chat: Option<&'a ChatSummary>,
    pub(in crate::ui) sender_name: &'a str,
    pub(in crate::ui) media_roots: &'a [PathBuf],
    pub(in crate::ui) wide: bool,
    /// What the style says about a channel's posts.
    pub(in crate::ui) posts: PostLook,
    /// The comment / reply thread the rows belong to: its replies to the
    /// root draw no reply strip.
    pub(in crate::ui) thread: Option<&'a quill::state::ThreadView>,
}

#[cfg(test)]
thread_local! {
    static CHROME_BUILT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Row chromes derived so far on this thread (a work counter for tests).
#[cfg(test)]
#[cfg(feature = "demo-capture")]
pub(in crate::ui) fn chrome_built() -> u64 {
    CHROME_BUILT.with(std::cell::Cell::get)
}

impl ChromeInputs<'_> {
    fn is_group(&self) -> bool {
        matches!(
            self.chat.map(|summary| &summary.kind),
            Some(
                ChatKind::BasicGroup { .. }
                    | ChatKind::Supergroup {
                        is_channel: false,
                        ..
                    }
            )
        )
    }

    /// Whether `message` is drawn as one of yours.
    pub(super) fn outgoing(&self, message: &HistoryMessage) -> bool {
        message.is_outgoing && !(self.posts.own == OwnPost::Incoming && self.is_channel())
    }

    fn is_channel(&self) -> bool {
        self.chat.is_some_and(ChatSummary::is_channel)
    }

    pub(super) fn chrome(&self, message: &HistoryMessage, spot: ChromeSpot) -> RowChrome {
        #[cfg(test)]
        CHROME_BUILT.with(|built| built.set(built.get().wrapping_add(1)));
        let session = self.session;
        let is_group = self.is_group();
        let outgoing = self.outgoing(message);
        let named_post = self.posts.name == Shown::Shown && self.is_channel();
        let named = is_group || named_post;
        let service = matches!(
            message.content,
            MessageContent::ScreenshotTaken | MessageContent::ChatJoinFromCommunity { .. }
        );
        let accent = match message.sender {
            Some(MessageSender::User { user_id }) => session
                .and_then(|s| s.user(user_id))
                .map(|u| u.accent_color_id),
            // Chats carry no parsed name color: derive one from the id the
            // way Telegram assigns defaults.
            Some(MessageSender::Chat { chat_id }) => Some(chat_id.rem_euclid(7) as i32),
            None => None,
        };
        let name = match message.sender {
            Some(MessageSender::User { user_id }) => session
                .and_then(|s| s.user(user_id))
                .map(|u| u.display_name()),
            Some(MessageSender::Chat { chat_id }) => session
                .and_then(|s| s.chats.get(&chat_id))
                .map(|c| c.title.clone()),
            None => None,
        }
        .unwrap_or_else(|| {
            if message.is_outgoing {
                session
                    .and_then(|s| s.my_user_id.and_then(|id| s.user(id)))
                    .map_or_else(|| tr(keys::FROM_YOU).into(), |u| u.display_name())
            } else if is_group {
                tr(keys::Q_CHAT_MEMBER).into()
            } else {
                self.sender_name.to_string()
            }
        });
        let sender =
            (!outgoing && (service || (named && spot.sender_changed))).then(|| SenderLabel {
                name: name.clone(),
                accent: accent.filter(|_| named),
                status: session.and_then(|s| s.sender_status(message)),
            });
        let receipt = if outgoing {
            self.chat
                .map(|summary| summary.outbox_receipt(message))
                .unwrap_or(OutboxReceiptView::Sent)
        } else {
            OutboxReceiptView::None
        };
        let photo = match message.sender {
            Some(MessageSender::User { user_id }) => {
                session.and_then(|s| s.user_photo_path(user_id))
            }
            Some(MessageSender::Chat { chat_id }) => {
                session.and_then(|s| s.chat_photo_path(ChatId(chat_id)))
            }
            None => None,
        }
        .and_then(|path| sandboxed_display_path(path, self.media_roots));
        let sender_avatar = self
            .chat
            .is_some_and(|chat| {
                quill::chat_wide::shows_sender_photo(&chat.kind, outgoing, self.wide)
            })
            .then(|| {
                if spot.next_same_sender {
                    (String::new(), None)
                } else {
                    (name, photo)
                }
            });
        let headers = spot.with_headers.then_some(session).flatten();
        RowChrome {
            sender,
            outgoing,
            receipt,
            sender_avatar,
            reply_header: headers
                .filter(|_| {
                    !self
                        .thread
                        .is_some_and(|thread| thread.hides_reply(message))
                })
                .and_then(|s| s.reply_header(message))
                .filter(|_| message.extras.suggested_post.is_none()),
            forward_header: headers.and_then(|s| s.forward_header(message)),
            via_bot: headers.and_then(|s| s.via_bot_label(message)),
        }
    }

    /// Each patched row's new messages and its chrome derived again
    /// (`patch` sorted by row: an album's items share one).
    pub(super) fn row_patches(
        &self,
        rows: &[HistoryRow],
        mut patch: Vec<(usize, HistoryMessage)>,
    ) -> Vec<RowPatch> {
        patch.sort_by_key(|(ix, _)| *ix);
        let mut patches: Vec<RowPatch> = Vec::new();
        for (ix, message) in patch {
            match patches.last_mut() {
                Some(last) if last.ix == ix => last.messages.push(message),
                _ => patches.push(RowPatch {
                    ix,
                    messages: vec![message],
                    chrome: None,
                }),
            }
        }
        for patch in &mut patches {
            let Some(row) = rows.get(patch.ix) else {
                continue;
            };
            let first = row
                .first_id()
                .and_then(|id| patch.messages.iter().find(|message| message.id == id))
                .or_else(|| row.first_message());
            patch.chrome = first.map(|first| self.chrome(first, row.spot()));
        }
        patches
    }

    /// The rows at `due` whose chrome predates `epoch`, with the chrome
    /// derived again (`None` when it came out the same). Patched rows are
    /// skipped: their chrome is new already.
    pub(super) fn stale_rows(
        &self,
        rows: &[HistoryRow],
        due: &[usize],
        patches: &[RowPatch],
        epoch: u64,
    ) -> Vec<(usize, Option<RowChrome>)> {
        due.iter()
            .filter(|ix| !patches.iter().any(|patch| patch.ix == **ix))
            .filter_map(|&ix| {
                let row = rows.get(ix).filter(|row| row.chrome_stamp() != epoch)?;
                let fresh = self.chrome(row.first_message()?, row.spot());
                Some((ix, (fresh != *row.chrome()).then_some(fresh)))
            })
            .collect()
    }
}

/// Rows on screen at the last paint and this many on each side get their
/// chrome derived again after a session change; the others when they are
/// drawn (`render_history_row` marks them due).
const CHROME_WINDOW_MARGIN: usize = 16;

/// New messages for one row (`RowsInput::Patch`), and its chrome.
pub(super) struct RowPatch {
    ix: usize,
    messages: Vec<HistoryMessage>,
    chrome: Option<RowChrome>,
}

/// The chrome generation the rows are brought to this render.
#[derive(Clone, Copy)]
pub(in crate::ui) struct ChromeMark {
    pub(in crate::ui) epoch: u64,
    /// `Session::revision_without_file_progress` it stands for.
    pub(super) revision: Option<u64>,
}

/// Which rows need remeasuring after `FileMap::paths_revision` or
/// `DownloadIntents::revision` moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MediaRemeasure {
    /// No row in this chat references the changed files.
    None,
    /// Only these row indices reference a changed file.
    Rows(Vec<usize>),
    /// Bounded change log overflowed (or session was unavailable): remeasure
    /// every row in the list.
    All,
}

pub(super) fn plan_media_remeasure_for(
    rows: &[HistoryRow],
    session: Option<&Session>,
    prev: (u64, u64),
    cur: (u64, u64),
) -> MediaRemeasure {
    if prev == cur {
        return MediaRemeasure::None;
    }
    let Some(session) = session else {
        return MediaRemeasure::All;
    };
    let mut changed_ids = Vec::new();
    if prev.0 != cur.0 {
        match session.media.files.changed_since(prev.0) {
            quill::state::ChangedFiles::None => {}
            quill::state::ChangedFiles::Ids(ids) => changed_ids.extend(ids),
            quill::state::ChangedFiles::Overflow => return MediaRemeasure::All,
        }
    }
    if prev.1 != cur.1 {
        match session.media.downloads.changed_since(prev.1) {
            quill::state::ChangedFiles::None => {}
            quill::state::ChangedFiles::Ids(ids) => changed_ids.extend(ids),
            quill::state::ChangedFiles::Overflow => return MediaRemeasure::All,
        }
    }
    if changed_ids.is_empty() {
        return MediaRemeasure::None;
    }
    changed_ids.sort_unstable();
    changed_ids.dedup();
    let affected: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            row.references_file(Some(session), &|fid| {
                changed_ids.binary_search(&fid).is_ok()
            })
        })
        .map(|(ix, _)| ix)
        .collect();
    if affected.is_empty() {
        MediaRemeasure::None
    } else {
        MediaRemeasure::Rows(affected)
    }
}

impl QuillApp {
    /// `(file_paths_revision, download_intents_revision)`: a change remeasures
    /// rows whose files changed (media grew or download state changed in place).
    pub(in crate::ui) fn history_media_signature(&self) -> (u64, u64) {
        self.session()
            .map(|s| (s.media.files.paths_revision(), s.media.downloads.revision()))
            .unwrap_or_default()
    }

    /// This render's chrome generation: a new one when the session changed
    /// in a way the chrome may show, or every render when the session's
    /// revision does not cover every change (screenshot demos).
    pub(in crate::ui) fn chrome_mark(&self) -> ChromeMark {
        let revision = self.session().map(Session::revision_without_file_progress);
        let epoch = if self.chrome_follows_revision() && self.history.chrome_seen == revision {
            self.history.chrome_epoch
        } else {
            self.history.chrome_epoch.wrapping_add(1)
        };
        ChromeMark { epoch, revision }
    }

    /// Rows whose chrome is brought up to date this render: those around
    /// the last painted ones and those drawn while stale, in order.
    pub(super) fn chrome_due_rows(&self) -> Vec<usize> {
        let len = self.history.rows.len();
        let mut due: Vec<usize> = match self.history.scroll_view_probe.get() {
            Some((first, last)) => (first.saturating_sub(CHROME_WINDOW_MARGIN)
                ..last.saturating_add(CHROME_WINDOW_MARGIN + 1).min(len))
                .collect(),
            None => (0..len).collect(),
        };
        if let Ok(mut drawn) = self.history.chrome_due.try_borrow_mut() {
            due.append(&mut drawn.take());
        }
        due.sort_unstable();
        due.dedup();
        due
    }

    /// A row drawn with chrome older than the rows around the viewport:
    /// render once more so `chrome_due_rows` brings it up to date. The
    /// list draws rows while the window draws, when a notify is not heard,
    /// so it is sent after the frame (once for all the rows it drew).
    pub(super) fn note_stale_chrome(&self, ix: usize, row: &HistoryRow, cx: &mut Context<Self>) {
        if row.chrome_stamp() == self.history.chrome_epoch {
            return;
        }
        let Ok(mut due) = self.history.chrome_due.try_borrow_mut() else {
            return;
        };
        // A render that skips the kept-rows branch (the chat is hidden)
        // leaves the rows undrained, and the next row must still get its
        // notify: `note` says when one is due.
        let first = due.note(ix);
        drop(due);
        if first {
            let app = cx.weak_entity();
            // The flag lives in this window's history: reset it in the
            // window that set it, not whichever one is in place later.
            let scope = self.windows.scope;
            let screen = self.screen_epoch();
            cx.defer(move |cx| {
                let _ = app.update(cx, |this, cx| {
                    this.in_screen_scope(screen, cx, |this, cx| {
                        this.finish_chrome_notify(scope, cx)
                    })
                });
            });
        }
    }

    /// Clear `scope`'s pending-notify flag and notify. When the window
    /// cannot be scoped in (it is live but its session view is gone), the
    /// flag is cleared on its slot directly so chrome notifies cannot stop.
    pub(in crate::ui) fn finish_chrome_notify(
        &mut self,
        scope: Option<ChatId>,
        cx: &mut Context<Self>,
    ) {
        let scoped = self.in_window_scope(scope, cx, |this, cx| {
            this.history.chrome_notify_done();
            cx.notify();
        });
        if scoped.is_some() {
            return;
        }
        if let Some(chat_id) = scope {
            self.clear_slot_chrome_notify(chat_id);
        }
    }

    /// Apply targeted or full height remeasurement to the history scroller.
    pub(super) fn remeasure_history_rows(
        &self,
        plan: MediaRemeasure,
        mut changed: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        match plan {
            MediaRemeasure::All => {
                self.history.scroller.update(cx, |state, cx| {
                    let _ = state.remeasure_items(0..state.item_count(), cx);
                });
            }
            MediaRemeasure::Rows(media_rows) => {
                changed.extend(media_rows);
                changed.sort_unstable();
                changed.dedup();
                if !changed.is_empty() {
                    self.history.scroller.update(cx, |state, cx| {
                        for ix in changed {
                            let _ = state.remeasure_items(ix..ix + 1, cx);
                        }
                    });
                }
            }
            MediaRemeasure::None => {
                if !changed.is_empty() {
                    changed.sort_unstable();
                    changed.dedup();
                    self.history.scroller.update(cx, |state, cx| {
                        for ix in changed {
                            let _ = state.remeasure_items(ix..ix + 1, cx);
                        }
                    });
                }
            }
        }
    }

    /// Apply this render's patches and chrome to the kept rows and remeasure
    /// only the rows that changed (or reference a file whose readiness moved).
    pub(super) fn apply_row_patches(
        &mut self,
        patches: Vec<RowPatch>,
        fresh: Vec<(usize, Option<RowChrome>)>,
        mark: ChromeMark,
        started: quill::clock::Instant,
        cx: &mut Context<Self>,
    ) {
        self.history.chrome_epoch = mark.epoch;
        self.history.chrome_seen = mark.revision;
        let prev_media = self.history.media_signature;
        let media_signature = self.history_media_signature();
        self.history.media_signature = media_signature;
        let checked = patches.len() + fresh.len();
        let patched_messages = !patches.is_empty();
        let mut changed = Vec::with_capacity(checked);
        for patch in patches {
            let Some(row) = self.screen.history.rows.get_mut(patch.ix) else {
                continue;
            };
            self.screen.history.row_stats.messages_cloned += patch.messages.len() as u64;
            for message in patch.messages {
                if let Some(slot) = row.message_mut(message.id) {
                    *slot = message;
                }
            }
            if let Some(chrome) = patch.chrome {
                row.set_chrome(chrome);
            }
            row.set_chrome_stamp(mark.epoch);
            changed.push(patch.ix);
        }
        for (ix, chrome) in fresh {
            let Some(row) = self.history.rows.get_mut(ix) else {
                continue;
            };
            row.set_chrome_stamp(mark.epoch);
            if let Some(chrome) = chrome {
                row.set_chrome(chrome);
                changed.push(ix);
            }
        }
        if checked > 0 {
            self.history.row_stats.note_patched(changed.len(), started);
        }
        let media_plan = plan_media_remeasure_for(
            &self.history.rows,
            self.session(),
            prev_media,
            media_signature,
        );
        self.remeasure_history_rows(media_plan, changed, cx);
        if patched_messages {
            self.history_a11y_rows_changed(cx);
        }
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "row_chrome_tests.rs"]
mod tests;

#[cfg(test)]
mod remeasure_tests {
    use super::{MediaRemeasure, plan_media_remeasure_for};
    use crate::ui::history_row::{ChromeSpot, HistoryRow, HistoryRowInputs, RowChrome};
    use quill::diagnostics::MemorySink;
    use quill::ids::{AccountKey, ChatId, FileId, MessageId};
    use quill::state::{
        CHANGED_DOWNLOADS_CAP, CHANGED_FILES_CAP, DownloadOrigin, HistoryMessage,
        OutboxReceiptView, SendState, Session,
    };
    use quill::telegram::envelope::{
        LocalFileState, MessageContent, ParsedFile, PhotoContent, PhotoSizeView,
    };
    use std::sync::Arc;

    fn test_session() -> Session {
        Session::new(AccountKey::primary(), Arc::new(MemorySink::new()))
    }

    fn sig(session: &Session) -> (u64, u64) {
        (
            session.media.files.paths_revision(),
            session.media.downloads.revision(),
        )
    }

    fn test_file(id: i32, path: &str) -> ParsedFile {
        ParsedFile {
            id: FileId(id),
            size: 100,
            expected_size: 100,
            remote_unique_id: String::new(),
            local: LocalFileState::from_parts(path, true, false, !path.is_empty(), 0),
        }
    }

    fn photo_row(msg_id: i64, file_id: i32) -> HistoryRow {
        HistoryRow::Single(Box::new(HistoryRowInputs {
            message: HistoryMessage {
                sender: None,
                id: MessageId(msg_id),
                chat_id: ChatId(1),
                is_outgoing: false,
                date: 1_700_000_000,
                content: MessageContent::Photo(PhotoContent {
                    caption: String::new(),
                    caption_entities: Vec::new(),
                    show_caption_above_media: false,
                    sizes: vec![PhotoSizeView {
                        type_name: "m".to_string(),
                        width: 320,
                        height: 240,
                        file_id: FileId(file_id),
                    }],
                    is_secret: false,
                    has_spoiler: false,
                    has_stickers: false,
                    minithumbnail: None,
                }),
                send: SendState::Delivered,
                reply_to: None,
                forward_info: None,
                extras: Default::default(),
                interaction_info: None,
                is_pinned: false,
                media_album_id: 0,
                reply_markup: None,
                self_destruct: None,
                auto_delete: None,
                author_signature: None,
                ephemeral: None,
            },
            chrome: RowChrome {
                sender: None,
                outgoing: false,
                receipt: OutboxReceiptView::None,
                sender_avatar: None,
                reply_header: None,
                forward_header: None,
                via_bot: None,
            },
            chrome_stamp: 0,
            spot: ChromeSpot {
                sender_changed: false,
                next_same_sender: false,
                with_headers: true,
            },
            highlighted: false,
            run_start: false,
            joined_above: false,
            day_label: None,
            day_number: None,
            unread_divider: false,
            fact_check_expanded: false,
            is_secret: false,
            vanishing: false,
        }))
    }

    #[test]
    fn unrelated_file_completion_remeasures_zero_rows() {
        let mut session = test_session();
        let rows = vec![photo_row(1, 10), photo_row(2, 20)];
        let prev = sig(&session);
        session
            .media
            .files
            .insert(test_file(999, "/tmp/avatar.jpg"));
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), prev, sig(&session)),
            MediaRemeasure::None
        );
    }

    #[test]
    fn matching_file_completion_remeasures_only_matching_row() {
        let mut session = test_session();
        let rows = vec![photo_row(1, 10), photo_row(2, 20), photo_row(3, 30)];
        let prev = sig(&session);
        session.media.files.insert(test_file(20, "/tmp/20.jpg"));
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), prev, sig(&session)),
            MediaRemeasure::Rows(vec![1])
        );
    }

    #[test]
    fn download_mutations_and_removals_remeasure_exact_rows() {
        let mut session = test_session();
        let rows = vec![photo_row(1, 10), photo_row(2, 20), photo_row(3, 30)];
        let prev = sig(&session);

        // Unrelated chat download touches zero open-chat rows.
        session.media.downloads.begin(999, DownloadOrigin::Auto);
        let after_other = sig(&session);
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), prev, after_other),
            MediaRemeasure::None
        );

        // Start download on row 1.
        session.media.downloads.begin(20, DownloadOrigin::User);
        let after_begin = sig(&session);
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), after_other, after_begin),
            MediaRemeasure::Rows(vec![1])
        );

        // Cancel + confirm_cancel removes the record, yet still remeasures row 1.
        session.media.downloads.cancel(20);
        let after_cancel = sig(&session);
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), after_begin, after_cancel),
            MediaRemeasure::Rows(vec![1])
        );
        session.media.downloads.confirm_cancel(20);
        let after_confirm = sig(&session);
        assert!(!session.media.downloads.has_record(20));
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), after_cancel, after_confirm),
            MediaRemeasure::Rows(vec![1])
        );

        // Settle, clear_stalled, and forget all trigger targeted remeasures.
        session.media.downloads.begin(10, DownloadOrigin::Auto);
        let before_settle = sig(&session);
        session.media.downloads.settle(10);
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), before_settle, sig(&session)),
            MediaRemeasure::Rows(vec![0])
        );

        session.media.downloads.end_as(10, DownloadOrigin::Auto);
        let before_clear = sig(&session);
        session.media.downloads.clear_stalled(10);
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), before_clear, sig(&session)),
            MediaRemeasure::Rows(vec![0])
        );

        session.media.downloads.begin(30, DownloadOrigin::User);
        let before_forget = sig(&session);
        session.media.downloads.forget(30);
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), before_forget, sig(&session)),
            MediaRemeasure::Rows(vec![2])
        );
    }

    #[test]
    fn same_tick_start_and_finish_remeasures_both_rows() {
        let mut session = test_session();
        let rows = vec![photo_row(1, 10), photo_row(2, 20), photo_row(3, 30)];
        session.media.downloads.begin(10, DownloadOrigin::User);
        let prev = sig(&session);
        let requested_before = session.media.downloads.requested_count();

        // One starts while another finishes in the same tick: requested_count
        // stays identical, but download revision captures both.
        session.media.downloads.settle(10);
        session.media.downloads.begin(30, DownloadOrigin::User);
        assert_eq!(session.media.downloads.requested_count(), requested_before);
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), prev, sig(&session)),
            MediaRemeasure::Rows(vec![0, 2])
        );
    }

    #[test]
    fn file_or_download_ring_overflow_falls_back_to_all_rows() {
        let mut session = test_session();
        let rows = vec![photo_row(1, 10)];
        let prev = sig(&session);
        for id in 100..=(100 + CHANGED_FILES_CAP as i32) {
            session
                .media
                .files
                .insert(test_file(id, &format!("/tmp/{id}.jpg")));
        }
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), prev, sig(&session)),
            MediaRemeasure::All
        );

        let prev_dl = sig(&session);
        for id in 500..=(500 + CHANGED_DOWNLOADS_CAP as i32) {
            session.media.downloads.begin(id, DownloadOrigin::Auto);
        }
        assert_eq!(
            plan_media_remeasure_for(&rows, Some(&session), prev_dl, sig(&session)),
            MediaRemeasure::All
        );
    }
}
