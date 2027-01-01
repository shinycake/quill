//! Settings, Dictation (tdesktop `settings_dictation.cpp`), without its
//! "Voice message transcription" choice: Quill transcribes received voice
//! messages on the server only.
#![deny(clippy::indexing_slicing)]

use super::models::{RowProgress, Trouble};
use super::{DeleteAsk, language_label};
use crate::ui::app::QuillApp;
use crate::ui::settings_window::rows::{danger_row, group, switch_row};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::dictation::catalog::{LanguageRow, RowState, rows};
use quill::ids::AccountId;
use quill::lang::{Key, keys, tr, tr_with};

fn trouble_text(trouble: Trouble) -> &'static str {
    tr(match trouble {
        Trouble::Network => keys::Q_DICTATION_FAILED_NETWORK,
        Trouble::NoSpace => keys::Q_DICTATION_FAILED_SPACE,
        Trouble::Damaged => keys::Q_DICTATION_FAILED_DAMAGED,
        Trouble::Disk => keys::Q_DICTATION_FAILED_DISK,
    })
}

/// An icon with a title and a sentence.
fn fact(icon: IconName, title: Key, text: Key, cx: &App) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap_3()
        .w_full()
        .px_3()
        .py_2()
        .child(
            Icon::new(icon)
                .size_4()
                .mt(px(2.))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_medium().child(tr(title)))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(tr(text)),
                ),
        )
        .into_any_element()
}

