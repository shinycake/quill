//! The reaction button on the hovered message, as Telegram Desktop's
//! (`HistoryView::Reactions::Manager` and `Button`,
//! history_view_reactions_button.cpp): once the pointer rests 300ms on a
//! message, the quick reaction shows on the bubble's lower outer corner;
//! under the pointer it grows into a column of every allowed reaction; a
//! click on one reacts. It is drawn over the window, clipped to what a
//! reader sees of the history, so it never covers the header or composer.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::menu_surface::MenuSurface;
use super::reaction_strip::StripState;
use super::vanish::painted_now;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use quill::clock::Instant;
use quill::ids::{ChatId, ChatMessage, MessageId};
use quill::lang::{keys, tr, tr_with};
use quill::state::ReactionChoice;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// `kButtonShowDelay`, `kButtonExpandDelay`, `kButtonHideDelay`.
const SHOW_DELAY: Duration = Duration::from_millis(300);
const EXPAND_DELAY: Duration = Duration::from_millis(25);
const HIDE_DELAY: Duration = Duration::from_millis(300);
/// `kToggleDuration`, `kExpandDuration`, `kCollapseDuration`.
const TOGGLE: Duration = Duration::from_millis(120);
const EXPAND: Duration = Duration::from_millis(300);
const COLLAPSE: Duration = Duration::from_millis(250);
/// `reactionCornerSize`, `reactionCornerCenter`, `reactionCornerImage`.
const WIDTH: f32 = 36.;
const HEIGHT: f32 = 32.;
const CENTER: (f32, f32) = (7., -9.);
const IMAGE: f32 = 22.;
const GLYPH: f32 = 19.;
/// From one reaction of the column to the next (`reactionCornerSkip` -4).
const STEP: f32 = 28.;
/// `reactionCornerAddedHeightMax`.
const ADDED_MAX: f32 = 100.;
/// `reactionExpandedSkip`.
const EXPANDED_SKIP: f32 = 2.;
/// `reactionCornerActiveAreaPadding`.
const NEAR: f32 = 10.;
/// Half the button with its shadow: its center stays that far inside.
const MIN_SKIP: f32 = 22.;
/// `reactionGradientSize`: the fade over an end with more beyond it.
const FADE: f32 = 24.;
/// The scale of a button the pointer is not near.
const SMALL: f32 = 2. / 3.;

/// What the button holds, in the order shown.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    Reaction(ReactionChoice),
    /// The Star reaction, which opens its own box.
    Paid,
}

/// How tall the button is.
enum Shape {
    Collapsed,
    /// The pointer came onto it: it opens after `EXPAND_DELAY`.
    Opening {
        _due: Task<()>,
    },
    Open {
        since: Instant,
    },
    Closing {
        since: Instant,
    },
}

pub(super) struct HoverButton {
    /// The message a pick reacts to.
    target: ChatMessage,
    /// The id its bubble is painted under (an album's is its album id).
    bubble: ChatMessage,
    /// Where the bubble was last painted.
    at: Bounds<Pixels>,
    shape: Shape,
    /// The pointer is on it or close to it, and since when that is so.
    near: Option<Instant>,
    /// Set while the pointer is away from it and its message.
    leave: Option<Task<()>>,
    /// First drawn, once its reactions are known.
    shown: Cell<Option<Instant>>,
    /// How far the column is scrolled from the quick reaction.
    scroll: f32,
    strip: Rc<StripState>,
}

/// Where one window's hover button stands.
#[derive(Default)]
pub(super) enum HoverReaction {
    #[default]
    Idle,
    /// The pointer is on a message and has not rested long enough.
    Resting {
        bubble: ChatMessage,
        pointer: Point<Pixels>,
        _due: Task<()>,
    },
    Shown(Box<HoverButton>),
    /// Fading out.
    Leaving {
        button: Box<HoverButton>,
        since: Instant,
    },
}

fn ease_out_circ(t: f32) -> f32 {
    (1. - (1. - t) * (1. - t)).max(0.).sqrt()
}

fn progress(since: Instant, over: Duration, now: Instant) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / over.as_secs_f32()).min(1.)
}

/// Where the button's parts are, in window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    /// The collapsed box.
    base: Bounds<Pixels>,
    /// The column opens upwards.
    up: bool,
    /// Its full added height, and what of it shows when open.
    added: f32,
    visible: f32,
}

