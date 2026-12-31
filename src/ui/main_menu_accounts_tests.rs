//! The signed-in accounts at the top of the main menu: which rows show,
//! what they say, what a click and the keyboard do, and that six long names
//! stay inside a small window. Every test works in a temporary app root.
use crate::ui::app::QuillApp;
use crate::ui::background_accounts::{BackgroundClient, ClientStage, Down};
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size,
};
use quill::ids::AccountKey;
use quill::notify_accounts::AccountUnread;
use quill::settings::{add_account, rename_account};
use std::path::PathBuf;

struct Menu {
    app: Entity<QuillApp>,
    vcx: VisualTestContext,
    root: PathBuf,
}

impl Drop for Menu {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
    vcx.run_until_parked();
}

fn key(n: usize) -> AccountKey {
    if n == 0 {
        AccountKey::primary()
    } else {
        AccountKey::new(&format!("account-{n}")).expect("key")
    }
}

const ROWS: [&str; 6] = [
    "main-menu-account-primary",
    "main-menu-account-account-1",
    "main-menu-account-account-2",
    "main-menu-account-account-3",
    "main-menu-account-account-4",
    "main-menu-account-account-5",
];

impl Menu {
    /// The demo's chat list over `names.len() + 1` accounts: the primary one
    /// on screen and `names` in the background with `unread` each.
    fn new(cx: &mut TestAppContext, window: (f32, f32), names: &[&str], unread: u32) -> Self {
        quill::lang::isolate_thread();
        cx.update(gpui_kit::init);
        cx.update(bind_keys);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot_in = slot.clone();
        let handle = cx.open_window(size(px(window.0), px(window.1)), move |window, cx| {
            let view = cx.new(|cx| {
                let demo = ScreenshotDemo::named("ready-chats");
                QuillApp::new_with_demo(window, cx, None, Some(demo))
            });
            *slot_in.borrow_mut() = Some(view.clone());
            let shell = cx.new(|_| QuillShell::new(view));
            Root::new(shell, window, cx)
        });
        let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let root = quill::scratch::unique_dir("quill-menu-accounts");
        for name in names {
            add_account(&root, name).expect("an account");
        }
        let test_root = root.clone();
        let count = names.len();
        app.update(&mut vcx, |app, cx| {
            app.background.test_root = Some(test_root);
            for n in 1..=count {
                app.background.clients_mut().push(BackgroundClient {
                    key: key(n),
                    stage: ClientStage::Down(Down::Failed("offline".into())),
                    unread: AccountUnread {
                        count: unread,
                        muted: false,
                    },
                });
            }
            cx.notify();
        });
        frames(&mut vcx);
        Self { app, vcx, root }
    }

    fn open(&mut self) {
        self.app.update_in(&mut self.vcx, |app, window, cx| {
            app.set_main_menu_open(true, window, cx);
        });
        frames(&mut self.vcx);
    }

    fn is_open(&self) -> bool {
        self.app
            .read_with(&self.vcx, |app, _| app.main_menu_grid_open())
    }

    fn asks_about_the_recording(&self) -> bool {
        self.app
            .read_with(&self.vcx, |app, _| app.recording.question().is_some())
    }

    fn bounds(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.vcx.debug_bounds(selector)
    }

    fn click(&mut self, row: &'static str) {
        let at = self.bounds(row).expect("the row is drawn").center();
        self.vcx.simulate_click(at, Default::default());
        frames(&mut self.vcx);
    }

    fn keys(&mut self, keys: &str) {
        self.vcx.simulate_keystrokes(keys);
        frames(&mut self.vcx);
    }

    /// What a screen reader hears for each account row, in order.
    fn heard(&mut self) -> Vec<String> {
        self.vcx.update(|window, cx| {
            window.set_a11y_forced(true);
            window.draw(cx).clear(cx);
            let tree = window.a11y_tree_snapshot().expect("a11y tree");
            tree.nodes
                .into_iter()
                .filter(|n| n.role == gpui_kit::accesskit::Role::Button)
                .filter_map(|n| n.label.map(|l| l.to_string()))
                .filter(|l| l.starts_with("Account: "))
                .collect()
        })
    }
}

#[gpui_kit::test]
fn one_account_shows_no_list(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &[], 0);
    menu.open();
    assert!(menu.bounds("main-menu-tile-settings").is_some());
    assert_eq!(menu.bounds(ROWS[0]), None);
    assert!(menu.heard().is_empty());
}

#[gpui_kit::test]
fn three_accounts_show_their_counts_and_the_active_one(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work", "Family"], 4);
    menu.open();
    let [first, second, third] =
        [ROWS[0], ROWS[1], ROWS[2]].map(|row| menu.bounds(row).expect("a row"));
    assert!(first.bottom() <= second.top() && second.bottom() <= third.top());
    let tile = menu.bounds("main-menu-tile-settings").expect("tiles stay");
    assert!(third.bottom() < tile.top(), "the rows are on top");
    assert_eq!(
        menu.heard(),
        [
            "Account: Primary, active",
            "Account: Work, 4 unread",
            "Account: Family, 4 unread",
        ]
    );
}

