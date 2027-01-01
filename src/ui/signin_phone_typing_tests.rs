//! Typing a phone number on the sign-in screen: the field regroups the
//! digits as they come, and the cursor stays after the last one typed, so
//! the number is never entered backwards.
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};

fn phone_step(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(800.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("wait-phone")))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let Some(app) = slot.borrow().clone() else {
        panic!("the window opened");
    };
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.run_until_parked();
    vcx.update(|window, cx| window.render_frame(cx));
    (app, vcx)
}

fn field(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> String {
    app.peek(vcx, |app, cx| {
        app.auth_ui.phone_input.read(cx).value().to_string()
    })
}

#[gpui_kit::test]
fn a_number_types_in_order_after_the_picked_country(cx: &mut TestAppContext) {
    let (app, mut vcx) = phone_step(cx);
    // France (+33): the demo's list has no Italy; the path is the same.
    app.act_in(&mut vcx, |app, window, cx| {
        app.signin_pick_country("FR", window, cx);
    });
    vcx.run_until_parked();
    assert_eq!(quill::phone::digits_only(&field(&app, &mut vcx)), "33");
    vcx.simulate_keystrokes("6 1 2 3 4 5 6 7 8");
    vcx.run_until_parked();
    assert_eq!(
        quill::phone::digits_only(&field(&app, &mut vcx)),
        "33612345678",
        "typed in order: {}",
        field(&app, &mut vcx)
    );
}

/// Backspace right after a space mid-number steps over the space (as in
/// Telegram Desktop); the next one takes the digit before it. No digit at the
/// end of the number goes instead.
#[gpui_kit::test]
fn backspace_after_a_space_steps_over_it(cx: &mut TestAppContext) {
    let (app, mut vcx) = phone_step(cx);
    app.act_in(&mut vcx, |app, window, cx| {
        app.signin_pick_country("FR", window, cx);
    });
    vcx.run_until_parked();
    vcx.simulate_keystrokes("6 1 2 3 4 5 6 7 8");
    vcx.run_until_parked();
    let text = field(&app, &mut vcx);
    // The first space after the calling code's group: "+33 6| 12…".
    let Some(space) = text
        .get(4..)
        .and_then(|rest| rest.find(' '))
        .map(|at| at + 4)
    else {
        panic!("the number is grouped: {text}");
    };
    let before = quill::phone::digits_only(text.get(..space).unwrap_or_default());
    let input = app.peek(&vcx, |app, _| app.auth_ui.phone_input.clone());
    input.update(&mut vcx, |input, cx| {
        input.set_selected_range(space + 1..space + 1, cx);
    });
    vcx.simulate_keystrokes("backspace");
    vcx.run_until_parked();
    assert_eq!(
        quill::phone::digits_only(&field(&app, &mut vcx)),
        "33612345678",
        "every digit stays: {}",
        field(&app, &mut vcx)
    );
    assert_eq!(input.read_with(&vcx, |input, _| input.cursor()), space);
    vcx.simulate_keystrokes("backspace");
    vcx.run_until_parked();
    // The digit just before the space goes, nothing else.
    let all = "33612345678";
    let gone = before.len().saturating_sub(1);
    let expected = format!(
        "{}{}",
        all.get(..gone).unwrap_or_default(),
        all.get(gone + 1..).unwrap_or_default()
    );
    assert_eq!(quill::phone::digits_only(&field(&app, &mut vcx)), expected);
}