impl Geometry {
    /// `updateExpandDirection` and `reactionButtonParameters`: `right` is a
    /// message on the right, whose button sits on its left.
    fn new(
        bubble: Bounds<Pixels>,
        view: Bounds<Pixels>,
        right: bool,
        fast_share: bool,
        count: usize,
    ) -> Self {
        let x = if right {
            f32::from(bubble.left()) - CENTER.0
        } else {
            f32::from(bubble.right()) + if fast_share { 0. } else { CENTER.0 }
        };
        let x = x
            .min(f32::from(view.right()) - MIN_SKIP)
            .max(f32::from(view.left()) + MIN_SKIP);
        let y = f32::from(bubble.bottom()) + CENTER.1;
        let base = Bounds::new(
            point(px(x - WIDTH / 2.), px(y - HEIGHT / 2.)),
            size(px(WIDTH), px(HEIGHT)),
        );
        let added = if count > 1 {
            (count - 1) as f32 * STEP + 2. * EXPANDED_SKIP
        } else {
            0.
        };
        let visible = added.min(ADDED_MAX);
        let up = f32::from(base.top()) - visible >= f32::from(view.top())
            || f32::from(base.bottom()) + visible > f32::from(view.bottom());
        Self {
            base,
            up,
            added,
            visible,
        }
    }

    /// The box with `open` (0 to 1) of the column showing.
    fn open_box(&self, open: f32) -> Bounds<Pixels> {
        let extra = px(self.visible * open);
        let mut bounds = self.base;
        if self.up {
            bounds.origin.y -= extra;
        }
        bounds.size.height += extra;
        bounds
    }

    fn max_scroll(&self) -> f32 {
        self.added - self.visible
    }
}

impl HoverButton {
    /// How much of the column shows, and whether that still changes.
    fn open(&self, now: Instant) -> (f32, bool) {
        match self.shape {
            Shape::Collapsed | Shape::Opening { .. } => (0., false),
            Shape::Open { since } => {
                let t = progress(since, EXPAND, now);
                (ease_out_circ(t), t < 1.)
            }
            Shape::Closing { since } => {
                let t = progress(since, COLLAPSE, now);
                (1. - ease_out_circ(t), t < 1.)
            }
        }
    }
}

/// The window's pointer, for the button: registered by each paint of the
/// history.
pub(super) fn listen(
    app: WeakEntity<QuillApp>,
    window_chat: Option<ChatId>,
    window: &mut Window,
    cx: &mut App,
) {
    let moved = app.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase.bubble() {
            let held = event.pressed_button.is_some();
            let _ = moved.update(cx, |this, cx| {
                this.in_window_scope(window_chat, cx, |this, cx| {
                    this.hover_reaction_pointer(event.position, held, cx);
                });
            });
        }
    });
    let left = app.clone();
    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
        if phase.bubble() {
            let _ = left.update(cx, |this, cx| {
                this.in_window_scope(window_chat, cx, |this, cx| this.hover_reaction_away(cx));
            });
        }
    });
    // The bubbles just painted may have moved under the button.
    // screen-scope: follows whatever history this window has just painted.
    cx.defer(move |cx| {
        let _ = app.update(cx, |this, cx| {
            this.in_window_scope(window_chat, cx, |this, cx| this.hover_reaction_follow(cx));
        });
    });
}

impl QuillApp {
    /// The message a button on the row `first` reacts to, and the id its
    /// bubble is painted under. `None`: that row gets no button.
    fn hover_reaction_message(&self, first: MessageId) -> Option<(ChatMessage, ChatMessage)> {
        // The row's own chat: a thread's messages need not be of the chat
        // viewed.
        let chat = self.hover_reaction_chat(first)?;
        let session = self.session()?;
        if !session.settings.media_prefs.corner_reaction
            || self.selecting_in(chat)
            || self.message_ui.selection_drag.is_some()
            || self.message_ui.menu.is_open()
        {
            return None;
        }
        let message = session.loaded_message(chat, first)?;
        let album = self.album_of(chat, first);
        let target = album
            .iter()
            .filter_map(|id| session.loaded_message(chat, *id))
            .find(|m| !m.reaction_chips().is_empty())
            .unwrap_or(message);
        if target.pending() || target.id.0 <= 0 || !session.can_react_to(target) {
            return None;
        }
        let bubble = match message.media_album_id {
            0 => first,
            id if album.len() > 1 => MessageId(id),
            _ => first,
        };
        Some((
            ChatMessage::new(chat, target.id),
            ChatMessage::new(chat, bubble),
        ))
    }

