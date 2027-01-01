//! The reaction selector dragged by its header, with real mouse events over
//! the demos.

use super::SelectorPlace;
use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::frame_clock::take_slice_renders;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Focusable as _, Modifiers, MouseButton,
    Pixels, Point, TestAppContext, VisualTestContext, point, px, size,
};
use quill::density::Density;
use quill::ids::{ChatId, MessageId};
use quill::layout_style::LayoutStyle;

const CHAT: ChatId = ChatId(11);
const MESSAGE: MessageId = MessageId(101);

fn open(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    quill::power_saving::isolate_for_tests();
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1200.), px(900.)), move |window, cx| {
        let view = cx.new(|cx| {
            let demo = ScreenshotDemo::named("ready-reactions");
            QuillApp::new_with_demo(window, cx, None, Some(demo))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let focus = view.focus_handle(cx);
        window.focus(&focus, cx);
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    frames(&mut vcx);
    (app, vcx)
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// The reaction selector for [`MESSAGE`], opened where a menu would be.
fn select(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    vcx.update(|window, cx| {
        app.act(cx, |app, cx| {
            if let Some(session) = app.clients.main_demo_mut() {
                crate::ui::demos::reaction_fixtures::seed_reaction_options(session, CHAT, MESSAGE);
            }
            app.open_reaction_selector(CHAT, MESSAGE, point(px(420.), px(200.)), window, cx);
        });
    });
    frames(vcx);
}

fn panel(vcx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    vcx.update(|window, _| window.try_find("media-panel").map(|panel| panel.bounds()))
}

fn shown(vcx: &mut VisualTestContext) -> Bounds<Pixels> {
    panel(vcx).expect("the selector")
}

/// A point of the header's empty room, beside the title.
fn handle(vcx: &mut VisualTestContext) -> Point<Pixels> {
    let handle = vcx
        .debug_bounds("reaction-selector-handle")
        .expect("handle");
    point(handle.right() - px(12.), handle.center().y)
}

fn press(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    frames(vcx);
}

fn move_held(vcx: &mut VisualTestContext, to: Point<Pixels>) {
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    frames(vcx);
}

fn release(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    frames(vcx);
}

/// A drag from `from` by `delta`, in two moves.
fn drag(vcx: &mut VisualTestContext, from: Point<Pixels>, delta: Point<Pixels>) {
    press(vcx, from);
    move_held(vcx, from + point(delta.x / 2., delta.y / 2.));
    move_held(vcx, from + delta);
    release(vcx, from + delta);
}

fn place(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> SelectorPlace {
    app.peek(vcx, |app, _| app.pickers.media_panel.selector_place())
}

fn target(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<(ChatId, MessageId)> {
    app.peek(vcx, |app, _| {
        app.pickers
            .media_panel
            .reaction()
            .map(|t| (t.chat_id, t.message_id))
    })
}

fn chosen(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Vec<String> {
    app.peek(vcx, |app, _| {
        app.main_session()
            .and_then(|s| s.histories.get(&CHAT.0))
            .and_then(|h| h.messages.get(&MESSAGE.0))
            .map(|m| {
                m.reaction_chips()
                    .iter()
                    .filter(|chip| chip.is_chosen)
                    .filter_map(|chip| chip.reaction_type.emoji_text().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    })
}

#[gpui_kit::test]
fn the_panel_moves_by_exactly_the_pointers_distance(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-selector-drag-exact");
    for style in [LayoutStyle::Classic, LayoutStyle::Floating] {
        for density in [Density::default(), Density::Compact] {
            let (app, mut vcx) = open(cx);
            app.act(&mut vcx, |app, cx| {
                app.appearance.layout = style;
                app.appearance.density = density;
                cx.notify();
            });
            select(&app, &mut vcx);
            let start = shown(&mut vcx);
            let from = handle(&mut vcx);

            press(&mut vcx, from);
            assert_eq!(shown(&mut vcx), start, "a press moves nothing");
            for delta in [point(px(1.), px(0.)), point(px(137.), px(91.))] {
                move_held(&mut vcx, from + delta);
                assert_eq!(
                    shown(&mut vcx).origin,
                    start.origin + delta,
                    "{style:?} {density:?}"
                );
            }
            release(&mut vcx, from + point(px(137.), px(91.)));
            let left = shown(&mut vcx);
            assert_eq!(left.size, start.size);
            assert_eq!(left.origin, start.origin + point(px(137.), px(91.)));
            // Let go, the pointer no longer carries it.
            vcx.simulate_mouse_move(from, None, Modifiers::default());
            frames(&mut vcx);
            assert_eq!(shown(&mut vcx), left);

            // A second drag starts from where it was left.
            let from = handle(&mut vcx);
            drag(&mut vcx, from, point(px(-60.), px(-40.)));
            assert_eq!(
                shown(&mut vcx).origin,
                left.origin - point(px(60.), px(40.))
            );
        }
    }
}

#[gpui_kit::test]
fn the_panel_stops_at_each_edge(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    select(&app, &mut vcx);
    let size = shown(&mut vcx).size;
    let from = handle(&mut vcx);
    press(&mut vcx, from);
    move_held(&mut vcx, point(px(-500.), from.y));
    assert_eq!(shown(&mut vcx).left(), px(8.));
    move_held(&mut vcx, point(px(5000.), from.y));
    assert_eq!(shown(&mut vcx).right(), px(1200. - 8.));
    move_held(&mut vcx, point(from.x, px(-500.)));
    assert_eq!(shown(&mut vcx).top(), px(8.));
    move_held(&mut vcx, point(from.x, px(5000.)));
    assert_eq!(shown(&mut vcx).bottom(), px(900. - 8.));
    assert_eq!(shown(&mut vcx).size, size);
}

#[gpui_kit::test]
fn a_smaller_window_keeps_the_header_in_reach(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    select(&app, &mut vcx);
    let from = handle(&mut vcx);
    drag(&mut vcx, from, point(px(2000.), px(2000.)));
    for (width, height) in [(900., 620.), (600., 300.)] {
        vcx.simulate_resize(size(px(width), px(height)));
        frames(&mut vcx);
        let panel = shown(&mut vcx);
        assert!(
            panel.left() >= px(0.) && panel.top() >= px(0.) && panel.right() <= px(width),
            "{width}x{height}: {panel:?}"
        );
        let close = vcx.update(|window, _| window.find("media-panel-close").bounds());
        assert!(
            close.bottom() <= px(height) && close.right() <= px(width),
            "{width}x{height}: {close:?}"
        );
    }
    // And it still drags there.
    let before = shown(&mut vcx);
    let from = handle(&mut vcx);
    drag(&mut vcx, from, point(px(-40.), px(0.)));
    assert_eq!(
        shown(&mut vcx).left(),
        (before.left() - px(40.)).max(px(8.))
    );
}

/// The cross, the search field, the grid and the pack row do their own work.
#[gpui_kit::test]
fn only_the_header_drags(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    select(&app, &mut vcx);
    let start = shown(&mut vcx);
    let close = vcx.update(|window, _| window.find("media-panel-close").bounds().center());
    let search = point(start.center().x, start.top() + px(60.));
    let grid = point(start.center().x, start.center().y);
    let packs = point(start.left() + px(120.), start.bottom() - px(14.));
    for from in [close, search, grid, packs] {
        press(&mut vcx, from);
        move_held(&mut vcx, from + point(px(70.), px(50.)));
        assert_eq!(shown(&mut vcx), start, "{from:?}");
        assert_eq!(place(&app, &mut vcx), SelectorPlace::Usual, "{from:?}");
        release(&mut vcx, from + point(px(70.), px(50.)));
        assert_eq!(shown(&mut vcx), start, "{from:?}");
    }
    vcx.simulate_click(close, Modifiers::default());
    frames(&mut vcx);
    assert_eq!(panel(&mut vcx), None, "the cross still closes");
}

#[gpui_kit::test]
fn a_release_outside_the_window_closes_and_picks_nothing(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    select(&app, &mut vcx);
    let before = chosen(&app, &mut vcx);
    let from = handle(&mut vcx);
    let outside = point(px(-300.), px(1400.));
    press(&mut vcx, from);
    move_held(&mut vcx, outside);
    release(&mut vcx, outside);
    let left = shown(&mut vcx);
    assert_eq!(target(&app, &mut vcx), Some((CHAT, MESSAGE)));
    assert_eq!(chosen(&app, &mut vcx), before, "nothing was reacted with");
    assert!(matches!(place(&app, &mut vcx), SelectorPlace::Moved(_)));
    vcx.simulate_mouse_move(point(px(600.), px(100.)), None, Modifiers::default());
    frames(&mut vcx);
    assert_eq!(shown(&mut vcx), left);

    // A release another window took: the next move without the button ends
    // the hold.
    let from = handle(&mut vcx);
    press(&mut vcx, from);
    move_held(&mut vcx, from + point(px(30.), px(-30.)));
    let held = shown(&mut vcx);
    vcx.simulate_mouse_move(point(px(600.), px(100.)), None, Modifiers::default());
    frames(&mut vcx);
    assert_eq!(shown(&mut vcx), held);
    assert!(matches!(place(&app, &mut vcx), SelectorPlace::Moved(_)));
}

#[gpui_kit::test]
fn the_next_selector_opens_in_its_usual_place(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    select(&app, &mut vcx);
    let usual = shown(&mut vcx);
    let from = handle(&mut vcx);
    drag(&mut vcx, from, point(px(200.), px(100.)));
    assert_ne!(shown(&mut vcx), usual);
    vcx.update(|window, cx| window.click("media-panel-close", cx));
    frames(&mut vcx);
    select(&app, &mut vcx);
    assert_eq!(shown(&mut vcx), usual);
    assert_eq!(place(&app, &mut vcx), SelectorPlace::Usual);
}

#[gpui_kit::test]
fn a_reaction_picked_after_a_drag_goes_to_the_same_message(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    select(&app, &mut vcx);
    let from = handle(&mut vcx);
    drag(&mut vcx, from, point(px(250.), px(120.)));
    assert_eq!(target(&app, &mut vcx), Some((CHAT, MESSAGE)));
    assert!(!chosen(&app, &mut vcx).iter().any(|emoji| emoji == "🔥"));
    let cell = vcx.debug_bounds("panel-emoji-🔥").expect("the fire cell");
    vcx.simulate_click(cell.center(), Modifiers::default());
    frames(&mut vcx);
    assert!(chosen(&app, &mut vcx).iter().any(|emoji| emoji == "🔥"));
    assert_eq!(panel(&mut vcx), None);
}

/// Search, scrolling and the keyboard stay as they were, and only the
/// window's own view draws again: the chat list, history and composer
/// replay.
#[gpui_kit::test]
fn a_drag_leaves_the_rest_as_it_was(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    select(&app, &mut vcx);
    vcx.simulate_input("fire");
    frames(&mut vcx);
    let state = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| {
            let app = app.read(cx);
            (
                app.pickers
                    .reaction_search_input
                    .read(cx)
                    .value()
                    .to_string(),
                app.pickers
                    .reaction_search_input
                    .focus_handle(cx)
                    .is_focused(window),
                app.pickers.media_panel.list.logical_scroll_top().item_ix,
                app.pickers.media_panel.rows.len(),
            )
        })
    };
    let before = state(&app, &mut vcx);
    assert_eq!((before.0.as_str(), before.1), ("fire", true));
    let from = handle(&mut vcx);
    press(&mut vcx, from);
    assert_eq!(state(&app, &mut vcx), before, "the press takes no focus");
    let _ = take_slice_renders();
    vcx.simulate_mouse_move(
        from + point(px(40.), px(20.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    vcx.run_until_parked();
    let drawn = take_slice_renders();
    for kind in ["(app notified)", "sidebar", "conversation", "composer"] {
        assert_eq!(drawn.get(kind), None, "{kind}: {drawn:?}");
    }
    release(&mut vcx, from + point(px(40.), px(20.)));
    assert_eq!(state(&app, &mut vcx), before);
}

/// A chat window's selector drags in its own window.
#[gpui_kit::test]
fn a_chat_windows_selector_drags_too(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let main: AnyWindowHandle = vcx.update(|window, _| window.window_handle());
    app.act_in(&mut vcx, |app, window, cx| {
        app.open_chat_in_new_window(CHAT, window, cx);
    });
    frames(&mut vcx);
    let other = vcx
        .windows()
        .into_iter()
        .find(|handle| handle.window_id() != main.window_id())
        .expect("the chat's window");
    let mut chat = VisualTestContext::from_window(other, &vcx);
    frames(&mut chat);
    chat.update(|window, cx| {
        app.act(cx, |app, cx| {
            app.in_window_scope(app.window_at(Some(CHAT)), cx, |app, cx| {
                if let Some(session) = app.clients.main_demo_mut() {
                    crate::ui::demos::reaction_fixtures::seed_reaction_options(
                        session, CHAT, MESSAGE,
                    );
                }
                app.open_reaction_selector(CHAT, MESSAGE, point(px(100.), px(100.)), window, cx);
            });
        });
    });
    frames(&mut chat);
    let start = shown(&mut chat);
    let from = handle(&mut chat);
    press(&mut chat, from);
    let delta = point(px(3.), px(5.));
    move_held(&mut chat, from + delta);
    let moved = shown(&mut chat);
    release(&mut chat, from + delta);
    let room = chat.update(|window, _| window.viewport_size());
    assert_eq!(
        moved.origin,
        point(
            (start.left() + delta.x).min(room.width - start.size.width - px(8.)),
            (start.top() + delta.y).min(room.height - start.size.height - px(8.)),
        )
        .max(&point(px(8.), px(8.))),
        "{start:?} in {room:?}"
    );
    assert_eq!(panel(&mut vcx), None, "not in the main window");
}
