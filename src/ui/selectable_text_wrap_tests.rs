//! Selecting on the later rows of a wrapped message (#1822): a row's first
//! letter is highlighted and copied like any other, by every gesture.

use super::SelectableRichText;
use gpui_kit::base::TextSelection;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Context, FontWeight, HighlightStyle, Hsla, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, SharedString, Styled,
    StyledText, TestAppContext, TextLayout, UnderlineStyle, VisualTestContext, Window, div, hsla,
    point, px, size,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

const ENGLISH: &str = "Over multiple political cycles, When local organizations grow, \
    Telegram keeps every message readable and searchable.";
const CYRILLIC: &str = "Привет всем участникам нашей группы, сегодня мы обсуждаем новые \
    возможности приложения и планы на будущее.";

fn highlight() -> Hsla {
    hsla(0.6, 1., 0.5, 1.)
}

struct Message {
    text: SharedString,
    width: f32,
    layout: Rc<RefCell<Option<TextLayout>>>,
}

impl Render for Message {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // A link and a bold span that both cross wraps.
        let span = |from: usize, to: usize| {
            let mut range = from.min(self.text.len())..to.min(self.text.len());
            while !self.text.is_char_boundary(range.start) {
                range.start += 1;
            }
            while !self.text.is_char_boundary(range.end) {
                range.end += 1;
            }
            range
        };
        let link = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let styled = StyledText::new(self.text.clone())
            .with_highlights([(span(5, 40), link), (span(50, 80), bold)]);
        *self.layout.borrow_mut() = Some(styled.layout().clone());
        div().w(px(self.width)).text_size(px(14.)).child(
            SelectableRichText::new("message", self.text.clone(), styled)
                .selection_color(highlight()),
        )
    }
}

fn rows(layout: &TextLayout) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    for line in layout.line_layouts() {
        let mut start = 0;
        for wrap in &line.wrap_boundaries {
            let at = line
                .unwrapped_layout
                .runs
                .get(wrap.run_ix)
                .and_then(|run| run.glyphs.get(wrap.glyph_ix))
                .expect("a wrap glyph")
                .index;
            rows.push(start..at);
            start = at;
        }
        rows.push(start..line.len());
    }
    rows
}

struct Open {
    vcx: VisualTestContext,
    layout: TextLayout,
    text: &'static str,
    rows: Vec<Range<usize>>,
}

