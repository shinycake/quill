//! Dragging a photo or video of the send box to another place in the tray
//! (tdesktop `AlbumPreview`): the tile lifts off under the pointer, the one
//! it is over shows the side it will land on, and releasing there moves it,
//! shifting the ones in between.
//!
//! The drag is GPUI's, and [`TileDrag`] is what this window knows of it:
//! the tray as it was when the tile was lifted. Entries are matched by
//! [`AttachmentId`], so two tiles of one file stay apart. A tray that
//! changed under the drag (a file added or removed, here or in another
//! window of the chat, "Group media", "Send as files") ends it, as do
//! Escape, the window losing focus, another chat and the box closing.
#![deny(clippy::indexing_slicing)]

use super::tiles::spoiler_veil;
use crate::ui::app::QuillApp;
use crate::ui::composer_sends::SendSlot;
use crate::ui::dialog_image_cache;
use crate::ui::image_budget::{BoundedImageCache, CacheScope};
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::album::AlbumRect;
use quill::composer::{AttachmentId, AttachmentKind, ComposerAttachment};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// How much smaller the lifted tile gets, and how long it takes.
const LIFT_SCALE: f32 = 0.92;
const LIFT: Duration = Duration::from_millis(120);

/// The tray a drag started on. It holds only while the open tray is still
/// exactly this.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::ui) struct DraggedTray {
    slot: SendSlot,
    order: Vec<(AttachmentId, AttachmentKind)>,
    grouped: bool,
}

/// This window's tile drag.
#[derive(Debug, Default)]
pub(in crate::ui) enum TileDrag {
    #[default]
    Idle,
    Dragging {
        tray: DraggedTray,
        moved: AttachmentId,
        /// The picture under the pointer draws while this lives, so ending
        /// the drag takes it away wherever it is ended from.
        _shown: Rc<()>,
    },
}

/// What a lifted tile carries to the tile it is dropped on.
#[derive(Clone)]
struct TileMove {
    id: AttachmentId,
}

/// The lifted tile, drawn by GPUI under the pointer.
struct LiftedTile {
    shown: Weak<()>,
    picture: Option<PathBuf>,
    /// Stands in for a picture that is not there.
    icon: IconName,
    spoiler: bool,
    size: Size<Pixels>,
    /// The window's image cache: GPUI draws a drag outside every scope, so
    /// without it the full picture stays in GPUI's cache for good.
    cache: Option<Entity<BoundedImageCache>>,
    _blur: Subscription,
}

impl Render for LiftedTile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tile = self.draw(cx);
        match self.cache.clone() {
            Some(cache) => CacheScope::new(cache, tile).into_any_element(),
            None => tile,
        }
    }
}

impl LiftedTile {
    fn draw(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.shown.upgrade().is_none() {
            return div().into_any_element();
        }
        let size = self.size;
        let theme = cx.theme();
        let (surface, ring, muted) = (theme.muted, theme.primary, theme.muted_foreground);
        let icon = self.icon;
        let lifted = div()
            .debug_selector(|| "send-card-ghost".to_string())
            .relative()
            .overflow_hidden()
            .rounded(theme.radius)
            .border_2()
            .border_color(ring)
            .bg(surface)
            .map(|this| match self.picture.clone() {
                Some(path) => this.child(
                    img(path)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                ),
                None => this.child(
                    div()
                        .debug_selector(|| "send-card-ghost-icon".to_string())
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size(px(24.)).text_color(muted)),
                ),
            })
            .shadow_lg()
            // A hidden picture stays hidden while it moves.
            .when(self.spoiler, |this| {
                this.child(spoiler_veil(Default::default(), false))
            });
        // Shrinks about its middle, from the tile it was.
        let at = move |this: Div, scale: f32| {
            let (width, height) = (size.width * scale, size.height * scale);
            this.ml((size.width - width) / 2.)
                .mt((size.height - height) / 2.)
                .w(width)
                .h(height)
                .opacity(0.92)
        };
        let frame = div()
            .debug_selector(|| "send-card-ghost-frame".to_string())
            .w(size.width)
            .h(size.height);
        if cx.reduce_motion() {
            return frame.child(at(lifted, LIFT_SCALE)).into_any_element();
        }
        frame
            .child(lifted.with_animation(
                "send-card-lift",
                Animation::new(LIFT).with_easing(ease_out_quint()),
                move |this, delta| at(this, 1. - (1. - LIFT_SCALE) * delta),
            ))
            .into_any_element()
    }
}

impl QuillApp {
    /// The open tray as a drag sees it.
    fn dragged_tray(&self) -> Option<DraggedTray> {
        Some(DraggedTray {
            slot: self.send_slot()?,
            order: self
                .pending_attachments()
                .iter()
                .map(|attachment| (attachment.id, attachment.kind))
                .collect(),
            grouped: self.composer_group_media_effective(),
        })
    }

    /// There is a second picture to trade places with, and no send is
    /// reading the tray (it goes out in the order it was taken).
    fn tiles_can_move(&self) -> bool {
        self.pending_attachments()
            .iter()
            .filter(|attachment| attachment.is_media())
            .nth(1)
            .is_some()
            && self
                .send_slot()
                .is_some_and(|slot| !self.composer_sends.prep.is_preparing(&slot))
    }

    /// The tile being dragged in the open tray.
    fn dragged_tile(&self) -> Option<AttachmentId> {
        match &self.composer_ui.send_box.tile_drag {
            TileDrag::Idle => None,
            TileDrag::Dragging { moved, .. } => Some(*moved),
        }
    }

    /// Forget the drag. GPUI's part of it, if it is still on, draws nothing
    /// and drops on nothing.
    pub(in crate::ui) fn cancel_tile_drag(&mut self) {
        self.composer_ui.send_box.tile_drag = TileDrag::Idle;
    }