impl QuillApp {
    pub(in crate::ui) fn dictation_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let account = self.window_session().map(|session| session.id);
        self.read_speech_shelf(cx);
        if let Some(account) = account {
            self.refresh_speech_catalog(account);
        }
        let about = group(
            None,
            [
                fact(
                    IconName::Mic,
                    keys::SETTINGS_DICTATION,
                    keys::DICTATION_ABOUT,
                    cx,
                ),
                fact(
                    IconName::Lock,
                    keys::DICTATION_PRIVATE_TITLE,
                    keys::DICTATION_PRIVATE_TEXT,
                    cx,
                ),
            ],
        );
        let live_text = switch_row(
            "dictation-live-text",
            tr(keys::DICTATION_LIVE_TEXT),
            Some(tr(keys::DICTATION_LIVE_TEXT_ABOUT)),
            self.preferences.dictation.prefs.live_text,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.change_dictation_prefs(|prefs| prefs.live_text = on, cx);
            }),
            cx,
        );
        let live_text = self.setting_spot(&["dictation.live_text"], live_text, cx);
        let languages = group(
            Some(tr(keys::DICTATION_LANGUAGES)),
            self.dictation_language_rows(account, cx),
        );
        let facts = group(
            None,
            [
                fact(
                    IconName::Lock,
                    keys::DICTATION_INFO_PRIVATE_TITLE,
                    keys::DICTATION_INFO_PRIVATE_TEXT,
                    cx,
                ),
                fact(
                    IconName::Bot,
                    keys::DICTATION_INFO_MODELS_TITLE,
                    keys::DICTATION_INFO_MODELS_TEXT,
                    cx,
                ),
                fact(
                    IconName::Download,
                    keys::DICTATION_INFO_COMPACT_TITLE,
                    keys::DICTATION_INFO_COMPACT_TEXT,
                    cx,
                ),
            ],
        );
        div()
            .id("dictation-page")
            .debug_selector(|| "dictation-page".into())
            .flex()
            .flex_col()
            .gap_6()
            .w_full()
            .child(about)
            .child(group(None, [live_text]))
            .child(self.setting_spot(&["dictation.languages"], languages, cx))
            .children(self.dictation_delete_all(cx))
            .child(facts)
            .into_any_element()
    }

    fn dictation_language_rows(
        &self,
        account: Option<AccountId>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let catalog = account.and_then(|account| self.speech_catalog(account));
        let languages = rows(catalog, self.preferences.dictation.installed());
        let chosen = &self.preferences.dictation.prefs.languages;
        let mut out = vec![
            div()
                .w_full()
                .px_3()
                .py_2()
                .child(
                    Checkbox::new("dictation-auto-detect")
                        .label(tr(keys::Q_CHAT_AUTO_DETECT))
                        .checked(!languages.iter().any(|row| {
                            row.state != RowState::NotInstalled && chosen.contains(&row.base)
                        }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.change_dictation_prefs(|prefs| prefs.languages.clear(), cx);
                        })),
                )
                .into_any_element(),
        ];
        let mut file: Option<&str> = None;
        for row in &languages {
            // The languages of one download stand together, a line before
            // the next download's.
            if file != Some(row.id.as_str()) {
                out.push(
                    div()
                        .h(px(1.))
                        .mx_3()
                        .bg(cx.theme().border)
                        .into_any_element(),
                );
            }
            file = Some(&row.id);
            out.push(self.dictation_language_row(account, row, cx));
        }
        if catalog.is_none()
            && let Some(note) = self.dictation_list_note(account)
        {
            out.push(
                div()
                    .px_3()
                    .py_2()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(note)
                    .into_any_element(),
            );
        }
        out
    }

    /// Why Telegram's languages are not listed.
    fn dictation_list_note(&self, account: Option<AccountId>) -> Option<&'static str> {
        let speech = &self.account(account?)?.media.speech;
        Some(tr(if !speech.allowed() {
            keys::Q_DICTATION_NOT_OFFERED
        } else if speech.list().is_loading() {
            keys::Q_DICTATION_LIST_LOADING
        } else if speech.list().error().is_some() {
            keys::Q_DICTATION_LIST_FAILED
        } else {
            keys::Q_DICTATION_NOT_OFFERED
        }))
    }

    fn dictation_language_row(
        &self,
        account: Option<AccountId>,
        row: &LanguageRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = row.base.clone();
        let varied = row.codes.len() > 1;
        let picked = self.preferences.dictation.prefs.variants.get(&base);
        let code =
            quill::dictation::catalog::variant(&row.codes, &base, picked.map(String::as_str))
                .unwrap_or(&base)
                .to_owned();
        let name = language_label(&code, varied);
        let installed = row.state != RowState::NotInstalled;
        let fetching = self.speech_fetching(&row.id);
        let muted = cx.theme().muted_foreground;
        let size = quill::spell_catalog::format_size(row.size);
        let (note, trouble) = match fetching {
            RowProgress::Broken(trouble) => (trouble_text(trouble).to_owned(), true),
            RowProgress::Still | RowProgress::Downloaded(_) => (size, false),
        };
        let title: AnyElement = if installed {
            let toggled = base.clone();
            Checkbox::new(SharedString::from(format!("dictation-language-{base}")))
                .label(name.clone())
                .checked(self.preferences.dictation.prefs.languages.contains(&base))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_dictation_prefs(|prefs| prefs.toggle_language(&toggled), cx);
                }))
                .into_any_element()
        } else {
            div().text_sm().child(name.clone()).into_any_element()
        };
        div()
            .id(SharedString::from(format!("dictation-row-{base}")))
            .role(Role::Group)
            .aria_label(name.clone())
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .min_h(px(44.))
            .px_3()
            .py_1p5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(title)
                    .child(
                        div()
                            .text_xs()
                            .text_color(if trouble { cx.theme().danger } else { muted })
                            .child(note),
                    ),
            )
            .child(self.dictation_row_action(account, row, fetching, cx))
            .when(varied, |line| {
                line.child(self.dictation_variants(row, &code, cx))
            })
            .into_any_element()
    }

    /// Download, Update, Try Again, or the progress with its Cancel.
    fn dictation_row_action(
        &self,
        account: Option<AccountId>,
        row: &LanguageRow,
        fetching: RowProgress,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (base, id) = (row.base.clone(), row.id.clone());
        let label = match (fetching, row.state) {
            (RowProgress::Downloaded(ready), _) => {
                let percent = (ready * 100.).floor() as i32;
                let progress = tr_with(
                    keys::Q_DICTATION_DOWNLOADING,
                    &[("percent", &percent.to_string())],
                );
                return div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id(SharedString::from(format!("dictation-progress-{base}")))
                            .role(Role::ProgressIndicator)
                            .aria_label(progress)
                            .child(
                                ProgressCircle::new(SharedString::from(format!(
                                    "dictation-ring-{base}"
                                )))
                                .value(ready * 100.)
                                .size_5(),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("dictation-cancel-{base}")))
                            .icon(IconName::Close)
                            .ghost()
                            .small()
                            .tooltip(tr(keys::Q_MISC_CANCEL_DOWNLOAD))
                            .accessibility_label(tr(keys::Q_MISC_CANCEL_DOWNLOAD))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_speech_download(&id, cx);
                            })),
                    )
                    .into_any_element();
            }
            (RowProgress::Broken(_), _) => keys::STORY_UPLOAD_RETRY,
            (RowProgress::Still, RowState::NotInstalled) => keys::MEDIA_DOWNLOAD,
            (RowProgress::Still, RowState::Outdated) => keys::Q_MONEY_UPDATE,
            (RowProgress::Still, RowState::Installed) => return div().into_any_element(),
        };
        let name = language_label(&base, false);
        let first = row.state == RowState::NotInstalled;
        Button::new(SharedString::from(format!("dictation-download-{base}")))
            .label(tr(label))
            .outline()
            .small()
            .accessibility_label(format!("{} {name}", tr(label)))
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(account) = account else {
                    return;
                };
                if first {
                    let base = base.clone();
                    this.change_dictation_prefs(
                        |prefs| {
                            if !prefs.added.contains(&base) {
                                prefs.added.push(base);
                            }
                        },
                        cx,
                    );
                }
                this.download_speech_model(account, &id, cx);
            }))
            .into_any_element()
    }

    fn dictation_variants(
        &self,
        row: &LanguageRow,
        code: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = tr_with(
            keys::DICTATION_VARIANTS,
            &[("language", &language_label(&row.base, false))],
        );
        let (base, current) = (row.base.clone(), code.to_owned());
        let codes: Vec<(String, String)> = row
            .codes
            .iter()
            .map(|code| (code.clone(), language_label(code, true)))
            .collect();
        let app = cx.entity().downgrade();
        Button::new(SharedString::from(format!("dictation-variants-{base}")))
            .icon(IconName::Ellipsis)
            .ghost()
            .small()
            .tooltip(label.clone())
            .accessibility_label(label)
            .dropdown_menu(move |menu, _, _| {
                codes.iter().fold(menu, |menu, (code, name)| {
                    let (app, base, picked) = (app.clone(), base.clone(), code.clone());
                    menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(*code == current)
                            .on_click(move |_, _, cx| {
                                let (base, picked) = (base.clone(), picked.clone());
                                let _ = app.update(cx, |this, cx| {
                                    this.change_dictation_prefs(
                                        |prefs| {
                                            prefs.variants.insert(base, picked);
                                        },
                                        cx,
                                    );
                                });
                            }),
                    )
                })
            })
            .into_any_element()
    }

    /// "Delete all languages", with its question in place.
    fn dictation_delete_all(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.preferences.dictation.installed().is_empty() {
            return None;
        }
        let row = match self.preferences.dictation.delete {
            DeleteAsk::Hidden => danger_row(
                "dictation-delete-all",
                IconName::Trash,
                tr(keys::DICTATION_DELETE_ALL),
                cx.listener(|this, _, _, cx| {
                    this.preferences.dictation.delete = DeleteAsk::Shown;
                    cx.notify();
                }),
                cx,
            ),
            DeleteAsk::Shown => div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .w_full()
                .px_3()
                .py_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.))
                        .text_sm()
                        .child(tr(keys::DICTATION_DELETE_SURE)),
                )
                .child(
                    Button::new("dictation-delete-keep")
                        .label(tr(keys::CANCEL))
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.preferences.dictation.delete = DeleteAsk::Hidden;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("dictation-delete-confirm")
                        .label(tr(keys::BOX_DELETE))
                        .danger()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.delete_speech_models(cx))),
                )
                .into_any_element(),
        };
        Some(group(None, [row]).into_any_element())
    }
}
