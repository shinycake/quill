//! Making Saved Messages' tag filter say what it is (a click on a tag
//! filters the chat by it, as Telegram Desktop searches for it): the header
//! names the tag with its picture, the clicked message stays where it was
//! while the rest cross over, and the same tag, Escape, "All" and the back
//! arrow all lead back to that place.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::conversation::landing::LandingGoal;
use super::motion::interface_animations_off;
use super::page_cross::CrossLook;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::*;
use quill::ids::{ChatId, ChatMessage, MessageId};
use quill::lang::{keys, tr, trn};
use quill::state::{ReactionChoice, ScrollKey};
use quill::telegram::envelope::ReactionType;
use std::time::Duration;

/// A message and how far below the view's top its row started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) struct Held {
    pub(in crate::ui) message: MessageId,
    pub(in crate::ui) from_top: f32,
}

/// Where a tag filter was opened from, for as long as it shows. It is the
/// chat's (`ChatUi`), so another chat forgets it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::ui) enum TagPlace {
    /// All messages, or a filter opened where no row could be noted.
    #[default]
    Plain,
    /// Waiting for the filtered rows, to put the message back where it was.
    Entering(Held),
    /// Filtered; this is where to return.
    Filtered(Held),
}

/// The filtered view and all messages cross: the old one fades out over the
/// new one fading in, both still, so a message in both reads as unmoved.
pub(super) const CROSS_TIME: Duration = Duration::from_millis(200);
const TAG_CROSS: CrossLook = CrossLook {
    name: "saved-filter",
    hold: "saved-filter-hold",
    duration: CROSS_TIME,
    old_scale: 1.0,
    leaving: |t, _, _| SnapshotDraw::IDENTITY.faded(1. - t),
    arriving: |t, _, _| SnapshotDraw::IDENTITY.faded(t),
};

/// What the history's stage is showing: the chat, its Saved view (0: all
/// messages) and how many messages have left the filter.
pub(in crate::ui) type FilterPage = (ChatId, i64, u32);

impl QuillApp {
    /// The tag the view in place filters by.
    pub(super) fn filtered_tag(&self) -> Option<&ReactionType> {
        let search = self.window_session()?.threads.saved.tag_view.search()?;
        Some(&search.tag)
    }

    /// A click on `tag`, on `message` or in the tags bar: filter by it, or
    /// go back when it is the one filtering already.
    pub(super) fn click_saved_tag(
        &mut self,
        tag: ReactionType,
        message: Option<MessageId>,
        cx: &mut Context<Self>,
    ) {
        if self.filtered_tag() == Some(&tag) {
            self.filter_saved_tag_ui(None, cx);
        } else {
            self.filter_saved_tag_from(tag, message, cx);
        }
    }

    /// Filter by `tag`, noting first where `message` (else the view's top
    /// message) stands, so the way back and the way in keep it there.
    pub(super) fn filter_saved_tag_from(
        &mut self,
        tag: ReactionType,
        message: Option<MessageId>,
        cx: &mut Context<Self>,
    ) {
        // From one tag to another the place noted on the way in stands.
        if self.filtered_tag().is_none() {
            self.chat_ui.tag_place = self
                .held_message(message)
                .map_or(TagPlace::Plain, TagPlace::Entering);
        }
        self.filter_saved_tag_ui(Some(tag), cx);
    }

    fn held_message(&self, message: Option<MessageId>) -> Option<Held> {
        let chat = self.window_session()?.open_chat_id()?;
        let view = self.history.viewport.get()?.readable;
        let row_top = |id: MessageId| {
            let row = super::vanish::painted_now(ChatMessage::new(chat, id))?.0;
            Some(f32::from(row.top() - view.top()))
        };
        let shown = |id: MessageId| Some((id, row_top(id)?));
        let (message, from_top) = message.and_then(shown).or_else(|| {
            // The first row that starts inside the view.
            let rows = self.history.rows.iter();
            rows.filter_map(|row| row.first_id())
                .find_map(|id| shown(id).filter(|(_, top)| *top >= 0.))
        })?;
        Some(Held { message, from_top })
    }