    /// End a drag under way, pointer and all. `false` when there was none.
    pub(in crate::ui) fn stop_tile_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let dragging = self.dragged_tile().is_some() && cx.has_active_drag();
        self.cancel_tile_drag();
        if dragging {
            cx.stop_active_drag(window);
            cx.notify();
        }
        dragging
    }

    /// Before the box draws: a drag that was released outside every tile,
    /// or whose tray is no longer what it was, is over.
    pub(super) fn settle_tile_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let TileDrag::Dragging { tray, .. } = &self.composer_ui.send_box.tile_drag else {
            return;
        };
        if !cx.has_active_drag() {
            self.cancel_tile_drag();
        } else if self.dragged_tray().as_ref() != Some(tray) || !self.tiles_can_move() {
            self.stop_tile_drag(window, cx);
        }
    }

    fn lift_tile(&mut self, id: AttachmentId) -> Weak<()> {
        let Some(tray) = self.dragged_tray() else {
            return Weak::new();
        };
        let shown = Rc::new(());
        let weak = Rc::downgrade(&shown);
        self.composer_ui.send_box.tile_drag = TileDrag::Dragging {
            tray,
            moved: id,
            _shown: shown,
        };
        weak
    }

    /// The lifted tile was released on the tile of `onto`.
    fn drop_tile(&mut self, id: AttachmentId, onto: AttachmentId, cx: &mut Context<Self>) {
        let TileDrag::Dragging { tray, moved, .. } =
            std::mem::take(&mut self.composer_ui.send_box.tile_drag)
        else {
            return;
        };
        if moved != id || self.dragged_tray() != Some(tray) || !self.tiles_can_move() {
            return;
        }
        self.update_pending_attachments(|list| ComposerAttachment::move_media(list, id, onto));
        cx.notify();
    }

    /// `element` takes a lifted tile for the tile of `onto`.
    pub(super) fn drop_on_tile<E: InteractiveElement>(
        &self,
        element: E,
        onto: AttachmentId,
        cx: &mut Context<Self>,
    ) -> E {
        element.on_drop(cx.listener(move |this, drag: &TileMove, window, cx| {
            this.in_window_of(window, cx, |this, _, cx| this.drop_tile(drag.id, onto, cx));
        }))
    }

    /// The tile of the tray's entry `index`, `tile` in its mosaic, as a
    /// handle to drag and a place to drop on.
    pub(super) fn draggable_tile(
        &self,
        element: Stateful<Div>,
        index: usize,
        tile: &AlbumRect,
        picture: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(attachment) = self.pending_attachments().get(index) else {
            return element;
        };
        if !attachment.is_media() || !self.tiles_can_move() {
            return element;
        }
        let icon = match attachment.kind {
            AttachmentKind::Photo => IconName::Image,
            _ => IconName::Film,
        };
        let (id, spoiler) = (attachment.id, attachment.spoiler);
        let size = size(px(tile.width as f32), px(tile.height as f32));
        let dragged = self.dragged_tile().filter(|_| cx.has_active_drag());
        let owner = cx.entity().downgrade();
        let shade = cx.theme().background.opacity(0.6);
        let element = self.drop_on_tile(element, id, cx);
        element
            .cursor_grab()
            .on_drag(TileMove { id }, move |drag, _, window, cx| {
                let (shown, cache) = owner
                    .update(cx, |this, cx| {
                        let cache = dialog_image_cache::of_window(this, window);
                        let shown = this
                            .in_window_of(window, cx, |this, _, _| this.lift_tile(drag.id))
                            .unwrap_or_default();
                        cx.notify();
                        (shown, cache)
                    })
                    .unwrap_or_default();
                // The pointer holds it from here on.
                window.defer(cx, |window, cx| {
                    cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
                });
                let owner = owner.clone();
                let picture = picture.clone();
                cx.new(|cx| LiftedTile {
                    shown,
                    picture,
                    icon,
                    spoiler,
                    size,
                    cache,
                    _blur: cx.observe_window_activation(window, move |_, window, cx| {
                        if window.is_window_active() {
                            return;
                        }
                        let _ = owner.update(cx, |this, cx| {
                            this.in_window_of(window, cx, |this, window, cx| {
                                this.stop_tile_drag(window, cx)
                            });
                        });
                    }),
                })
            })
            // The place it was lifted from stays, dimmed.
            .when(dragged == Some(id), |this| {
                this.child(
                    div()
                        .debug_selector(move || format!("send-card-lifted-{index}"))
                        .absolute()
                        .inset_0()
                        .bg(shade),
                )
            })
    }

    /// The ring of the tile of the tray's entry `index` while another is
    /// carried over it, heavier on the side that one will land.
    pub(super) fn tile_drop_mark(&self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let attachment = self.pending_attachments().get(index)?;
        let id = attachment.id;
        let moved = self.dragged_tile().filter(|_| cx.has_active_drag())?;
        if moved == id || !attachment.is_media() || !self.tiles_can_move() {
            return None;
        }
        // Which way the tile being dragged comes from.
        let place = |wanted: AttachmentId| {
            self.pending_attachments()
                .iter()
                .position(|attachment| attachment.id == wanted)
        };
        let moving_later = place(moved) < place(id);
        let ring = cx.theme().primary;
        Some(
            div()
                .id(("send-card-drop", index as u64))
                .debug_selector(move || format!("send-card-drop-{index}"))
                .absolute()
                .inset_0()
                .border_2()
                .border_color(transparent_black())
                .drag_over::<TileMove>(move |style, _, _, _| {
                    let style = style.border_color(ring);
                    if moving_later {
                        style.border_r(px(6.))
                    } else {
                        style.border_l(px(6.))
                    }
                })
                .into_any_element(),
        )
    }
}
