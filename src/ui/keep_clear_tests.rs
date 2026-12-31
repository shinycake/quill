//! A repaint whose rows note nothing leaves no boxes of the frame before.

use super::{mark, rows, within};
use gpui_kit::{
    Bounds, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    VisualTestContext, Window, div, point, px, size,
};

struct Rows {
    marked: bool,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = div().size(px(50.));
        rows(if self.marked {
            row.child(mark(div().size(px(20.))))
        } else {
            row
        })
    }
}

#[gpui_kit::test]
fn a_repaint_that_notes_nothing_leaves_no_old_boxes(cx: &mut TestAppContext) {
    let handle = cx.open_window(size(px(200.), px(200.)), |_, _| Rows { marked: true });
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    let noted = |vcx: &mut VisualTestContext| {
        vcx.run_until_parked();
        vcx.update(|window, _| {
            let all = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(200.)));
            within(all, window.window_handle().window_id()).len()
        })
    };
    assert_eq!(noted(&mut vcx), 1);
    handle
        .update(&mut vcx, |view, _, cx| {
            view.marked = false;
            cx.notify();
        })
        .expect("the window");
    assert_eq!(noted(&mut vcx), 0);
}
