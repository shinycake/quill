#![deny(clippy::indexing_slicing)]

mod file_refs;

use quill::ids::MessageId;
use quill::state::{HistoryMessage, OutboxReceiptView, Session};
use std::borrow::Cow;
use std::path::PathBuf;

/// kit Phase 3: everything `session_history_row` needs for one message,
/// snapshotted when the rows are built so the `MessageScroller` renderer
/// can build visible rows without re-deriving them per frame. Playback
/// (the seek bar, a looping GIF) is read when the row renders instead: it
/// changes every frame and never changes the row's size.
#[derive(Clone)]
pub(crate) struct HistoryRowInputs {
    pub(crate) message: HistoryMessage,
    pub(crate) chrome: RowChrome,
    /// `HistoryUi::chrome_epoch` when `chrome` was derived.
    pub(crate) chrome_stamp: u64,
    pub(crate) spot: ChromeSpot,
    pub(crate) highlighted: bool,
    /// First row of a sender run (gets extra top spacing).
    pub(crate) run_start: bool,
    /// Continues the previous bubble of the same sender (no day divider or
    /// unread marker between): the bubble joins it with a small corner.
    pub(crate) joined_above: bool,
    /// Local-day separator rendered above the row ("Today", "Monday",
    /// "12 March") when this row starts a new day.
    pub(crate) day_label: Option<String>,
    /// Civil day number (`civil.day_number()`) of `day_label`, used as a stable
    /// key and AccessKit ElementId for the day separator across prepends/deletes.
    pub(crate) day_number: Option<i64>,
    /// First unread incoming message: the "Unread messages" divider sits
    /// above it.
    pub(crate) unread_divider: bool,
    /// The message's fact-check block is expanded (`message_ui`): the
    /// row's height depends on it.
    pub(crate) fact_check_expanded: bool,
    pub(crate) is_secret: bool,
    /// The deleted message is dissolving; its progress is read at render
    /// (`vanish_progress`), so the row stays the same while it runs.
    pub(crate) vanishing: bool,
}

impl RowChrome {
    /// Whether `message` renders with outgoing alignment/styling under this
    /// chrome, without cloning `message`.
    pub(crate) fn draws_as_outgoing(&self, message: &HistoryMessage) -> bool {
        message.is_outgoing
            && (self.outgoing || super::service_row::has_no_bubble(&message.content))
    }

    /// `messages` as their row draws them: a post of yours that looks like the
    /// others (`channel_post.own`) is a received one there and nowhere else.
    /// A notice has no side and keeps its words.
    pub(crate) fn drawn<'a>(&self, messages: &'a [HistoryMessage]) -> Cow<'a, [HistoryMessage]> {
        let turned = !self.outgoing
            && messages.iter().any(|message| {
                message.is_outgoing && !super::service_row::has_no_bubble(&message.content)
            });
        if !turned {
            return Cow::Borrowed(messages);
        }
        let as_received = |message: &HistoryMessage| HistoryMessage {
            is_outgoing: self.draws_as_outgoing(message),
            ..message.clone()
        };
        Cow::Owned(messages.iter().map(as_received).collect())
    }
}

/// Whether `message` is yours, also where its row draws it as a received one
/// ([`RowChrome::drawn`]): the session has it as it is.
pub(crate) fn is_yours(message: &HistoryMessage, session: Option<&Session>) -> bool {
    message.is_outgoing
        || session
            .and_then(|session| session.loaded_message(message.chat_id, message.id))
            .is_some_and(|message| message.is_outgoing)
}

/// The part of a row derived from the session rather than from its
/// messages (`conversation::row_chrome`): after a session change only this
/// is derived again.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RowChrome {
    /// kit Phase 4: incoming sender name for the kit `MessageHeader`;
    /// `None` for outgoing rows and when the header collapses (same
    /// direction as the previous row).
    pub(crate) sender: Option<SenderLabel>,
    /// The row looks like your own messages. Your posts in a channel need not
    /// (`channel_post.own`).
    pub(crate) outgoing: bool,
    pub(crate) receipt: OutboxReceiptView,
    /// kit Phase 4: `(name, photo)` for the kit `Message` avatar slot.
    /// `None` where the sender can't be identified (groups) or the row is
    /// outgoing — never invented.
    pub(crate) sender_avatar: Option<(String, Option<PathBuf>)>,
    pub(crate) reply_header: Option<quill::state::ReplyHeader>,
    pub(crate) forward_header: Option<quill::state::ForwardHeader>,
    pub(crate) via_bot: Option<String>,
}

