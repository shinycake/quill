//! The folder editor's "Included chats" / "Excluded chats" sections and the
//! chat picker with search (tdesktop `boxes/filters/edit_filter_box.cpp`
//! and `edit_filter_chats_list.cpp`).
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::chat_row::{chat_avatar, saved_messages_avatar};
use crate::ui::scroll_bar::BarredList;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::*;
use gpui_kit::gpui::Size as ItemSize;
use gpui_kit::*;
use quill::folder_limits::FolderLimitKind;
use quill::folder_picker::{PickerMode, chats_count_text, filter_chats, may_tick, picker_counter};
use quill::lang::{keys, tr, tr_with};
use quill::local_path::sandboxed_display_path;
use std::path::PathBuf;
use std::rc::Rc;

const AVATAR: f32 = 30.;
/// Tallest viewport for the virtualized picker list before it scrolls.
const PICKER_MAX_HEIGHT: f32 = 300.;

/// Derive single-line picker row height from the active root font size (`rem`)
/// and avatar diameter so larger text scales never clip or overlap.
fn folder_picker_row_height(font_size: Pixels) -> f32 {
    let rem = f32::from(font_size).max(12.);
    let text_line = (rem * 0.875 * 1.25).ceil();
    (AVATAR.max(text_line) + 8.).ceil()
}

fn folder_picker_list_height(row_count: usize, row_height: f32) -> Pixels {
    px((row_count as f32 * row_height).min(PICKER_MAX_HEIGHT))
}

impl QuillApp {
    /// Every chat the picker can offer, A to Z.
    fn folder_picker_chats(&self) -> Vec<(i64, String)> {
        let mut chats: Vec<(i64, String)> = self
            .window_session()
            .map(|s| {
                s.chats
                    .values()
                    .map(|c| (c.id.0, s.chat_display_title(c)))
                    .collect()
            })
            .unwrap_or_default();
        chats.sort_by_key(|a| a.1.to_lowercase());
        chats
    }

    fn folder_chat_limit(&self, mode: PickerMode) -> i32 {
        let kind = match mode {
            PickerMode::Include => FolderLimitKind::ChatsIncluded,
            PickerMode::Exclude => FolderLimitKind::ChatsExcluded,
        };
        self.window_session().map_or(0, |s| {
            s.chat_list.folder_limits.current(kind, s.my_is_premium())
        })
    }

    fn folder_chat_title(&self, chat_id: i64) -> String {
        self.window_session()
            .and_then(|s| s.chats.get(&chat_id).map(|c| s.chat_display_title(c)))
            .unwrap_or_else(|| tr_with(keys::Q_CHATLIST_CHAT, &[("id", &chat_id.to_string())]))
    }

    fn folder_avatar_with_roots(&self, chat_id: i64, title: &str, roots: &[PathBuf]) -> AnyElement {
        if self
            .window_session()
            .is_some_and(|s| s.is_saved_messages(quill::ids::ChatId(chat_id)))
        {
            return saved_messages_avatar(AVATAR);
        }
        let photo = self
            .window_session()
            .and_then(|s| s.chat_photo_path(quill::ids::ChatId(chat_id)))
            .and_then(|path| sandboxed_display_path(path, roots));
        chat_avatar(title, photo.as_deref(), AVATAR).into_any_element()
    }

