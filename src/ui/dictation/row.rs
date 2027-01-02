//! The dictation button of the message field, and the slim row over the
//! field while it is dictated into. The words themselves are in the field.
#![deny(clippy::indexing_slicing)]

use super::languages::LanguageOf;
use super::words::WordsShown;
use crate::ui::app::QuillApp;
use crate::ui::chrome::bars::field_button;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr};
use std::time::Duration;

/// How long the row takes to appear.
const APPEAR: Duration = Duration::from_millis(150);
/// Steps of the loudness mark a second.
const LEVEL_FPS: u32 = 10;

impl QuillApp {
    /// The button beside the voice button. It stays where it is while the
    /// field has text, and while it listens, so the next click stops it.
    pub(in crate::ui) fn dictation_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.dictation_offered_here() {
            return None;
        }
        let on = self.dictating_here();
        let label = tr(if on {
            keys::Q_DICTATION_STOP
        } else {
            keys::Q_DICTATION_START
        });
        let button = Button::new("composer-dictate")
            .icon(Icon::new(IconName::Speech).when(on, |icon| icon.text_color(cx.theme().primary)))
            .ghost()
            .selected(on)
            .tooltip_with_action(label, &crate::ui::actions::Dictate, None)
            .accessibility_label(label)
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.toggle_dictation(cx);
                // A click leaves the caret where it was; a key press keeps
                // the button, so the next one stops.
                if !matches!(event, ClickEvent::Keyboard(_)) {
                    this.composer
                        .update(cx, |input, cx| input.focus(window, cx));
                }
            }));
        Some(
            div()
                .flex_none()
                .debug_selector(|| "composer-dictate".into())
                .child(field_button(button, self.shape().composer_button()))
                .into_any_element(),
        )
    }

    /// The row over the field: whether it listens, and the language.
    pub(in crate::ui) fn dictation_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(shown) = self.words_shown() else {
            return self.ai_row(cx);
        };
        let state = match shown {
            WordsShown::BeforeMic => tr(keys::Q_DICTATION_STARTING),
            WordsShown::Listening => tr(keys::DICTATION_LISTENING),
            WordsShown::Finishing => tr(keys::Q_DICTATION_FINISHING),
            WordsShown::Done => tr(keys::Q_DICTATION_DONE),
        };
        let listening = shown == WordsShown::Listening;
        if listening && !cx.reduce_motion() {
            self.request_animation_tick(LEVEL_FPS, cx);
        }
        let level = self.words().map_or(0., |words| words.level());
        let mark = div()
            .flex_none()
            .size_2()
            .rounded_full()
            .bg(if listening {
                cx.theme().primary
            } else {
                cx.theme().muted_foreground
            })
            .when(listening && !cx.reduce_motion(), |mark| {
                mark.opacity(0.45 + 0.55 * level)
            });
        let row = div()
            .id("dictation-row")
            .debug_selector(|| "dictation-row".into())
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .min_w_0()
            .child(
                // Said when it starts and when it ends; the words are the
                // field's.
                div()
                    .id("dictation-state")
                    .role(Role::Status)
                    .aria_label(state)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1p5()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(mark)
                    .child(div().min_w_0().truncate().child(state)),
            )
            .children(self.touch_button(cx))
            .children(self.words_enhance(cx))
            .children(self.words_language(cx));
        // The kit's animations rest under reduced motion.
        Some(
            row.with_animation(
                "dictation-row-appear",
                Animation::new(APPEAR),
                |row, shown| row.opacity(shown),
            )
            .into_any_element(),
        )
    }

    /// The language of the words, and how to get one that was heard and is
    /// not there.
    fn words_language(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(words) = self.words() else {
            return Vec::new();
        };
        let (account, output) = (words.account, &words.output);
        let missing = output.missing.as_ref();
        let offer = missing.and_then(|base| {
            self.missing_language_offer(LanguageOf::Words, account, base, None, cx)
        });
        let button = self.language_button(LanguageOf::Words, account, &output.language, None, cx);
        offer.into_iter().chain([button]).collect()
    }

    /// The row while AI works on typed text, or wrote it.
    fn ai_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let button = self.touch_button(cx)?;
        Some(
            div()
                .id("ai-touch-row")
                .debug_selector(|| "ai-touch-row".into())
                .role(Role::Status)
                .flex()
                .items_center()
                .justify_end()
                .w_full()
                .min_w_0()
                .child(button)
                .into_any_element(),
        )
    }

    /// "Enhance" with the AI menu behind it, once there are words. It stands
    /// in for the AI button, which is not there meanwhile.
    fn words_enhance(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.ai_tools_here() || self.words_region().is_none() {
            return None;
        }
        let menu = self.ai_menu(true, cx);
        let working = self.touch_shown() == Some(crate::ui::ai_compose::TouchShown::Rewriting);
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .child(
                    Button::new("dictation-enhance")
                        .label(tr(keys::DICTATION_ENHANCE))
                        .icon(IconName::Sparkles)
                        .ghost()
                        .xsmall()
                        .disabled(working)
                        // Said before the first press: this goes to Telegram.
                        .tooltip(tr(keys::Q_DICTATION_ENHANCE_ABOUT))
                        .accessibility_label(tr(keys::DICTATION_ENHANCE))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.touch_up(quill::ai_compose::TouchUp::Enhance, window, cx);
                        })),
                )
                .child(
                    Button::new("dictation-styles")
                        .icon(IconName::ChevronDown)
                        .ghost()
                        .xsmall()
                        .disabled(working)
                        .tooltip(tr(keys::AI_COMPOSE_STYLE_TOOLTIP))
                        .accessibility_label(tr(keys::AI_COMPOSE_STYLE_TOOLTIP))
                        .dropdown_menu(move |popup, _, _| menu(popup)),
                )
                .into_any_element(),
        )
    }
}