    /// The chat of the row `first` of this window's history.
    fn hover_reaction_chat(&self, first: MessageId) -> Option<ChatId> {
        self.history
            .rows
            .iter()
            .find(|row| row.first_id() == Some(first))?
            .messages()
            .first()
            .map(|message| message.chat_id)
    }

    /// Whether this window's history still holds the button's message.
    fn hover_reaction_listed(&self, at: ChatMessage) -> bool {
        self.history.rows.iter().any(|row| {
            row.messages()
                .iter()
                .any(|m| m.chat_id == at.chat && m.id == at.message)
        })
    }

    /// What the button offers, the quick reaction first
    /// (`LookupPossibleReactions`): tags keep their order.
    fn hover_reaction_items(&self, at: ChatMessage) -> Vec<Item> {
        let Some(session) = self.session() else {
            return Vec::new();
        };
        let Some(options) = session
            .stickers
            .message_reaction_options
            .ready_for(at.chat, at.message)
        else {
            return Vec::new();
        };
        let premium = session.my_is_premium();
        let mut items: Vec<Item> = options
            .all()
            .into_iter()
            .filter(|choice| {
                premium
                    || !matches!(choice, ReactionChoice::CustomEmoji(_))
                    || !options.premium_locked.contains(choice)
            })
            .map(Item::Reaction)
            .collect();
        if options.paid_offered {
            items.insert(0, Item::Paid);
        }
        if !session.is_saved_messages(at.chat)
            && let Some(quick) = session.stickers.default_reaction.clone()
            && let Some(ix) = items
                .iter()
                .position(|item| *item == Item::Reaction(quick.clone()))
        {
            let quick = items.remove(ix);
            items.insert(0, quick);
        }
        items
    }

    fn hover_reaction_geometry(&self, button: &HoverButton, count: usize) -> Option<Geometry> {
        let view = self.history.viewport.get()?.readable;
        let session = self.session()?;
        let message = session.loaded_message(button.target.chat, button.target.message)?;
        let right = quill::chat_wide::has_right_layout(message.is_outgoing, self.chat_wide());
        let fast_share = crate::ui::history::fast_share_shown(message, session);
        Some(Geometry::new(button.at, view, right, fast_share, count))
    }

