//! The live text over the recording bar (tdesktop `VoiceLiveText`): a row
//! of controls and the text under it. Drawn from [`Shown`] alone.
#![deny(clippy::indexing_slicing)]

use super::languages::LanguageOf;
use super::live::{Mode, Shown};
use crate::ui::app::QuillApp;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::settings_catalog::Page;
use std::time::Duration;

/// The text grows up to this many lines, then shows its end.
pub(super) const MAX_LINES: usize = 6;
/// tdesktop `kAppearDuration`.
const APPEAR: Duration = Duration::from_millis(210);

impl QuillApp {
    /// The live text of the recording in this window, if there is any.
    pub(in crate::ui) fn live_text_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.live_text_shown()?;
        let panel = div()
            .id("live-text")
            .debug_selector(|| "live-text".into())
            .role(Role::Group)
            .aria_label(tr(keys::Q_DICTATION_TEXT))
            .flex()
            .flex_col()
            .gap_1p5()
            .w_full()
            .min_w_0()
            .child(self.live_text_controls(&shown, cx))
            .child(self.live_text_body(&shown, cx));
        // The kit's animations rest under reduced motion.
        Some(
            panel
                .with_animation(
                    "live-text-appear",
                    Animation::new(APPEAR),
                    |panel, shown| panel.opacity(shown),
                )
                .into_any_element(),
        )
    }

    fn live_text_controls(&self, shown: &Shown, cx: &mut Context<Self>) -> AnyElement {
        let has_text = !shown.text.trim().is_empty();
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .w_full()
            .min_w_0()
            .child(
                Button::new("live-text-settings")
                    .icon(IconName::Settings)
                    .ghost()
                    .small()
                    .tooltip(tr(keys::SETTINGS_DICTATION))
                    .accessibility_label(tr(keys::SETTINGS_DICTATION))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(Some(Page::Dictation), cx);
                    })),
            );
        match shown.mode {
            Mode::Speaking => {
                row.children(self.live_text_language(shown, cx))
                    .when(has_text, |row| {
                        row.child(
                            Button::new("live-text-send")
                                .label(tr(keys::SEND_BUTTON))
                                .outline()
                                .small()
                                .tooltip(tr(keys::Q_DICTATION_SEND_TEXT))
                                .accessibility_label(tr(keys::Q_DICTATION_SEND_TEXT))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.send_live_text(window, cx);
                                })),
                        )
                    })
            }
            Mode::Paused { ai, restorable } => row
                .children(self.live_text_language(shown, cx))
                .when(ai && has_text, |row| {
                    row.child(
                        Button::new("live-text-enhance")
                            .label(tr(keys::DICTATION_ENHANCE))
                            .icon(IconName::Sparkles)
                            .outline()
                            .small()
                            .accessibility_label(tr(keys::DICTATION_ENHANCE))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.polish_live_text(None, cx);
                            })),
                    )
                    .children(self.live_text_styles(cx))
                })
                .when(restorable, |row| {
                    row.child(
                        Button::new("live-text-restore")
                            .icon(IconName::Undo2)
                            .ghost()
                            .small()
                            .tooltip(tr(keys::DICTATION_ORIGINAL))
                            .accessibility_label(tr(keys::DICTATION_ORIGINAL))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.restore_live_text(cx);
                            })),
                    )
                }),
            Mode::Polishing => row.child(
                Button::new("live-text-enhance")
                    .label(tr(keys::DICTATION_ENHANCING))
                    .outline()
                    .small()
                    .loading(true)
                    .accessibility_label(tr(keys::DICTATION_ENHANCING)),
            ),
        }
        .into_any_element()
    }

    /// The text while speaking, or its field while paused.
    fn live_text_body(&self, shown: &Shown, cx: &mut Context<Self>) -> AnyElement {
        let has_text = !shown.text.trim().is_empty();
        let field = self
            .recording
            .live_text()
            .and_then(|live| live.field())
            .filter(|_| matches!(shown.mode, Mode::Paused { .. }));
        let surface = div()
            .w_full()
            .min_w_0()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted);
        let Some(field) = field else {
            let text: SharedString = if has_text {
                shown.text.clone().into()
            } else {
                tr(keys::DICTATION_LISTENING).into()
            };
            return surface
                .id("live-text-words")
                .debug_selector(|| "live-text-words".into())
                // Read out when the reader gets there, not at every word.
                .role(Role::Label)
                .aria_label(text.clone())
                .px_3()
                .py_2()
                .flex()
                .flex_col()
                .justify_end()
                .max_h(rems(1.25 * MAX_LINES as f32 + 1.))
                .overflow_hidden()
                .text_sm()
                .line_height(rems(1.25))
                .when(!has_text || shown.mode == Mode::Polishing, |this| {
                    this.text_color(cx.theme().muted_foreground)
                })
                .child(div().flex_none().w_full().child(text))
                .into_any_element();
        };
        surface
            .flex()
            .items_end()
            .gap_1()
            .pr_1()
            .pb_1()
            .child(
                div().flex_1().min_w_0().child(
                    Textarea::new(field)
                        .aria_label(tr(keys::Q_DICTATION_TEXT))
                        .appearance(false),
                ),
            )
            .when(has_text, |this| {
                this.child(
                    Button::new("live-text-send")
                        .icon(IconName::Send)
                        .primary()
                        .small()
                        .rounded_full()
                        .tooltip(tr(keys::Q_DICTATION_SEND_TEXT))
                        .accessibility_label(tr(keys::Q_DICTATION_SEND_TEXT))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.send_live_text(window, cx);
                        })),
                )
            })
            .into_any_element()
    }

    /// The language, and how to get one that was heard and is not there.
    fn live_text_language(&self, shown: &Shown, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(account) = self.recording.live_text().map(|live| live.account()) else {
            return Vec::new();
        };
        let button =
            self.language_button(LanguageOf::Recording, account, &shown.language, None, cx);
        let missing = shown.missing.as_ref();
        let offer = missing.and_then(|base| {
            self.missing_language_offer(LanguageOf::Recording, account, base, None, cx)
        });
        std::iter::once(button).chain(offer).collect()
    }

    /// The styles of the AI editor, and "Enhance" last as in tdesktop.
    fn live_text_styles(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let styles: Vec<(String, String)> = self
            .window_session()?
            .messages
            .ai_compose
            .styles
            .styles()
            .iter()
            .filter(|style| !style.title.is_empty())
            .map(|style| (style.name.clone(), style.title.clone()))
            .collect();
        if styles.is_empty() {
            return None;
        }
        let app = cx.entity().downgrade();
        Some(
            Button::new("live-text-styles")
                .icon(IconName::ChevronDown)
                .outline()
                .small()
                .tooltip(tr(keys::AI_COMPOSE_STYLE_TOOLTIP))
                .accessibility_label(tr(keys::AI_COMPOSE_STYLE_TOOLTIP))
                .dropdown_menu(move |menu, _, _| {
                    let polish = |style: Option<String>| {
                        let app = app.clone();
                        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                            let style = style.clone();
                            let _ = app.update(cx, |this, cx| this.polish_live_text(style, cx));
                        }
                    };
                    styles
                        .iter()
                        .fold(
                            menu.scrollable(true).max_h(px(360.)),
                            |menu, (name, title)| {
                                menu.item(
                                    PopupMenuItem::new(title.clone())
                                        .on_click(polish(Some(name.clone()))),
                                )
                            },
                        )
                        .item(
                            PopupMenuItem::new(tr(keys::DICTATION_ENHANCE)).on_click(polish(None)),
                        )
                })
                .into_any_element(),
        )
    }
}
