//! The composer's AI button (tdesktop compose_ai_button_factory.cpp and
//! history_view_compose_ai_button.cpp): a sparkle that blinks out and back
//! in when the button appears, with a one-time hint above it. Where tdesktop
//! waits for three lines, it is there from the first letter, always in the
//! same place, and opens a menu (`touch_up`).

use crate::ui::app::QuillApp;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::*;
use quill::ai_compose::{ai_button_visible, prefs};
use quill::clock::Instant;
use quill::lang::{keys, tr};
use std::time::Duration;

/// tdesktop `kAnimationDuration`.
const BLINK: Duration = Duration::from_millis(640);

/// The sparkle's opacity `elapsed` after the button appeared. tdesktop
/// blinks two stars out and back in one after the other; the single kit
/// sparkle dims out over the first half and back in over the second.
fn sparkle_opacity(elapsed: Duration, reduce_motion: bool) -> f32 {
    if reduce_motion || elapsed >= BLINK {
        return 1.0;
    }
    let progress = elapsed.as_secs_f32() / BLINK.as_secs_f32();
    (1.0 - 2.0 * progress).abs()
}

/// A hint that stays until it is dismissed (tdesktop `ImportantTooltip`),
/// drawn with the kit tooltip's surface.
pub(super) fn hint_bubble(text: &'static str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .border_1()
        .border_color(theme.border)
        .shadow_md()
        .rounded(theme.radius)
        .py_1()
        .px_2()
        .text_sm()
        .child(text)
}

impl QuillApp {
    fn ai_compose_button_wanted(&self, cx: &App) -> bool {
        let Some(session) = self.window_session() else {
            return false;
        };
        let text = self.composer.read(cx).value();
        let max = usize::try_from(session.messages.message_text_length_max).unwrap_or(0);
        ai_button_visible(&text, max)
    }

    /// The AI button's place beside the dictation button. It is there while
    /// AI tools are, so the button appearing with the first letter moves
    /// neither the text nor the caret. A dictation's "Enhance" opens the same
    /// menu: never both, and the field has the room meanwhile.
    pub(in crate::ui) fn ai_compose_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let since = &self.composer_ui.ai_button_since;
        if !self.ai_tools_here()
            || self.recording_active()
            || self.shown_rich_draft().is_some()
            || self.words_shown().is_some()
        {
            since.set(None);
            return None;
        }
        let sizes = self.shape().composer_button();
        let place = div()
            .relative()
            .flex_none()
            .w(px(sizes.width))
            .debug_selector(|| "composer-ai-place".into());
        if !self.ai_compose_button_wanted(cx) {
            since.set(None);
            return Some(place.into_any_element());
        }
        let shown_at = since.get().unwrap_or_else(|| {
            let now = Instant::now();
            since.set(Some(now));
            now
        });
        let elapsed = shown_at.elapsed();
        // A window in the background gets no ticks.
        let still = cx.reduce_motion() || !self.frame.window_active.get();
        if !still && elapsed < BLINK {
            self.request_animation_tick(60, cx);
        }
        let sparkle = cx.theme().primary.opacity(sparkle_opacity(elapsed, still));
        let menu = self.ai_menu(false, cx);
        let button = crate::ui::chrome::bars::field_button(Button::new("composer-ai"), sizes)
            .ghost()
            .icon(Icon::new(IconName::Sparkles).text_color(sparkle))
            .tooltip(tr(keys::AI_COMPOSE_TITLE))
            .accessibility_label(tr(keys::AI_COMPOSE_TITLE))
            .dropdown_menu(move |popup, _, _| menu(popup));
        let hide = self.scoped_app(cx);
        Some(
            place
                .child(
                    div()
                        .id("composer-ai-wrap")
                        .debug_selector(|| "composer-ai".into())
                        .child(button)
                        .context_menu(move |menu, _, _| {
                            let hide = hide.clone();
                            menu.item(PopupMenuItem::new(tr(keys::Q_AI_TOOLS_HIDE)).on_click(
                                move |_, _, cx| {
                                    let _ = hide.update(cx, |this, cx| this.hide_ai_tools(cx));
                                },
                            ))
                        }),
                )
                .into_any_element(),
        )
    }

    /// The one-time hint, over the whole message field and its bars and
    /// never over the text: closed here or gone with the first use, for
    /// good. It takes no keyboard.
    pub(in crate::ui) fn ai_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if prefs::current().tooltip_hidden
            || self.send_box_shown()
            || !self.ai_tools_here()
            || self.recording_active()
            || self.shown_rich_draft().is_some()
            || self.words_shown().is_some()
            || !self.ai_compose_button_wanted(cx)
        {
            return None;
        }
        let bubble = hint_bubble("", cx)
            .id("composer-ai-hint")
            .debug_selector(|| "composer-ai-hint".into())
            .occlude()
            .w(px(260.))
            .flex()
            .items_start()
            .gap_2()
            .child(div().flex_1().min_w_0().child(tr(keys::AI_COMPOSE_TOOLTIP)))
            .child(
                Button::new("composer-ai-hint-close")
                    .icon(IconName::Close)
                    .ghost()
                    .xsmall()
                    .flex_none()
                    .accessibility_label(tr(keys::CLOSE))
                    .on_click(cx.listener(|_, _, _, cx| {
                        prefs::update(|prefs| prefs.tooltip_hidden = true);
                        cx.notify();
                    })),
            );
        // A gap between it and the line, or the card's edge, over the field.
        Some(
            div()
                .absolute()
                .right_3()
                .bottom(relative(1.))
                .pb_2()
                .child(crate::ui::anim_layer::occluder(bubble))
                .into_any_element(),
        )
    }

    /// The attach button, with a rich draft's discard button above it.
    pub(in crate::ui) fn ai_compose_attach_column(
        &self,
        attach: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .self_stretch()
            .items_center()
            .children(self.rich_draft_discard_button(cx))
            .child(div().flex_1())
            .child(attach)
            .into_any_element()
    }
}

#[cfg(test)]
mod sparkle_tests {
    use super::{BLINK, sparkle_opacity};
    use std::time::Duration;

    #[test]
    fn sparkle_blinks_out_and_back_once() {
        assert_eq!(sparkle_opacity(Duration::ZERO, false), 1.0);
        assert!(sparkle_opacity(BLINK / 2, false) < 0.01);
        assert!((sparkle_opacity(BLINK / 4, false) - 0.5).abs() < 0.01);
        assert_eq!(sparkle_opacity(BLINK, false), 1.0);
        assert_eq!(sparkle_opacity(BLINK * 3, false), 1.0);
    }

    #[test]
    fn reduced_motion_keeps_the_sparkle_lit() {
        assert_eq!(sparkle_opacity(BLINK / 2, true), 1.0);
    }
}