    /// The pointer moved to `at`; `held` with a button down.
    pub(super) fn hover_reaction_pointer(
        &mut self,
        at: Point<Pixels>,
        held: bool,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        // On the button, or close enough to keep it.
        let (over, near) = match &self.chat_ui.hover_reaction {
            HoverReaction::Shown(button) => {
                let count = self.hover_reaction_items(button.target).len();
                let area = self
                    .hover_reaction_geometry(button, count)
                    .filter(|_| count > 0)
                    .map(|g| g.open_box(button.open(now).0));
                let inflated = area.map(|area| area.dilate(px(NEAR)));
                (
                    area.is_some_and(|area| area.contains(&at)),
                    inflated.is_some_and(|area| area.contains(&at)),
                )
            }
            _ => (false, false),
        };
        if held && !over {
            // A drag selects or moves: no button.
            self.hover_reaction_hide(cx);
            return;
        }
        let readable = self
            .history
            .viewport
            .get()
            .is_some_and(|view| view.readable.contains(&at));
        let on_message = self
            .history
            .row_hover
            .under()
            .filter(|_| readable)
            .and_then(|row| self.hover_reaction_message(row))
            .and_then(|(_, bubble)| {
                let bounds = painted_now(bubble)?.1?;
                bounds.contains(&at).then_some((bubble, bounds))
            });
        let open_due = matches!(
            &self.chat_ui.hover_reaction,
            HoverReaction::Shown(button) if matches!(button.shape, Shape::Collapsed | Shape::Closing { .. })
        ) && over;
        let due = open_due.then(|| self.hover_reaction_open_later(cx));
        let other = match &mut self.chat_ui.hover_reaction {
            HoverReaction::Shown(button) => {
                let same = on_message.is_some_and(|(bubble, _)| bubble == button.bubble);
                if near || same {
                    button.leave = None;
                    if near != button.near.is_some() {
                        button.near = near.then_some(now);
                        cx.notify();
                    }
                    if let Some(due) = due {
                        button.shape = Shape::Opening { _due: due };
                    } else if !near {
                        match button.shape {
                            Shape::Open { .. } => {
                                button.shape = Shape::Closing { since: now };
                                cx.notify();
                            }
                            Shape::Opening { .. } => button.shape = Shape::Collapsed,
                            Shape::Collapsed | Shape::Closing { .. } => {}
                        }
                    }
                    return;
                }
                if on_message.is_none() {
                    // An open column goes at once, a button after a moment.
                    if matches!(button.shape, Shape::Open { .. }) {
                        self.hover_reaction_hide(cx);
                    } else {
                        self.hover_reaction_away(cx);
                    }
                    return;
                }
                true
            }
            _ => false,
        };
        if other {
            self.hover_reaction_hide(cx);
        }
        let Some((bubble, _)) = on_message else {
            if matches!(self.chat_ui.hover_reaction, HoverReaction::Resting { .. }) {
                self.chat_ui.hover_reaction = HoverReaction::Idle;
            }
            return;
        };
        if let HoverReaction::Resting {
            bubble: resting,
            pointer,
            ..
        } = &self.chat_ui.hover_reaction
            && *resting == bubble
            && *pointer == at
        {
            return;
        }
        // Moved: it rests anew.
        let due = self.spawn_scoped(cx, async move |app, cx| {
            cx.background_executor().timer(SHOW_DELAY).await;
            let _ = app.update(cx, |this, cx| this.hover_reaction_show(cx));
        });
        let fading = std::mem::take(&mut self.chat_ui.hover_reaction);
        self.chat_ui.hover_reaction = match fading {
            // The one fading out is gone as the next starts.
            HoverReaction::Leaving { button, .. } => {
                self.hover_reaction_forget(button.target, cx);
                HoverReaction::Resting {
                    bubble,
                    pointer: at,
                    _due: due,
                }
            }
            _ => HoverReaction::Resting {
                bubble,
                pointer: at,
                _due: due,
            },
        };
    }

    fn hover_reaction_open_later(&self, cx: &mut Context<Self>) -> Task<()> {
        self.spawn_scoped(cx, async move |app, cx| {
            cx.background_executor().timer(EXPAND_DELAY).await;
            let _ = app.update(cx, |this, cx| {
                let now = cx.background_executor().now();
                if let HoverReaction::Shown(button) = &mut this.chat_ui.hover_reaction
                    && matches!(button.shape, Shape::Opening { .. })
                {
                    button.shape = Shape::Open { since: now };
                    cx.notify();
                }
            });
        })
    }

    /// The pointer rested: show the button and ask what it offers.
    fn hover_reaction_show(&mut self, cx: &mut Context<Self>) {
        let HoverReaction::Resting { bubble, .. } = &self.chat_ui.hover_reaction else {
            return;
        };
        let bubble = *bubble;
        let row = self.history.row_hover.under();
        let found = row
            .and_then(|row| self.hover_reaction_message(row))
            .filter(|(_, found)| *found == bubble)
            .and_then(|(target, _)| Some((target, painted_now(bubble)?.1?)));
        let Some((target, at)) = found else {
            self.chat_ui.hover_reaction = HoverReaction::Idle;
            return;
        };
        if let Some(live) = self.live.as_mut() {
            let _ = live
                .driver
                .fetch_message_reactions(target.chat, target.message);
        }
        self.chat_ui.hover_reaction = HoverReaction::Shown(Box::new(HoverButton {
            target,
            bubble,
            at,
            shape: Shape::Collapsed,
            near: None,
            leave: None,
            shown: Cell::default(),
            scroll: 0.,
            strip: Default::default(),
        }));
        cx.notify();
    }

    /// The pointer left the button and its message: gone after a moment.
    fn hover_reaction_away(&mut self, cx: &mut Context<Self>) {
        match &self.chat_ui.hover_reaction {
            HoverReaction::Resting { .. } => {
                self.chat_ui.hover_reaction = HoverReaction::Idle;
                return;
            }
            HoverReaction::Shown(button) if button.leave.is_none() => {}
            _ => return,
        }
        let leave = self.spawn_scoped(cx, async move |app, cx| {
            cx.background_executor().timer(HIDE_DELAY).await;
            let _ = app.update(cx, |this, cx| this.hover_reaction_hide(cx));
        });
        if let HoverReaction::Shown(button) = &mut self.chat_ui.hover_reaction {
            button.leave = Some(leave);
        }
    }

