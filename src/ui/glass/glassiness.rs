//! Settings › Appearance › Glass effects › Glassiness: a notched slider
//! from a few touches of glass to everything (`quill::glass::Glassiness`).
//! Each notch adds one group of surfaces (`GlassRole::notch`); the names
//! sit under the notches and a line says what the chosen one adds.
//! Customize… unfolds a checkbox per group for a mix of one's own
//! (`GlassCoverage::Custom`); a mix that matches a notch snaps to it, and
//! the slider shows Custom for one that matches none. The slider is built
//! from `AppearancePrefs::glassiness` and rebuilt when the prefs move
//! without it.
#![deny(clippy::indexing_slicing)]

use crate::ui::QuillApp;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::theme::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use quill::glass::{GlassCoverage, Glassiness};
use quill::lang::{Key, keys, tr};

/// Whether the group checkboxes show under the slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Customize {
    Folded,
    Unfolded,
}

/// The slider, the coverage it was built on, and the checkboxes' fold.
pub(crate) struct GlassinessSlider {
    built_from: GlassCoverage,
    slider: Entity<SliderState>,
    customize: Customize,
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

/// A group's checkbox label: the surfaces it holds.
fn group_name(group: Glassiness) -> Key {
    match group {
        Glassiness::Accents => keys::Q_PREFS_GLASS_GROUP_ACCENTS,
        Glassiness::Media => keys::Q_PREFS_GLASS_GROUP_MEDIA,
        Glassiness::Overlays => keys::Q_PREFS_GLASS_GROUP_OVERLAYS,
        Glassiness::Full => keys::Q_PREFS_GLASS_GROUP_FULL,
    }
}

fn group_id(group: Glassiness) -> &'static str {
    match group {
        Glassiness::Accents => "glass-group-accents",
        Glassiness::Media => "glass-group-media",
        Glassiness::Overlays => "glass-group-overlays",
        Glassiness::Full => "glass-group-full",
    }
}

impl QuillApp {
    /// Build the slider on the prefs' coverage, unless it already shows it.
    /// Called as the Appearance page renders. A stored mix opens with the
    /// checkboxes unfolded, as they are what set it.
    pub(in crate::ui) fn sync_glassiness_slider(&mut self, cx: &mut Context<Self>) {
        let coverage = self.appearance.glassiness;
        let built = self.preferences.glass_tuner.glassiness.as_ref();
        if built.is_some_and(|built| built.built_from == coverage) {
            return;
        }
        let customize = match (built.map(|built| built.customize), coverage) {
            (Some(fold), _) => fold,
            (None, GlassCoverage::Custom(_)) => Customize::Unfolded,
            (None, GlassCoverage::Notch(_)) => Customize::Folded,
        };
        let last = Glassiness::ALL.len().saturating_sub(1) as f32;
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(last)
                .step(1.0)
                .default_value(coverage.slider_notch().notch() as f32)
        });
        cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            this.on_glassiness(
                GlassCoverage::Notch(Glassiness::from_notch(value.end())),
                cx,
            );
        })
        .detach();
        self.preferences.glass_tuner.glassiness = Some(GlassinessSlider {
            built_from: coverage,
            slider,
            customize,
        });
    }

    /// The slider landed on a notch: every window redraws with it and it
    /// is saved.
    fn on_glassiness(&mut self, coverage: GlassCoverage, cx: &mut Context<Self>) {
        if let Some(built) = self.preferences.glass_tuner.glassiness.as_mut() {
            built.built_from = coverage;
        }
        if self.appearance.glassiness != coverage {
            self.set_appearance(cx, |appearance| appearance.glassiness = coverage);
        }
    }

    /// A group's checkbox: the mix with it in or out, as the notch it
    /// matches when it matches one. The slider is rebuilt on the next
    /// render to show it.
    fn on_glass_group(&mut self, group: Glassiness, on: bool, cx: &mut Context<Self>) {
        let groups = self.appearance.glassiness.groups().with(group, on);
        let coverage = GlassCoverage::from_groups(groups);
        if self.appearance.glassiness != coverage {
            self.set_appearance(cx, |appearance| appearance.glassiness = coverage);
        }
    }

    fn toggle_glass_customize(&mut self, cx: &mut Context<Self>) {
        if let Some(built) = self.preferences.glass_tuner.glassiness.as_mut() {
            built.customize = match built.customize {
                Customize::Folded => Customize::Unfolded,
                Customize::Unfolded => Customize::Folded,
            };
        }
        cx.notify();
    }

    /// The slider with the notch names under it, what the chosen notch
    /// adds, and Customize…, while glass shows.
    pub(super) fn glassiness_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let built = self.preferences.glass_tuner.glassiness.as_ref()?;
        let coverage = self.appearance.glassiness;
        let theme = cx.theme();
        let label = tr(keys::Q_PREFS_GLASSINESS);
        let (value, caption) = match coverage {
            GlassCoverage::Notch(notch) => (tr(name(notch)), tr(about(notch))),
            GlassCoverage::Custom(_) => (
                tr(keys::GROUP_INVITE_EXPIRE_CUSTOM),
                tr(keys::Q_PREFS_GLASSINESS_CUSTOM_ABOUT),
            ),
        };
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
                .text_color(match coverage == GlassCoverage::Notch(notch) {
                    true => theme.foreground,
                    false => theme.muted_foreground,
                })
                .child(tr(name(notch)))
        });
        let customize = Button::new("appearance-glassiness-customize")
            .label(tr(keys::Q_PREFS_GLASSINESS_CUSTOMIZE))
            .link()
            .small()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_glass_customize(cx)));
        let groups = coverage.groups();
        let checks = match built.customize {
            Customize::Folded => None,
            Customize::Unfolded => Some(div().flex().flex_col().gap_2().pt_1().children(
                Glassiness::ALL.into_iter().map(|group| {
                    Checkbox::new(group_id(group))
                        .label(tr(group_name(group)))
                        .checked(groups.has(group))
                        .on_click(cx.listener(move |this, &on, _, cx| {
                            this.on_glass_group(group, on, cx);
                        }))
                }),
            )),
        };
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
                                .child(value),
                        ),
                )
                .child(Slider::new(&built.slider).accessibility_label(label))
                .child(div().grid().grid_cols(6).children(notches))
                .child(
                    div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(caption),
                        )
                        .child(div().flex_none().child(customize)),
                )
                .children(checks)
                .into_any_element(),
        )
    }
}
