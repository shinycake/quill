//! `sidebar_tabs.mode` in the drawn window: hidden puts the menu beside the
//! search field and gives Contacts and Calls a way back, on every mix of
//! layout, density, theme, glass, width and folder column.

use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::appearance::test_window::{Named, come_back, follow, frames};
use crate::ui::chat_list_state::SidebarTab;
use crate::ui::folders_stories_a11y_tests::seed_stories;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::calls::proxy::ProxyKind;
use quill::density::Density;
use quill::folder_icons::FolderTabsView;
use quill::glass::Material;
use quill::layout_style::LayoutStyle;
use quill::proxy::{ProxyDraft, ProxyEntry, ProxyState};
use quill::settings::{MIN_SIDEBAR_WIDTH, ThemeChoice};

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

const CONTACTS_TILE: &str = "main-menu-tile-contacts";
const CALLS_TILE: &str = "main-menu-tile-calls";

/// Clicks `tile` in the main menu, opened by its button.
fn pick_in_menu(vcx: &mut VisualTestContext, tile: &'static str) {
    vcx.update(|window, cx| window.click("main-menu", cx));
    frames(vcx);
    let bounds = vcx.debug_bounds(tile).expect(tile);
    vcx.simulate_click(bounds.center(), gpui_kit::Modifiers::default());
    frames(vcx);
}

fn hide_tabs(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, file: &Named) {
    file.write("sidebar_tabs.mode: hidden;");
    follow(app, vcx, file);
}

#[gpui_kit::test]
fn the_main_menu_offers_contacts_and_calls_without_the_tabs(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-sidebar-tabs-menu");
    let file = Named::new("sidebar-tabs-menu");
    let (app, mut vcx) = open(cx, WIDE);
    let vcx = &mut vcx;
    hide_tabs(&app, vcx, &file);
    for (tile, to) in [
        (CONTACTS_TILE, SidebarTab::Contacts),
        (CALLS_TILE, SidebarTab::Calls),
    ] {
        pick_in_menu(vcx, tile);
        assert_eq!(tab(&app, vcx), to);
        open_tab(&app, vcx, SidebarTab::Chats);
    }
}

/// From the composer of an open chat, Escape leads back to the chats and
/// leaves the chat open; from inside the chat it closes the chat.
#[gpui_kit::test]
fn escape_after_the_menu_returns_to_chats_and_keeps_the_chat(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-sidebar-tabs-composer");
    let file = Named::new("sidebar-tabs-composer");
    let (app, mut vcx) = open(cx, WIDE);
    let vcx = &mut vcx;
    hide_tabs(&app, vcx, &file);
    let open_chat = |vcx: &mut VisualTestContext| app.read_with(vcx, |app, _| app.open_chat_id());
    let compose = |vcx: &mut VisualTestContext| {
        app.update_in(vcx, |app, window, cx| {
            app.composer.update(cx, |input, cx| input.focus(window, cx));
        });
        frames(vcx);
    };
    let escape = |vcx: &mut VisualTestContext| {
        vcx.simulate_keystrokes("escape");
        frames(vcx);
    };
    let chat = open_chat(vcx);
    assert!(chat.is_some(), "the demo opens a chat");
    for (tile, to) in [
        (CONTACTS_TILE, SidebarTab::Contacts),
        (CALLS_TILE, SidebarTab::Calls),
    ] {
        compose(vcx);
        pick_in_menu(vcx, tile);
        assert_eq!(tab(&app, vcx), to);
        escape(vcx);
        assert_eq!(tab(&app, vcx), SidebarTab::Chats, "{to:?}");
        assert_eq!(open_chat(vcx), chat, "{to:?} closed the chat");
    }
    // The shortcut for Contacts does the same.
    compose(vcx);
    app.update_in(vcx, |app, window, cx| app.open_contacts_by_key(window, cx));
    frames(vcx);
    escape(vcx);
    assert_eq!(tab(&app, vcx), SidebarTab::Chats, "the shortcut");
    assert_eq!(open_chat(vcx), chat, "the shortcut closed the chat");
    // With the keyboard back in the chat, Escape closes the chat.
    pick_in_menu(vcx, CALLS_TILE);
    compose(vcx);
    escape(vcx);
    assert_eq!(open_chat(vcx), None);
    assert_eq!(tab(&app, vcx), SidebarTab::Calls);
}

