//! "Reply in Another Chat": a modal chat chooser for the composer's reply
//! (tdesktop `ShowReplyToChatBox`, window/window_peer_menu.cpp). The
//! message's author comes first when the message is from a group, then the
//! chat list; one click takes the reply to that chat. Rows and search are the
//! forward box's (`forward_box`). See `docs/decisions/codex-reply-elsewhere.md`.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::forward_box::{ROW_HEIGHT, RowPick, chooser_row, list_height};
use super::shell::{DialogKind, QuillShell};
use crate::ui::scroll_bar::BarredList;
use gpui_kit::component::button::*;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::*;
use gpui_kit::gpui::Size as ItemSize;
use gpui_kit::*;
use quill::agent::ui_driver::redact;
use quill::ids::ChatId;
use quill::lang::{keys, tr};
use quill::telegram::envelope::{ChatKind, MessageSender};
use std::rc::Rc;

/// tdesktop `boxWideWidth`, as the forward box.
const BOX_WIDTH: f32 = 420.;
/// Minimum height of the compact "Message author" / "Chats" section headings
/// inside the virtualized destination list.
const SECTION_LABEL_HEIGHT: f32 = 24.;

/// Derive single-line section heading height from the active root font size
/// (`rem`) so larger text scales never clip or overlap adjacent virtual rows.
fn section_label_height(font_size: Pixels) -> f32 {
    let rem = f32::from(font_size).max(12.);
    (rem * 1.25 + 6.).ceil().max(SECTION_LABEL_HEIGHT)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReplyListRow {
    Section(&'static str),
    Author(ChatId),
    Dest(ChatId),
    Empty(bool),
}

impl ReplyListRow {
    fn height(self, section_height: f32) -> f32 {
        match self {
            Self::Section(_) => section_height,
            Self::Author(_) | Self::Dest(_) | Self::Empty(_) => ROW_HEIGHT,
        }
    }
}

fn build_reply_list_rows(
    author: Option<ChatId>,
    dest_ids: &[ChatId],
    searching: bool,
) -> Vec<ReplyListRow> {
    let mut rows = Vec::with_capacity(dest_ids.len() + if author.is_some() { 4 } else { 0 });
    if let Some(author_id) = author {
        rows.push(ReplyListRow::Section(tr(keys::REPLY_IN_AUTHOR)));
        rows.push(ReplyListRow::Author(author_id));
        rows.push(ReplyListRow::Section(tr(keys::REPLY_IN_CHATS_LIST)));
        if dest_ids.is_empty() {
            rows.push(ReplyListRow::Empty(searching));
            return rows;
        }
    }
    rows.extend(dest_ids.iter().copied().map(ReplyListRow::Dest));
    rows
}

fn section_label(text: &'static str, height: f32, cx: &App) -> Div {
    div()
        .w_full()
        .h(px(height))
        .overflow_hidden()
        .flex()
        .items_center()
        .px_2()
        .pt_1()
        .child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .whitespace_nowrap()
                .text_xs()
                .font_semibold()
                .text_color(cx.theme().muted_foreground)
                .child(text),
        )
}

impl QuillApp {
    /// The author of the replied-to message, when they have a chat of their
    /// own to answer in that the chooser can list.
    fn reply_author_chat(&self) -> Option<ChatId> {
        let reply = self.chat_ui.reply()?;
        let session = self.window_session()?;
        let message = session.loaded_message(reply.chat_id, reply.message_id)?;
        let MessageSender::User { user_id } = message.sender? else {
            return None;
        };
        let chat = session.chats.get(&user_id)?;
        (chat.id != reply.chat_id && !matches!(chat.kind, ChatKind::Secret { .. }))
            .then_some(chat.id)
    }

    fn reply_elsewhere_list(
        &self,
        author: Option<ChatId>,
        dest_ids: Vec<ChatId>,
        viewport: Pixels,
        searching: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let height = list_height(viewport);
        if author.is_none() && dest_ids.is_empty() {
            return div()
                .id("reply-dest-list")
                .flex()
                .flex_col()
                .h(height)
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .text_color(muted)
                        .child(if searching {
                            tr(keys::Q_OPS_SEARCHING)
                        } else {
                            tr(keys::Q_OPS_NO_MATCHING_CHATS)
                        }),
                )
                .into_any_element();
        }
        let section_h = section_label_height(cx.theme().font_size);
        let entries = build_reply_list_rows(author, &dest_ids, searching);
        let sizes: Rc<Vec<ItemSize<Pixels>>> = Rc::new(
            entries
                .iter()
                .map(|entry| ItemSize::new(px(0.), px(entry.height(section_h))))
                .collect(),
        );
        let entries = Rc::new(entries);
        let list = BarredList {
            id: "reply-dest-scroll",
            list: v_virtual_list(
                cx.entity(),
                "reply-dest-vlist",
                sizes,
                move |this: &mut QuillApp, range, _window, cx| {
                    let Some(slice) = entries.get(range) else {
                        return Vec::new();
                    };
                    let roots = this.media_display_roots();
                    let muted = cx.theme().muted_foreground;
                    slice
                        .iter()
                        .copied()
                        .map(|entry| match entry {
                            ReplyListRow::Section(text) => {
                                section_label(text, section_h, cx).into_any_element()
                            }
                            ReplyListRow::Author(id) => match this.dest_row_for_chat(id, &roots) {
                                Some(row) => {
                                    chooser_row(row, RowPick::ReplyAuthor, cx).into_any_element()
                                }
                                None => div().w_full().h(px(ROW_HEIGHT)).into_any_element(),
                            },
                            ReplyListRow::Dest(id) => match this.dest_row_for_chat(id, &roots) {
                                Some(row) => {
                                    chooser_row(row, RowPick::Reply, cx).into_any_element()
                                }
                                None => div().w_full().h(px(ROW_HEIGHT)).into_any_element(),
                            },
                            ReplyListRow::Empty(is_searching) => div()
                                .w_full()
                                .h(px(ROW_HEIGHT))
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_sm()
                                .text_color(muted)
                                .child(if is_searching {
                                    tr(keys::Q_OPS_SEARCHING)
                                } else {
                                    tr(keys::Q_OPS_NO_MATCHING_CHATS)
                                })
                                .into_any_element(),
                        })
                        .collect()
                },
            )
            .size_full(),
        };
        div()
            .id("reply-dest-list")
            .w_full()
            .h(height)
            .child(list)
            .into_any_element()
    }

    fn reply_elsewhere_body(&self, viewport: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let query = self.share.search_input.read(cx).value().to_string();
        let searching = self
            .window_session()
            .is_some_and(|s| s.messages.share_search.is_searching());
        let secret = |id: ChatId| {
            self.window_session().is_some_and(|s| {
                s.chats
                    .get(&id.0)
                    .is_some_and(|chat| matches!(chat.kind, ChatKind::Secret { .. }))
            })
        };
        let author = query
            .trim()
            .is_empty()
            .then(|| self.reply_author_chat())
            .flatten()
            .filter(|&id| self.is_shareable_chat(id));
        let dest_ids: Vec<ChatId> = self
            .chooser_chat_ids(&query)
            .into_iter()
            .filter(|&id| !secret(id))
            .collect();
        let list = self.reply_elsewhere_list(author, dest_ids, viewport, searching, cx);
        // The chooser lists chats, so it is a list to the UI driver: only
        // the tagged rows of granted chats and the search survive the
        // granted scope (`redact::LIST`, `redact::CONTROLS`).
        div()
            .id("reply-elsewhere")
            .role(gpui_kit::Role::Group)
            .a11y_tag(redact::LIST)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("reply-elsewhere-controls")
                    .role(gpui_kit::Role::Group)
                    .a11y_tag(redact::CONTROLS)
                    .child(self.chooser_search(tr(keys::Q_OPS_SEARCH_CHATS), cx)),
            )
            .child(list)
            .into_any_element()
    }

    pub(super) fn build_reply_elsewhere_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        _cx: &mut App,
    ) -> Dialog {
        let on_close = QuillShell::on_close_kind(
            app,
            shell,
            DialogKind::ReplyElsewhere,
            |this, window, cx| {
                this.close_reply_panels(window, cx);
            },
        );
        let body_app = app.clone();
        let cancel_app = app.downgrade();
        dialog
            .overlay(true)
            .w(px(BOX_WIDTH))
            .title(crate::ui::shell::dialog_title(tr(
                keys::REPLY_IN_ANOTHER_TITLE,
            )))
            .content(move |content, window, cx| {
                let viewport = window.viewport_size().height;
                let body = body_app.update(cx, |this, cx| {
                    if this.chat_ui.take_chooser_first_draw() {
                        let search = this.share.search_input.clone();
                        window.defer(cx, move |window, cx| {
                            search.update(cx, |input, cx| input.focus(window, cx));
                        });
                    }
                    this.reply_elsewhere_body(viewport, cx)
                });
                content.child(body)
            })
            .footer(
                div().flex().justify_end().w_full().child(
                    Button::new("reply-elsewhere-cancel")
                        .label(tr(keys::CANCEL))
                        .ghost()
                        .on_click(move |_, window, cx| {
                            let _ = cancel_app.update(cx, |this, cx| {
                                this.close_reply_panels(window, cx);
                                this.close_kit_dialog_if_done(
                                    DialogKind::ReplyElsewhere,
                                    window,
                                    cx,
                                );
                            });
                        }),
                ),
            )
            .on_close(on_close)
    }
}