/// A row's userpic as it renders: the chrome's `sender_avatar` (an empty
/// name is a spacer) and the sender's playing clip, if any.
#[derive(Clone)]
pub(crate) struct SenderAvatar {
    pub(crate) name: String,
    pub(crate) photo: Option<PathBuf>,
    pub(crate) video: Option<super::userpic_videos::UserpicFrame>,
}

/// Where a row sits among its neighbours, decided by the messages alone:
/// it is kept with the row so its chrome can be derived again without
/// walking the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChromeSpot {
    pub(crate) sender_changed: bool,
    pub(crate) next_same_sender: bool,
    pub(crate) with_headers: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RowCacheStats {
    /// Whole row lists built.
    pub(crate) rebuilds: u64,
    /// Rows replaced in place: a message changed, or its chrome did.
    pub(crate) rows_patched: u64,
    /// Messages copied out of the session to build or patch rows.
    pub(crate) messages_cloned: u64,
    /// Runs of rows built again around messages that came or went
    /// (`RowsInput::Splice`), the rest of the list kept.
    pub(crate) splices: u64,
    /// Rows those runs built.
    pub(crate) rows_spliced: u64,
}

impl RowCacheStats {
    pub(crate) fn note_built(&mut self, started: quill::clock::Instant) {
        self.rebuilds += 1;
        super::frame_clock::trace_history_rows("rebuilds", 1);
        super::frame_clock::trace_history_rows("rebuild us", micros(started));
    }

    pub(crate) fn note_spliced(&mut self, rows: usize, started: quill::clock::Instant) {
        self.splices += 1;
        self.rows_spliced += rows as u64;
        super::frame_clock::trace_history_rows("splices", 1);
        super::frame_clock::trace_history_rows("rows spliced", rows);
        super::frame_clock::trace_history_rows("splice us", micros(started));
    }

    pub(crate) fn note_patched(&mut self, rows: usize, started: quill::clock::Instant) {
        self.rows_patched += rows as u64;
        super::frame_clock::trace_history_rows("chrome passes", 1);
        super::frame_clock::trace_history_rows("chrome us", micros(started));
        super::frame_clock::trace_history_rows("rows patched", rows);
    }
}

fn micros(started: quill::clock::Instant) -> usize {
    usize::try_from(started.elapsed().as_micros()).unwrap_or(usize::MAX)
}

/// A message row's sender header: display name plus the sender's
/// Telegram name color (`accent_color_id`), when known.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SenderLabel {
    pub(crate) name: String,
    pub(crate) accent: Option<i32>,
    /// What follows the name: `Some(id)` a Premium emoji status, `Some(0)`
    /// the bare Premium star (`Session::sender_status`).
    pub(crate) status: Option<i64>,
}

#[derive(Clone)]
pub(crate) enum HistoryRow {
    Single(Box<HistoryRowInputs>),
    Album {
        album_id: i64,
        messages: Vec<HistoryMessage>,
        chrome: Box<RowChrome>,
        chrome_stamp: u64,
        spot: ChromeSpot,
        day_label: Option<String>,
        day_number: Option<i64>,
        unread_divider: bool,
    },
}

/// Which neighbours the bubble of a row joins in one run. A line without a
/// bubble ends a run for the bubble above it and for the one below.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Joins {
    pub(crate) above: bool,
    pub(crate) below: bool,
}

impl Joins {
    pub(crate) fn of(rows: &[HistoryRow], ix: usize) -> Self {
        let bubble = |ix: usize| rows.get(ix).filter(|row| !row.has_no_bubble());
        let join = |upper: Option<&HistoryRow>, lower: Option<&HistoryRow>| {
            upper.is_some() && lower.is_some_and(HistoryRow::joins_above)
        };
        let row = bubble(ix);
        Self {
            above: join(ix.checked_sub(1).and_then(bubble), row),
            below: join(row, ix.checked_add(1).and_then(bubble)),
        }
    }
}

impl HistoryRow {
    pub(crate) fn day_label(&self) -> Option<&str> {
        match self {
            HistoryRow::Single(inputs) => inputs.day_label.as_deref(),
            HistoryRow::Album { day_label, .. } => day_label.as_deref(),
        }
    }

