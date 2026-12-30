//! Collapsing the chat list by its edge (issue 1743): a short drag past the
//! smallest width gets the pictures, a short drag out leaves them. Real
//! pointer events over demos; nothing reaches Telegram.

use super::tests::{double_click, drag, frames, open};
use crate::ui::app::{ChatListFilter, QuillApp};
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::chat_list::pictures::ListForm;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::{Root, ThemeMode};
use gpui_kit::{
    AppContext as _, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px,
    size,
};
use quill::density::Density;
use quill::folder_icons::FolderTabsView;
use quill::glass::Material;
use quill::settings::{DEFAULT_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH};

const EDGE: &str = "sidebar-resize-hit";

/// The list collapses under this width, dragged from the full list.
const COLLAPSE_BELOW: f32 = MIN_SIDEBAR_WIDTH - 24.;

fn form(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> ListForm {
    app.read_with(vcx, |app, _| app.frame.list_column.form())
}

fn shown(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> f32 {
    app.read_with(vcx, |app, _| f32::from(app.list_width()))
}

/// Where the edge stands, and where the layout says it does.
fn edge_x(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> (f32, f32) {
    let drawn = f32::from(vcx.debug_bounds(EDGE).expect("the edge").center().x);
    let laid_out = app.read_with(vcx, |app, _| {
        app.shell_layout().list_column(app.folder_rail_width())
    });
    (drawn, laid_out)
}

/// The full list, `width` wide.
fn set_full(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, width: f32) {
    app.update_in(vcx, |app, window, cx| {
        app.set_list_form(ListForm::Full, window, cx);
        app.set_sidebar_width(px(width), window, cx);
        cx.notify();
    });
    frames(vcx);
    assert_eq!(shown(app, vcx), width);
}

/// Every step of one round: stop at the smallest width, collapse just past
/// it, stay on a small drag out, come back on a longer one, reset.
fn round(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, case: &str) {
    // Applying a look sets motion from the preferences again.
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    set_full(app, vcx, 300.);
    let (drawn, laid_out) = edge_x(app, vcx);
    assert_eq!(drawn, laid_out, "{case}: the edge is at the list's right");
    // The list is exactly as wide as the pointer says.
    drag(vcx, EDGE, -20.);
    assert_eq!(shown(app, vcx), 280., "{case}");
    drag(vcx, EDGE, COLLAPSE_BELOW - 280.);
    assert_eq!(form(app, vcx), ListForm::Full, "{case}: at the limit");
    assert_eq!(shown(app, vcx), MIN_SIDEBAR_WIDTH, "{case}");
    drag(vcx, EDGE, COLLAPSE_BELOW - 1. - MIN_SIDEBAR_WIDTH);
    assert_eq!(form(app, vcx), ListForm::Pictures, "{case}: past it");
    let narrow = shown(app, vcx);
    assert!(narrow < 100., "{case}: {narrow}");
    drag(vcx, EDGE, 16.);
    assert_eq!(form(app, vcx), ListForm::Pictures, "{case}: a nudge out");
    drag(vcx, EDGE, 32.);
    assert_eq!(form(app, vcx), ListForm::Full, "{case}: out again");
    assert_eq!(shown(app, vcx), MIN_SIDEBAR_WIDTH, "{case}");
    drag(vcx, EDGE, -40.);
    assert_eq!(form(app, vcx), ListForm::Pictures, "{case}");
    double_click(vcx, EDGE);
    assert_eq!(form(app, vcx), ListForm::Full, "{case}: reset");
    assert_eq!(shown(app, vcx), DEFAULT_SIDEBAR_WIDTH, "{case}");
}

/// The reporter's drag: from the smallest width, to about the unread marks.
#[gpui_kit::test]
fn a_short_drag_past_the_smallest_width_collapses(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-collapse-short");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    set_full(&app, vcx, MIN_SIDEBAR_WIDTH);
    drag(vcx, EDGE, -38.);
    assert_eq!(form(&app, vcx), ListForm::Pictures);
}

/// One drag, the button held: in, out and in again, each change once.
#[gpui_kit::test]
fn one_held_drag_goes_in_and_out_without_flickering(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-collapse-held");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    set_full(&app, vcx, MIN_SIDEBAR_WIDTH);
    let from = vcx.debug_bounds(EDGE).expect("the edge").center();
    let none = Modifiers::default();
    vcx.simulate_mouse_down(from, MouseButton::Left, none);
    frames(vcx);
    use ListForm::{Full, Pictures};
    for (by, want) in [
        (-10., Full),
        (-30., Pictures),
        (-30., Pictures),
        (-100., Pictures),
        (-100., Pictures),
        (-20., Full),
        (30., Full),
        (-30., Pictures),
    ] {
        let to = point(from.x + px(by), from.y);
        vcx.simulate_mouse_move(to, Some(MouseButton::Left), none);
        frames(vcx);
        assert_eq!(form(&app, vcx), want, "by {by}");
    }
    vcx.simulate_mouse_up(from, MouseButton::Left, none);
    frames(vcx);
}

#[gpui_kit::test]
fn the_edge_is_exact_beside_and_without_a_rail(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-collapse-rail");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    for floating in [false, true] {
        for folders in [FolderTabsView::Top, FolderTabsView::Left] {
            app.update(vcx, |app, cx| {
                app.set_floating_layout(floating, cx);
                app.set_appearance(cx, |a| a.folder_tabs_view = folders);
            });
            frames(vcx);
            let rail = app.read_with(vcx, |app, _| app.folder_rail_width());
            assert_eq!(rail > 0., folders == FolderTabsView::Left);
            round(&app, vcx, &format!("floating={floating} {folders:?}"));
        }
    }
}

/// Archive, a custom folder and a channels folder, each beside an open
/// forum's topic column, all have the narrow form.
#[gpui_kit::test]
fn every_chat_list_view_collapses_beside_a_forum(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-collapse-views");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    assert!(vcx.debug_bounds("forum-column").is_some());
    app.update(vcx, |app, cx| {
        app.set_appearance(cx, |a| a.folder_tabs_view = FolderTabsView::Left);
        let session = app.demo_session.as_mut().expect("demo");
        let folder = |id: i32, name: &str| {
            format!(
                r#"{{"@type":"chatFolderInfo","id":{id},"name":{{"@type":"chatFolderName","text":{{"@type":"formattedText","text":"{name}","entities":[]}},"animate_custom_emoji":true}},"icon":{{"@type":"chatFolderIcon","name":"Custom"}},"color_id":1,"is_shareable":false,"has_my_invite_links":false}}"#
            )
        };
        let json = format!(
            r#"{{"@type":"updateChatFolders","chat_folders":[{},{}],"main_chat_list_position":0,"are_tags_enabled":false}}"#,
            folder(1, "Work"),
            folder(2, "Channels"),
        );
        let envelope = quill::telegram::envelope::parse_envelope(&json).expect("folders");
        session.apply(quill::telegram::client::OwnedEnvelope {
            seq: session.last_seq + 1,
            client_id: None,
            envelope,
        });
        cx.notify();
    });
    for (filter, folder) in [
        (ChatListFilter::All, None),
        (ChatListFilter::Archived, None),
        (ChatListFilter::All, Some(1)),
        (ChatListFilter::All, Some(2)),
    ] {
        app.update(vcx, |app, cx| {
            app.set_chat_list_view(filter, folder);
            app.notify_chat_list(cx);
        });
        frames(vcx);
        let case = format!("{filter:?} {folder:?}");
        assert!(vcx.debug_bounds("forum-column").is_some(), "{case}");
        round(&app, vcx, &case);
    }
}

/// What needs the width keeps it, whatever the edge is dragged to, and the
/// pictures show once it is gone.
#[gpui_kit::test]
fn the_newsfeed_and_a_community_hold_the_width(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-collapse-holds");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    app.update(vcx, |app, cx| {
        app.chat_prefs.show_newsfeed = true;
        let session = app.demo_session.as_mut().expect("demo");
        session.newsfeed.availability.available = true;
        cx.notify();
    });
    for community in [false, true] {
        set_full(&app, vcx, MIN_SIDEBAR_WIDTH);
        app.update(vcx, |app, cx| {
            if community {
                app.set_chat_list_view(ChatListFilter::Community(77), None);
                app.notify_chat_list(cx);
            } else {
                app.open_newsfeed(cx);
            }
        });
        frames(vcx);
        app.read_with(vcx, |app, _| assert_eq!(app.newsfeed.is_open(), !community));
        drag(vcx, EDGE, -200.);
        assert_eq!(form(&app, vcx), ListForm::Pictures);
        assert_eq!(shown(&app, vcx), MIN_SIDEBAR_WIDTH, "community={community}");
        app.update(vcx, |app, cx| {
            app.close_newsfeed_view(cx);
            app.set_chat_list_view(ChatListFilter::All, None);
            app.notify_chat_list(cx);
        });
        frames(vcx);
        assert!(shown(&app, vcx) < 100., "community={community}");
    }
}

