// Added by the Quill project (2026) to gpui-base 1.2.0; licensed Apache-2.0
// like the rest of this crate. See third_party/gpui-base/QUILL-CHANGES.md.
//! Dictated words: text another source than the keyboard writes into the
//! document while the person goes on using it.
//!
//! [`InputBaseState::write_dictated`] applies what changed since the last
//! write. Writes of one `step` undo together, whatever the caret did in
//! between; an edit made by hand ends the step's entry, so the next write
//! starts a new one after it. The view follows the caret only if the caret
//! was on screen: who scrolled away stays there. The words that may still
//! change are drawn with the style the span styler gives [`UNSETTLED_TAG`].
//! They are no spans of the document, so neither undo nor a copy holds them.
use std::ops::Range;

use gpui::{Context, HighlightStyle, Window};

use super::RopeExt as _;
use super::{InputBaseState, InputEvent, InputModeKind, undo_manager::EditIntent};

/// The tag the styler is asked about for words that may still change.
pub const UNSETTLED_TAG: &str = "gpui-base:unsettled";

/// The words that may still change, in the document at `revision`. Any other
/// edit leaves them drawn as settled until the next write.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Unsettled {
    ranges: Vec<Range<usize>>,
    revision: u64,
}

/// One write of dictated words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DictatedWrite {
    /// Which undo entry the write belongs to.
    pub step: u64,
    /// The replacements in order, each in the document the ones before left.
    pub edits: Vec<(Range<usize>, String)>,
    /// Where the selection stands afterwards, and whether it is reversed.
    pub selection: Range<usize>,
    pub reversed: bool,
    /// The words that may still change, in the document afterwards.
    pub unsettled: Vec<Range<usize>>,
}

impl<M: InputModeKind> InputBaseState<M> {
    /// Whether the caret was drawn inside the field in the last frame.
    fn caret_shown(&self) -> bool {
        match (self.caret_bounds(), self.last_bounds) {
            (Some(caret), Some(bounds)) => {
                caret.center().y >= bounds.top() && caret.center().y <= bounds.bottom()
            }
            _ => true,
        }
    }

    pub(super) fn apply_dictated(
        &mut self,
        write: DictatedWrite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.ime_marked_range.is_some() || self.masked {
            return false;
        }
        let follow = self.caret_shown();
        let before: Vec<_> = self.selections.iter().copied().collect();
        let emit_events = self.emit_events;
        let mut changed = false;
        if !write.edits.is_empty() {
            self.emit_events = false;
            self.keep_spans_closed = true;
            self.undo_manager
                .begin_transaction_with(EditIntent::Dictated(write.step));
            self.undo_manager.record_selections(before.clone(), before);
            for (range, text) in &write.edits {
                let range = self.normalize_token_range(
                    range.start.min(self.text.len())..range.end.min(self.text.len()),
                );
                let range_utf16 = self.range_to_utf16(&range);
                self.with_edits_allowed(|state| {
                    state.undo_manager.set_pending_intent(EditIntent::Atomic);
                    state.replace_text_in_range_silent(Some(range_utf16), text, window, cx);
                });
                changed = true;
            }
            self.keep_spans_closed = false;
            self.emit_events = emit_events;
        }
        let len = self.text.len();
        let clip = |at: usize| self.text.clip_offset(at.min(len), sum_tree::Bias::Left);
        let (start, end) = (clip(write.selection.start), clip(write.selection.end));
        let selection = self.active_selection();
        if (selection.start, selection.end) != (start, end) {
            self.set_cursor_to(start);
            let active = self.active_selection_mut();
            active.end = end.max(start);
            active.reversed = write.reversed && start < end;
        }
        if !write.edits.is_empty() {
            let after = self.selections.iter().copied().collect::<Vec<_>>();
            self.undo_manager.record_selections(after.clone(), after);
            self.undo_manager.commit_transaction();
        }
        if !follow {
            // The next frame scrolls to a selection it has not seen.
            self.last_selected_range = Some(*self.active_selection());
        }
        self.unsettled = Unsettled {
            ranges: write.unsettled,
            revision: self.document_revision,
        };
        if changed && emit_events {
            cx.emit(InputEvent::Change);
        }
        cx.notify();
        true
    }

    /// The highlights of the words that may still change.
    pub(super) fn unsettled_highlights(
        &self,
        visible: &Range<usize>,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        if self.masked || self.unsettled.revision != self.document_revision {
            return Vec::new();
        }
        let Some(style) = self
            .span_styler
            .as_ref()
            .filter(|_| !self.unsettled.ranges.is_empty())
            .and_then(|styler| styler(UNSETTLED_TAG))
        else {
            return Vec::new();
        };
        self.unsettled
            .ranges
            .iter()
            .filter(|range| range.start < visible.end && visible.start < range.end)
            .map(|range| (range.clone(), style.highlight))
            .collect()
    }
}

impl InputBaseState<super::TextareaMode> {
    /// Write dictated words. `false` while a composition is open, which is
    /// left alone: write again once it ended.
    pub fn write_dictated(
        &mut self,
        write: DictatedWrite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.apply_dictated(write, window, cx)
    }

    /// No write follows: the words that could still change stay as they are.
    pub fn settle_dictated(&mut self, cx: &mut Context<Self>) {
        if !self.unsettled.ranges.is_empty() {
            self.unsettled = Unsettled::default();
            cx.notify();
        }
    }

    /// Whether a write would be taken now: no composition is open, and no
    /// mouse is selecting text.
    pub fn takes_dictation(&self) -> bool {
        self.ime_marked_range.is_none() && !self.selecting && !self.masked
    }

    /// The words drawn as still changing.
    pub fn unsettled(&self) -> &[Range<usize>] {
        if self.unsettled.revision == self.document_revision {
            &self.unsettled.ranges
        } else {
            &[]
        }
    }
}
