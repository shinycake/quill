//! The first step of dictation: no language of the person's is there yet.
//! It names them with their size, lets some be left out and fetches the rest
//! with one click. The microphone stays closed until one is there, and
//! nothing starts to listen by itself once it is.
#![deny(clippy::indexing_slicing)]

use super::language_label;
use super::models::RowProgress;
use super::page::trouble_text;
use crate::ui::app::QuillApp;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::dictation::catalog::{LanguageRow, RowState};
use quill::ids::AccountId;
use quill::lang::{keys, tr, tr_with};
use quill::settings_catalog::Page;
use std::collections::BTreeSet;

/// The open step; it belongs to the chat it was opened in (`ChatUi`).
#[derive(Debug, Clone, Default)]
pub(in crate::ui) struct Setup {
    left_out: BTreeSet<String>,
}

/// What is to be downloaded for `rows`: each file once, however many of the
/// languages it holds.
pub(super) fn files(rows: &[LanguageRow], left_out: &BTreeSet<String>) -> Vec<(String, u64)> {
    let mut files: Vec<(String, u64)> = Vec::new();
    for row in rows {
        let wanted = row.state == RowState::NotInstalled && !left_out.contains(&row.base);
        if wanted && !files.iter().any(|(id, _)| *id == row.id) {
            files.push((row.id.clone(), row.size));
        }
    }
    files
}

impl QuillApp {
    pub(super) fn offer_dictation_setup(&mut self, cx: &mut Context<Self>) {
        self.chat_ui.dictation_setup = Some(Setup::default());
        cx.notify();
    }

    fn setup_rows(&self, account: AccountId) -> Vec<LanguageRow> {
        self.dictation_language_rows_of(account)
            .into_iter()
            .map(|(_, row)| row)
            .collect()
    }

    /// The one click: every language that was not left out.
    pub(super) fn download_dictation_setup(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.window_session().map(|session| session.id) else {
            return;
        };
        let Some(setup) = self.chat_ui.dictation_setup.clone() else {
            return;
        };
        for base in &setup.left_out {
            let base = base.clone();
            self.change_dictation_prefs(|prefs| prefs.remove_language(&base), cx);
        }
        let files = files(&self.setup_rows(account), &setup.left_out);
        for (id, _) in files {
            self.download_speech_model(account, &id, cx);
        }
        if let Some(setup) = &mut self.chat_ui.dictation_setup {
            setup.left_out.clear();
        }
        cx.notify();
    }

    /// The step over the message field, while it is open.
    pub(in crate::ui) fn dictation_setup_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let setup = self.chat_ui.dictation_setup.as_ref()?;
        let account = self.window_session().map(|session| session.id)?;
        let rows = self.setup_rows(account);
        let ready = self.dictation_ready();
        let muted = cx.theme().muted_foreground;
        let files = files(&rows, &setup.left_out);
        let busy = files
            .iter()
            .any(|(id, _)| matches!(self.speech_fetching(id), RowProgress::Downloaded(_)));
        let text = if ready && files.is_empty() {
            tr(keys::Q_DICTATION_SETUP_READY)
        } else if rows.is_empty() {
            match self.speech_catalog(account) {
                Some(_) => tr(keys::Q_DICTATION_SETUP_NONE),
                None => self
                    .dictation_list_note(Some(account))
                    .unwrap_or(tr(keys::Q_DICTATION_LIST_FAILED)),
            }
        } else {
            tr(keys::Q_DICTATION_SETUP_ABOUT)
        };
        let close = Button::new("dictation-setup-close")
            .icon(IconName::Close)
            .ghost()
            .xsmall()
            .tooltip(tr(keys::CLOSE))
            .accessibility_label(tr(keys::CLOSE))
            .on_click(cx.listener(|this, _, _, cx| {
                this.chat_ui.dictation_setup = None;
                cx.notify();
            }));
        let lines: Vec<AnyElement> = rows
            .iter()
            .filter(|row| row.state == RowState::NotInstalled)
            .map(|row| {
                let size = Self::language_size(row, &rows, |one| {
                    one.state != RowState::NotInstalled || !setup.left_out.contains(&one.base)
                });
                self.setup_line(setup, row, size, cx)
            })
            .collect();
        let size: u64 = files.iter().map(|(_, size)| size).sum();
        let none = files.is_empty();
        Some(
            div()
                .id("dictation-setup")
                .debug_selector(|| "dictation-setup".into())
                .role(Role::Group)
                .aria_label(tr(keys::SETTINGS_DICTATION))
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .min_w_0()
                .p_3()
                .rounded(cx.theme().radius)
                .bg(cx.theme().muted)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .id("dictation-setup-text")
                                .role(Role::Status)
                                .aria_label(text)
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .child(text),
                        )
                        .child(close),
                )
                .children(lines)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .when(!none && !busy, |line| {
                            let size = quill::spell_catalog::format_size(size);
                            line.child(
                                Button::new("dictation-setup-download")
                                    .label(tr_with(
                                        keys::Q_DICTATION_SETUP_DOWNLOAD,
                                        &[("size", &size)],
                                    ))
                                    .primary()
                                    .small()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.download_dictation_setup(cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("dictation-setup-add")
                                .label(tr(keys::Q_DICTATION_ADD_LANGUAGE))
                                .ghost()
                                .small()
                                .text_color(muted)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_settings(Some(Page::Dictation), cx);
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn setup_line(
        &self,
        setup: &Setup,
        row: &LanguageRow,
        size: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = row.base.clone();
        let name = language_label(&base, false);
        let (note, trouble) = match self.speech_fetching(&row.id) {
            RowProgress::Still => (size, false),
            RowProgress::Downloaded(ready) => {
                let percent = ((ready * 100.).floor() as i32).to_string();
                let text = tr_with(keys::Q_DICTATION_DOWNLOADING, &[("percent", &percent)]);
                (text, false)
            }
            RowProgress::Broken(trouble) => (trouble_text(trouble).to_owned(), true),
        };
        let checked = !setup.left_out.contains(&base);
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(
                Checkbox::new(SharedString::from(format!("dictation-setup-{base}")))
                    .label(name)
                    .checked(checked)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(setup) = &mut this.chat_ui.dictation_setup
                            && !setup.left_out.remove(&base)
                        {
                            setup.left_out.insert(base.clone());
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(if trouble {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(note),
            )
            .into_any_element()
    }
}
