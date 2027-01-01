//! A slideshow: one picture at a time in a box all of them fit, the round
//! buttons that step through them and wrap around, and a dot for each
//! (tdesktop `IvHistoryViewSlideshowBlock`, `iv_markdown_slideshow_chrome`).

use super::super::{bg_canvas, text_primary};
use super::*;
use crate::ui::pressable::PressableDiv;
use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use quill::ids::FileId;
use quill::lang::tr_with;
use std::collections::HashMap;
use std::rc::Rc;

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

/// A picture of a slideshow: its file, and how many of the same file come
/// before it there.
type Slide = (Option<FileId>, usize);

/// The pictures the slideshows of a chat were stepped to, by the article's
/// first item id; one that was never stepped is on its first. They go by
/// their file, so a slideshow an edit moved or changed stays on its picture.
#[derive(Debug, Default)]
pub(in crate::ui) struct ArticleSlides(HashMap<MessageId, Vec<Slide>>);

fn slide(files: &[Option<FileId>], at: usize) -> Slide {
    let file = files.get(at).copied().flatten();
    let before = files.iter().take(at).filter(|other| **other == file);
    (file, before.count())
}

impl ArticleSlides {
    /// Which of the pictures `files` is shown.
    pub(super) fn shown(&self, article: MessageId, files: &[Option<FileId>]) -> usize {
        let stepped = self.0.get(&article).map_or(&[][..], Vec::as_slice);
        (0..files.len())
            .find(|at| stepped.contains(&slide(files, *at)))
            .unwrap_or(0)
    }

    /// The next picture, or the one before; either end leads to the other.
    pub(super) fn step(&mut self, article: MessageId, files: &[Option<FileId>], back: bool) {
        let last = files.len().saturating_sub(1);
        let at = self.shown(article, files);
        let to = match back {
            true => at.checked_sub(1).unwrap_or(last),
            false if at >= last => 0,
            false => at + 1,
        };
        let stepped = self.0.entry(article).or_default();
        stepped.retain(|(file, _)| !files.contains(file));
        stepped.push(slide(files, to));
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
        let show = self.article_row(host, items);
        let article = host.owner.item_id(0);
        let count = items.len();
        let files: Rc<[_]> = items.iter().map(|item| item_file(&item.content)).collect();
        let at = self.chat_ui.article_slides.shown(article, &files);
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
        let (n, amount) = ((at + 1).to_string(), count.to_string());
        let place = [("n", n.as_str()), ("amount", amount.as_str())];
        let step = |back, cx: &mut Context<Self>| {
            self.slide_button((show, article), &files, back, (width, height), cx)
        };
        div()
            .id(format!("article-slides-{show}"))
            .role(Role::Group)
            .aria_label(tr_with(keys::MEDIAVIEW_N_OF_AMOUNT, &place))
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
            .child(step(true, cx))
            .child(step(false, cx))
            .child(dots(count, at, width))
            .into_any_element()
    }

    fn slide_button(
        &self,
        (show, article): (i64, MessageId),
        files: &Rc<[Option<FileId>]>,
        back: bool,
        (width, height): (i32, i32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = BUTTON.min(height).min((width - 2 * BUTTON_SKIP) / 2).max(0);
        let (icon, label, side) = match back {
            true => (IconName::ChevronLeft, tr(keys::Q_AV_PREVIOUS), "previous"),
            false => (IconName::ChevronRight, tr(keys::Q_AV_NEXT), "next"),
        };
        let files = files.clone();
        div()
            .id(format!("article-slide-{side}-{show}"))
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
                this.chat_ui.article_slides.step(article, &files, back);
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
        let article = MessageId(5);
        let files = |ids: &[i32]| -> Vec<_> { ids.iter().map(|id| Some(FileId(*id))).collect() };
        let three = files(&[1, 2, 3]);
        assert_eq!(slides.shown(article, &three), 0);
        slides.step(article, &three, true);
        assert_eq!(slides.shown(article, &three), 2);
        slides.step(article, &three, false);
        assert_eq!(slides.shown(article, &three), 0);
        slides.step(article, &three, false);
        // Another slideshow is its own, and so is another article's.
        assert_eq!(slides.shown(article, &files(&[7, 8])), 0);
        assert_eq!(slides.shown(MessageId(6), &three), 0);
        // An edit: the picture moved, then went.
        assert_eq!(slides.shown(article, &files(&[9, 1, 2])), 2);
        assert_eq!(slides.shown(article, &files(&[1, 3])), 0);
        assert_eq!(slides.shown(article, &[]), 0);
        // The same picture twice is two slides.
        let twice = files(&[4, 4, 5]);
        for shown in [1, 2, 0] {
            slides.step(article, &twice, false);
            assert_eq!(slides.shown(article, &twice), shown);
        }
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
