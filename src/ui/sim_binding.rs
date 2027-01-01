//! The page a signed-in account shows while Telegram waits for its SIM card
//! (`simBindingState.is_restricted`, TDLib 1.8.73): TDLib holds most requests
//! back until the card is verified in the primary session, so the chats would
//! only look stuck. The session holds the state, so the page goes with the
//! account on a switch or a log out, and by itself with the update that lifts
//! the restriction. Settings and Accounts stay in reach.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr};

const TEXT_WIDTH: f32 = 420.;

impl QuillApp {
    /// Whether the account on screen shows [`Self::sim_binding_page`].
    pub(super) fn sim_restricted(&self) -> bool {
        self.main_session()
            .is_some_and(|session| session.sim_restricted())
    }

    /// In place of the chats. A chat window leaves the buttons to the main
    /// window, which owns Settings and Accounts.
    pub(super) fn sim_binding_page(&self, buttons: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let paragraph = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .role(Role::Label)
                .aria_label(text)
                .w_full()
                .text_sm()
                .text_center()
                .child(text)
        };
        let title = tr(keys::Q_SIM_BINDING_TITLE);
        let card = div()
            .w(px(TEXT_WIDTH))
            .max_w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(
                Icon::new(IconName::Smartphone)
                    .size(px(48.))
                    .text_color(super::chat_theme::accent_strong()),
            )
            .child(
                div()
                    .id("sim-binding-title")
                    .role(Role::Heading)
                    .aria_label(title)
                    .text_xl()
                    .text_center()
                    .font_semibold()
                    .child(title),
            )
            .child(paragraph("sim-binding-body", tr(keys::Q_SIM_BINDING_BODY)))
            .child(paragraph("sim-binding-wait", tr(keys::Q_SIM_BINDING_WAIT)).text_color(muted))
            .when(buttons, |card| {
                card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .pt_2()
                        .child(
                            Button::new("sim-binding-accounts")
                                .label(tr(keys::Q_NAVIGATION_ACCOUNTS))
                                .outline()
                                .on_click(cx.listener(|this, _, _, cx| this.open_accounts(cx))),
                        )
                        .child(
                            Button::new("sim-binding-settings")
                                .label(tr(keys::MENU_SETTINGS))
                                .outline()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_settings(None, cx);
                                    cx.notify();
                                })),
                        ),
                )
            });
        div()
            .id("sim-binding-page")
            .debug_selector(|| "sim-binding-page".into())
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .occlude()
            .bg(theme.background)
            .flex()
            .flex_col()
            .p_6()
            // Centered while it fits, scrolled from its top when it doesn't.
            .child(div().m_auto().max_w_full().child(card))
            .into_any_element()
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod tests;