#[gpui_kit::test]
fn a_signed_out_account_is_not_listed(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 0);
    menu.app.update(&mut menu.vcx, |app, cx| {
        app.background
            .client_mut(&key(1))
            .expect("the client")
            .stage = ClientStage::Down(Down::SignedOut);
        cx.notify();
    });
    menu.open();
    assert_eq!(menu.bounds(ROWS[0]), None, "one signed in: no list");
    assert_eq!(menu.bounds(ROWS[1]), None);
}

#[gpui_kit::test]
fn counts_and_names_follow_while_the_menu_is_open(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 1);
    menu.open();
    assert_eq!(menu.heard()[1], "Account: Work, 1 unread");
    rename_account(&menu.root, &key(1), "Office").expect("renamed");
    menu.app.update(&mut menu.vcx, |app, cx| {
        app.background
            .client_mut(&key(1))
            .expect("the client")
            .unread
            .count = 7;
        cx.notify();
    });
    frames(&mut menu.vcx);
    assert_eq!(menu.heard()[1], "Account: Office, 7 unread");
}

#[gpui_kit::test]
fn a_click_on_another_account_asks_what_a_switch_asks(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 0);
    crate::ui::task_rig_tests::record(&menu.app, &mut menu.vcx);
    menu.open();
    menu.click(ROWS[1]);
    assert!(!menu.is_open());
    assert!(menu.asks_about_the_recording());
}

#[gpui_kit::test]
fn a_click_on_the_active_account_only_closes(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 0);
    crate::ui::task_rig_tests::record(&menu.app, &mut menu.vcx);
    menu.open();
    menu.click(ROWS[0]);
    assert!(!menu.is_open());
    assert!(!menu.asks_about_the_recording());
}

#[gpui_kit::test]
fn the_keyboard_goes_from_the_accounts_to_the_tiles(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 0);
    crate::ui::task_rig_tests::record(&menu.app, &mut menu.vcx);
    // Down, Down, Enter: the second row.
    menu.open();
    menu.keys("down down enter");
    assert!(!menu.is_open());
    assert!(menu.asks_about_the_recording());
    menu.app.update(&mut menu.vcx, |app, cx| {
        app.recording.ask_discard(None);
        cx.notify();
    });
    frames(&mut menu.vcx);
    // Past the rows the arrows reach the grid, whose first tile is My
    // Profile, and back up to the active row, which only closes.
    menu.open();
    menu.keys("down down down up up enter");
    assert!(!menu.is_open());
    assert!(!menu.asks_about_the_recording());
    menu.open();
    menu.keys("down escape");
    assert!(!menu.is_open());
}

/// A language's own strings, on this test's thread only.
fn speak(code: &str) {
    if code == "en" {
        quill::lang::install(None);
        return;
    }
    let plural = code.split('-').next().unwrap_or(code);
    let mut pack = quill::lang::Snapshot::new(code, plural, false);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("lang")
        .join(code);
    for entry in std::fs::read_dir(dir).expect("the language folder") {
        let text = std::fs::read_to_string(entry.expect("a file").path()).expect("readable");
        pack.layer_entries(&quill::lang::parse::parse_strings(&text).expect("parses"));
    }
    quill::lang::install(Some(pack));
}

#[gpui_kit::test]
fn six_long_names_fit_a_small_window_in_every_language(cx: &mut TestAppContext) {
    let long = "Bartholomew Maximilian Featherstonehaugh-Worthington the Third";
    let names: Vec<String> = (1..6).map(|n| format!("{n} {long}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut menu = Menu::new(cx, (380., 480.), &names, 4321);
    rename_account(&menu.root, &key(0), long).expect("renamed");
    // One column: the list, and with it the menu button, shows once no
    // chat is open.
    menu.app.update_in(&mut menu.vcx, |app, window, cx| {
        app.back_to_chat_list(window, cx);
    });
    frames(&mut menu.vcx);
    let window = Bounds::new(Default::default(), size(px(380.), px(480.)));
    let inside = |b: Bounds<Pixels>| {
        b.left() >= window.left()
            && b.right() <= window.right()
            && b.top() >= window.top()
            && b.bottom() <= window.bottom()
    };
    for code in ["en", "it", "ru", "zh-hans", "zh-hant"] {
        speak(code);
        menu.open();
        let view = menu.bounds("main-menu-scroll").expect("the menu scrolls");
        assert!(inside(view), "{code}: {view:?}");
        for row in ROWS {
            let drawn = menu.bounds(row).expect("every row is laid out");
            assert!(
                drawn.left() >= view.left() && drawn.right() <= view.right(),
                "{code} {row}: {drawn:?} in {view:?}"
            );
        }
        // The keyboard brings each row, and the last tile, into view.
        for row in ROWS {
            menu.keys("down");
            let drawn = menu.bounds(row).expect("a row");
            assert!(
                drawn.top() >= view.top() && drawn.bottom() <= view.bottom(),
                "{code} {row}: {drawn:?} in {view:?}"
            );
        }
        for _ in 0..8 {
            menu.keys("down");
        }
        let last = menu
            .bounds("main-menu-tile-settings")
            .or_else(|| menu.bounds("main-menu-tile-accounts"))
            .expect("the last tiles");
        assert!(
            last.top() >= view.top() && last.bottom() <= view.bottom(),
            "{code}: {last:?} in {view:?}"
        );
        menu.keys("escape");
    }
    speak("en");
}