    pub(crate) fn day_number(&self) -> Option<i64> {
        match self {
            HistoryRow::Single(inputs) => inputs.day_number,
            HistoryRow::Album { day_number, .. } => *day_number,
        }
    }

    pub(crate) fn unread_divider(&self) -> bool {
        match self {
            HistoryRow::Single(inputs) => inputs.unread_divider,
            HistoryRow::Album { unread_divider, .. } => *unread_divider,
        }
    }

    pub(crate) fn chrome(&self) -> &RowChrome {
        match self {
            HistoryRow::Single(inputs) => &inputs.chrome,
            HistoryRow::Album { chrome, .. } => chrome,
        }
    }

    pub(crate) fn set_chrome(&mut self, fresh: RowChrome) {
        match self {
            HistoryRow::Single(inputs) => inputs.chrome = fresh,
            HistoryRow::Album { chrome, .. } => **chrome = fresh,
        }
    }

    /// The `HistoryUi::chrome_epoch` the chrome was last derived at.
    pub(crate) fn chrome_stamp(&self) -> u64 {
        match self {
            HistoryRow::Single(inputs) => inputs.chrome_stamp,
            HistoryRow::Album { chrome_stamp, .. } => *chrome_stamp,
        }
    }

    pub(crate) fn set_chrome_stamp(&mut self, stamp: u64) {
        match self {
            HistoryRow::Single(inputs) => inputs.chrome_stamp = stamp,
            HistoryRow::Album { chrome_stamp, .. } => *chrome_stamp = stamp,
        }
    }

    /// The row's copy of message `id`.
    pub(crate) fn message(&self, id: MessageId) -> Option<&HistoryMessage> {
        match self {
            HistoryRow::Single(inputs) => Some(&inputs.message).filter(|m| m.id == id),
            HistoryRow::Album { messages, .. } => messages.iter().find(|m| m.id == id),
        }
    }

    pub(crate) fn message_mut(&mut self, id: MessageId) -> Option<&mut HistoryMessage> {
        match self {
            HistoryRow::Single(inputs) => Some(&mut inputs.message).filter(|m| m.id == id),
            HistoryRow::Album { messages, .. } => messages.iter_mut().find(|m| m.id == id),
        }
    }

    pub(crate) fn spot(&self) -> ChromeSpot {
        match self {
            HistoryRow::Single(inputs) => inputs.spot,
            HistoryRow::Album { spot, .. } => *spot,
        }
    }

    /// The same sender as the row above, and no day or unread marker between.
    /// Whether there is a bubble to join is for [`Joins`].
    fn joins_above(&self) -> bool {
        !self.spot().sender_changed && self.day_label().is_none() && !self.unread_divider()
    }

    /// The row is a line without a bubble (`service_row::has_no_bubble`).
    fn has_no_bubble(&self) -> bool {
        self.first_message()
            .is_some_and(|message| super::service_row::has_no_bubble(&message.content))
    }

    pub(crate) fn first_message(&self) -> Option<&HistoryMessage> {
        match self {
            HistoryRow::Single(inputs) => Some(&inputs.message),
            HistoryRow::Album { messages, .. } => messages.first(),
        }
    }

    /// Same rendered inputs as `other` (height-relevant comparison for the
    /// virtualized list).
    pub(crate) fn renders_like(&self, other: &HistoryRow) -> bool {
        match (self, other) {
            (HistoryRow::Single(a), HistoryRow::Single(b)) => {
                a.message == b.message
                    && a.chrome == b.chrome
                    && a.day_label == b.day_label
                    && a.unread_divider == b.unread_divider
                    && a.fact_check_expanded == b.fact_check_expanded
                    && a.run_start == b.run_start
                    && a.joined_above == b.joined_above
            }
            (
                HistoryRow::Album {
                    messages: a,
                    chrome: ca,
                    ..
                },
                HistoryRow::Album {
                    messages: b,
                    chrome: cb,
                    ..
                },
            ) => {
                a == b
                    && ca.sender == cb.sender
                    && self.day_label() == other.day_label()
                    && self.unread_divider() == other.unread_divider()
            }
            _ => false,
        }
    }

    /// The messages the row shows, oldest first.
    pub(crate) fn messages(&self) -> &[HistoryMessage] {
        match self {
            HistoryRow::Single(inputs) => std::slice::from_ref(&inputs.message),
            HistoryRow::Album { messages, .. } => messages,
        }
    }

