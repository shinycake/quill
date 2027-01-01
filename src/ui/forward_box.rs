//! The forward box: a modal chat chooser for the selected messages.
//!
//! Mirrors tdesktop's `ShowForwardMessagesBox` (window/window_peer_menu.cpp):
//! a `PeerListBox` over the window with a search field, Saved Messages first,
//! one row per chat (userpic, name, status line), a check on the userpic of
//! every chosen chat, a comment field that appears once a chat is chosen,
//! and Send / Cancel. The send menu (tdesktop opens it with a right click on
//! Send) holds the forward options, send without sound, schedule, open chat
//! and copy link. See `docs/decisions/forward-box.md`.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::chat_row::{chat_avatar, saved_messages_avatar};
use super::pressable::PressableDiv;
use super::scheduled::ScheduleTarget;
use super::shell::{DialogKind, QuillShell};
use crate::ui::scroll_bar::{BarredList, ScrollBarred as _};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::*;
use gpui_kit::gpui::Size as ItemSize;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::ids::ChatId;
use quill::lang::{keys, tr, tr_with, trn};
use quill::schedule::ScheduleKind;
use quill::share_box::ShareSend;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// tdesktop `boxWideWidth`.
const BOX_WIDTH: f32 = 420.;
/// One row: a 40 px userpic with 6 px above and below (tdesktop
/// `peerListBox` rows are 58 px with a 46 px photo; Quill's denser type
/// scale keeps the same proportions).
pub(super) const ROW_HEIGHT: f32 = 52.;
/// Small destination lists stay eagerly mounted (keeping short-list scrollbar
/// bounds tests simple and O(1) bounded); larger lists virtualize so off-screen
/// chats never build GPUI row trees or sandbox photo paths.
const VIRTUALIZE_THRESHOLD: usize = 24;
const USERPIC: f32 = 40.;
const CHECK: f32 = 20.;
/// At most this many rows show before the list scrolls.
const VISIBLE_ROWS: f32 = 7.;
/// The fewest rows the list keeps in a short window.
const MIN_ROWS: f32 = 3.;
/// Room the title, search, comment and footer take around the list.
const CHROME_HEIGHT: f32 = 400.;
const CHECK_POP: Duration = Duration::from_millis(160);

/// One chat a chooser offers, already resolved for drawing.
pub(super) struct DestRow {
    pub(super) id: ChatId,
    title: String,
    saved: bool,
    photo: Option<PathBuf>,
    status: Option<(String, bool)>,
    checked: bool,
    pub(super) archived: bool,
}

/// What a click on a chooser row does.
#[derive(Clone, Copy)]
pub(super) enum RowPick {
    /// Tick or untick the chat (forward box).
    Toggle,
    /// Take the reply to this chat ("Reply in Another Chat").
    Reply,
    /// Take the reply to the author's pinned top row ("Reply in Another Chat"),
    /// with a distinct element id so it never collides with the same chat in
    /// the main list below.
    ReplyAuthor,
}

fn use_virtual_forward_list(count: usize) -> bool {
    count > VIRTUALIZE_THRESHOLD
}

/// The list height for a window `viewport` tall: up to [`VISIBLE_ROWS`],
/// never fewer than [`MIN_ROWS`].
pub(super) fn list_height(viewport: Pixels) -> Pixels {
    let room = (f32::from(viewport) - CHROME_HEIGHT).max(MIN_ROWS * ROW_HEIGHT);
    px(room.min(VISIBLE_ROWS * ROW_HEIGHT))
}

/// The userpic, with the accent check of a chosen chat on its corner.
fn userpic_with_check(row: &DestRow, cx: &App) -> Div {
    let theme = cx.theme();
    let (primary, on_primary, ring) = (theme.primary, theme.primary_foreground, theme.background);
    let reduce_motion = cx.reduce_motion();
    let pic = if row.saved {
        saved_messages_avatar(USERPIC)
    } else {
        chat_avatar(&row.title, row.photo.as_deref(), USERPIC).into_any_element()
    };
    let id = row.id.0 as u64;
    div()
        .relative()
        .flex_none()
        .size(px(USERPIC))
        .child(pic)
        .when(row.checked, |this| {
            let check = div()
                .absolute()
                .right(px(-3.))
                .bottom(px(-3.))
                .size(px(CHECK))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(ring)
                .bg(primary)
                .child(
                    Icon::new(IconName::Check)
                        .size(px(11.))
                        .text_color(on_primary),
                );
            if reduce_motion {
                return this.child(check);
            }
            this.child(check.with_animation(
                ("forward-check-pop", id),
                Animation::new(CHECK_POP).with_easing(ease_out_quint()),
                |check, t| check.opacity(t).size(px(CHECK * (0.55 + 0.45 * t))),
            ))
        })
}

