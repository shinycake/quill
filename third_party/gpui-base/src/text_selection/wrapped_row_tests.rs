// Added by the Quill project (2026) to gpui-base; licensed Apache-2.0 like the rest of
// this crate. See third_party/gpui-base/QUILL-CHANGES.md.
//! Selecting on the second and later rows of a wrapped paragraph (Quill issue #1822):
//! a row's first letter is selected like any other, by every gesture, both for a run
//! over a `TextLayout` and for one that hands the same layout over as its geometry.

use super::*;
use gpui::{
    FontStyle, FontWeight, HighlightStyle, ParentElement as _, Render, Styled as _, StyledText,
    TestAppContext, UnderlineStyle, div, point, px,
};

struct Paragraph {
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    width: f32,
    layout: Option<TextLayout>,
}

impl Render for Paragraph {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        let styled = StyledText::new(self.text.clone()).with_highlights(self.highlights.clone());
        self.layout = Some(styled.layout().clone());
        div().w(px(self.width)).text_size(px(14.)).child(styled)
    }
}

fn laid_out(
    text: &str,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    width: f32,
    cx: &mut TestAppContext,
) -> TextLayout {
    let text = SharedString::from(text.to_owned());
    let view = cx.add_window(move |_, _| Paragraph {
        text,
        highlights,
        width,
        layout: None,
    });
    cx.update_window(*view, |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
    cx.update(|cx| view.read(cx).unwrap().layout.clone().unwrap())
}

/// The byte ranges of the visual rows: a row ends where the next one's first glyph is.
fn rows(layout: &TextLayout) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut line_start = 0;
    for line in layout.line_layouts() {
        let mut row_start = 0;
        for wrap in &line.wrap_boundaries {
            let at = line.unwrapped_layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].index;
            rows.push(line_start + row_start..line_start + at);
            row_start = at;
        }
        rows.push(line_start + row_start..line_start + line.len());
        line_start += line.len() + 1;
    }
    rows
}

/// The left and right x of the character at `index` on the row starting at `row_start`.
fn char_span(layout: &TextLayout, row_start: usize, index: usize, text: &str) -> (Pixels, Pixels) {
    let line = &layout.line_layouts()[0];
    let unwrapped = &line.unwrapped_layout;
    let origin = layout.bounds().left() - unwrapped.x_for_index(row_start);
    let next = index + text[index..].chars().next().map_or(0, char::len_utf8);
    (
        origin + unwrapped.x_for_index(index),
        origin + unwrapped.x_for_index(next),
    )
}

fn row_y(layout: &TextLayout, row: usize) -> Pixels {
    layout.bounds().top() + layout.line_height() * (row as f32 + 0.5)
}

