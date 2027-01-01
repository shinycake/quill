//! The box's language pages: the one posts are translated to, and the ones
//! left alone.

use super::SettingsPage;
use crate::ui::app::QuillApp;
use crate::ui::chat_theme::accent_strong;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::translate::{normalize_code, search_languages};

impl QuillApp {
    fn newsfeed_languages_left_alone(&self) -> Vec<&'static str> {
        self.main_session().map_or_else(Vec::new, |session| {
            let rules = session.newsfeed.translation_rules();
            let codes = rules.do_not_translate.iter();
            codes.filter_map(|code| normalize_code(code)).collect()
        })
    }

    /// `several`: the languages left alone, each a toggle; else a pick goes
    /// back to the first page.
    pub(super) fn newsfeed_settings_languages(
        &self,
        several: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(open) = self.newsfeed.settings.as_ref() else {
            return div().into_any_element();
        };
        let draft = &open.draft;
        let query = open.search.read(cx).value().to_string();
        let current = normalize_code(&draft.translate_to);
        let theme = cx.theme();
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        // The saved ones first. Not the draft's: a row stays put when ticked.
        let saved = self.newsfeed_languages_left_alone();
        let mut languages = search_languages(&query);
        if several {
            languages.sort_by_key(|(code, ..)| !saved.contains(code));
        }
        let rows: Vec<AnyElement> = languages
            .into_iter()
            .map(|(code, english, native)| {
                let picked = if several {
                    draft.leaves_alone(code)
                } else {
                    current == Some(code)
                };
                div()
                    .id(SharedString::from(format!("newsfeed-settings-lang-{code}")))
                    .debug_selector(move || format!("newsfeed-settings-lang-{code}"))
                    .test_support()
                    .role(if several {
                        Role::CheckBox
                    } else {
                        Role::Button
                    })
                    .aria_label(english)
                    .aria_selected(picked)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if several {
                            this.edit_newsfeed_draft(cx, |draft| draft.toggle_left_alone(code));
                        } else {
                            this.edit_newsfeed_draft(cx, |draft| {
                                draft.translate_to = code.to_string();
                            });
                            this.show_newsfeed_settings_page(SettingsPage::Main, window, cx);
                        }
                    }))
                    .child(div().w(px(18.)).flex_none().when(picked, |slot| {
                        slot.child(
                            Icon::new(IconName::Check)
                                .size(px(16.))
                                .text_color(accent_strong()),
                        )
                    }))
                    .child(div().flex_1().min_w_0().text_sm().child(english))
                    .when(native != english, |row| {
                        row.child(div().text_xs().text_color(muted).child(native))
                    })
                    .into_any_element()
            })
            .collect();
        let none = rows.is_empty();
        div()
            .id("newsfeed-settings-languages")
            .debug_selector(|| "newsfeed-settings-languages".into())
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&open.search).cleanable(true))
            .when(none, |list| {
                list.child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(tr(keys::Q_MEDIA_NO_RESULTS)),
                )
            })
            .children(rows)
            .into_any_element()
    }
}
