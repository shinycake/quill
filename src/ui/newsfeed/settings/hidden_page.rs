//! The box's hidden channels page (`getNewsfeedHiddenChats`): searched,
//! paged, each with Unhide.

use super::{SearchPause, SettingsPage};
use crate::ui::app::QuillApp;
use crate::ui::chat_row::chat_avatar;
use crate::ui::shell::DialogKind;
use gpui_kit::component::button::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::ids::ChatId;
use quill::lang::{keys, tr};
use quill::local_path::sandboxed_display_path;

impl QuillApp {
    /// How many channels are hidden, once the whole list was asked.
    pub(super) fn hidden_channels_count(&self) -> Option<String> {
        let hidden = &self.session()?.newsfeed.hidden_channels;
        let list = hidden.list.data().filter(|_| hidden.query.is_empty())?;
        Some(list.total_count.max(0).to_string())
    }

    /// Asks for the hidden channels that match `query`. One that cannot go
    /// out leaves the list as it was.
    pub(super) fn load_hidden_channels(&mut self, query: &str) {
        if let Some(live) = self.clients.live.as_mut() {
            let _ = live.driver.fetch_newsfeed_hidden_chats(query);
        }
    }

    pub(super) fn search_hidden_channels(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.newsfeed.settings.as_mut() else {
            return;
        };
        open.pause = SearchPause::Idle;
        if open.page == SettingsPage::Hidden {
            let query = open.search.read(cx).value().to_string();
            self.load_hidden_channels(&query);
        }
        cx.notify();
    }

    fn unhide_newsfeed_channel(&mut self, chat_id: i64, cx: &mut Context<Self>) {
        if let Some(live) = self.clients.live.as_mut() {
            let sent = live.driver.set_newsfeed_chat_is_hidden(chat_id, false);
            if sent.is_err() {
                let note = &mut live.driver.session.newsfeed.hidden_channels.note;
                note.refused(None, tr(keys::Q_OPS_ERR_INVALID_REQUEST));
            }
        } else if let Some(session) = self.clients.demo.as_deref_mut() {
            if let Some(list) = session.newsfeed.hidden_channels.list.data_mut() {
                list.chats.retain(|chat| chat.chat_id != chat_id);
                list.total_count = i32::try_from(list.chats.len()).unwrap_or(i32::MAX);
            }
            self.newsfeed.hidden_channels.remove(&chat_id);
        }
        cx.notify();
    }

    pub(super) fn newsfeed_settings_hidden(&self, cx: &mut Context<Self>) -> AnyElement {
        let (Some(open), Some(session)) = (self.newsfeed.settings.as_ref(), self.session()) else {
            return div().into_any_element();
        };
        let hidden = &session.newsfeed.hidden_channels;
        let theme = cx.theme();
        let (muted, danger, hover) = (theme.muted_foreground, theme.danger, theme.accent);
        let line = |id: &'static str, text: String, color: Hsla| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .test_support()
                .role(Role::Label)
                .aria_label(text.clone())
                .px_1()
                .text_sm()
                .text_color(color)
                .child(text)
        };
        let mut page = div()
            .id("newsfeed-settings-hidden-page")
            .debug_selector(|| "newsfeed-settings-hidden-page".into())
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&open.search).cleanable(true));
        if let Some(why) = hidden.note.line() {
            page = page.child(line("newsfeed-hidden-refused", why.to_string(), danger));
        }
        let roots = self.media_display_roots();
        let list = hidden.list.data();
        for chat in list.into_iter().flat_map(|list| &list.chats) {
            let chat_id = chat.chat_id;
            let known = session.chats.get(&chat_id);
            let title = known
                .map(|chat| chat.title.clone())
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| tr(keys::Q_NEWSFEED_OPEN_CHANNEL).to_string());
            let photo = known
                .and_then(|chat| chat.photo_file_id)
                .and_then(|file| session.media.files.get(&file))
                .and_then(|file| sandboxed_display_path(file.local.path(), &roots));
            let busy = session.newsfeed.chat_hide_in_flight(chat_id);
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id(SharedString::from(format!("newsfeed-hidden-{chat_id}")))
                            .debug_selector(move || format!("newsfeed-hidden-{chat_id}"))
                            .test_support()
                            .role(Role::Button)
                            .aria_label(title.clone())
                            .tab_index(0)
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_3()
                            .px_1()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |row| row.bg(hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_newsfeed_settings(cx);
                                this.close_kit_dialog_if_done(
                                    DialogKind::NewsfeedSettings,
                                    window,
                                    cx,
                                );
                                this.newsfeed_open_chat(ChatId(chat_id), 0, None, window, cx);
                            }))
                            .child(chat_avatar(&title, photo.as_deref(), 32.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .truncate()
                                    .child(crate::ui::bidi_line::name_line(title.clone())),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("newsfeed-unhide-{chat_id}")))
                            .label(tr(keys::NEWS_HIDDEN_CHANNELS_UNHIDE))
                            .accessibility_label(format!(
                                "{} {title}",
                                tr(keys::NEWS_HIDDEN_CHANNELS_UNHIDE)
                            ))
                            .small()
                            .outline()
                            .loading(busy)
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.unhide_newsfeed_channel(chat_id, cx);
                            })),
                    ),
            );
        }
        let loading = hidden.list.shows_loading();
        if let Some(error) = hidden.list.error() {
            page = page
                .child(line("newsfeed-hidden-error", error.to_string(), danger))
                .child(
                    div().flex().child(
                        Button::new("newsfeed-hidden-retry")
                            .label(tr(keys::STORY_UPLOAD_RETRY))
                            .small()
                            .outline()
                            .on_click(cx.listener(|this, _, _, cx| this.retry_hidden_channels(cx))),
                    ),
                );
        } else if loading {
            let text = tr(keys::CONTACTS_LOADING).to_string();
            page = page.child(line("newsfeed-hidden-loading", text, muted));
        } else if list.is_none_or(|list| list.chats.is_empty() && list.next_offset.is_empty()) {
            let text = if hidden.query.is_empty() {
                tr(keys::Q_NEWSFEED_HIDDEN_CHANNELS_EMPTY)
            } else {
                tr(keys::Q_MEDIA_NO_RESULTS)
            };
            page = page.child(line("newsfeed-hidden-empty", text.to_string(), muted));
        }
        page.when(
            !loading
                && hidden.list.error().is_none()
                && list.is_some_and(|list| !list.next_offset.is_empty()),
            |page| {
                page.child(
                    div().flex().justify_center().child(
                        Button::new("newsfeed-hidden-more")
                            .label(tr(keys::Q_OPS_LOAD_MORE))
                            .small()
                            .outline()
                            .on_click(cx.listener(|this, _, _, cx| this.load_more_hidden(cx))),
                    ),
                )
            },
        )
        .into_any_element()
    }

    fn load_more_hidden(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.clients.live.as_mut() {
            let _ = live.driver.fetch_more_newsfeed_hidden_chats();
        }
        cx.notify();
    }

    /// Try Again: the page that failed, or the first when none is held.
    fn retry_hidden_channels(&mut self, cx: &mut Context<Self>) {
        let held = self
            .session()
            .is_some_and(|s| s.newsfeed.hidden_channels.list.data().is_some());
        if held {
            self.load_more_hidden(cx);
        } else {
            self.search_hidden_channels(cx);
        }
    }
}