    pub(crate) fn first_id(&self) -> Option<MessageId> {
        self.first_message().map(|m| m.id)
    }

    pub(crate) fn last_id(&self) -> Option<MessageId> {
        match self {
            HistoryRow::Single(inputs) => Some(inputs.message.id),
            HistoryRow::Album { messages, .. } => messages.last().map(|m| m.id),
        }
    }

    /// Every message id the row shows (one, or each album item).
    pub(crate) fn message_ids(&self) -> Vec<MessageId> {
        match self {
            HistoryRow::Single(inputs) => vec![inputs.message.id],
            HistoryRow::Album { messages, .. } => messages.iter().map(|m| m.id).collect(),
        }
    }

    pub(crate) fn contains(&self, id: MessageId) -> bool {
        match self {
            HistoryRow::Single(inputs) => inputs.message.id == id,
            HistoryRow::Album { messages, .. } => messages.iter().any(|m| m.id == id),
        }
    }
}

/// Binary-search a contiguous slice of positive-id rows sorted by message id
/// (oldest first, including multi-message albums).
fn find_positive_in_sorted(rows: &[HistoryRow], id: MessageId) -> Option<usize> {
    let ix = rows.partition_point(|row| row.last_id().is_some_and(|last| last.0 < id.0));
    rows.get(ix)
        .is_some_and(|row| row.contains(id))
        .then_some(ix)
}

/// Find the row containing `id`, using O(log N) binary search in the common
/// monotonic case and falling back to a linear scan if an unusual layout
/// (e.g. a wide thread root > 12 rows or a non-monotonic synthetic row) defeats
/// the fast probe so a present row is never missed.
pub(crate) fn find_row_by_id(rows: &[HistoryRow], id: MessageId) -> Option<usize> {
    let mut body_end = rows.len();
    while body_end > 0
        && rows
            .get(body_end - 1)
            .and_then(HistoryRow::first_id)
            .is_some_and(|first| first.0 < 0)
    {
        body_end -= 1;
    }
    if id.0 < 0 {
        if let Some(tail) = rows.get(body_end..)
            && let Some(offset) = tail.iter().position(|row| row.contains(id))
        {
            return Some(body_end + offset);
        }
        return rows
            .get(..body_end)
            .and_then(|body| body.iter().position(|row| row.contains(id)));
    }
    let body = rows.get(..body_end)?;
    const THREAD_DIVIDER_SCAN_LIMIT: usize = 12;
    let fast = if let Some(div_ix) = body
        .iter()
        .take(THREAD_DIVIDER_SCAN_LIMIT)
        .position(|row| row.first_id().is_some_and(|first| first.0 < 0))
    {
        body.get(..div_ix)
            .and_then(|prefix| find_positive_in_sorted(prefix, id))
            .or_else(|| {
                body.get(div_ix + 1..)
                    .and_then(|rest| find_positive_in_sorted(rest, id))
                    .map(|offset| div_ix + 1 + offset)
            })
    } else {
        find_positive_in_sorted(body, id)
    };
    fast.or_else(|| body.iter().position(|row| row.contains(id)))
}

#[cfg(test)]
mod tests {
    use super::{ChromeSpot, HistoryRow, HistoryRowInputs, RowChrome, find_row_by_id};
    use quill::ids::{ChatId, FileId, MessageId};
    use quill::state::{HistoryMessage, OutboxReceiptView, SendState};
    use quill::telegram::envelope::{MessageContent, PhotoContent, PhotoSizeView, TextContent};
    use std::borrow::Cow;

    pub(super) fn test_message(
        id: i64,
        content: MessageContent,
        is_outgoing: bool,
    ) -> HistoryMessage {
        HistoryMessage {
            sender: None,
            id: MessageId(id),
            chat_id: ChatId(1),
            is_outgoing,
            date: 1_700_000_000,
            content,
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
        }
    }

    pub(super) fn text_content(text: &str) -> MessageContent {
        MessageContent::Text(TextContent {
            text: text.to_string(),
            entities: Vec::new(),
            link_preview: None,
            link_preview_options: None,
            animated: None,
        })
    }

    pub(super) fn photo_content(file_id: i32) -> MessageContent {
        MessageContent::Photo(PhotoContent {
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
        })
    }

    pub(super) fn test_chrome(outgoing: bool) -> RowChrome {
        RowChrome {
            sender: None,
            outgoing,
            receipt: OutboxReceiptView::None,
            sender_avatar: None,
            reply_header: None,
            forward_header: None,
            via_bot: None,
        }
    }

