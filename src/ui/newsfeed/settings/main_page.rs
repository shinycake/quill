//! The box's first page: translation, sources, the way to the hidden
//! channels, and Cancel / Save.

use super::{SaveStage, SettingsPage};
use crate::ui::app::QuillApp;
use crate::ui::settings_window::rows::{group, link_row, switch_row};
use crate::ui::shell::DialogKind;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::group_box::GroupBox;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr, tr_with, trn};
use quill::translate::language_native_name;

impl QuillApp {
    pub(super) fn newsfeed_settings_main(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.newsfeed.settings.as_ref() else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let about = |text: &'static str| div().px_1().text_xs().text_color(muted).child(text);
        div()
            .id("newsfeed-settings")
            .debug_selector(|| "newsfeed-settings".into())
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .child(group(None, self.newsfeed_translation_rows(cx)))
            .child(group(
                None,
                [switch_row(
                    "newsfeed-settings-archive",
                    tr(keys::Q_NEWSFEED_EXCLUDE_ARCHIVED),
                    Some(tr(keys::Q_NEWSFEED_EXCLUDE_ARCHIVED_ABOUT)),
                    open.draft.sources.exclude_archived_chats,
                    cx.listener(|this, &on: &bool, _, cx| {
                        this.edit_newsfeed_draft(cx, |draft| {
                            draft.sources.exclude_archived_chats = on;
                        });
                    }),
                    cx,
                )],
            ))
            .children(self.newsfeed_folder_checks(cx).map(|folders| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(folders)
                    .child(about(tr(keys::NEWS_SETTINGS_FOLDERS_ABOUT)))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(group(
                        None,
                        [link_row(
                            "newsfeed-settings-hidden",
                            tr(keys::NEWS_HIDDEN_CHANNELS),
                            self.hidden_channels_count().map(SharedString::from),
                            cx.listener(|this, _, window, cx| {
                                this.show_newsfeed_settings_page(SettingsPage::Hidden, window, cx);
                            }),
                            cx,
                        )],
                    ))
                    .child(about(tr(keys::NEWS_HIDDEN_CHANNELS_ABOUT))),
            )
            .into_any_element()
    }

    fn newsfeed_translation_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(open) = self.newsfeed.settings.as_ref() else {
            return Vec::new();
        };
        let draft = &open.draft;
        let mut rows = vec![switch_row(
            "newsfeed-settings-translate",
            tr(keys::NEWS_SETTINGS_TRANSLATE),
            None,
            draft.translate,
            cx.listener(|this, &on: &bool, _, cx| {
                this.edit_newsfeed_draft(cx, |draft| draft.translate = on);
            }),
            cx,
        )];
        if !draft.translate {
            return rows;
        }
        rows.push(link_row(
            "newsfeed-settings-translate-to",
            tr_with(
                keys::NEWS_SETTINGS_TRANSLATE_TO,
                &[("language", &language_native_name(&draft.translate_to))],
            ),
            None,
            cx.listener(|this, _, window, cx| {
                this.show_newsfeed_settings_page(SettingsPage::TranslateTo, window, cx);
            }),
            cx,
        ));
        let left_alone = match draft.left_alone.as_slice() {
            [] => None,
            [one] => Some(language_native_name(one)),
            many => Some(trn(
                keys::LANGUAGES_COUNT,
                i64::try_from(many.len()).unwrap_or(i64::MAX),
            )),
        };
        rows.push(link_row(
            "newsfeed-settings-left-alone",
            tr(keys::NEWS_SETTINGS_TRANSLATE_SKIP),
            left_alone.map(SharedString::from),
            cx.listener(|this, _, window, cx| {
                this.show_newsfeed_settings_page(SettingsPage::LeftAlone, window, cx);
            }),
            cx,
        ));
        rows
    }

    /// One check per folder; `None` for an account without folders.
    fn newsfeed_folder_checks(&self, cx: &mut Context<Self>) -> Option<GroupBox> {
        let draft = &self.newsfeed.settings.as_ref()?.draft;
        let folders = &self.main_session()?.chat_list.chat_folders;
        if folders.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = folders
            .iter()
            .map(|folder| {
                let id = folder.id;
                div()
                    .px_3()
                    .py_2()
                    .child(
                        Checkbox::new(SharedString::from(format!("newsfeed-settings-folder-{id}")))
                            .label(folder.name.clone())
                            .checked(draft.sources.chat_folder_ids.contains(&id))
                            .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                this.edit_newsfeed_draft(cx, |draft| draft.toggle_folder(id));
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        Some(group(Some(tr(keys::NEWS_SETTINGS_FOLDERS)), rows))
    }

    pub(super) fn newsfeed_settings_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let save = self.newsfeed.settings.as_ref().map(|open| &open.save);
        let saving = matches!(save, Some(SaveStage::Saving { .. }));
        let refused = match save {
            Some(SaveStage::Refused(why)) => Some(why.clone()),
            _ => None,
        };
        let danger = cx.theme().danger;
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .when_some(refused, |footer, why| {
                footer.child(
                    div()
                        .id("newsfeed-settings-refused")
                        .debug_selector(|| "newsfeed-settings-refused".into())
                        .role(Role::Label)
                        .aria_label(why.clone())
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(danger)
                        .child(why),
                )
            })
            .child(
                Button::new("newsfeed-settings-cancel")
                    .label(tr(keys::CANCEL))
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_newsfeed_settings(cx);
                        this.close_kit_dialog_if_done(DialogKind::NewsfeedSettings, window, cx);
                    })),
            )
            .child(
                Button::new("newsfeed-settings-save")
                    .label(tr(keys::SETTINGS_SAVE))
                    .primary()
                    .loading(saving)
                    .disabled(saving)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.save_newsfeed_settings(cx);
                        this.close_kit_dialog_if_done(DialogKind::NewsfeedSettings, window, cx);
                    })),
            )
            .into_any_element()
    }

    /// The footer of the other pages: back to the first.
    pub(super) fn newsfeed_settings_back(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .justify_end()
            .child(
                Button::new("newsfeed-settings-back")
                    .label(tr(keys::CREATE_GROUP_BACK))
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_newsfeed_settings_page(SettingsPage::Main, window, cx);
                    })),
            )
            .into_any_element()
    }
}
