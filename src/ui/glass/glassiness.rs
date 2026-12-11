//! Settings › Appearance › Glass effects › Glassiness: a notched slider
//! from a few touches of glass to everything (`quill::glass::Glassiness`).
//! Each notch adds one group of surfaces (`GlassRole::notch`); the names
//! sit under the notches and a line says what the chosen one adds. The
//! slider is built from `AppearancePrefs::glassiness` and rebuilt when the
//! prefs move without it.
#![deny(clippy::indexing_slicing)]

use crate::ui::QuillApp;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::theme::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use quill::glass::Glassiness;
use quill::lang::{Key, keys, tr};

/// The slider, and the notch it was built on.
pub(crate) struct GlassinessSlider {
    built_from: Glassiness,
    slider: Entity<SliderState>,
}

fn name(level: Glassiness) -> Key {
    match level {
        Glassiness::Accents => keys::Q_PREFS_GLASSINESS_ACCENTS,
        Glassiness::Media => keys::MEDIA_TYPE_MEDIA,
        Glassiness::Overlays => keys::Q_PREFS_GLASSINESS_OVERLAYS,
        Glassiness::Full => keys::Q_PREFS_GLASSINESS_FULL,
    }
}

/// What the notch adds to the one before it.
fn about(level: Glassiness) -> Key {
    match level {
        Glassiness::Accents => keys::Q_PREFS_GLASSINESS_ACCENTS_ABOUT,
        Glassiness::Media => keys::Q_PREFS_GLASSINESS_MEDIA_ABOUT,
        Glassiness::Overlays => keys::Q_PREFS_GLASSINESS_OVERLAYS_ABOUT,
        Glassiness::Full => keys::Q_PREFS_GLASSINESS_FULL_ABOUT,
    }
}

impl QuillApp {
    /// Build the slider on the prefs' notch, unless it already shows it.
    /// Called as the Appearance page renders.
    pub(in crate::ui) fn sync_glassiness_slider(&mut self, cx: &mut Context<Self>) {
        let level = self.appearance.glassiness;
        if self
            .preferences
            .glass_tuner
            .glassiness
            .as_ref()
            .is_some_and(|built| built.built_from == level)
        {
            return;
        }
        let last = Glassiness::ALL.len().saturating_sub(1) as f32;
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(last)
                .step(1.0)
                .default_value(level.notch() as f32)
        });
        cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            this.on_glassiness(Glassiness::from_notch(value.end()), cx);
        })
        .detach();
        self.preferences.glass_tuner.glassiness = Some(GlassinessSlider {
            built_from: level,
            slider,
        });
    }

    /// The slider landed on a notch: every window redraws with it and it
    /// is saved.
    fn on_glassiness(&mut self, level: Glassiness, cx: &mut Context<Self>) {
        if let Some(built) = self.preferences.glass_tuner.glassiness.as_mut() {
            built.built_from = level;
        }
        if self.appearance.glassiness != level {
            self.set_appearance(cx, |appearance| appearance.glassiness = level);
        }
    }

    /// The slider with the notch names under it and what the chosen notch
    /// adds, while glass shows.
    pub(super) fn glassiness_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let built = self.preferences.glass_tuner.glassiness.as_ref()?;
        let level = self.appearance.glassiness;
        let theme = cx.theme();
        let label = tr(keys::Q_PREFS_GLASSINESS);
        // Six columns put the middle names' centres under the slider's
        // middle notches (a third and two thirds along); the end names sit
        // flush with the track's ends.
        let notches = Glassiness::ALL.into_iter().map(|notch| {
            let ends = notch.notch() == 0 || notch.notch() + 1 == Glassiness::ALL.len();
            div()
                .col_span(if ends { 1 } else { 2 })
                .text_xs()
                .whitespace_nowrap()
                .map(|this| match notch.notch() {
                    0 => this,
                    _ if ends => this.text_right(),
                    _ => this.text_center(),
                })
                .text_color(match notch == level {
                    true => theme.foreground,
                    false => theme.muted_foreground,
                })
                .child(tr(name(notch)))
        });
        Some(
            div()
                .id("appearance-glassiness")
                .test_support()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(div().text_sm().child(label))
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(tr(name(level))),
                        ),
                )
                .child(Slider::new(&built.slider).accessibility_label(label))
                .child(div().grid().grid_cols(6).children(notches))
                .child(
                    div()
                        .pt_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tr(about(level))),
                )
                .into_any_element(),
        )
    }
}
