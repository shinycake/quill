//! A link preview card's texts, cut to the lines Telegram Desktop gives them
//! (`WebPage::countCurrentSize`): five between the site name (one), the
//! title (two) and the description (the rest), ending in an ellipsis.
//!
//! The description's share depends on how the title wraps, so each text
//! is measured and cut at the width the card gives it, with the same
//! shaping that draws it. It is drawn by [`SelectableRichText`], and a
//! selection taking the ellipsis copies the hidden rest too.
#![deny(clippy::indexing_slicing)]

use super::super::paragraph_cache;
use super::super::selectable_text::{CARD_PIECE, Clipped, SelectableRichText, message_order};
use super::*;
use crate::ui::history::bubble_width::{PREVIEW_LINES, PREVIEW_TITLE_LINES};
use unicode_segmentation::UnicodeSegmentation as _;

const ELLIPSIS: &str = "\u{2026}";

/// How many lines a text of the card may take.
#[derive(Clone)]
pub(super) enum LineBudget {
    Fixed(usize),
    /// The description's: what `linesMax` leaves after the site name
    /// (`site` lines) and the title, wrapped at the description's width.
    Rest {
        site: usize,
        /// Empty without a title.
        title: SharedString,
        title_size: Pixels,
    },
}

/// One text of a link preview card, selectable like the message's own.
/// `part` is its place in the card: site name, title, description, URL.
pub(super) fn card_text(
    msg_key: (i64, u64),
    part: u64,
    above: bool,
    text: String,
    budget: LineBudget,
) -> AnyElement {
    let piece = if above { part } else { CARD_PIECE + part };
    div()
        .debug_selector(move || format!("link-preview-text-{}-{part}", msg_key.1))
        .min_w_0()
        .child(CardText {
            id: format!("link-preview-text-{}-{part}", msg_key.1).into(),
            msg_key,
            order: message_order(msg_key.1, piece, false),
            text: text.into(),
            budget,
            reveal: crate::ui::text_reveal::current(),
            drawn: None,
        })
        .into_any_element()
}

struct CardText {
    id: SharedString,
    msg_key: (i64, u64),
    order: u64,
    text: SharedString,
    budget: LineBudget,
    reveal: Option<crate::ui::text_reveal::RevealPaint>,
    drawn: Option<AnyElement>,
}

/// A text as it is drawn: all of it, or a prefix and an ellipsis.
#[derive(Debug, PartialEq, Eq)]
struct Fit {
    visible: String,
    /// Bytes of the source `visible` starts with.
    kept: usize,
    cut: bool,
}

