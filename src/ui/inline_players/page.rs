//! The clips of the Instant View reader. A page draws all its items, on
//! screen or not, so a clip holds a player only while its tile is inside the
//! visible part of the page: else the clips above would keep the whole
//! budget from the one being read.
#![deny(clippy::indexing_slicing)]

use super::demand::DemandStage;
use super::windows::List;
use super::*;

const PAGE: List = List::Panel(Panel::Page);

impl State {
    /// `window`'s reader closed or is covered: nothing of it is in view, and
    /// what was pressed there is not asked for any more.
    pub(super) fn leave_page(&mut self, window: Option<ChatId>) {
        self.page_in_view.retain(|(on, _)| *on != window);
        self.on_demand
            .retain(|key, asked| List::of(*key) != PAGE || asked.window != window);
    }
}

impl InlineVideos {
    /// Whether the page clip `key` was painted inside the visible part of
    /// `window`'s reader.
    pub(in crate::ui) fn page_clip_in_view(&self, window: Option<ChatId>, key: Key) -> bool {
        self.with(|state| state.page_in_view.contains(&(window, key)))
            .unwrap_or(false)
    }

    /// The page clip `key` came into `window`'s view, or left it: then its
    /// player goes. A clip a press started plays again when it is back.
    fn set_page_clip_in_view(&self, window: Option<ChatId>, key: Key, in_view: bool) {
        let dropped = self.with(|state| {
            if in_view {
                state.page_in_view.insert((window, key));
                return None;
            }
            state.page_in_view.remove(&(window, key));
            let slot = state.players.get_mut(&key)?;
            slot.windows.remove(&window);
            if !slot.windows.is_empty() {
                return None;
            }
            if let Some(asked) = state.on_demand.get_mut(&key) {
                asked.stage = DemandStage::Started;
            }
            state.players.remove(&key)
        });
        drop(dropped);
    }

    /// Lies over the tile of the page clip `key` and follows whether it is
    /// in view; `view` redraws when that changes.
    pub(in crate::ui) fn page_clip_probe(
        self: &Rc<Self>,
        window: Option<ChatId>,
        key: Key,
        view: EntityId,
    ) -> impl IntoElement + use<> {
        let videos = self.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, host, cx| {
                let seen = bounds.intersect(&host.content_mask().bounds);
                let in_view = seen.size.width > px(0.) && seen.size.height > px(0.);
                if in_view == videos.page_clip_in_view(window, key) {
                    return;
                }
                // Once the frame is drawn: its pictures are still in use.
                cx.defer(move |cx| {
                    videos.set_page_clip_in_view(window, key, in_view);
                    cx.notify(view);
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
