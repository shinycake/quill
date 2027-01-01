//! The end of a topic list: it asks for the next page as it nears the view,
//! and shows the page in flight or its Retry. Every list of a forum's topics
//! ends with it, and so does the chooser over a channel's direct messages.
#![deny(clippy::indexing_slicing)]

use super::*;
use crate::ui::scroll_load::{NEAR_END_PX, loading_row};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::{Axis, canvas};
use quill::lang::{keys, tr};
use quill::state::{MoreTopics, TopicsLoad};

impl QuillApp {
    /// What follows the topics of `chat_id` in a list running along `axis`;
    /// `None` once every topic is held.
    pub(in crate::ui) fn forum_topics_tail(
        &self,
        chat_id: ChatId,
        axis: Axis,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let more = self.window_session()?.threads.forum_topics.more(chat_id.0);
        let tail = match more {
            MoreTopics::End => return None,
            MoreTopics::Ready { .. } => {
                self.near_end_mark(chat_id, axis, Self::load_more_forum_topics, cx)
            }
            MoreTopics::Loading { .. } if axis == Axis::Horizontal => div()
                .flex()
                .flex_none()
                .px_3()
                .child(Spinner::new().small())
                .into_any_element(),
            MoreTopics::Loading { .. } => {
                loading_row("forum-topics-more-loading", cx).into_any_element()
            }
            MoreTopics::Failed { .. } => {
                Self::more_topics_retry(chat_id, Self::load_more_forum_topics, cx)
            }
        };
        Some(tail)
    }

    /// The same end for a vertical list of the conversations of a channel's
    /// direct messages; `None` once every one is held.
    pub(in crate::ui) fn direct_topics_tail(
        &self,
        chat_id: ChatId,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let load = *self
            .window_session()?
            .threads
            .direct
            .loads
            .get(&chat_id.0)?;
        match load {
            TopicsLoad::Exhausted => None,
            TopicsLoad::Loaded => Some(self.near_end_mark(
                chat_id,
                Axis::Vertical,
                Self::load_more_direct_topics_ui,
                cx,
            )),
            TopicsLoad::Loading { .. } => {
                Some(loading_row("forum-topics-more-loading", cx).into_any_element())
            }
            TopicsLoad::Failed => Some(Self::more_topics_retry(
                chat_id,
                Self::load_more_direct_topics_ui,
                cx,
            )),
        }
    }

    /// The failed page's Retry, which runs `load` again.
    fn more_topics_retry(
        chat_id: ChatId,
        load: fn(&mut Self, ChatId, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .justify_center()
            .py_1()
            .debug_selector(|| "forum-topics-more-retry".into())
            .child(
                Button::new("forum-topics-more-retry")
                    .label(tr(keys::Q_MEDIA_RETRY))
                    .ghost()
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| load(this, chat_id, cx))),
            )
            .into_any_element()
    }

    fn load_more_forum_topics(&mut self, chat_id: ChatId, cx: &mut Context<Self>) {
        if let Some(live) = self.window_client_mut() {
            // A send that never left marks the page failed, which also
            // changes what is drawn.
            if !matches!(live.driver.load_more_forum_topics(chat_id), Ok(None)) {
                cx.notify();
            }
        }
    }

    /// An empty mark after the last row. Once it is laid out within
    /// [`NEAR_END_PX`] of what the list's clip shows, the next page is asked
    /// for: after a scroll, and also when a page leaves the list short of its
    /// view. A failed page is not asked again from here.
    fn near_end_mark(
        &self,
        chat_id: ChatId,
        axis: Axis,
        load: fn(&mut Self, ChatId, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = cx.entity().downgrade();
        let screen = self.screen_epoch();
        canvas(
            move |bounds, window, cx| {
                let shown = window.content_mask().bounds;
                let near = match axis {
                    Axis::Vertical => bounds.top() <= shown.bottom() + px(NEAR_END_PX),
                    Axis::Horizontal => bounds.left() <= shown.right() + px(NEAR_END_PX),
                };
                if near {
                    // window-scope: the request names its own forum
                    // screen-scope: in_screen_scope below, for this screen
                    cx.defer(move |cx| {
                        let _ = app.update(cx, |this, cx| {
                            this.in_screen_scope(screen, cx, |this, cx| load(this, chat_id, cx))
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .flex_none()
        .w(px(1.))
        .h(px(1.))
        .into_any_element()
    }
}