fn runs_of(text: &str, layout: &TextLayout) -> [(&'static str, TextSelectionRun); 2] {
    let text = SharedString::from(text.to_owned());
    [
        (
            "layout",
            TextSelectionRun::new(text.clone(), layout.clone(), layout.bounds()),
        ),
        (
            "geometry",
            TextSelectionRun::with_geometry(text, Rc::new(layout.clone()), layout.bounds()),
        ),
    ]
}

/// The last character of a row that is not a space the row wraps after.
fn last_letter(text: &str, row: &Range<usize>) -> usize {
    let shown = text[row.clone()].trim_end();
    row.start + shown.char_indices().next_back().map_or(0, |(at, _)| at)
}

/// Every single-row drag, multi-row drag, double and triple click over `text`
/// wrapped at `width`.
fn check(
    text: &str,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    width: f32,
    cx: &mut TestAppContext,
) {
    let layout = laid_out(text, highlights, width, cx);
    let rows = rows(&layout);
    assert!(rows.len() >= 3, "{text:?} wraps to three rows at {width}");
    for (kind, run) in runs_of(text, &layout) {
        for (ix, row) in rows.iter().enumerate() {
            let y = row_y(&layout, ix);
            let first = char_span(&layout, row.start, row.start, text);
            let last = char_span(&layout, row.start, last_letter(text, row), text);
            let from = point(first.0 + px(0.5), y);
            let to = point(last.1 - px(0.5), y);
            let shown = row.start..row.start + text[row.clone()].trim_end().len();
            for (a, b) in [(from, to), (to, from)] {
                let range = selection_range_for_run(&run, a, b);
                assert_eq!(range, Some(shown.clone()), "{kind} row {ix} of {text:?}");
                assert_eq!(&text[range.unwrap()], text[row.clone()].trim_end());
            }
            // Far past the row's end takes nothing of the row below.
            let far = point(layout.bounds().left() + px(width + 40.), y);
            let range = selection_range_for_run(&run, from, far).unwrap();
            assert!(
                range.end <= row.end,
                "{kind} row {ix}: {range:?} past {row:?}"
            );

            // From the first row's first letter down to this row's last one.
            if ix > 0 {
                let top = point(layout.bounds().left(), row_y(&layout, 0));
                for (a, b) in [(top, to), (to, top)] {
                    assert_eq!(
                        selection_range_for_run(&run, a, b),
                        Some(0..shown.end),
                        "{kind} rows 0..={ix} of {text:?}"
                    );
                }
                // From this row's first letter to the end of the text.
                let bottom = point(
                    layout.bounds().left() + px(width),
                    row_y(&layout, rows.len() - 1),
                );
                assert_eq!(
                    selection_range_for_run(&run, from, bottom),
                    Some(row.start..text.len()),
                    "{kind} rows {ix}.. of {text:?}"
                );
            }

            let click = point((first.0 + first.1) * 0.5, y);
            let word = word_range_at(text, row.start).unwrap();
            for (clicks, expected) in [(2, word), (3, 0..text.len())] {
                let (start, end) =
                    carets_for_multi_click(std::slice::from_ref(&run), click, clicks)
                        .expect("a word under the click");
                let a = point(start.left(), start.center().y);
                let b = point(end.left(), end.center().y);
                assert_eq!(
                    selection_range_for_run(&run, a, b),
                    Some(expected.clone()),
                    "{kind} {clicks} clicks on row {ix} of {text:?}"
                );
            }
        }
    }
}

const ENGLISH: &str = "Over multiple political cycles, When local organizations grow, \
    Telegram keeps every message readable and searchable for members.";
const CYRILLIC: &str = "Привет всем участникам нашей группы, сегодня мы обсуждаем новые \
    возможности приложения и планы на будущее.";

#[gpui::test]
fn the_first_letter_of_every_row_is_selectable(cx: &mut TestAppContext) {
    for text in [ENGLISH, CYRILLIC] {
        for width in [130., 240., 330.] {
            check(text, Vec::new(), width, cx);
        }
    }
}

#[gpui::test]
fn a_row_starting_inside_a_link_or_a_styled_span_is_selectable(cx: &mut TestAppContext) {
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        font_style: Some(FontStyle::Italic),
        ..Default::default()
    };
    let link = HighlightStyle {
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    };
    let at = |word: &str| {
        let start = ENGLISH.find(word).unwrap();
        start..start + word.len()
    };
    let highlights = vec![
        (at("multiple political cycles"), link),
        (at("organizations grow, Telegram"), bold),
    ];
    for width in [120., 200.] {
        check(ENGLISH, highlights.clone(), width, cx);
    }
}

/// A word longer than a row is cut wherever it overflows, with no space at the wrap.
#[gpui::test]
fn a_row_cut_inside_a_word_keeps_both_edge_letters(cx: &mut TestAppContext) {
    let text = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghij";
    let layout = laid_out(text, Vec::new(), 100., cx);
    let rows = rows(&layout);
    assert!(rows.len() >= 3);
    for (kind, run) in runs_of(text, &layout) {
        for (ix, row) in rows.iter().enumerate() {
            let y = row_y(&layout, ix);
            let first = char_span(&layout, row.start, row.start, text);
            let last = char_span(&layout, row.start, last_letter(text, row), text);
            assert_eq!(
                selection_range_for_run(
                    &run,
                    point(first.0 + px(0.5), y),
                    point(last.1 - px(0.5), y)
                ),
                Some(row.clone()),
                "{kind} row {ix}"
            );
        }
    }
}