    /// Start fading out (or drop a wait).
    pub(super) fn hover_reaction_hide(&mut self, cx: &mut Context<Self>) {
        let since = cx.background_executor().now();
        match std::mem::take(&mut self.chat_ui.hover_reaction) {
            HoverReaction::Shown(mut button) => {
                button.leave = None;
                if matches!(button.shape, Shape::Opening { .. }) {
                    button.shape = Shape::Collapsed;
                }
                self.chat_ui.hover_reaction = HoverReaction::Leaving { button, since };
                cx.notify();
            }
            leaving @ HoverReaction::Leaving { .. } => self.chat_ui.hover_reaction = leaving,
            HoverReaction::Resting { .. } | HoverReaction::Idle => {}
        }
    }

    /// Drop the button now.
    fn hover_reaction_drop(&mut self, cx: &mut Context<Self>) {
        match std::mem::take(&mut self.chat_ui.hover_reaction) {
            HoverReaction::Shown(button) | HoverReaction::Leaving { button, .. } => {
                self.hover_reaction_forget(button.target, cx);
                cx.notify();
            }
            HoverReaction::Resting { .. } | HoverReaction::Idle => {}
        }
    }

    /// The options the button asked for go with it, unless a menu open now,
    /// in any window, reads them.
    fn hover_reaction_forget(&mut self, at: ChatMessage, cx: &mut Context<Self>) {
        let mut menu = false;
        self.in_every_window(cx, |app, _| {
            menu |= app
                .message_ui
                .menu
                .at()
                .is_some_and(|menu| menu.chat_id == at.chat && menu.message_id == at.message);
        });
        // A demo's options are seeded once; only a driver can ask again.
        if !menu && self.live.is_some() {
            self.forget_message_reactions(at.chat, at.message);
        }
    }

    /// The history painted: keep the button on its bubble, or drop it with
    /// the message (another chat, scrolled away, a menu, the setting off).
    fn hover_reaction_follow(&mut self, cx: &mut Context<Self>) {
        let HoverReaction::Shown(button) = &self.chat_ui.hover_reaction else {
            return;
        };
        let gone = !self.hover_reaction_listed(button.target)
            || self.message_ui.menu.is_open()
            || self.selecting_in(button.target.chat)
            || !self
                .session()
                .is_some_and(|s| s.settings.media_prefs.corner_reaction);
        let at = painted_now(button.bubble).and_then(|painted| painted.1);
        match at.filter(|_| !gone) {
            None => self.hover_reaction_drop(cx),
            Some(at) => {
                if let HoverReaction::Shown(button) = &mut self.chat_ui.hover_reaction
                    && button.at != at
                {
                    button.at = at;
                    cx.notify();
                }
            }
        }
    }

    fn hover_reaction_pick(
        &mut self,
        at: ChatMessage,
        item: Item,
        from: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        match item {
            Item::Paid => self.open_paid_box(at.chat, at.message, cx),
            Item::Reaction(choice) => {
                self.pick_reaction(at.chat, at.message, choice, from, cx);
            }
        }
        self.hover_reaction_hide(cx);
        cx.notify();
    }

    fn hover_reaction_wheel(&mut self, delta: f32, max: f32, cx: &mut Context<Self>) {
        if let HoverReaction::Shown(button) = &mut self.chat_ui.hover_reaction
            && matches!(button.shape, Shape::Open { .. })
        {
            let toward = if delta > 0. { 1. } else { -1. };
            // At most two reactions a turn (`kMaxReactionsScrollAtOnce`).
            let step = delta.abs().min(2. * STEP) * toward;
            button.scroll = (button.scroll + step).clamp(0., max);
            cx.notify();
        }
    }

