//! `sidebar_tabs.mode` in the drawn window: hidden puts the menu beside the
//! search field and gives Contacts and Calls a way back, on every mix of
//! layout, density, theme, glass, width and folder column.

use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::appearance::test_window::{Named, come_back, follow, frames};
use crate::ui::chat_list_state::SidebarTab;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::density::Density;
use quill::folder_icons::FolderTabsView;
use quill::glass::Material;
use quill::layout_style::LayoutStyle;
use quill::settings::ThemeChoice;

const WIDE: f32 = 1100.;
const NARROW: f32 = 420.;

fn open(cx: &mut TestAppContext, width: f32) -> (Entity<QuillApp>, VisualTestContext) {
    quill::settings::use_isolated_app_root(quill::scratch::process_dir("quill-sidebar-tabs"));
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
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
    frames(&mut vcx);
    (app, vcx)
}

fn drawn(vcx: &mut VisualTestContext, id: &'static str) -> bool {
    vcx.debug_bounds(id).is_some() || vcx.update(|window, _| window.try_find(id).is_some())
}

fn tab(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> SidebarTab {
    app.read_with(vcx, |app, _| app.chat_list.tab)
}

fn open_tab(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, to: SidebarTab) {
    app.update(vcx, |app, cx| match to {
        SidebarTab::Contacts => app.open_contacts_tab(cx),
        SidebarTab::Calls => app.open_calls_tab(cx),
        SidebarTab::Chats => app.open_chats_tab(cx),
    });
    frames(vcx);
}

/// The menu and the search field share one row; no tabs are drawn.
fn assert_one_row(vcx: &mut VisualTestContext, case: &str) {
    assert!(!drawn(vcx, "sidebar-tabs"), "{case}: the tabs");
    let row = vcx.debug_bounds("sidebar-menu-search-row").expect(case);
    let (menu, search) = vcx.update(|window, _| {
        (
            window.find("main-menu").bounds(),
            window.find("sidebar-search-field").bounds(),
        )
    });
    assert!(menu.right() <= search.left(), "{case}: {menu:?} {search:?}");
    assert!(search.right() <= row.right() + px(1.), "{case}");
    assert!(menu.center().y > search.top() && menu.center().y < search.bottom());
}

#[gpui_kit::test]
fn hidden_tabs_leave_one_row_in_every_mix(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-sidebar-tabs-mix");
    let file = Named::new("sidebar-tabs-mix");
    let (app, mut vcx) = open(cx, WIDE);
    let vcx = &mut vcx;
    for width in [WIDE, NARROW] {
        vcx.simulate_resize(size(px(width), px(800.)));
        // In one column the list shows once no chat is open.
        app.update_in(vcx, |app, window, cx| app.back_to_chat_list(window, cx));
        frames(vcx);
        for (base, layout) in [
            ("classic", LayoutStyle::Classic),
            ("floating", LayoutStyle::Floating),
        ] {
            file.write(&format!("base: {base}; sidebar_tabs.mode: hidden;"));
            follow(&app, vcx, &file);
            come_back(vcx);
            for (density, material, theme, rail) in [
                (
                    Density::Standard,
                    Material::Solid,
                    ThemeChoice::Light,
                    FolderTabsView::Top,
                ),
                (
                    Density::Compact,
                    Material::Glass,
                    ThemeChoice::Dark,
                    FolderTabsView::Top,
                ),
                (
                    Density::Standard,
                    Material::Glass,
                    ThemeChoice::Light,
                    FolderTabsView::Left,
                ),
                (
                    Density::Compact,
                    Material::Solid,
                    ThemeChoice::Dark,
                    FolderTabsView::Left,
                ),
            ] {
                app.update(vcx, |app, cx| {
                    app.set_appearance(cx, |appearance| {
                        appearance.layout = layout;
                        appearance.density = density;
                        appearance.material = material;
                        appearance.theme = theme;
                        appearance.folder_tabs_view = rail;
                    });
                });
                frames(vcx);
                let case = format!("{width} {base} {density:?} {material:?} {theme:?} {rail:?}");
                assert_one_row(vcx, &case);
            }
        }
    }
}

#[gpui_kit::test]
fn contacts_and_calls_have_a_way_back_without_the_tabs(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-sidebar-tabs-back");
    let file = Named::new("sidebar-tabs-back");
    let (app, mut vcx) = open(cx, WIDE);
    let vcx = &mut vcx;
    file.write("sidebar_tabs.mode: hidden;");
    follow(&app, vcx, &file);
    for to in [SidebarTab::Contacts, SidebarTab::Calls] {
        open_tab(&app, vcx, to);
        assert!(drawn(vcx, "sidebar-back-header"), "{to:?}");
        assert!(!drawn(vcx, "sidebar-menu-search-row"), "{to:?}");
        vcx.update(|window, cx| window.click("sidebar-back-to-chats", cx));
        frames(vcx);
        assert_eq!(tab(&app, vcx), SidebarTab::Chats, "{to:?}: the button");

        open_tab(&app, vcx, to);
        vcx.simulate_keystrokes("escape");
        frames(vcx);
        assert_eq!(tab(&app, vcx), SidebarTab::Chats, "{to:?}: Escape");
        assert_one_row(vcx, "back on the chats");
    }
    // Typing in Contacts' own field, Escape still leads back.
    open_tab(&app, vcx, SidebarTab::Contacts);
    app.update_in(vcx, |app, window, cx| {
        app.chat_list
            .global
            .contacts_search
            .update(cx, |field, cx| field.focus(window, cx));
    });
    frames(vcx);
    vcx.simulate_keystrokes("escape");
    frames(vcx);
    assert_eq!(tab(&app, vcx), SidebarTab::Chats);
}

/// With the tabs shown, Escape and the headers are as they were.
#[gpui_kit::test]
fn shown_tabs_keep_contacts_on_escape(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-sidebar-tabs-shown");
    let file = Named::new("sidebar-tabs-shown");
    let (app, mut vcx) = open(cx, WIDE);
    let vcx = &mut vcx;
    for mode in ["auto", "icons"] {
        file.write(&format!(
            "sidebar_tabs.mode: {mode}; sidebar_tabs.corner: 3;"
        ));
        follow(&app, vcx, &file);
        come_back(vcx);
        open_tab(&app, vcx, SidebarTab::Contacts);
        assert!(drawn(vcx, "sidebar-tabs"), "{mode}");
        assert!(!drawn(vcx, "sidebar-back-header"), "{mode}");
        vcx.simulate_keystrokes("escape");
        frames(vcx);
        assert_eq!(tab(&app, vcx), SidebarTab::Contacts, "{mode}");
        open_tab(&app, vcx, SidebarTab::Chats);
    }
}
