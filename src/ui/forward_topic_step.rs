//! The forward box's topic step: a forum (or a channel's direct messages its
//! administrator reads) is ticked only with a topic chosen (tdesktop
//! `ChooseTopicBoxController`), and the forward goes to that topic.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::chat_list::drop_on_row::needs_topic;
use super::chat_list::{ListedTopics, TopicChoice};
use super::forward_stage::BoxStep;
use super::pressable::PressableDiv;
use crate::ui::scroll_bar::ScrollBarred as _;
use crate::ui::status_note::StatusNote;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::ids::{ChatId, TopicId};
use quill::lang::{keys, tr};

const TOPIC_ROW_HEIGHT: f32 = 36.;

impl QuillApp {
    /// A click on a chat row of the box: untick it, tick it, or first ask
    /// for its topic.
    pub(super) fn toggle_share_destination(
        &mut self,
        id: ChatId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asks = !self.share.is_ticked(id)
            && self
                .window_session()
                .is_some_and(|session| needs_topic(session, id));
        if asks {
            self.share.forward.set_step(BoxStep::Topics(id));
            self.load_drop_topics(id);
            self.clear_share_search(window, cx);
        } else {
            self.share.toggle_tick(id);
        }
        cx.notify();
    }

    /// The chat whose topics the box is asking for, while it still has them.
    pub(super) fn forward_topic_step(&self) -> Option<ChatId> {
        match self.share.forward.step() {
            BoxStep::Topics(chat_id) => self
                .window_session()
                .is_some_and(|session| needs_topic(session, chat_id))
                .then_some(chat_id),
            BoxStep::Chats => None,
        }
    }

    /// The topics listed for what is typed in the box's search field.
    pub(super) fn forward_topic_choices(&self, chat_id: ChatId, cx: &App) -> Vec<TopicChoice> {
        let query = self.share.search_input.read(cx).value().to_string();
        self.topic_choices(chat_id, &query)
    }

    /// Tick `chat_id` with `topic` and go back to the chats. A topic that is
    /// gone, or closed to this account, is refused and the list stays.
    pub(super) fn pick_forward_topic(
        &mut self,
        chat_id: ChatId,
        topic: TopicId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closed = topic.forum_topic_id().is_some_and(|id| {
            self.window_session().is_some_and(|session| {
                session
                    .ordered_forum_topic_refs(chat_id)
                    .iter()
                    .any(|held| {
                        held.forum_topic_id == id && session.topic_closed_to_viewer(chat_id, held)
                    })
            })
        });
        if closed || !self.drop_topic_exists(chat_id, topic) {
            self.set_note(StatusNote::error(tr(if closed {
                keys::Q_OPS_THIS_MESSAGE_CANNOT_BE_FORWARDED
            } else {
                keys::Q_PEOPLE_COULD_NOT_OPEN_TOPIC
            })));
            cx.notify();
            return;
        }
        if let Some(ticks) = self.share.forward.ticks_mut() {
            ticks.tick(chat_id, topic);
        }
        self.leave_forward_topic_step(window, cx);
    }

    pub(super) fn leave_forward_topic_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.share.forward.set_step(BoxStep::Chats);
        self.clear_share_search(window, cx);
        cx.notify();
    }

    fn clear_share_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.share.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
    }

    /// The name of the topic ticked for `chat_id`, for its row.
    pub(super) fn ticked_topic_name(&self, chat_id: ChatId) -> Option<String> {
        let topic = self.share.forward.ticks()?.topic_of(chat_id)?;
        if topic == TopicId::None {
            return None;
        }
        self.topic_choices(chat_id, "")
            .into_iter()
            .find(|choice| choice.topic == topic)
            .map(|choice| choice.name)
    }

    /// The box's body while it asks for a topic.
    pub(super) fn forward_topic_body(&self, chat_id: ChatId, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let title = self
            .window_session()
            .and_then(|s| s.chats.get(&chat_id.0))
            .map(|chat| chat.title.clone())
            .unwrap_or_default();
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("forward-topic-back")
                    .icon(gpui_kit::assets::IconName::ArrowLeft)
                    .ghost()
                    .small()
                    .tooltip(tr(keys::Q_OPS_BACK))
                    .accessibility_label(tr(keys::Q_OPS_BACK))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.leave_forward_topic_step(window, cx);
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_medium()
                    .child(super::bidi_line::one_line_plain(title)),
            );
        let choices = self.forward_topic_choices(chat_id, cx);
        let listed = self.listed_topics(chat_id);
        let mut list = div()
            .id("forward-topic-list")
            .debug_selector(|| "forward-topic-list".into())
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(280.))
            .overflow_y_scroll()
            .with_scrollbar();
        if choices.is_empty() {
            let text = match listed {
                ListedTopics::Failed => tr(keys::Q_CHATLIST_TOPICS_COULD_NOT_LOAD),
                ListedTopics::All => tr(keys::TOPICS_NOT_FOUND),
                ListedTopics::More => tr(keys::CONTACTS_LOADING),
            };
            list = list.child(div().text_sm().text_color(muted).child(text));
            if listed == ListedTopics::Failed {
                list = list.child(
                    Button::new("forward-topic-retry")
                        .label(tr(keys::Q_MEDIA_RETRY))
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.load_drop_topics(chat_id);
                            cx.notify();
                        })),
                );
            }
        }
        let empty = choices.is_empty();
        for choice in choices {
            let topic = choice.topic;
            let key = match topic {
                TopicId::Forum { forum_topic_id } => forum_topic_id,
                TopicId::DirectMessages {
                    direct_messages_chat_topic_id,
                } => direct_messages_chat_topic_id,
                _ => 0,
            };
            let selector = format!("forward-topic-{key}");
            // A row like the chat list's: the name from the start edge, the
            // lock of a closed topic at the end.
            let name = super::emoji_sprites::one_line(&choice.name, px(14.)).unwrap_or_else(|| {
                super::bidi_line::one_line_plain(choice.name.clone()).into_any_element()
            });
            let row = div()
                .id(("forward-topic", key as u64))
                .test_support()
                .debug_selector(move || selector.clone())
                .w_full()
                .overflow_hidden()
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .h(px(TOPIC_ROW_HEIGHT))
                .px_2()
                .rounded_md()
                .role(gpui_kit::Role::Button)
                .a11y_tag(quill::agent::ui_driver::redact::chat_tag(chat_id.0))
                .aria_label(choice.name)
                .tab_index(0)
                .pressable(cx.theme())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick_forward_topic(chat_id, topic, window, cx);
                }))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().min_w_0().truncate().text_sm().child(name)),
                )
                .when(choice.closed, |row| {
                    row.child(
                        div().flex_none().child(
                            Icon::new(gpui_kit::assets::IconName::Lock)
                                .size(px(14.))
                                .text_color(muted),
                        ),
                    )
                });
            list = list.child(row);
        }
        let direct = self
            .window_session()
            .is_some_and(|s| s.is_direct_messages_admin(chat_id));
        list = list.children(if !direct {
            self.forum_topics_tail(chat_id, gpui_kit::Axis::Vertical, cx)
        } else if empty && listed == ListedTopics::Failed {
            None
        } else {
            self.direct_topics_tail(chat_id, cx)
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(header)
            .child(self.chooser_search(tr(keys::DLG_FILTER), cx))
            .child(list)
            .into_any_element()
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "forward_topic_tests.rs"]
mod tests;
