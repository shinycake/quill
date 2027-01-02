//! Settings, Dictation (tdesktop `settings_dictation.cpp`).
#![deny(clippy::indexing_slicing)]

use super::models::{RowProgress, Trouble};
use super::{DeleteAsk, language_label};
use crate::ui::app::QuillApp;
use crate::ui::settings_window::rows::{danger_row, group, switch_row};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::dictation::catalog::{LanguageRow, RowState, rows};
use quill::dictation::prefs::{Mine, Why};
use quill::ids::AccountId;
use quill::lang::{Key, keys, tr, tr_with};

pub(super) fn trouble_text(trouble: Trouble) -> &'static str {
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
        if self.preferences.dictation.keyboards.is_empty() {
            self.read_keyboards();
        }
        let about = group(
            None,
            [
                fact(
                    IconName::Speech,
                    keys::SETTINGS_DICTATION,
                    keys::Q_DICTATION_ABOUT,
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
            Some(tr(keys::Q_DICTATION_MY_LANGUAGES)),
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
            .child(self.dictation_voice_way(cx))
            .children(self.dictation_delete_all(cx))
            .child(facts)
            .into_any_element()
    }

    /// Who turns received voice messages into text. Where this device may
    /// not, the server does and there is nothing to choose.
    fn dictation_voice_way(&self, cx: &mut Context<Self>) -> AnyElement {
        let session = self.window_session();
        let offered = session.is_some_and(|session| session.media.speech.allowed());
        let cloud = session.is_none_or(|session| !self.hears_on_device(session));
        let choice = div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .px_3()
            .py_2()
            .child(
                RadioGroup::vertical("dictation-voice-way")
                    .disabled(!offered)
                    .selected_index(Some(usize::from(cloud)))
                    .child(
                        Radio::new("dictation-voice-device")
                            .label(tr(keys::DICTATION_VOICE_ON_DEVICE)),
                    )
                    .child(
                        Radio::new("dictation-voice-cloud").label(tr(keys::DICTATION_VOICE_CLOUD)),
                    )
                    .on_click(cx.listener(|this, &at: &usize, _, cx| {
                        this.choose_voice_way(at == 1, cx);
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr(keys::DICTATION_VOICE_ABOUT)),
            )
            .into_any_element();
        let choice = group(Some(tr(keys::DICTATION_VOICE_TITLE)), [choice]);
        self.setting_spot(&["dictation.voice"], choice, cx)
    }

    /// The server's way is a part of Premium: without it the choice shows
    /// what Premium gives and stays as it is.
    pub(super) fn choose_voice_way(&mut self, cloud: bool, cx: &mut Context<Self>) {
        let premium = self
            .window_session()
            .is_some_and(|session| session.my_is_premium());
        if cloud && !premium {
            self.open_premium_at(quill::premium_hub::PremiumFeature::VoiceRecognition, cx);
            return;
        }
        self.change_dictation_prefs(|prefs| prefs.voice_cloud = cloud, cx);
        self.pump_transcripts(cx);
    }

    fn dictation_language_rows(
        &self,
        account: Option<AccountId>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let catalog = account.and_then(|account| self.speech_catalog(account));
        let mut out: Vec<AnyElement> = Vec::new();
        if let Some(account) = account {
            let mine = self.dictation_language_rows_of(account);
            for (one, row) in &mine {
                let size = Self::language_size(row, mine.iter().map(|(_, row)| row), |_| true);
                out.push(self.dictation_language_row(account, one, row, &size, cx));
            }
            out.push(self.dictation_add_language(account, cx));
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

    /// "Add a language": every one there is a model for and that is not in
    /// the list. It is fetched at once.
    fn dictation_add_language(&self, account: AccountId, cx: &mut Context<Self>) -> AnyElement {
        let here = self.dictation_languages(account);
        let installed = self.preferences.dictation.installed();
        let mut others: Vec<(String, String)> = rows(self.speech_catalog(account), installed)
            .into_iter()
            .filter(|row| !here.iter().any(|one| one.base == row.base))
            .map(|row| (language_label(&row.base, false), row.base))
            .collect();
        others.sort();
        let app = self.scoped_app(cx);
        div()
            .px_3()
            .py_2()
            .child(
                Button::new("dictation-add-language")
                    .label(tr(keys::Q_DICTATION_ADD_LANGUAGE))
                    .icon(IconName::Plus)
                    .outline()
                    .small()
                    .disabled(others.is_empty())
                    .dropdown_menu(move |menu, _, _| {
                        let menu = menu.scrollable(true).max_h(px(360.));
                        others.iter().fold(menu, |menu, (name, base)| {
                            let (app, base) = (app.clone(), base.clone());
                            menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| {
                                let _ = app.update(cx, |this, cx| {
                                    this.add_dictation_language(account, &base, cx);
                                });
                            }))
                        })
                    }),
            )
            .into_any_element()
    }

    pub(super) fn add_dictation_language(
        &mut self,
        account: AccountId,
        base: &str,
        cx: &mut Context<Self>,
    ) {
        self.change_dictation_prefs(|prefs| prefs.add_language(base), cx);
        self.get_dictation_language(account, base, cx);
    }

    /// Take a language out of the list. Its file goes too, unless another
    /// language of the list is in it.
    pub(super) fn remove_dictation_language(
        &mut self,
        account: AccountId,
        base: &str,
        cx: &mut Context<Self>,
    ) {
        let rows = self.dictation_language_rows_of(account);
        let id = rows
            .iter()
            .find(|(one, _)| one.base == base)
            .map(|(_, row)| row.id.clone());
        let shared = rows
            .iter()
            .any(|(one, row)| one.base != base && Some(&row.id) == id.as_ref());
        self.change_dictation_prefs(|prefs| prefs.remove_language(base), cx);
        if let Some(id) = id.filter(|_| !shared) {
            self.delete_speech_model(&id, base, cx);
        }
    }

    /// Why Telegram's languages are not listed.
    pub(super) fn dictation_list_note(&self, account: Option<AccountId>) -> Option<&'static str> {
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
        account: AccountId,
        one: &Mine,
        row: &LanguageRow,
        size: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = row.base.clone();
        let varied = row.codes.len() > 1;
        let variants = self.preferences.dictation.variants();
        let picked = variants.get(&base);
        let code =
            quill::dictation::catalog::variant(&row.codes, &base, picked.map(String::as_str))
                .unwrap_or(&base)
                .to_owned();
        let name = language_label(&code, varied);
        let why = tr(match one.why {
            Why::Keyboard => keys::Q_DICTATION_WHY_KEYBOARD,
            Why::Quill => keys::Q_DICTATION_WHY_QUILL,
            Why::System => keys::Q_DICTATION_WHY_SYSTEM,
            Why::Added => keys::Q_DICTATION_WHY_ADDED,
        });
        let fetching = self.speech_fetching(&row.id);
        let muted = cx.theme().muted_foreground;
        let (note, trouble) = match fetching {
            RowProgress::Broken(trouble) => (trouble_text(trouble).to_owned(), true),
            RowProgress::Still | RowProgress::Downloaded(_) => (format!("{why} · {size}"), false),
        };
        let title = div().text_sm().child(name.clone());
        let removed = base.clone();
        let remove_label = tr_with(keys::Q_DICTATION_REMOVE, &[("language", &name)]);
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
            .child(
                Button::new(SharedString::from(format!("dictation-remove-{}", row.base)))
                    .icon(IconName::Trash)
                    .ghost()
                    .small()
                    .tooltip(remove_label.clone())
                    .accessibility_label(remove_label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_dictation_language(account, &removed, cx);
                    })),
            )
            .into_any_element()
    }

    /// Download, Update, Try Again, or the progress with its Cancel.
    fn dictation_row_action(
        &self,
        account: AccountId,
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
        Button::new(SharedString::from(format!("dictation-download-{base}")))
            .label(tr(label))
            .outline()
            .small()
            .accessibility_label(format!("{} {name}", tr(label)))
            .on_click(cx.listener(move |this, _, _, cx| {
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