crate::ui::shell::register_dialogs! {
    /// "Reply in Another Chat" over the window (tdesktop `ShowReplyToChatBox`).
    ReplyElsewhere => DialogSpec::new(
        2931,
        |app| app.reply_chooser_open(),
        QuillApp::build_reply_elsewhere_dialog,
    )
    .per_window()
    .close(|app, window, cx| app.close_reply_panels(window, cx)),
}

#[cfg(test)]
mod tests {
    use super::{
        ROW_HEIGHT, ReplyListRow, SECTION_LABEL_HEIGHT, build_reply_list_rows, section_label_height,
    };
    use gpui_kit::px;
    use quill::ids::ChatId;
    use quill::lang::{keys, tr};

    #[test]
    fn builds_flat_list_without_author() {
        let section_h = section_label_height(px(16.));
        let rows = build_reply_list_rows(None, &[ChatId(10), ChatId(20)], false);
        assert_eq!(
            rows,
            vec![
                ReplyListRow::Dest(ChatId(10)),
                ReplyListRow::Dest(ChatId(20))
            ]
        );
        assert_eq!(rows.first().map(|r| r.height(section_h)), Some(ROW_HEIGHT));
    }

    #[test]
    fn prepends_author_and_section_headings() {
        let section_h = section_label_height(px(16.));
        let rows = build_reply_list_rows(Some(ChatId(7)), &[ChatId(10), ChatId(20)], false);
        assert_eq!(
            rows,
            vec![
                ReplyListRow::Section(tr(keys::REPLY_IN_AUTHOR)),
                ReplyListRow::Author(ChatId(7)),
                ReplyListRow::Section(tr(keys::REPLY_IN_CHATS_LIST)),
                ReplyListRow::Dest(ChatId(10)),
                ReplyListRow::Dest(ChatId(20)),
            ]
        );
        assert_eq!(rows.first().map(|r| r.height(section_h)), Some(section_h));
        assert_eq!(rows.get(1).map(|r| r.height(section_h)), Some(ROW_HEIGHT));
        assert!(section_label_height(px(24.)) > section_label_height(px(16.)));
        assert!(section_label_height(px(12.)) >= SECTION_LABEL_HEIGHT);
    }

    #[test]
    fn preserves_empty_placeholder_below_author() {
        let rows = build_reply_list_rows(Some(ChatId(7)), &[], true);
        assert_eq!(
            rows,
            vec![
                ReplyListRow::Section(tr(keys::REPLY_IN_AUTHOR)),
                ReplyListRow::Author(ChatId(7)),
                ReplyListRow::Section(tr(keys::REPLY_IN_CHATS_LIST)),
                ReplyListRow::Empty(true),
            ]
        );
    }
}