/// At the narrowest column with every extra control shown, the buttons lift
/// into the header row (still with tabs hidden) so the search field is not
/// squeezed, and rejoin the search row once the column widens.
#[gpui_kit::test]
fn the_fullest_row_fits_the_narrowest_column(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-sidebar-tabs-full-row");
    let file = Named::new("sidebar-tabs-full-row");
    let (app, mut vcx) = open(cx, WIDE);
    let vcx = &mut vcx;
    hide_tabs(&app, vcx, &file);
    let posters: Vec<(i64, i32, i32, bool, bool)> =
        (0..4).map(|i| (11 + i, 0, 1, false, false)).collect();
    seed_stories(&app, vcx, &posters);
    app.update_in(vcx, |app, window, cx| {
        app.account.passcode.enabled = true;
        let mut proxy = ProxyDraft::empty(ProxyKind::Socks5);
        proxy.server = "127.0.0.1".into();
        proxy.port = 1080;
        if let Some(session) = app.demo_session.as_mut() {
            session.settings.proxy = ProxyState {
                list: Some(vec![ProxyEntry {
                    id: 1,
                    last_used_date: 0,
                    is_enabled: true,
                    comment: String::new(),
                    proxy,
                }]),
                ..ProxyState::default()
            };
        }
        app.set_sidebar_width(px(MIN_SIDEBAR_WIDTH), window, cx);
        app.notify_sidebar(cx);
        cx.notify();
    });
    frames(vcx);
    assert_eq!(
        app.read_with(vcx, |app, _| app.list_width()),
        px(MIN_SIDEBAR_WIDTH)
    );
    // Tabs stay hidden, buttons lift above the search field, and the search
    // field keeps comfortable room instead of being squeezed to a sliver.
    assert!(!drawn(vcx, "sidebar-tabs"));
    assert!(!drawn(vcx, "sidebar-menu-search-row"));
    let stack = vcx.debug_bounds("story-compact").expect("the story stack");
    let [menu, lock, search, proxy] = vcx.update(|window, _| {
        [
            "main-menu",
            "lock-app",
            "sidebar-search-field",
            "proxy-shield",
        ]
        .map(|id| window.find(id).bounds())
    });
    assert!(
        menu.bottom() <= search.top() + px(0.5),
        "{menu:?} {search:?}"
    );
    assert!(
        lock.bottom() <= search.top() + px(0.5),
        "{lock:?} {search:?}"
    );
    assert!(
        proxy.bottom() <= search.top() + px(0.5),
        "{proxy:?} {search:?}"
    );
    assert!(
        search.size.width >= px(120.),
        "search field squeezed at narrowest width: {search:?}"
    );
    assert!(
        search.right() <= stack.left() + px(0.5),
        "{search:?} {stack:?}"
    );

    // Widening the sidebar brings the buttons back onto the search row.
    app.update_in(vcx, |app, window, cx| {
        app.set_sidebar_width(px(380.), window, cx);
        app.notify_sidebar(cx);
        cx.notify();
    });
    frames(vcx);
    let row = vcx
        .debug_bounds("sidebar-menu-search-row")
        .expect("one row when wide enough");
    let stack = vcx.debug_bounds("story-compact").expect("the story stack");
    let [menu, lock, search, proxy] = vcx.update(|window, _| {
        [
            "main-menu",
            "lock-app",
            "sidebar-search-field",
            "proxy-shield",
        ]
        .map(|id| window.find(id).bounds())
    });
    let parts = ["menu", "lock", "search", "stories", "proxy"];
    let bounds = [menu, lock, search, stack, proxy];
    let mut right = row.left();
    for (id, part) in parts.iter().zip(bounds) {
        assert!(part.left() >= right - px(0.5), "{id} overlaps: {bounds:?}");
        assert!(part.size.width > px(0.), "{id} has no room: {bounds:?}");
        right = part.right();
    }
    assert!(
        search.size.width >= px(120.),
        "search field squeezed on one row: {search:?}"
    );
    assert!(right <= row.right() + px(0.5), "{row:?} {bounds:?}");
}
