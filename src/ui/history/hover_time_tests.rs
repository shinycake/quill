//! What one chat's picture remembers, the focus on it, is not another chat's
//! with the same message id.

use super::HoverTime;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext,
    VisualTestContext, Window, div, point, px,
};
use quill::ids::ChatId;

struct One {
    chat: ChatId,
}

impl Render for One {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(HoverTime {
            chat: self.chat,
            id: 7,
            media: div()
                .id("picture")
                .tab_index(0)
                .size(px(200.))
                .into_any_element(),
            footer: div().child("12:00").into_any_element(),
            rebuild: None,
        })
    }
}

/// Whether the pill's dark ground is painted.
fn shown(vcx: &mut VisualTestContext) -> bool {
    let pill = vcx
        .debug_bounds("media-time")
        .expect("the time is in the tree");
    vcx.update(|window, _| {
        let at = pill.scale(window.scale_factor());
        window.painted_quads().into_iter().any(|quad| {
            quad.bounds == at && quad.background.as_solid().is_some_and(|fill| fill.a > 0.2)
        })
    })
}

fn frames(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

#[gpui_kit::test]
fn the_same_message_id_in_another_chat_has_its_own_state(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (view, vcx) = cx.add_window_view(|_, _| One { chat: ChatId(1) });
    // A new test window has its pointer at the corner, on the picture.
    vcx.simulate_mouse_move(point(px(500.), px(500.)), None, Default::default());
    frames(vcx);
    assert!(!shown(vcx));
    vcx.update(|window, cx| window.focus_next(cx));
    frames(vcx);
    assert!(shown(vcx), "with the keyboard's focus");
    // The other chat's message of the same id takes its place.
    view.update(vcx, |view, cx| {
        view.chat = ChatId(2);
        cx.notify();
    });
    frames(vcx);
    assert!(!shown(vcx), "the first chat's focus is not the second's");
}
