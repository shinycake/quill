//! The connection state, as a small pill over the window's lower left
//! corner (tdesktop `Window::ConnectionState`,
//! `window_connecting_widget.cpp`). It is not part of the layout, so
//! nothing moves when the connection drops, and a short interruption
//! shows nothing at all.
//!
//! In two columns the pill lies over the foot of the chat list; where the
//! conversation is at the lower left (one column, the list column hidden)
//! it sits above the composer. Unlike tdesktop's widget its text is read
//! without hovering, and it carries the proxy settings link.
#![deny(clippy::indexing_slicing)]

use std::time::Duration;

use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use quill::clock::Instant;
use quill::state::ConnectionIndicator;

use super::app::{PaneMode, QuillApp};
use super::glass::{GlassRole, GlassSurface as _};
use super::shell_layout::ForumPane;
use super::surface_reveal::{animate, now_in};

/// tdesktop `kConnectingStateDelay`: how long a connection stays lost
/// before anything says so.
pub(super) const DELAY: Duration = Duration::from_secs(1);
/// tdesktop `kIgnoreStartConnectingFor`: the quiet after the app starts.
pub(super) const START_QUIET: Duration = Duration::from_secs(3);

/// The space between the pill and the column's or composer's edges.
const INSET: f32 = 8.;
/// What the pill leaves free at the right of the chat list, so a row's
/// unread badge stays in sight.
const BADGE_CLEAR: f32 = 64.;
/// The widest the pill gets over a conversation or a page.
const MAX_WIDTH: f32 = 320.;
/// How far below its place the pill starts as it slides in.
const RISE: f32 = 24.;

/// How long the connection has been lost, as far as the window cares. A
/// field of the account's `ConnectionUi`.
#[derive(Default)]
pub(super) enum Outage {
    #[default]
    Connected,
    /// Lost, not yet worth saying. `_wake` redraws the window at `due`,
    /// and ends with this stage.
    Waiting {
        due: Instant,
        _wake: Task<()>,
    },
    Shown,
}

/// Where the pill goes this frame, from the window's lower left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    left: f32,
    bottom: f32,
    max_width: f32,
}

impl QuillApp {
    /// Follows the connection and says whether it has been lost long
    /// enough to show.
    fn follow_outage(&mut self, lost: bool, cx: &mut Context<Self>) -> bool {
        let now = now_in(cx);
        let (next, show) = match std::mem::take(&mut self.connection.outage) {
            _ if !lost => (Outage::Connected, false),
            Outage::Shown => (Outage::Shown, true),
            Outage::Waiting { due, .. } if now >= due => (Outage::Shown, true),
            waiting @ Outage::Waiting { .. } => (waiting, false),
            Outage::Connected => {
                let due = (now + DELAY).max(self.frame.started + START_QUIET);
                let wait = due.saturating_duration_since(now);
                let wake = self.spawn_screen(cx, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                });
                (Outage::Waiting { due, _wake: wake }, false)
            }
        };
        self.connection.outage = next;
        show
    }

    fn connection_spot(&self) -> Spot {
        let page = Spot {
            left: INSET,
            bottom: INSET,
            max_width: MAX_WIDTH,
        };
        // Sign-in, first run and Settings have no columns.
        if self.pane_mode() != PaneMode::Ready
            || self.settings.open()
            || !matches!(self.first_run, super::first_run_state::FirstRun::Done)
        {
            return page;
        }
        let layout = self.shell_layout();
        let rail = self.folder_rail_width();
        let gutter = layout.gutter();
        let conversation_at_left =
            layout.chat && (layout.one_column || layout.list_column(rail) <= 0.);
        if conversation_at_left {
            let composer = match self.session().and_then(|s| s.open_chat_id()) {
                Some(_) => f32::from(self.slices.composer_height()),
                None => 0.,
            };
            return Spot {
                left: gutter + INSET,
                bottom: gutter + composer + INSET,
                ..page
            };
        }
        // The chat list, or the topics that replaced it.
        let (left, column) = match (layout.list, layout.forum) {
            (Some(list), _) => (rail, list),
            (None, ForumPane::Column { width, .. }) => (0., width),
            (None, ForumPane::Hidden | ForumPane::Fill) => return page,
        };
        Spot {
            left: gutter + left + INSET,
            bottom: gutter + INSET,
            max_width: (column - INSET - BADGE_CLEAR).min(MAX_WIDTH),
        }
    }

    /// The pill, while the connection has been lost long enough, and on
    /// its way out after it came back.
    pub(super) fn connection_pill(
        &mut self,
        connection: Option<ConnectionIndicator>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.follow_outage(connection.is_some(), cx);
        let now = now_in(cx);
        // Behind another app no tick comes, and a slide would stay at its
        // first, invisible frame: the pill snaps there.
        let animate = animate(cx) && self.frame.window_active.get();
        let (drawn, moving) = {
            let Ok(mut presence) = self.frame.surfaces.connection_pill.try_borrow_mut() else {
                return None;
            };
            let drawn = presence.follow(connection.filter(|_| shown), 0, animate, now);
            (drawn, presence.moving(now))
        };
        if moving {
            self.request_animation_tick(60, cx);
        }
        let drawn = drawn?;
        let spot = self.connection_spot();
        let content = self.connection_pill_content(drawn.value, cx);
        Some(
            div()
                .absolute()
                .left(px(spot.left))
                .bottom(px(spot.bottom - RISE * (1. - drawn.shown)))
                .max_w(px(spot.max_width))
                .opacity(drawn.shown)
                .child(
                    div()
                        .id("connection-pill")
                        // A click on the pill is the pill's; beside it,
                        // what is under it gets the click.
                        .when(!drawn.leaving(), |this| this.occlude())
                        .test_support()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(6.))
                        .px_3()
                        .py_1()
                        .rounded_xl()
                        .border_1()
                        .glass_or(GlassRole::Panel, cx, |this| {
                            this.border_color(cx.theme().border)
                                .bg(cx.theme().popover)
                                .shadow_md()
                        })
                        .text_sm()
                        .text_color(cx.theme().popover_foreground)
                        .children(content),
                )
                .into_any_element(),
        )
    }

    fn connection_pill_content(
        &self,
        indicator: ConnectionIndicator,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let label = indicator.label();
        let (mark, link) = match indicator {
            ConnectionIndicator::Offline => (
                Icon::new(gpui_kit::assets::IconName::TriangleAlert)
                    .xsmall()
                    .text_color(cx.theme().warning)
                    .into_any_element(),
                None,
            ),
            // tdesktop's connecting widget spins.
            ConnectionIndicator::Transitioning(_) => (
                Spinner::new()
                    .xsmall()
                    .color(cx.theme().muted_foreground)
                    .into_any_element(),
                Some(self.proxy_strip_link(cx)),
            ),
        };
        let status = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(mark)
            .child(
                div()
                    .min_w_0()
                    .child(LiveRegion::new("connection-pill-text", label)),
            )
            .into_any_element();
        std::iter::once(status).chain(link).collect()
    }
}

#[cfg(test)]
mod tests;
