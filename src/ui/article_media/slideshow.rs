//! A slideshow: one picture at a time in a box all of them fit, the round
//! buttons that step through them and wrap around, and a dot for each
//! (tdesktop `IvHistoryViewSlideshowBlock`, `iv_markdown_slideshow_chrome`).

use super::super::{bg_canvas, text_primary};
use super::*;
use crate::ui::pressable::PressableDiv;
use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use std::collections::HashMap;

/// `slideshowMinHeight`, `navButtonSize`, `navButtonSkip`, `dotSize`,
/// `dotSkip` and `dotsBottomSkip` of `defaultMarkdownGroupedMedia`.
const MIN_HEIGHT: i32 = 200;
const BUTTON: i32 = 36;
const BUTTON_SKIP: i32 = 12;
const DOT: f32 = 6.;
const DOT_ADVANCE: i32 = 14;
const DOTS_BOTTOM: f32 = 12.;
/// `kInactiveDotOpacity` and `dotsBgOpacity`.
const DOT_RESTING: f32 = 0.5;
const DOTS_SHADE: f32 = 0.34;

/// Which picture each slideshow of a chat is on, by its first item's id;
/// one that was never stepped is on its first.
#[derive(Debug, Default)]
pub(in crate::ui) struct ArticleSlides(HashMap<MessageId, usize>);

impl ArticleSlides {
    /// The picture shown of `count`: an edit may have left fewer.
    pub(super) fn shown(&self, show: MessageId, count: usize) -> usize {
        self.0
            .get(&show)
            .copied()
            .unwrap_or(0)
            .min(count.saturating_sub(1))
    }

    /// The next picture, or the one before; either end leads to the other.
    pub(super) fn step(&mut self, show: MessageId, count: usize, back: bool) {
        let last = count.saturating_sub(1);
        let at = self.shown(show, count);
        let to = match back {
            true => at.checked_sub(1).unwrap_or(last),
            false if at >= last => 0,
            false => at + 1,
        };
        self.0.insert(show, to);
    }
}

/// The height of a slideshow `width` wide: its tallest picture's, none of
/// them counted taller than wide.
fn stage_height(sizes: &[Option<(i32, i32)>], width: i32) -> i32 {
    sizes
        .iter()
        .map(|size| {
            let (w, h) = size.unwrap_or((3, 2));
            let natural = (i64::from(width) * i64::from(h.max(1))) / i64::from(w.max(1));
            i32::try_from(natural).unwrap_or(i32::MAX).min(width)
        })
        .fold(MIN_HEIGHT, i32::max)
}

/// The box of a picture of `size` whole inside `stage`.
fn fitted(size: Option<(i32, i32)>, (width, height): (i32, i32)) -> (Pixels, Pixels) {
    let (w, h) = size.map_or((3., 2.), |(w, h)| (w.max(1) as f32, h.max(1) as f32));
    let scale = (width as f32 / w).min(height as f32 / h);
    (
        px((w * scale).round().max(1.)),
        px((h * scale).round().max(1.)),
    )
}

impl QuillApp {
    pub(super) fn article_slideshow(
        &self,
        host: &ArticleHost,
        items: &[ArticleItem],
        width: i32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let show = MessageId(self.article_row(host, items));
        let count = items.len();
        let at = self.chat_ui.article_slides.shown(show, count);
        let Some(item) = items.get(at) else {
            return div().into_any_element();
        };
        let sizes: Vec<_> = items
            .iter()
            .map(|item| picture_size(&item.content))
            .collect();
        let height = stage_height(&sizes, width);
        let frame = fitted(picture_size(&item.content), (width, height));
        let corners = MediaCorners::small();
        let picture = self.article_picture(host, item, frame, corners, cx);
        div()
            .id(format!("article-slides-{}", show.0))
            .test_support()
            .relative()
            .w(px(width as f32))
            .h(px(height as f32))
            .map(|this| corners.round(this))
            .overflow_hidden()
            .bg(gpui_kit::black())
            .flex()
            .items_center()
            .justify_center()
            .child(picture)
            .child(self.slide_button(show, count, true, (width, height), cx))
            .child(self.slide_button(show, count, false, (width, height), cx))
            .child(dots(count, at, width))
            .into_any_element()
    }