    /// The button over the window, when this window has one.
    pub(super) fn hover_reaction_layer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (button, leaving) = match &self.chat_ui.hover_reaction {
            HoverReaction::Shown(button) => (button, None),
            HoverReaction::Leaving { button, since } => (button, Some(*since)),
            HoverReaction::Idle | HoverReaction::Resting { .. } => return None,
        };
        if !self.hover_reaction_listed(button.target) || self.message_ui.menu.is_open() {
            return None;
        }
        let items = self.hover_reaction_items(button.target);
        if items.is_empty() {
            return None;
        }
        let geometry = self.hover_reaction_geometry(button, items.len())?;
        let view = self.history.viewport.get()?.readable;
        let still = cx.reduce_motion()
            || quill::power_saving::on(quill::power_saving::Flag::EmojiChat)
            || quill::power_saving::on(quill::power_saving::Flag::EmojiReactions);
        // No ticks come to a window out of focus: everything is at its end.
        let ticking = self.frame.window_active.get() || crate::ui::frame_clock::assume_active();
        let animate = !still && ticking;
        let now = cx.background_executor().now();
        let target = button.target;
        let (open, opening) = match button.open(now) {
            (open, moving) if animate => (open, moving),
            _ => (
                match button.shape {
                    Shape::Open { .. } => 1.,
                    _ => 0.,
                },
                false,
            ),
        };
        let shown = button.shown.get().unwrap_or_else(|| {
            button.shown.set(Some(now));
            now
        });
        // Fading in or out; a finished fade out draws nothing.
        let presence = match leaving {
            Some(since) if animate => 1. - progress(since, TOGGLE, now),
            Some(_) => 0.,
            None if animate => progress(shown, TOGGLE, now),
            None => 1.,
        };
        if leaving.is_some() && presence <= 0. {
            let window = self.windows.scope;
            self.defer_screen(cx, move |this, cx| {
                this.in_window_scope(window, cx, |this, cx| {
                    if matches!(this.chat_ui.hover_reaction, HoverReaction::Leaving { .. }) {
                        this.hover_reaction_drop(cx);
                    }
                });
            });
            return None;
        }
        // Small until the pointer is near (`ScaleForState`).
        let big = button.near.is_some() || open > 0. || still;
        let grown = match button.near {
            Some(since) if animate => progress(since, TOGGLE, now),
            _ => 1.,
        };
        let scale = if big {
            SMALL + (1. - SMALL) * if still { 1. } else { grown }
        } else {
            SMALL
        };
        let scale = if still {
            1.
        } else {
            scale * (0.5 + 0.5 * presence)
        };
        let moving = opening
            || (animate && presence < 1.)
            || (animate && leaving.is_some())
            || (animate && button.near.is_some() && grown < 1.);
        if moving {
            self.request_app_tick(60, cx);
        }