impl Open {
    fn new(cx: &mut TestAppContext, text: &'static str, width: f32) -> Self {
        cx.update(gpui_kit::init);
        let slot = Rc::new(RefCell::new(None));
        let handle = cx.open_window(size(px(width + 100.), px(600.)), {
            let slot = slot.clone();
            move |window, cx| {
                let view = cx.new(|_| Message {
                    text: text.into(),
                    width,
                    layout: slot,
                });
                Root::new(view, window, cx)
            }
        });
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);
        vcx.update(|window, cx| window.render_frame(cx));
        let layout = slot.borrow().clone().expect("rendered");
        let rows = rows(&layout);
        assert!(rows.len() >= 3, "wraps to three rows at {width}");
        Self {
            vcx,
            layout,
            text,
            rows,
        }
    }

    fn row(&self, ix: usize) -> Range<usize> {
        self.rows.get(ix).cloned().expect("a row")
    }

    /// The row's text without the space it wraps after.
    fn shown(&self, ix: usize) -> Range<usize> {
        let row = self.row(ix);
        let shown = self.text.get(row.clone()).map_or("", str::trim_end);
        row.start..row.start + shown.len()
    }

    fn y(&self, ix: usize) -> Pixels {
        self.layout.bounds().top() + self.layout.line_height() * (ix as f32 + 0.5)
    }

    fn left(&self, ix: usize) -> Point<Pixels> {
        point(self.layout.bounds().left() + px(0.5), self.y(ix))
    }

    /// Just short of the right edge of the row's last letter.
    fn right(&self, ix: usize) -> Point<Pixels> {
        let line = self.layout.line_layouts();
        let unwrapped = &line.first().expect("one line").unwrapped_layout;
        let width =
            unwrapped.x_for_index(self.shown(ix).end) - unwrapped.x_for_index(self.row(ix).start);
        point(self.layout.bounds().left() + width - px(0.5), self.y(ix))
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let none = Modifiers::none();
        self.vcx.simulate_mouse_move(from, None, none);
        self.vcx.simulate_mouse_down(from, MouseButton::Left, none);
        self.vcx.simulate_mouse_move(to, MouseButton::Left, none);
        self.vcx.simulate_mouse_up(to, MouseButton::Left, none);
        self.vcx.update(|window, cx| window.render_frame(cx));
    }

    fn click(&mut self, at: Point<Pixels>, click_count: usize) {
        self.vcx.simulate_event(MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            click_count,
            ..Default::default()
        });
        self.vcx.simulate_event(MouseUpEvent {
            position: at,
            button: MouseButton::Left,
            click_count,
            ..Default::default()
        });
        self.vcx.update(|window, cx| window.render_frame(cx));
    }

    fn copied(&mut self) -> String {
        self.vcx.update(TextSelection::selected_text).to_string()
    }

    /// Left edge and top of every highlight rectangle, top to bottom.
    fn highlights(&mut self) -> Vec<(f32, f32)> {
        let color = gpui_kit::Background::from(highlight());
        let (quads, scale) = self
            .vcx
            .update(|window, _| (window.painted_quads(), window.scale_factor()));
        let mut at: Vec<(f32, f32)> = quads
            .into_iter()
            .filter(|quad| quad.background == color)
            .map(|quad| {
                (
                    quad.bounds.origin.x.0 / scale,
                    quad.bounds.origin.y.0 / scale,
                )
            })
            .collect();
        at.sort_by(|a, b| a.1.total_cmp(&b.1));
        at
    }

    fn assert_rows_highlighted(&mut self, rows: Range<usize>) {
        let highlights = self.highlights();
        assert_eq!(highlights.len(), rows.len(), "one rectangle a row");
        let left = f32::from(self.layout.bounds().left());
        for ((x, y), ix) in highlights.into_iter().zip(rows) {
            let top = f32::from(self.y(ix) - self.layout.line_height() / 2.);
            assert!((x - left).abs() < 1., "row {ix} starts at {x}, not {left}");
            assert!((y - top).abs() < 1., "row {ix} is at {y}, not {top}");
        }
    }
}

fn single_rows(cx: &mut TestAppContext, text: &'static str, width: f32) {
    let mut open = Open::new(cx, text, width);
    for ix in 0..open.rows.len() {
        let expected = text.get(open.shown(ix)).expect("row text").to_string();
        for (from, to) in [
            (open.left(ix), open.right(ix)),
            (open.right(ix), open.left(ix)),
        ] {
            open.drag(from, to);
            assert_eq!(open.copied(), expected, "row {ix} at {width}");
            open.assert_rows_highlighted(ix..ix + 1);
        }
    }
}

#[gpui_kit::test]
fn a_drag_along_any_row_takes_its_first_letter(cx: &mut TestAppContext) {
    for (text, width) in [(ENGLISH, 150.), (ENGLISH, 320.), (CYRILLIC, 150.)] {
        single_rows(cx, text, width);
    }
}

#[gpui_kit::test]
fn a_drag_across_rows_copies_from_the_first_letter(cx: &mut TestAppContext) {
    let mut open = Open::new(cx, ENGLISH, 200.);
    let (from, to) = (open.left(1), open.right(2));
    let expected = ENGLISH
        .get(open.row(1).start..open.shown(2).end)
        .expect("two rows")
        .to_string();
    for (from, to) in [(from, to), (to, from)] {
        open.drag(from, to);
        assert_eq!(open.copied(), expected);
        open.assert_rows_highlighted(1..3);
    }
}

#[gpui_kit::test]
fn double_and_triple_clicks_on_a_later_row(cx: &mut TestAppContext) {
    let mut open = Open::new(cx, CYRILLIC, 200.);
    for ix in 1..3 {
        let start = open.row(ix).start;
        let word = CYRILLIC
            .get(start..)
            .and_then(|rest| rest.split(|c: char| !c.is_alphabetic()).next())
            .expect("a word");
        let at = open.left(ix) + point(px(2.), px(0.));
        open.click(at, 1);
        open.click(at, 2);
        assert_eq!(open.copied(), word, "double click on row {ix}");
        open.assert_rows_highlighted(ix..ix + 1);
        open.click(at, 3);
        assert_eq!(open.copied(), CYRILLIC, "triple click on row {ix}");
        open.assert_rows_highlighted(0..open.rows.len());
    }
}