    fn slide_button(
        &self,
        show: MessageId,
        count: usize,
        back: bool,
        (width, height): (i32, i32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = BUTTON.min(height).min((width - 2 * BUTTON_SKIP) / 2).max(0);
        let (icon, label, side) = match back {
            true => (IconName::ChevronLeft, tr(keys::Q_AV_PREVIOUS), "previous"),
            false => (IconName::ChevronRight, tr(keys::Q_AV_NEXT), "next"),
        };
        div()
            .id(format!("article-slide-{side}-{}", show.0))
            .absolute()
            .top(px(((height - size) / 2) as f32))
            .map(|this| match back {
                true => this.left(px(BUTTON_SKIP as f32)),
                false => this.right(px(BUTTON_SKIP as f32)),
            })
            .size(px(size as f32))
            .rounded_full()
            .bg(bg_canvas())
            .text_color(text_primary())
            .flex()
            .items_center()
            .justify_center()
            .role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .cursor_pointer()
            .hover(|this| this.opacity(0.85))
            .focus_ring_visible(cx.theme())
            .child(Icon::new(icon).size(px(20.)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.chat_ui.article_slides.step(show, count, back);
                this.notify_conversation(cx);
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }
}

/// One dot a picture, as many as fit, the shown one bright
/// (`ComputeSlideshowDots`).
fn dots(count: usize, at: usize, width: i32) -> AnyElement {
    let room = (width - 2 * BUTTON_SKIP - DOT_ADVANCE) / DOT_ADVANCE;
    let visible = usize::try_from(room).unwrap_or(0).clamp(1, count.max(1));
    let first = at
        .saturating_sub(visible / 2)
        .min(count - visible.min(count));
    div()
        .absolute()
        .bottom(px(DOTS_BOTTOM))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .flex()
                .items_center()
                .h(px(DOT_ADVANCE as f32))
                .rounded_full()
                .bg(gpui_kit::black().opacity(DOTS_SHADE))
                .children((first..first + visible).map(|dot| {
                    div()
                        .w(px(DOT_ADVANCE as f32))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .size(px(DOT))
                                .rounded_full()
                                .bg(gpui_kit::white())
                                .when(dot != at, |this| this.opacity(DOT_RESTING)),
                        )
                })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::rust_2021::test;

    #[test]
    fn stepping_wraps_at_both_ends() {
        let mut slides = ArticleSlides::default();
        let show = MessageId(5);
        assert_eq!(slides.shown(show, 3), 0);
        slides.step(show, 3, true);
        assert_eq!(slides.shown(show, 3), 2);
        slides.step(show, 3, false);
        assert_eq!(slides.shown(show, 3), 0);
        slides.step(show, 3, false);
        slides.step(show, 3, false);
        // Another slideshow is its own, and one that lost pictures shows
        // its last.
        assert_eq!(slides.shown(MessageId(6), 3), 0);
        assert_eq!(slides.shown(show, 2), 1);
        assert_eq!(slides.shown(show, 0), 0);
    }

    #[test]
    fn the_stage_holds_every_picture_whole() {
        let sizes = [Some((1600, 900)), Some((900, 1600)), None];
        // The tall one is not counted taller than wide.
        assert_eq!(stage_height(&sizes, 400), 400);
        assert_eq!(stage_height(&[Some((1600, 400))], 400), MIN_HEIGHT);
        assert_eq!(stage_height(&[Some((0, 0))], 400), 400);
        for size in sizes {
            let (w, h) = fitted(size, (400, 400));
            assert!(w <= px(400.) && h <= px(400.), "{w:?} x {h:?}");
        }
        assert_eq!(fitted(Some((900, 1600)), (400, 400)).1, px(400.));
    }
}
