//! What a selectable paragraph paints over what.
use super::SelectableRichText;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Context, HighlightStyle, IntoElement, Modifiers, MouseButton, ParentElement,
    Render, Styled, StyledText, TestAppContext, TextLayout, VisualTestContext, Window, div, point,
    px, size,
};
use std::cell::RefCell;
use std::rc::Rc;

struct Chipped {
    layout: Rc<RefCell<Option<TextLayout>>>,
}

impl Render for Chipped {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let chip = HighlightStyle {
            background_color: Some(gpui_kit::red()),
            ..Default::default()
        };
        let styled = StyledText::new("run cargo test now").with_highlights([(4..14, chip)]);
        *self.layout.borrow_mut() = Some(styled.layout().clone());
        div().w(px(300.)).text_size(px(14.)).child(
            SelectableRichText::new("chip", "run cargo test now".into(), styled)
                .selection_color(gpui_kit::blue()),
        )
    }
}

/// The highlight is painted over a code chip's fill, not under it.
#[gpui_kit::test]
fn a_selection_is_painted_over_a_code_chip(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let slot = Rc::new(RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(320.), px(200.)), move |window, cx| {
        let view = cx.new(|_| Chipped { layout: slot_in });
        Root::new(view, window, cx)
    });
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|window, cx| window.render_frame(cx));
    let layout = slot.borrow().clone().expect("rendered");
    let y = layout.bounds().top() + layout.line_height() / 2.;
    let from = point(layout.bounds().left() + px(1.), y);
    let to = point(layout.bounds().right() - px(1.), y);
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    let quads = vcx.update(|window, cx| {
        window.render_frame(cx);
        window.painted_quads()
    });
    // What lies on top: the later draw order, and within one the later
    // place in the list.
    let depth = |color: gpui_kit::Hsla| {
        let fill = gpui_kit::Background::from(color);
        let found = quads.iter().enumerate().find(|(_, q)| q.background == fill);
        found.map(|(place, q)| (q.order, place))
    };
    let chip = depth(gpui_kit::red()).expect("the chip");
    let selection = depth(gpui_kit::blue()).expect("the selection");
    assert!(selection > chip, "{selection:?} over {chip:?}");
}