    /// The rows of the view `key` are in for the first time: put the noted
    /// message back where it was, unless a jump (`jumped`) places them.
    /// `true` when this placed the view.
    pub(super) fn place_tag_view(
        &mut self,
        key: ScrollKey,
        jumped: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let filtered = self.saved_view_scope().is_some();
        // A send closed the filter: the new message is at the bottom. The
        // note is this window's view's, and Saved Messages' alone.
        let sent = self.window_session_mut().and_then(|session| {
            let chat = session.open_chat_id()?;
            if !session.is_saved_messages(chat) {
                return None;
            }
            session.threads.saved.tag_view.take_sent()
        });
        if jumped {
            // Where the filter was opened is no place to go back to.
            if !filtered {
                self.chat_ui.tag_place = TagPlace::Plain;
            }
            return false;
        }
        if sent.is_some() {
            self.chat_ui.tag_place = TagPlace::Plain;
            self.history.scroll_memory.forget(key);
            self.history
                .scroller
                .update(cx, |state, cx| state.scroll_to_end(cx));
            return true;
        }
        let (held, next) = match self.chat_ui.tag_place {
            TagPlace::Entering(held) if filtered => (held, TagPlace::Filtered(held)),
            TagPlace::Entering(held) | TagPlace::Filtered(held) if !filtered => {
                (held, TagPlace::Plain)
            }
            _ => return false,
        };
        self.chat_ui.tag_place = next;
        let goal = LandingGoal::At {
            message: held.message,
            from_top: held.from_top,
        };
        let placed = self.start_landing(goal, cx);
        if placed && !filtered {
            self.history.scroll_memory.forget(key);
        }
        placed
    }

    /// The bar's chip for the tag filtering now, coming to its selected
    /// look as the views cross; as it is with motion off.
    pub(super) fn selected_tag_chip(&self, chip: Div, ix: usize, cx: &App) -> AnyElement {
        if interface_animations_off() || cx.reduce_motion() {
            return chip.into_any_element();
        }
        chip.with_animation(
            ("saved-tag-selected", ix),
            Animation::new(CROSS_TIME).with_easing(super::motion::ease_out_cubic),
            |chip, t| chip.opacity(0.3 + 0.7 * t),
        )
        .into_any_element()
    }

    /// `pane`, crossing from what it showed when Saved Messages' view
    /// changes. Every other chat draws it as it is.
    pub(super) fn saved_filter_stage(
        &mut self,
        pane: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page: Option<FilterPage> = self.window_session().and_then(|session| {
            let chat = session.open_chat_id()?;
            if !session.is_saved_messages(chat) {
                return None;
            }
            let search = session.threads.saved.tag_view.search();
            let left = search.map_or(0, |search| search.untagged);
            Some((chat, self.saved_view_scope().unwrap_or(0), left))
        });
        let now = cx.background_executor().now();
        let animate = !interface_animations_off() && !cx.reduce_motion();
        let same_chat = |a: FilterPage, b: FilterPage| (a.0 == b.0).then_some(true);
        let running = self
            .history
            .saved_cross
            .settle(page, animate, same_chat, &TAG_CROSS, window, now);
        if running {
            self.request_app_tick(60, cx);
        }
        if page.is_none() {
            return pane;
        }
        self.history.saved_cross.draw(pane, &TAG_CROSS, now)
    }

    /// The header's second line under a tag filter: how many messages, then
    /// the tag's picture and its name if it has one.
    pub(super) fn saved_tag_status(&self) -> Option<(String, AnyElement)> {
        let session = self.window_session()?;
        let search = session.threads.saved.tag_view.search()?;
        let waiting = search.history.messages.is_empty() && !search.history.loaded_complete();
        let line = if waiting {
            tr(keys::Q_PEOPLE_MESSAGES_TAGGED).to_owned()
        } else {
            trn(keys::Q_PEOPLE_TAGGED, search.history.total_count.max(0))
        };
        let name = session
            .saved_tag_choices()
            .iter()
            .chain(session.threads.saved.tag_list())
            .find(|entry| entry.tag == search.tag && !entry.label.is_empty())
            .map(|entry| entry.label.clone());
        let size = self.shape().header_sizes().status;
        let picture =
            ReactionChoice::from_type(&search.tag).map(|choice| self.reaction_glyph(&choice, size));
        // Said once, as the view changes; the line itself only shows.
        let spoken = [
            line.as_str(),
            search.tag.emoji_text().unwrap_or_default(),
            name.as_deref().unwrap_or_default(),
        ]
        .join(" ");
        let tail = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .debug_selector(|| "saved-filter-tag".into())
            .children(picture)
            .children(name.map(|name| div().min_w_0().truncate().child(name)))
            .child(
                LiveRegion::new("saved-filter-announce", spoken.trim().to_owned())
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            );
        Some((line, tail.into_any_element()))
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "saved_tag_filter_tests.rs"]
mod tests;