/// One chat of a chooser: userpic, name and status line.
pub(super) fn chooser_row(
    row: DestRow,
    pick: RowPick,
    cx: &mut Context<QuillApp>,
) -> impl IntoElement {
    let theme = cx.theme();
    let (muted, primary) = (theme.muted_foreground, theme.primary);
    let selected_fill = theme.primary.opacity(0.10);
    let id = row.id;
    let shown_title = if row.saved {
        tr(keys::SAVED_MESSAGES).to_string()
    } else {
        row.title.clone()
    };
    let label = match pick {
        RowPick::Toggle => format!(
            "{shown_title}, {}",
            if row.checked {
                tr(keys::Q_OPS_SELECTED)
            } else {
                tr(keys::Q_OPS_NOT_SELECTED)
            }
        ),
        RowPick::Reply | RowPick::ReplyAuthor => {
            tr_with(keys::FORUM_REPLY_IN, &[("topic", &shown_title)])
        }
    };
    let pic = userpic_with_check(&row, cx);
    // Name and status sit in rows of their own and keep their natural
    // width, so a right-to-left name starts next to the userpic instead of
    // resting against the far edge of the list (`bidi_line::one_line`).
    let name =
        div()
            .flex()
            .min_w_0()
            .child(div().min_w_0().truncate().text_sm().font_medium().child(
                super::emoji_sprites::one_line(&shown_title, px(14.)).unwrap_or_else(|| {
                    super::bidi_line::one_line_plain(shown_title.clone()).into_any_element()
                }),
            ));
    let status = row.status.map(|(line, online)| {
        div().flex().min_w_0().child(
            div()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(if online { primary } else { muted })
                .child(super::bidi_line::one_line_plain(line)),
        )
    });
    div()
        .id((
            match pick {
                RowPick::Toggle => "forward-dest",
                RowPick::Reply => "reply-dest",
                RowPick::ReplyAuthor => "reply-author-dest",
            },
            id.0 as u64,
        ))
        .debug_selector(move || format!("chooser-row-{}", id.0))
        .w_full()
        .overflow_hidden()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .h(px(ROW_HEIGHT))
        .px_2()
        .rounded_md()
        .role(gpui_kit::Role::Button)
        .a11y_tag(quill::agent::ui_driver::redact::chat_tag(id.0))
        .aria_label(label)
        .tab_index(0)
        .when(row.checked, |this| this.bg(selected_fill))
        .pressable(cx.theme())
        .on_click(cx.listener(move |this, _, window, cx| match pick {
            RowPick::Toggle => this.toggle_share_destination(id, window, cx),
            RowPick::Reply | RowPick::ReplyAuthor => {
                this.choose_reply_chat(id, window, cx);
                this.close_kit_dialog_if_done(DialogKind::ReplyElsewhere, window, cx);
            }
        }))
        .child(pic)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(name)
                .children(status),
        )
        .when(row.archived, |this| {
            this.child(
                div()
                    .flex_none()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .bg(theme.foreground.opacity(0.08))
                    .text_xs()
                    .text_color(muted)
                    .child(tr(keys::FILTERS_TYPE_NO_ARCHIVED)),
            )
        })
}