    /// One list of the editor: title with its "N chats" counter, what it
    /// does, the chosen chats (each can be removed) and the add button.
    pub(super) fn folder_chat_section(
        &self,
        mode: PickerMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(dialog) = self.folders.editor.as_ref() else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let chosen: Vec<i64> = {
            let set = match mode {
                PickerMode::Include => &dialog.editor.included,
                PickerMode::Exclude => &dialog.editor.excluded,
            };
            let mut ids: Vec<i64> = set.iter().copied().collect();
            ids.sort_unstable();
            ids
        };
        let roots = self.media_display_roots();
        let key = match mode {
            PickerMode::Include => "include",
            PickerMode::Exclude => "exclude",
        };
        let mut section = div()
            .id(format!("folder-section-{key}"))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(muted)
                            .child(mode.section_title()),
                    )
                    .child(
                        div()
                            .id(format!("folder-count-{key}"))
                            .text_xs()
                            .text_color(muted)
                            .child(chats_count_text(chosen.len())),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(mode.about()));
        for chat_id in chosen {
            let title = self.folder_chat_title(chat_id);
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .py_0p5()
                    .child(self.folder_avatar_with_roots(chat_id, &title, &roots))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .truncate()
                            .child(super::bidi_line::name_line(title.clone())),
                    )
                    .child(
                        Button::new((
                            if mode == PickerMode::Include {
                                "folder-include-remove"
                            } else {
                                "folder-exclude-remove"
                            },
                            chat_id as u64,
                        ))
                        .icon(IconName::X)
                        .ghost()
                        .tooltip(tr(keys::FILTERS_REMOVE_YES))
                        .accessibility_label(tr_with(
                            keys::Q_CHATLIST_REMOVE,
                            &[("title", &title.to_string())],
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(dialog) = this.folders.editor.as_mut() {
                                match mode {
                                    PickerMode::Include => dialog.editor.included.remove(&chat_id),
                                    PickerMode::Exclude => dialog.editor.excluded.remove(&chat_id),
                                };
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        section
            .child(
                Button::new(format!("folder-add-{key}"))
                    .label(mode.add_label())
                    .icon(IconName::Plus)
                    .ghost()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(dialog) = this.folders.editor.as_mut() {
                            dialog.picker = Some(mode);
                            dialog.picker_search.update(cx, |input, cx| {
                                input.set_value("", window, cx);
                            });
                        }
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// The picker: title with "N / limit", a search field and the chats
    /// with checkboxes. Ticking past the limit opens the limit box.
    pub(super) fn folder_chat_picker(
        &self,
        mode: PickerMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(dialog) = self.folders.editor.as_ref() else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let limit = self.folder_chat_limit(mode);
        let selected_count = match mode {
            PickerMode::Include => dialog.editor.included.len() + dialog.editor.pinned.len(),
            PickerMode::Exclude => dialog.editor.excluded.len(),
        };
        let query = dialog.picker_search.read(cx).value().to_string();
        let rows = filter_chats(&self.folder_picker_chats(), &query);
        let key = match mode {
            PickerMode::Include => "include",
            PickerMode::Exclude => "exclude",
        };
        let list: AnyElement = if rows.is_empty() {
            div()
                .id(format!("folder-picker-list-{key}"))
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("folder-picker-empty")
                        .py_3()
                        .text_sm()
                        .text_color(muted)
                        .child(tr(keys::Q_CHATLIST_NO_CHATS_FOUND)),
                )
                .into_any_element()
        } else {
            let row_h = folder_picker_row_height(cx.theme().font_size);
            let list_height = folder_picker_list_height(rows.len(), row_h);
            let sizes: Rc<Vec<ItemSize<Pixels>>> =
                Rc::new(vec![ItemSize::new(px(0.), px(row_h)); rows.len()]);
            let rows = Rc::new(rows);
            let (scroll_id, list_id) = match mode {
                PickerMode::Include => (
                    "folder-picker-scroll-include",
                    "folder-picker-vlist-include",
                ),
                PickerMode::Exclude => (
                    "folder-picker-scroll-exclude",
                    "folder-picker-vlist-exclude",
                ),
            };
            let virtual_list = BarredList {
                id: scroll_id,
                list: v_virtual_list(
                    cx.entity(),
                    list_id,
                    sizes,
                    move |this: &mut QuillApp, range, _window, cx| {
                        let Some(slice) = rows.get(range) else {
                            return Vec::new();
                        };
                        let Some(dialog) = this.folders.editor.as_ref() else {
                            return slice
                                .iter()
                                .map(|_| div().w_full().h(px(row_h)).into_any_element())
                                .collect();
                        };
                        let limit = this.folder_chat_limit(mode);
                        let selected_count = match mode {
                            PickerMode::Include => {
                                dialog.editor.included.len() + dialog.editor.pinned.len()
                            }
                            PickerMode::Exclude => dialog.editor.excluded.len(),
                        };
                        let roots = this.media_display_roots();
                        slice
                            .iter()
                            .map(|(chat_id, title)| {
                                let chat_id = *chat_id;
                                let ticked = match mode {
                                    PickerMode::Include => {
                                        dialog.editor.included.contains(&chat_id)
                                    }
                                    PickerMode::Exclude => {
                                        dialog.editor.excluded.contains(&chat_id)
                                    }
                                };
                                div()
                                    .w_full()
                                    .h(px(row_h))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_1()
                                    .child(this.folder_avatar_with_roots(chat_id, title, &roots))
                                    .child(
                                        Checkbox::new((
                                            if mode == PickerMode::Include {
                                                "folder-pick-include"
                                            } else {
                                                "folder-pick-exclude"
                                            },
                                            chat_id as u64,
                                        ))
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .checked(ticked)
                                        .accessibility_label(title.clone())
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .truncate()
                                                .whitespace_nowrap()
                                                .child(title.clone()),
                                        )
                                        .on_click(
                                            cx.listener(move |this, &on, _, cx| {
                                                if on == ticked {
                                                    return;
                                                }
                                                if on && !may_tick(selected_count, limit, ticked) {
                                                    let kind = match mode {
                                                        PickerMode::Include => {
                                                            FolderLimitKind::ChatsIncluded
                                                        }
                                                        PickerMode::Exclude => {
                                                            FolderLimitKind::ChatsExcluded
                                                        }
                                                    };
                                                    this.show_folder_limit(kind, cx);
                                                    return;
                                                }
                                                if let Some(dialog) = this.folders.editor.as_mut() {
                                                    match mode {
                                                        PickerMode::Include => {
                                                            dialog.editor.toggle_included(chat_id)
                                                        }
                                                        PickerMode::Exclude => {
                                                            dialog.editor.toggle_excluded(chat_id)
                                                        }
                                                    }
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .into_any_element()
                            })
                            .collect()
                    },
                )
                .size_full(),
            };
            div()
                .id(format!("folder-picker-list-{key}"))
                .w_full()
                .h(list_height)
                .child(virtual_list)
                .into_any_element()
        };
        div()
            .id("folder-picker")
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .child(div().text_sm().font_semibold().child(mode.picker_title()))
                    .child(
                        div()
                            .id("folder-picker-counter")
                            .text_xs()
                            .text_color(muted)
                            .child(picker_counter(selected_count, limit)),
                    ),
            )
            .child(
                Textarea::new(&dialog.picker_search).aria_label(tr(keys::Q_CHATLIST_SEARCH_CHATS)),
            )
            .child(list)
            .child(
                div().flex().justify_end().child(
                    Button::new("folder-picker-done")
                        .label(tr(keys::BOX_DONE))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(dialog) = this.folders.editor.as_mut() {
                                dialog.picker = None;
                            }
                            cx.notify();
                        })),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{AVATAR, PICKER_MAX_HEIGHT, folder_picker_list_height, folder_picker_row_height};
    use gpui_kit::px;

    #[test]
    fn picker_height_scales_with_font_and_caps_at_max() {
        let row_h = folder_picker_row_height(px(16.));
        assert!(row_h >= AVATAR + 8.);
        assert!(folder_picker_row_height(px(32.)) > row_h);
        assert_eq!(folder_picker_list_height(0, row_h), px(0.));
        assert_eq!(folder_picker_list_height(3, row_h), px(3. * row_h));
        assert_eq!(folder_picker_list_height(50, row_h), px(PICKER_MAX_HEIGHT));
    }
}