        let mut bounds = geometry.open_box(open);
        if open == 0. && scale < 1. {
            let inset = point(
                px(WIDTH * (1. - scale) / 2.),
                px(HEIGHT * (1. - scale) / 2.),
            );
            bounds = Bounds::new(
                bounds.origin + inset,
                size(px(WIDTH * scale), px(HEIGHT * scale)),
            );
        }
        let height = f32::from(bounds.size.height);
        let scroll = button.scroll.min(geometry.max_scroll());
        let mut column = div()
            .id("hover-reaction")
            .debug_selector(|| "hover-reaction".into())
            .absolute()
            .left(bounds.origin.x - view.origin.x)
            .top(bounds.origin.y - view.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .overflow_hidden()
            .rounded(px(f32::from(bounds.size.width) / 2.))
            .menu_surface(self.look(), cx)
            .rounded(px(f32::from(bounds.size.width) / 2.))
            .opacity(presence);
        // The column takes the pointer while it stands.
        if leaving.is_none() {
            column =
                column
                    .occlude()
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                        let delta = f32::from(event.delta.pixel_delta(px(STEP)).y);
                        let delta = if geometry.up { delta } else { -delta };
                        this.hover_reaction_wheel(delta, geometry.max_scroll(), cx);
                        cx.stop_propagation();
                    }));
        }
        let showing = if open > 0. { items.len() } else { 1 };
        let skip = EXPANDED_SKIP * open;
        for (ix, item) in items.into_iter().take(showing).enumerate() {
            // From the quick reaction's end of the column.
            let offset = skip + ix as f32 * STEP - scroll * open;
            let cell_height = HEIGHT.min(height);
            let top = if geometry.up {
                height - cell_height - offset
            } else {
                offset
            };
            // Only what shows is built, so its appear starts as it does.
            if top + cell_height <= 0. || top >= height {
                continue;
            }
            let picture = match &item {
                Item::Reaction(choice) => self.strip_picture(
                    &button.strip,
                    ix,
                    choice,
                    (IMAGE * scale.min(1.), GLYPH * scale.min(1.)),
                    cx,
                ),
                Item::Paid => div()
                    .text_size(px(GLYPH * scale))
                    .child("\u{2B50}")
                    .into_any_element(),
            };
            let label: SharedString = match &item {
                Item::Reaction(ReactionChoice::Emoji(emoji)) => {
                    tr_with(keys::Q_MISC_REACT, &[("emoji", &emoji.to_string())]).into()
                }
                Item::Reaction(ReactionChoice::CustomEmoji(_)) => {
                    tr(keys::Q_MISC_REACT_WITH_CUSTOM_EMOJI).into()
                }
                Item::Paid => tr(keys::PAID_REACTION_TITLE).into(),
            };
            let pressed = crate::ui::history::PressedCell::default();
            let probe = crate::ui::history::press_probe(&pressed);
            let strip = button.strip.clone();
            let mut cell = div()
                .id(("hover-reaction-item", ix as u64))
                .debug_selector(move || format!("hover-reaction-item-{ix}"))
                .absolute()
                .left_0()
                .top(px(top))
                .w(bounds.size.width)
                .h(px(cell_height))
                .flex()
                .items_center()
                .justify_center()
                .role(Role::Button)
                .aria_label(label)
                .child(picture)
                .child(probe);
            if leaving.is_none() {
                cell = cell
                    .cursor_pointer()
                    .on_hover(cx.listener(move |_, over: &bool, _, cx| {
                        let now = cx.background_executor().now();
                        if *over {
                            strip.select(Some(ix), now);
                        } else if strip.over() == Some(ix) {
                            strip.select(None, now);
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let from = pressed.get().unwrap_or_else(|| window.mouse_position());
                        this.hover_reaction_pick(target, item.clone(), from, cx);
                    }));
            }
            column = column.child(cell);
        }
        // `paintInnerGradients`: over each end the column goes on past.
        if open > 0. {
            let fill = cx.theme().popover;
            let (near, far) = (scroll > 0., scroll < geometry.max_scroll());
            for (shown, top) in [(far, geometry.up), (near, !geometry.up)] {
                if !shown {
                    continue;
                }
                // Opaque at the box's edge: 180deg runs top to bottom.
                let angle = if top { 180. } else { 0. };
                let fade = linear_gradient(
                    angle,
                    linear_color_stop(fill.opacity(open), 0.),
                    linear_color_stop(fill.opacity(0.), 1.),
                );
                column = column.child(
                    div()
                        .absolute()
                        .left_0()
                        .w(bounds.size.width)
                        .h(px(FADE.min(height)))
                        .when(top, |this| this.top_0())
                        .when(!top, |this| this.bottom_0())
                        .bg(fade),
                );
            }
        }
        Some(
            anchored()
                .position(view.origin)
                .child(
                    div()
                        .relative()
                        .w(view.size.width)
                        .h(view.size.height)
                        .overflow_hidden()
                        .child(column),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ADDED_MAX, Geometry, MIN_SKIP, STEP};
    use gpui_kit::{Bounds, Pixels, point, px, size};

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn the_button_sits_on_the_outer_lower_corner() {
        let view = bounds(0., 0., 800., 600.);
        let bubble = bounds(100., 200., 200., 50.);
        let center = |right, fast_share| {
            let base = Geometry::new(bubble, view, right, fast_share, 5).base;
            (f32::from(base.center().x), f32::from(base.center().y))
        };
        assert_eq!(center(false, false), (307., 241.));
        assert_eq!(center(false, true), (300., 241.));
        assert_eq!(center(true, false), (93., 241.));
        let flush = bounds(0., 200., 800., 50.);
        let base = Geometry::new(flush, view, false, false, 5).base;
        assert_eq!(f32::from(base.center().x), 800. - MIN_SKIP);
    }

    #[test]
    fn the_column_opens_up_unless_only_down_has_room() {
        let view = bounds(0., 100., 800., 500.);
        let up = |y, count| Geometry::new(bounds(100., y, 200., 40.), view, false, false, count);
        assert!(up(300., 8).up);
        assert!(!up(110., 8).up);
        assert_eq!(up(300., 8).visible, ADDED_MAX);
        assert_eq!(up(300., 8).max_scroll(), 7. * STEP + 4. - ADDED_MAX);
        assert_eq!(up(300., 1).visible, 0.);
    }
}
