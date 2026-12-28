//! The narrow chat list of pictures (issue 1743), with real drags on its
//! edge. Over demos; nothing reaches Telegram.

use super::ListForm;
use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::column_resize::tests::{double_click, drag, frames, open};
use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};
use quill::ids::ChatId;
use quill::settings::{DEFAULT_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, WindowState};

fn form(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> ListForm {
    app.read_with(vcx, |app, _| app.frame.list_column.form())
}

fn shown(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> f32 {
    app.read_with(vcx, |app, _| f32::from(app.list_width()))
}

fn pictures(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> bool {
    app.read_with(vcx, |app, _| app.list_is_pictures())
}

/// A chat in the list other than the open one.
fn listed(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> ChatId {
    app.read_with(vcx, |app, _| {
        let open = app.session().and_then(|s| s.open_chat_id());
        app.chat_list
            .items
            .iter()
            .filter_map(|item| match item {
                crate::ui::chat_row::ChatListItem::Chat { id, .. } => Some(*id),
                _ => None,
            })
            .find(|id| Some(*id) != open)
            .expect("another chat")
    })
}

/// The window with the list dragged down to its pictures.
fn narrowed(cx: &mut TestAppContext, width: f32) -> (Entity<QuillApp>, VisualTestContext) {
    let (app, mut vcx) = open(cx, width);
    // Motion is measured by its own test.
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    drag(&mut vcx, "sidebar-resize-hit", -900.);
    assert!(pictures(&app, &mut vcx));
    (app, vcx)
}

#[gpui_kit::test]
fn the_edge_snaps_below_half_and_comes_back(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-snap");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    assert_eq!(form(&app, vcx), ListForm::Full);
    assert_eq!(shown(&app, vcx), DEFAULT_SIDEBAR_WIDTH);
    // Under the smallest width, still over half of it: it stays.
    drag(vcx, "sidebar-resize-hit", 130. - DEFAULT_SIDEBAR_WIDTH);
    assert_eq!(form(&app, vcx), ListForm::Full);
    assert_eq!(shown(&app, vcx), MIN_SIDEBAR_WIDTH);
    drag(vcx, "sidebar-resize-hit", 100. - MIN_SIDEBAR_WIDTH);
    assert_eq!(form(&app, vcx), ListForm::Pictures);
    let narrow = shown(&app, vcx);
    assert!(narrow < 100., "a column of pictures: {narrow}");
    assert!(pictures(&app, vcx));
    // Out past half the smallest width: the list at its smallest.
    drag(vcx, "sidebar-resize-hit", 130. - narrow);
    assert_eq!(form(&app, vcx), ListForm::Full);
    assert_eq!(shown(&app, vcx), MIN_SIDEBAR_WIDTH);
    drag(vcx, "sidebar-resize-hit", -900.);
    drag(vcx, "sidebar-resize-hit", 320. - narrow);
    assert_eq!(shown(&app, vcx), 320.);
    drag(vcx, "sidebar-resize-hit", -900.);
    double_click(vcx, "sidebar-resize-hit");
    assert_eq!(form(&app, vcx), ListForm::Full);
    assert_eq!(shown(&app, vcx), DEFAULT_SIDEBAR_WIDTH);
}

#[gpui_kit::test]
fn a_restart_keeps_the_pictures_and_an_older_quill_reads_the_state(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-saved");
    let (app, mut vcx) = narrowed(cx, 1400.);
    let vcx = &mut vcx;
    let state = app.update_in(vcx, |app, window, _| app.window_state(window));
    assert!(state.sidebar_narrow);
    assert_eq!(state.sidebar_width, MIN_SIDEBAR_WIDTH);
    let json = serde_json::to_string(&state).expect("json");
    app.update(vcx, |app, cx| {
        app.frame.restore_columns(None);
        cx.notify();
    });
    frames(vcx);
    assert!(!pictures(&app, vcx));
    let stored: WindowState = serde_json::from_str(&json).expect("read back");
    app.update(vcx, |app, cx| {
        app.frame.restore_columns(Some(stored));
        cx.notify();
    });
    frames(vcx);
    assert!(pictures(&app, vcx));
    // A state from before the column has no such field, and a Quill from
    // before it skips one it does not know.
    let old = r#"{"x":0,"y":0,"width":800,"height":600,"sidebar_width":300}"#;
    let old: WindowState = serde_json::from_str(old).expect("an old state");
    assert!(!old.sidebar_narrow);
    #[derive(serde::Deserialize)]
    struct Before {
        sidebar_width: f32,
    }
    let before: Before = serde_json::from_str(&json).expect("skips the new field");
    assert_eq!(before.sidebar_width, MIN_SIDEBAR_WIDTH);
}

#[gpui_kit::test]
fn search_has_the_full_width_while_it_is_open(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-search");
    let (app, mut vcx) = narrowed(cx, 1400.);
    let vcx = &mut vcx;
    let narrow = shown(&app, vcx);
    let at = vcx
        .debug_bounds("chat-list-pictures-search")
        .expect("the search button")
        .center();
    vcx.simulate_click(at, Modifiers::default());
    frames(vcx);
    app.read_with(vcx, |app, _| assert!(app.search_is_open()));
    assert!(!pictures(&app, vcx));
    assert_eq!(shown(&app, vcx), MIN_SIDEBAR_WIDTH);
    app.update_in(vcx, |app, window, cx| app.close_search_ui(window, cx));
    frames(vcx);
    assert_eq!(shown(&app, vcx), narrow);
    assert!(pictures(&app, vcx));
}

#[gpui_kit::test]
fn a_drag_below_the_limit_during_a_search_shows_when_it_ends(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-search-drag");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    app.update_in(vcx, |app, window, cx| app.open_search_ui(window, cx));
    frames(vcx);
    drag(vcx, "sidebar-resize-hit", -900.);
    // The search holds the column at its smallest width.
    assert_eq!(form(&app, vcx), ListForm::Pictures);
    assert_eq!(shown(&app, vcx), MIN_SIDEBAR_WIDTH);
    app.update_in(vcx, |app, window, cx| app.close_search_ui(window, cx));
    frames(vcx);
    assert!(pictures(&app, vcx));
}

#[gpui_kit::test]
fn what_needs_the_width_has_it(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-wide");
    let (app, mut vcx) = narrowed(cx, 1400.);
    let vcx = &mut vcx;
    let narrow = shown(&app, vcx);
    app.update(vcx, |app, cx| app.open_contacts_tab(cx));
    frames(vcx);
    assert_eq!(shown(&app, vcx), MIN_SIDEBAR_WIDTH, "contacts");
    app.update(vcx, |app, cx| app.open_chats_tab(cx));
    frames(vcx);
    assert_eq!(shown(&app, vcx), narrow);
    let chat = listed(&app, vcx);
    app.update(vcx, |app, cx| app.enter_select_mode(chat, cx));
    frames(vcx);
    assert_eq!(shown(&app, vcx), MIN_SIDEBAR_WIDTH, "multi-select");
    app.update(vcx, |app, cx| app.exit_select_mode(cx));
    frames(vcx);
    assert_eq!(shown(&app, vcx), narrow);
}

#[gpui_kit::test]
fn one_column_keeps_the_full_list(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-one-column");
    let (app, mut vcx) = narrowed(cx, 1400.);
    let vcx = &mut vcx;
    vcx.simulate_resize(size(px(500.), px(800.)));
    app.update_in(vcx, |app, window, cx| app.back_to_chat_list(window, cx));
    frames(vcx);
    assert!(!pictures(&app, vcx));
    assert_eq!(form(&app, vcx), ListForm::Pictures, "the choice stays");
}

#[gpui_kit::test]
fn a_row_still_opens_its_chat_and_its_menu(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-rows");
    let (app, mut vcx) = narrowed(cx, 1400.);
    let vcx = &mut vcx;
    let column = shown(&app, vcx);
    let chat = listed(&app, vcx);
    let rows = vcx.debug_bounds("chat-list-rows").expect("rows");
    let row = vcx.update(|window, _| {
        gpui_kit::test::TestWindowExt::find(window, ("chat-row", chat.0 as u64)).bounds()
    });
    assert!(f32::from(row.size.width) <= column, "{row:?}");
    assert!(row.left() >= rows.left());
    vcx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
    vcx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::default());
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.message_ui.menu.row().is_some()));
    vcx.simulate_keystrokes("escape");
    frames(vcx);
    vcx.simulate_click(row.center(), Modifiers::default());
    frames(vcx);
    let open = app.read_with(vcx, |app, _| app.session().and_then(|s| s.open_chat_id()));
    assert_eq!(open, Some(chat));
}

#[gpui_kit::test]
fn the_width_glides_and_reduced_motion_does_not(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-pictures-motion");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    app.update_in(vcx, |app, window, cx| {
        app.set_list_form(ListForm::Pictures, window, cx)
    });
    frames(vcx);
    let start = shown(&app, vcx);
    vcx.executor()
        .advance_clock(crate::ui::motion::REVEAL_DURATION / 2);
    app.update(vcx, |_, cx| cx.notify());
    frames(vcx);
    let half = shown(&app, vcx);
    vcx.executor()
        .advance_clock(crate::ui::motion::REVEAL_DURATION);
    app.update(vcx, |_, cx| cx.notify());
    frames(vcx);
    let end = shown(&app, vcx);
    assert!(start > half && half > end, "{start} {half} {end}");
}