/// `text` within `max` rows, `rows` counting the rows a text takes drawn.
/// What is cut ends at a character boundary, without the blanks before the
/// ellipsis.
fn fit(text: &str, max: usize, mut rows: impl FnMut(&str) -> usize) -> Fit {
    let content = text.trim_end();
    let whole = Fit {
        visible: content.to_string(),
        kept: content.len(),
        cut: false,
    };
    if content.is_empty() || rows(content) <= max {
        return whole;
    }
    let cut_at = |end: usize| {
        let kept = content.get(..end).unwrap_or_default().trim_end();
        Fit {
            visible: format!("{kept}{ELLIPSIS}"),
            kept: kept.len(),
            cut: true,
        }
    };
    let mut ends = content
        .grapheme_indices(true)
        .map(|(at, _)| at)
        .skip(1)
        .chain(std::iter::once(content.len()));
    // Ends are taken in doubling steps until one no longer fits, so a long
    // text costs about what is shown of it; then the last step is halved.
    let mut tried: Vec<usize> = Vec::new();
    let mut fitting = 0;
    let mut step = 32;
    loop {
        tried.extend(ends.by_ref().take(step));
        let Some(&last) = tried.last() else { break };
        if rows(&cut_at(last).visible) > max {
            break;
        }
        fitting = last;
        if tried.len() < step {
            break;
        }
        tried.clear();
        step *= 2;
    }
    let (mut low, mut high) = (0, tried.len());
    while low < high {
        let mid = low + (high - low) / 2;
        let Some(&end) = tried.get(mid) else { break };
        if rows(&cut_at(end).visible) <= max {
            fitting = fitting.max(end);
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    cut_at(fitting)
}

/// The widest row and the number of rows of `text` in `style`, wrapped at
/// `wrap`: what `SelectableRichText` draws it as.
fn measure(
    text: &str,
    style: &TextStyle,
    wrap: Option<Pixels>,
    window: &mut Window,
) -> (Pixels, usize) {
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = line_height(style, window);
    let text: SharedString = text.to_string().into();
    let runs = [style.to_run(text.len())];
    // Right-to-left text is wrapped by the bidirectional layout.
    if quill::text::has_rtl_text(&text)
        && let Some(size) =
            paragraph_cache::measure(&text, &runs, font_size, line_height, wrap, window)
    {
        let rows = (size.height / line_height).round().max(1.) as usize;
        return (size.width, rows);
    }
    let Ok(lines) = window
        .text_system()
        .shape_text(text, font_size, &runs, wrap, None)
    else {
        return (px(0.), 1);
    };
    let width = lines
        .iter()
        .fold(px(0.), |width, line| width.max(line.width()));
    let rows = lines
        .iter()
        .map(|line| line.wrap_boundaries().len() + 1)
        .sum::<usize>();
    (width, rows.max(1))
}

fn line_height(style: &TextStyle, window: &Window) -> Pixels {
    let font_size = style.font_size.to_pixels(window.rem_size());
    window.pixel_snap(
        style
            .line_height
            .to_pixels(font_size.into(), window.rem_size()),
    )
}

/// The rows `budget` allows a text of `style` at `wrap`.
fn max_rows(
    budget: &LineBudget,
    style: &TextStyle,
    wrap: Option<Pixels>,
    window: &mut Window,
) -> usize {
    match budget {
        LineBudget::Fixed(rows) => *rows,
        LineBudget::Rest {
            site,
            title,
            title_size,
        } => {
            let title_rows = if title.is_empty() {
                0
            } else {
                let title_style = TextStyle {
                    font_size: (*title_size).into(),
                    font_weight: FontWeight::MEDIUM,
                    ..style.clone()
                };
                measure(title, &title_style, wrap, window)
                    .1
                    .min(PREVIEW_TITLE_LINES)
            };
            PREVIEW_LINES.saturating_sub(site + title_rows)
        }
    }
}

/// `text` cut for `budget` at `wrap`.
fn fitted(
    text: &str,
    budget: &LineBudget,
    style: &TextStyle,
    wrap: Option<Pixels>,
    window: &mut Window,
) -> Fit {
    let max = max_rows(budget, style, wrap, window);
    fit(text, max, |candidate| {
        measure(candidate, style, wrap, window).1
    })
}

impl Element for CardText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let text = self.text.clone();
        let budget = self.budget.clone();
        let mut layout_style = Style::default();
        layout_style.min_size.width = px(0.).into();
        let id =
            window.request_measured_layout(layout_style, move |known, available, window, _| {
                let wrap = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let shown = fitted(&text, &budget, &style, wrap, window);
                let (mut width, rows) = measure(&shown.visible, &style, wrap, window);
                // Unconstrained, the card is as wide as the whole text asks
                // (`Ui::Text::String::maxWidth`), cut or not.
                if wrap.is_none() && shown.cut {
                    width = measure(&text, &style, None, window).0;
                }
                size(width.ceil(), line_height(&style, window) * rows as f32)
            });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let shown = fitted(
            &self.text,
            &self.budget,
            &style,
            Some(bounds.size.width),
            window,
        );
        let visible: SharedString = shown.visible.into();
        let selectable =
            SelectableRichText::new(self.id.clone(), visible.clone(), StyledText::new(visible))
                .bidi(Vec::new(), Vec::new())
                .selection_color(accent().opacity(0.35).into())
                .message(self.msg_key)
                .document_order(self.order)
                .beside_message_text()
                .revealing(self.reveal.clone())
                .clipped(Clipped {
                    source: self.text.clone(),
                    kept: shown.kept,
                    elided: shown.cut,
                });
        let mut drawn = div()
            .w(bounds.size.width)
            .child(selectable)
            .into_any_element();
        drawn.prepaint_as_root(
            bounds.origin,
            size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::MinContent,
            ),
            window,
            cx,
        );
        self.drawn = Some(drawn);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(drawn) = self.drawn.as_mut() {
            drawn.paint(window, cx);
        }
    }
}