/// The plain chats demo in a window `width` wide.
fn chats(cx: &mut TestAppContext, width: f32) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(crate::ui::bind_keys);
    crate::ui::interface_zoom::set_initial_zoom(1.);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named("ready-chats");
    let handle = cx.open_window(size(px(width), px(800.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    app.update(&mut vcx, |app, cx| {
        app.frame.restore_columns(None);
        cx.notify();
    });
    frames(&mut vcx);
    (app, vcx)
}

/// Every look, together: layout, material, density, folders and theme, in
/// the window `width` wide.
fn every_look(cx: &mut TestAppContext, width: f32) {
    let _prefs = own_appearance_prefs(&format!("quill-collapse-looks-{width}"));
    let (app, mut vcx) = chats(cx, width);
    let vcx = &mut vcx;
    for bits in 0..32_u8 {
        let floating = bits & 1 != 0;
        let glass = bits & 2 != 0;
        let compact = bits & 4 != 0;
        let rail = bits & 8 != 0;
        let dark = bits & 16 != 0;
        app.update(vcx, |app, cx| {
            app.set_floating_layout(floating, cx);
            app.set_appearance(cx, |a| {
                a.material = if glass {
                    Material::Glass
                } else {
                    Material::default()
                };
                a.density = if compact {
                    Density::Compact
                } else {
                    Density::Standard
                };
                a.folder_tabs_view = if rail {
                    FolderTabsView::Left
                } else {
                    FolderTabsView::Top
                };
            });
        });
        vcx.update(|window, cx| {
            let mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            crate::ui::chat_theme::set_theme_mode(mode, Some(window), cx);
        });
        frames(vcx);
        let case = format!(
            "{width} floating={floating} glass={glass} compact={compact} rail={rail} dark={dark}"
        );
        round(&app, vcx, &case);
    }
}

#[gpui_kit::test]
fn every_look_collapses_in_a_wide_window(cx: &mut TestAppContext) {
    every_look(cx, 1400.);
}

#[gpui_kit::test]
fn every_look_collapses_in_a_narrow_window(cx: &mut TestAppContext) {
    every_look(cx, 960.);
}