    pub(super) fn single_row_from(message: HistoryMessage) -> HistoryRow {
        HistoryRow::Single(Box::new(HistoryRowInputs {
            message,
            chrome: test_chrome(false),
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

    pub(super) fn single_row(id: i64, content: MessageContent) -> HistoryRow {
        single_row_from(test_message(id, content, false))
    }

    pub(super) fn album_row(ids: &[i64]) -> HistoryRow {
        HistoryRow::Album {
            album_id: 99,
            messages: ids
                .iter()
                .map(|&id| test_message(id, photo_content(id as i32), false))
                .collect(),
            chrome: Box::new(test_chrome(false)),
            chrome_stamp: 0,
            spot: ChromeSpot {
                sender_changed: false,
                next_same_sender: false,
                with_headers: true,
            },
            day_label: None,
            day_number: None,
            unread_divider: false,
        }
    }

    #[test]
    fn find_row_by_id_handles_singles_albums_synthetic_tail_and_thread_divider() {
        let rows = vec![
            single_row(100, text_content("root")),
            single_row(-9_000_000_002, text_content("divider")),
            single_row(200, text_content("reply 1")),
            album_row(&[300, 301, 302]),
            single_row(400, text_content("reply 2")),
            single_row(-9_000_000_001, text_content("joined notice")),
        ];
        assert_eq!(find_row_by_id(&rows, MessageId(100)), Some(0));
        assert_eq!(find_row_by_id(&rows, MessageId(-9_000_000_002)), Some(1));
        assert_eq!(find_row_by_id(&rows, MessageId(200)), Some(2));
        assert_eq!(find_row_by_id(&rows, MessageId(300)), Some(3));
        assert_eq!(find_row_by_id(&rows, MessageId(301)), Some(3));
        assert_eq!(find_row_by_id(&rows, MessageId(302)), Some(3));
        assert_eq!(find_row_by_id(&rows, MessageId(400)), Some(4));
        assert_eq!(find_row_by_id(&rows, MessageId(-9_000_000_001)), Some(5));
        assert_eq!(find_row_by_id(&rows, MessageId(250)), None);
        assert_eq!(find_row_by_id(&rows, MessageId(999)), None);
    }

    #[test]
    fn find_row_by_id_linear_fallback_catches_wide_thread_and_non_monotonic_rows() {
        // Wide thread root (> 12 rows before the negative-id divider).
        let mut wide: Vec<HistoryRow> = (1..=15)
            .map(|id| single_row(id * 10, text_content("root")))
            .collect();
        wide.push(single_row(-9_000_000_002, text_content("divider")));
        wide.push(single_row(200, text_content("reply")));
        assert_eq!(find_row_by_id(&wide, MessageId(10)), Some(0));
        assert_eq!(find_row_by_id(&wide, MessageId(150)), Some(14));
        assert_eq!(find_row_by_id(&wide, MessageId(200)), Some(16));
        assert_eq!(find_row_by_id(&wide, MessageId(-9_000_000_002)), Some(15));

        // Out-of-order positive row still found via linear fallback.
        let non_monotonic = vec![
            single_row(100, text_content("a")),
            single_row(500, text_content("out of order")),
            single_row(200, text_content("b")),
            single_row(300, text_content("c")),
        ];
        assert_eq!(find_row_by_id(&non_monotonic, MessageId(500)), Some(1));
        assert_eq!(find_row_by_id(&non_monotonic, MessageId(200)), Some(2));
        assert_eq!(find_row_by_id(&non_monotonic, MessageId(999)), None);
    }

    #[test]
    fn draws_as_outgoing_and_drawn_avoid_cloning_normal_rows() {
        let msg = test_message(1, text_content("hi"), true);
        let outgoing_chrome = test_chrome(true);
        assert!(outgoing_chrome.draws_as_outgoing(&msg));
        assert!(matches!(
            outgoing_chrome.drawn(std::slice::from_ref(&msg)),
            Cow::Borrowed(_)
        ));

        let channel_chrome = test_chrome(false);
        assert!(!channel_chrome.draws_as_outgoing(&msg));
        let drawn = channel_chrome.drawn(std::slice::from_ref(&msg));
        assert!(matches!(drawn, Cow::Owned(_)));
        assert_eq!(drawn.first().map(|m| m.is_outgoing), Some(false));
    }
}