/// The lines `text` wraps to at `width`, at most `max`; none when empty.
fn wrapped_lines(
    cx: &App,
    text: &str,
    size: Pixels,
    weight: FontWeight,
    width: i32,
    max: usize,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut face = font(cx.theme().font_family.clone());
    face.weight = weight;
    let mut wrapper = cx.text_system().line_wrapper(face, size);
    let mut lines = 0;
    for line in text.split('\n') {
        if lines >= max {
            break;
        }
        let fragments = [LineFragment::text(line)];
        lines += 1 + wrapper
            .wrap_line(
                &fragments,
                px(width.max(1) as f32),
                IndentAdjustment::NoIndent,
            )
            .take(max)
            .count();
    }
    lines.min(max)
}

/// The box of a link preview's picture, as `WebPage::countCurrentSize`
/// sizes it: the large photo across the card's inside
/// (`bubble_width::preview_photo_frame`), the small thumbnail as tall as
/// the copy beside it up to five lines and at most square
/// (`bubble_width::article_thumb`).
pub(super) fn preview_frame(
    preview: &quill::telegram::envelope::LinkPreview,
    photo: &quill::telegram::envelope::PhotoContent,
    font: Pixels,
    small: Pixels,
    room: crate::ui::history::bubble_width::BubbleRoom,
    cx: &App,
) -> ThumbFrame {
    use crate::ui::history::bubble_width::{
        CopyLines, article_thumb, preview_inner_max, preview_photo_frame,
    };
    let dims = photo
        .largest_size()
        .or_else(|| photo.thumb_size())
        .map_or((0, 0), |size| (size.width, size.height));
    if preview.show_large_media {
        let (w, h) = preview_photo_frame(dims, room);
        return ThumbFrame::Fill {
            min_width: px(w as f32),
            ratio: w as f32 / h.max(1) as f32,
        };
    }
    // The bubble's line height (`relative(1.4)`).
    let heights = (f32::from(font) * 1.4, f32::from(small) * 1.4);
    let site = usize::from(!preview.site_name.is_empty());
    let title = preview.title.replace('\n', " ");
    let description = preview.description.trim_end();
    let (w, h) = article_thumb(dims, heights, preview_inner_max(room), |width| {
        let title = wrapped_lines(
            cx,
            &title,
            font,
            FontWeight::MEDIUM,
            width,
            PREVIEW_TITLE_LINES,
        );
        let rest = PREVIEW_LINES.saturating_sub(site + title);
        CopyLines {
            site,
            title,
            description: wrapped_lines(cx, description, small, FontWeight::NORMAL, width, rest),
        }
    });
    ThumbFrame::Fixed(px(w as f32), px(h as f32))
}

#[cfg(test)]
mod tests {
    use super::fit;

    /// Rows of at most `per_row` characters, one more for each line break.
    fn rows(per_row: usize) -> impl FnMut(&str) -> usize {
        move |text| {
            text.split('\n')
                .map(|line| line.chars().count().div_ceil(per_row).max(1))
                .sum()
        }
    }

    #[test]
    fn a_text_within_its_lines_is_whole() {
        let fit = fit("one\ntwo\n\n", 2, rows(10));
        assert_eq!((fit.visible.as_str(), fit.cut), ("one\ntwo", false));
    }

    #[test]
    fn many_short_lines_are_cut_at_the_last_allowed() {
        let text: Vec<String> = (1..=60).map(|i| format!("#tag{i}")).collect();
        let fit = fit(&text.join("\n"), 3, rows(10));
        assert_eq!(fit.visible, "#tag1\n#tag2\n#tag3\u{2026}");
        assert_eq!(fit.kept, "#tag1\n#tag2\n#tag3".len());
        assert!(fit.cut);
    }

    #[test]
    fn a_long_paragraph_keeps_room_for_the_ellipsis() {
        let text = "a".repeat(5_000);
        let fit = fit(&text, 2, rows(10));
        assert_eq!(fit.visible, format!("{}\u{2026}", "a".repeat(19)));
        assert_eq!(fit.kept, 19);
    }

    #[test]
    fn a_cut_never_splits_a_character() {
        let family = "\u{1F468}\u{200D}\u{1F469}";
        let fit = fit(&family.repeat(40), 1, rows(10));
        assert!(fit.visible.strip_suffix('\u{2026}').is_some());
        assert_eq!(fit.kept % family.len(), 0);
    }
}
