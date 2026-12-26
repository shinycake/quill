//! The connection state, as a small pill over the window's lower left
//! corner (tdesktop `Window::ConnectionState`,
//! `window_connecting_widget.cpp`). It is not part of the layout, so
//! nothing moves when the connection drops, and a short interruption
//! shows nothing at all.
//!
//! The pill lies over the foot of the chat list (or of the topics, when
//! they are what is there), Settings and the sign-in pages. Where an open
//! conversation is at the lower left (one column, the list hidden) nothing
//! covers its messages: the chat header's status line says it, as
//! tdesktop's `TopBarWidget::paintConnectingState` does. Unlike tdesktop's
//! widget the pill's text is read without hovering, and it carries the
//! proxy settings link.
#![deny(clippy::indexing_slicing)]

use std::time::Duration;

use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use quill::clock::Instant;
use quill::state::{ConnectionIndicator, connection_indicator};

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
/// The widest the pill gets over a page.
const MAX_WIDTH: f32 = 320.;
/// The foot of the Settings list: the kit sidebar's bottom padding (12)
/// under the version line and its "What's new" link.
const SETTINGS_FOOTER: f32 = 36.;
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

/// Where the lost connection is said this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// The pill over the column or page at the lower left.
    Pill(Spot),
    /// The open chat's header: the messages are at the lower left.
    Header,
}

/// Where the pill goes, from the window's lower left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    left: f32,
    bottom: f32,
    max_width: f32,
}

impl QuillApp {
    /// Follows the connection and says whether it has been lost long
    /// enough to show.
    pub(super) fn follow_outage(&mut self, lost: bool, cx: &mut Context<Self>) -> bool {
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

    /// Signed in, with the columns on screen (not Settings or first run).
    fn columns_shown(&self) -> bool {
        self.pane_mode() == PaneMode::Ready
            && !self.settings.open()
            && matches!(self.first_run, super::first_run_state::FirstRun::Done)
    }

    fn connection_place(&self) -> Place {
        let page = Spot {
            left: INSET,
            bottom: INSET,
            max_width: MAX_WIDTH,
        };
        if !self.columns_shown() {
            return Place::Pill(page);
        }
        let layout = self.shell_layout();
        let rail = self.folder_rail_width();
        let gutter = layout.gutter();
        let column = |left: f32, width: f32| {
            Place::Pill(Spot {
                left: gutter + left + INSET,
                bottom: gutter + INSET,
                max_width: (width - INSET - BADGE_CLEAR).min(MAX_WIDTH),
            })
        };
        let list_takes_room = !layout.one_column && layout.list_column(rail) > 0.;
        if !list_takes_room {
            // A hidden list leaves the topics at the lower left.
            if let (false, ForumPane::Column { width, .. }) = (layout.one_column, layout.forum) {
                return column(0., width);
            }
            if layout.chat {
                let open = self.session().and_then(|s| s.open_chat_id()).is_some();
                return if open && !self.newsfeed.is_open() {
                    Place::Header
                } else {
                    Place::Pill(page)
                };
            }
        }
        match (layout.list, layout.forum) {
            (Some(list), _) => column(rail, list),
            (None, ForumPane::Column { width, .. }) => column(0., width),
            (None, ForumPane::Hidden | ForumPane::Fill) => Place::Pill(page),
        }
    }

    /// What the chat header's status line says of the connection: `None`
    /// while it is fine, or while the pill says it instead.
    pub(super) fn header_connection(&self) -> Option<ConnectionIndicator> {
        // Chat windows are left as they were.
        if self.windows.scope.is_some()
            || !matches!(self.connection.outage, Outage::Shown)
            || self.connection_place() != Place::Header
        {
            return None;
        }
        self.session()
            .and_then(|session| connection_indicator(session.connection))
    }

    /// The pill, while the connection has been lost long enough
    /// ([`Self::follow_outage`] said `shown`), and on its way out after it
    /// came back.
    pub(super) fn connection_pill(
        &mut self,
        connection: Option<ConnectionIndicator>,
        shown: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let place = self.connection_place();
        let now = now_in(cx);
        // Behind another app no tick comes, and a slide would stay at its
        // first, invisible frame: the pill snaps there.
        let animate = animate(cx) && self.frame.window_active.get();
        let (drawn, moving) = {
            let Ok(mut presence) = self.frame.surfaces.connection_pill.try_borrow_mut() else {
                return None;
            };
            // As a scope of its own the header takes the pill away at once,
            // not sliding out over the messages.
            let header = place == Place::Header;
            let state = connection.filter(|_| shown && !header);
            let drawn = presence.follow(state, u64::from(header), animate, now);
            (drawn, presence.moving(now))
        };
        if moving {
            self.request_animation_tick(60, cx);
        }
        let drawn = drawn?;
        let Place::Pill(mut spot) = place else {
            return None;
        };
        // The Settings list's foot stays readable and clickable.
        let settings_list = self.settings.open()
            && (f32::from(window.viewport_size().width) >= super::settings_window::NARROW
                || self.settings.page().is_none());
        if settings_list && self.pane_mode() == PaneMode::Ready {
            let gutter = self.card_gutter().unwrap_or(0.);
            spot.bottom += gutter + SETTINGS_FOOTER;
            spot.left += gutter;
        }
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