impl QuillApp {
    /// The chooser's search field with its magnifier.
    pub(super) fn chooser_search(&self, label: &'static str, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        div()
            .relative()
            .flex()
            .items_center()
            .child(crate::ui::chrome::list_parts::search_field(
                Textarea::new(&self.share.search_input)
                    .aria_label(label)
                    .w_full()
                    .pl(px(30.))
                    .h(px(36.))
                    .center_line(true),
                &self.shape(),
                cx.theme(),
            ))
            .child(
                div()
                    .absolute()
                    .left(px(10.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(Icon::new(IconName::Search).size(px(14.)).text_color(muted)),
            )
    }

    /// Lightweight destination ids for the typed query, in display order.
    pub(super) fn chooser_chat_ids(&self, query: &str) -> Vec<ChatId> {
        self.chooser_chat_ids_in_folder(query, None)
    }

    /// Lightweight destination ids for the typed query within `folder`
    /// (`None` = `All`, including Main and Archive), without allocating titles,
    /// status strings, or sandboxed photo paths for off-screen rows.
    pub(super) fn chooser_chat_ids_in_folder(
        &self,
        query: &str,
        folder: Option<i32>,
    ) -> Vec<ChatId> {
        let Some(session) = self.window_session() else {
            return Vec::new();
        };
        session
            .share_destinations_in_folder(query, folder)
            .into_iter()
            .map(|chat| chat.id)
            .collect()
    }

    /// O(1) membership check equivalent to `self.chooser_rows("").any(|r| r.id == id)`.
    pub(super) fn is_shareable_chat(&self, id: ChatId) -> bool {
        let Some(session) = self.window_session() else {
            return false;
        };
        let Some(chat) = session.chats.get(&id.0) else {
            return false;
        };
        quill::state::Session::can_share_to(chat)
            && (chat.in_main_list() || chat.in_archive() || session.is_saved_messages(chat.id))
    }

    /// Resolve one chat into a drawable [`DestRow`] using precomputed media roots.
    pub(super) fn dest_row_for_chat(&self, id: ChatId, roots: &[PathBuf]) -> Option<DestRow> {
        let session = self.window_session()?;
        let chat = session.chats.get(&id.0)?;
        Some(DestRow {
            id: chat.id,
            title: chat.title.clone(),
            saved: session.is_saved_messages(chat.id),
            photo: session
                .chat_photo_path(chat.id)
                .and_then(|path| quill::local_path::sandboxed_display_path(path, roots)),
            status: self
                .ticked_topic_name(chat.id)
                .map(|topic| (topic, false))
                .or_else(|| session.share_row_status(chat)),
            checked: self.share.is_ticked(chat.id),
            archived: chat.in_archive()
                && !chat.in_main_list()
                && !session.is_saved_messages(chat.id),
        })
    }

    /// The chats a chooser lists for the typed query, ready to draw.
    #[cfg(test)]
    pub(super) fn chooser_rows(&self, query: &str) -> Vec<DestRow> {
        self.chooser_rows_in_folder(query, None)
    }

    /// The chats a chooser lists for the typed query within `folder`
    /// (`None` = `All`, including Main and Archive), ready to draw.
    #[cfg(test)]
    pub(super) fn chooser_rows_in_folder(&self, query: &str, folder: Option<i32>) -> Vec<DestRow> {
        let roots = self.media_display_roots();
        self.chooser_chat_ids_in_folder(query, folder)
            .into_iter()
            .filter_map(|id| self.dest_row_for_chat(id, &roots))
            .collect()
    }

    /// Horizontal folder filter strip (`All` + user folders) when the
    /// account has at least one chat folder.
    fn forward_folder_tabs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let folders: Vec<(i32, String)> = self
            .window_session()
            .map(|s| {
                s.chat_list
                    .chat_folders
                    .iter()
                    .map(|f| (f.id, f.name.clone()))
                    .collect()
            })
            .filter(|list: &Vec<(i32, String)>| !list.is_empty())?;
        let active = self.active_forward_folder();
        let selected = active
            .and_then(|id| {
                folders
                    .iter()
                    .position(|(fid, _)| *fid == id)
                    .map(|ix| ix + 1)
            })
            .unwrap_or(0);
        let mut tabs = Vec::with_capacity(folders.len() + 1);
        tabs.push(Tab::new().label(tr(keys::FILTERS_ALL_SHORT)));
        let mut ids: Vec<Option<i32>> = Vec::with_capacity(folders.len() + 1);
        ids.push(None);
        for (fid, name) in folders {
            tabs.push(Tab::new().label(name));
            ids.push(Some(fid));
        }
        let weak = cx.weak_entity();
        let bar = TabBar::new("forward-folder-tabs")
            .children(tabs)
            .selected_index(selected);
        let bar = super::chrome::list_parts::folder_tabs(bar, &self.shape())
            .with_size(self.control_size())
            .max_width(px(140.))
            .track_scroll(&self.share.folder_scroll)
            .w_full()
            .on_click(move |ix, _window, cx| {
                if let Some(folder) = ids.get(*ix).copied() {
                    let _ = weak.update(cx, |this, cx| {
                        this.select_forward_folder(folder, cx);
                    });
                }
            });
        Some(
            div()
                .id("forward-folder-tabs-strip")
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .child(bar)
                .into_any_element(),
        )
    }

    /// The scrollable destination list: virtualized when large so only the
    /// visible window resolves `DestRow` and GPUI elements.
    fn forward_dest_list(
        &self,
        ids: Vec<ChatId>,
        viewport: Pixels,
        searching: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let height = list_height(viewport);
        if ids.is_empty() {
            return div()
                .id("forward-dest-list")
                .debug_selector(|| "forward-dest-list".into())
                .flex()
                .flex_col()
                .h(height)
                .overflow_y_scroll()
                .with_scrollbar()
                .child(
                    div()
                        .size_full()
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
        if !use_virtual_forward_list(ids.len()) {
            let roots = self.media_display_roots();
            let mut list = div()
                .id("forward-dest-list")
                .debug_selector(|| "forward-dest-list".into())
                .flex()
                .flex_col()
                .h(height)
                .overflow_y_scroll()
                .with_scrollbar();
            for id in ids {
                if let Some(row) = self.dest_row_for_chat(id, &roots) {
                    list = list.child(chooser_row(row, RowPick::Toggle, cx));
                }
            }
            return list.into_any_element();
        }
        let sizes: Rc<Vec<ItemSize<Pixels>>> =
            Rc::new(vec![ItemSize::new(px(0.), px(ROW_HEIGHT)); ids.len()]);
        let ids = Rc::new(ids);
        let list = BarredList {
            id: "forward-dest-scroll",
            list: v_virtual_list(
                cx.entity(),
                "forward-dest-vlist",
                sizes,
                move |this: &mut QuillApp, range, _window, cx| {
                    let Some(slice) = ids.get(range) else {
                        return Vec::new();
                    };
                    let roots = this.media_display_roots();
                    slice
                        .iter()
                        .map(|&id| match this.dest_row_for_chat(id, &roots) {
                            Some(row) => chooser_row(row, RowPick::Toggle, cx).into_any_element(),
                            None => div().w_full().h(px(ROW_HEIGHT)).into_any_element(),
                        })
                        .collect()
                },
            )
            .size_full(),
        };
        div()
            .id("forward-dest-list")
            .debug_selector(|| "forward-dest-list".into())
            .w_full()
            .h(height)
            .child(list)
            .into_any_element()
    }

    /// The search field with its magnifier, the list, and the comment
    /// field once a chat is chosen.
    fn forward_box_body(&self, viewport: Pixels, cx: &mut Context<Self>) -> AnyElement {
        if self
            .chat_ui
            .schedule_picker
            .as_ref()
            .is_some_and(|picker| picker.target == ScheduleTarget::Share)
        {
            // Schedule is a step of the box, not a second dialog over it.
            return self.schedule_popup(cx);
        }
        if let Some(chat_id) = self.forward_topic_step() {
            return self.forward_topic_body(chat_id, cx);
        }
        let query = self.share.search_input.read(cx).value().to_string();
        let folder = self.active_forward_folder();
        let ids = self.chooser_chat_ids_in_folder(&query, folder);
        let searching = self
            .window_session()
            .is_some_and(|s| s.messages.share_search.is_searching());
        let search = self.chooser_search(tr(keys::Q_OPS_SEARCH_FORWARDING_DESTINATIONS), cx);
        let list = self.forward_dest_list(ids, viewport, searching, cx);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(self.forward_box_preview(cx))
            .children(self.story_repost_row(cx))
            .child(search)
            .children(self.forward_folder_tabs(cx))
            .child(list)
            .when(self.share.tick_count() > 0, |this| {
                this.child(
                    Textarea::new(&self.share.comment_input)
                        .aria_label(tr(keys::Q_OPS_COMMENT))
                        .w_full(),
                )
            })
            .into_any_element()
    }

    /// Who is chosen, the send menu, Cancel and Send.
    fn forward_box_footer(&self, owner: WeakEntity<Self>, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.share.tick_count();
        let summary = match selected {
            0 => tr(keys::Q_OPS_CHOOSE_ONE_OR_MORE_CHATS).to_string(),
            1 => tr(keys::Q_OPS_1_CHAT_SELECTED).to_string(),
            n => trn(keys::Q_OPS_CHATS_SELECTED, n),
        };
        let menu = self.forward_box_menu(owner);
        div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary),
            )
            .child(menu)
            .child(
                Button::new("forward-box-cancel")
                    .label(tr(keys::CANCEL))
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_forward_picker(window, cx);
                        this.close_kit_dialog_if_done(DialogKind::ForwardBox, window, cx);
                    })),
            )
            .child(
                Button::new("share-send")
                    .label(tr(keys::SHARE_CONFIRM))
                    .primary()
                    .disabled(selected == 0)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.submit_share(ShareSend::Normal, window, cx);
                        this.close_kit_dialog_if_done(DialogKind::ForwardBox, window, cx);
                    })),
            )
            .into_any_element()
    }

    /// tdesktop's send menu on the Send button: forward options, then the
    /// send variants, then the box's other ways out.
    fn forward_box_menu(&self, owner: WeakEntity<Self>) -> impl IntoElement {
        let draft = self.forward_draft();
        let multiple = draft.as_ref().is_some_and(|d| d.count() > 1);
        let send_copy = self.share.forward.draft().is_some_and(|d| d.send_copy);
        let remove_caption = self.share.forward.draft().is_some_and(|d| d.remove_caption);
        let selected = self.share.tick_count();
        let single_saved = self
            .share
            .single_tick()
            .and_then(|id| self.window_session().map(|s| s.is_saved_messages(id)))
            .unwrap_or(false);
        let schedule_label = match ScheduleKind::for_saved_messages(single_saved) {
            ScheduleKind::Reminder => tr(keys::Q_OPS_REMIND_ME),
            ScheduleKind::Schedule => tr(keys::Q_OPS_SCHEDULE),
        };
        let can_link =
            draft.as_ref().is_some_and(|d| d.count() == 1) && self.window_client().is_some();
        let hide_names = if multiple {
            tr(keys::Q_OPS_HIDE_SENDER_NAMES)
        } else {
            tr(keys::Q_OPS_HIDE_SENDER_NAME)
        };
        let hide_captions = if multiple {
            tr(keys::Q_OPS_HIDE_CAPTIONS)
        } else {
            tr(keys::Q_OPS_HIDE_CAPTION)
        };
        Button::new("forward-box-more")
            .icon(IconName::EllipsisVertical)
            .ghost()
            .tooltip(tr(keys::Q_MEDIA_MORE))
            .accessibility_label(tr(keys::Q_MEDIA_MORE))
            .dropdown_menu(move |menu, _, _| {
                let act = |owner: &WeakEntity<QuillApp>,
                           run: fn(&mut QuillApp, &mut Window, &mut Context<QuillApp>)| {
                    let owner = owner.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        let _ = owner.update(cx, |this, cx| run(this, window, cx));
                    }
                };
                let mut menu = menu
                    .item(
                        PopupMenuItem::new(hide_names)
                            .checked(send_copy)
                            .on_click(act(&owner, |this, _, cx| {
                                this.set_forward_send_copy(
                                    !this.share.forward.draft().is_some_and(|d| d.send_copy),
                                    cx,
                                );
                            })),
                    )
                    .item(
                        PopupMenuItem::new(hide_captions)
                            .checked(remove_caption)
                            .disabled(!send_copy)
                            .on_click(act(&owner, |this, _, cx| {
                                this.toggle_forward_remove_caption(cx);
                            })),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new(tr(keys::Q_OPS_SEND_WITHOUT_SOUND))
                            .disabled(selected == 0)
                            .on_click(act(&owner, |this, window, cx| {
                                this.submit_share(ShareSend::Silent, window, cx);
                                this.close_kit_dialog_if_done(DialogKind::ForwardBox, window, cx);
                            })),
                    )
                    .item(
                        PopupMenuItem::new(schedule_label)
                            .disabled(selected == 0)
                            .on_click(act(&owner, |this, window, cx| {
                                this.open_schedule_picker(ScheduleTarget::Share, window, cx);
                            })),
                    )
                    .item(
                        PopupMenuItem::new(tr(keys::Q_OPS_OPEN_CHAT))
                            .disabled(selected != 1)
                            .on_click(act(&owner, |this, window, cx| {
                                this.share_continue_in_chat(window, cx);
                                this.close_kit_dialog_if_done(DialogKind::ForwardBox, window, cx);
                            })),
                    );
                if can_link {
                    menu = menu.separator().item(
                        PopupMenuItem::new(tr(keys::CONTEXT_COPY_LINK)).on_click(act(
                            &owner,
                            |this, _, cx| {
                                this.share_copy_link(cx);
                            },
                        )),
                    );
                }
                menu
            })
    }

    pub(super) fn build_forward_box_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let on_close =
            QuillShell::on_close_kind(app, shell, DialogKind::ForwardBox, |this, window, cx| {
                this.close_forward_picker(window, cx);
            });
        let owner = app.downgrade();
        let scheduling = app
            .read(cx)
            .chat_ui
            .schedule_picker
            .as_ref()
            .is_some_and(|picker| picker.target == ScheduleTarget::Share);
        // Asking for a topic, nothing may act on the chats already ticked.
        let asking = app.read(cx).forward_topic_step().is_some();
        let footer = (!scheduling && !asking)
            .then(|| app.update(cx, |this, cx| this.forward_box_footer(owner.clone(), cx)));
        let body_app = app.clone();
        let cancel_app = app.clone();
        let dialog = dialog
            .overlay(true)
            .w(px(BOX_WIDTH))
            .title(crate::ui::shell::dialog_title(tr(keys::Q_OPS_FORWARD_TO)))
            .content(move |content, window, cx| {
                let viewport = window.viewport_size().height;
                let body = body_app.update(cx, |this, cx| {
                    if this.share.forward.take_first_draw() {
                        let search = this.share.search_input.clone();
                        window.defer(cx, move |window, cx| {
                            search.update(cx, |input, cx| input.focus(window, cx));
                        });
                    }
                    this.forward_box_body(viewport, cx)
                });
                content.child(body)
            });
        let dialog = match footer {
            Some(footer) => dialog.footer(footer),
            None => dialog,
        };
        // Escape steps back from the topic list and keeps the box; the close
        // button and the backdrop still close it. The kit sends all three
        // here, so the last input tells them apart.
        dialog
            .on_cancel(move |_, window, cx| {
                if !window.last_input_was_keyboard() {
                    return true;
                }
                cancel_app.update(cx, |this, cx| {
                    let asking = this.forward_topic_step().is_some();
                    if asking {
                        this.leave_forward_topic_step(window, cx);
                    }
                    !asking
                })
            })
            .on_close(on_close)
    }
}

crate::ui::shell::register_dialogs! {
    /// The forward box over the window (tdesktop `ShowForwardMessagesBox`).
    ForwardBox => DialogSpec::new(
        2930,
        |app| app.share.forward.picker_open() && app.forward_draft().is_some(),
        QuillApp::build_forward_box_dialog,
    )
    .per_window()
    .close(|app, window, cx| app.close_forward_picker(window, cx)),
}

#[cfg(test)]
mod tests {
    use super::{VIRTUALIZE_THRESHOLD, list_height, use_virtual_forward_list};
    use gpui_kit::px;

    #[test]
    fn the_list_shows_seven_rows_and_keeps_three_in_a_short_window() {
        assert_eq!(list_height(px(1000.)), px(364.));
        assert_eq!(list_height(px(300.)), px(156.));
    }

    #[test]
    fn forward_list_virtualizes_above_threshold() {
        assert!(!use_virtual_forward_list(0));
        assert!(!use_virtual_forward_list(12));
        assert!(!use_virtual_forward_list(VIRTUALIZE_THRESHOLD));
        assert!(use_virtual_forward_list(VIRTUALIZE_THRESHOLD + 1));
        assert!(use_virtual_forward_list(1_000));
    }
}
