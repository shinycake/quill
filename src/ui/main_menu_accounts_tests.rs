//! The signed-in accounts at the top of the main menu: which rows show,
//! what they say, what a click and the keyboard do, and that six long names
//! stay inside a small window. Every test works in a temporary app root.
use crate::ui::app::QuillApp;
use crate::ui::background_accounts::test_support::background;
use crate::ui::background_accounts::{BackgroundClient, ClientStage, Down};
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::scroll_bar::tests::{show_bars, thumb};
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size,
};
use quill::connect::{DriverMode, LiveConnect, prepare_connect};
use quill::credentials::TelegramCredentials;
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::ids::AccountKey;
use quill::lang::{keys, tr};
use quill::notify_accounts::AccountUnread;
use quill::platform::MemorySecretStore;
use quill::settings::{add_account, rename_account};
use quill::telegram::client::{OwnedEnvelope, copy_and_parse};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Sender;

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
                    // A stand-in with nothing to say: no client runs.
                    stage: ClientStage::Down(Down::Failed(String::new())),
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

    /// `key(n)`'s client could not start, for the reason `why`.
    fn fail(&mut self, n: usize, why: &str) {
        let why = why.to_string();
        self.app.update(&mut self.vcx, |app, cx| {
            app.background
                .client_mut(&key(n))
                .expect("the client")
                .stage = ClientStage::Down(Down::Failed(why));
            cx.notify();
        });
        frames(&mut self.vcx);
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

/// A second account whose client runs in the background on a recording
/// `tdjson`.
struct Running {
    updates: Sender<OwnedEnvelope>,
    seq: AtomicU64,
    sink: Arc<dyn DiagnosticSink>,
    /// A folder its pictures may be shown from.
    files: PathBuf,
}

const ME: i64 = 7;
const PICTURE: i32 = 92;

fn my_user(name: &str) -> Value {
    json!({"@type": "updateUser", "user": {"id": ME, "first_name": name, "last_name": "Lee",
        "type": {"@type": "userTypeRegular"}, "profile_photo": {"@type": "profilePhoto",
        "small": {"@type": "file", "id": PICTURE, "local": {"@type": "localFile", "path": "",
        "can_be_downloaded": true, "is_downloading_completed": false}}, "big": null}}})
}

impl Running {
    fn parsed(&self, update: Value) -> OwnedEnvelope {
        copy_and_parse(&update.to_string(), &self.seq, &self.sink).expect("parses")
    }
}

impl Menu {
    /// Put a signed-in client for `key(1)` in the background, in place of
    /// its stand-in.
    fn run_second(&mut self) -> Running {
        let credentials = TelegramCredentials {
            api_id: 99,
            api_hash: "unit-test-hash-not-for-network".into(),
        };
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let prepared = prepare_connect(&self.root, key(1), &MemorySecretStore::new(), &credentials)
            .expect("prepare");
        let (mut live, updates) =
            LiveConnect::stub(credentials, prepared, sink.clone()).expect("stub");
        live.driver.session.account = key(1);
        let files = live.driver.tdlib_media_roots()[0].clone();
        let running = Running {
            updates,
            seq: AtomicU64::new(0),
            sink,
            files,
        };
        for update in [
            json!({"@type": "updateAuthorizationState",
                "authorization_state": {"@type": "authorizationStateReady"}}),
            json!({"@type": "updateOption", "name": "my_id",
                "value": {"@type": "optionValueInteger", "value": ME.to_string()}}),
            my_user("Ann"),
        ] {
            let _ = live.driver.ingest(running.parsed(update));
        }
        live.driver.set_driver_mode(DriverMode::Background);
        self.app.update(&mut self.vcx, |app, cx| {
            app.background
                .clients_mut()
                .retain(|client| client.key != key(1));
            background(app, live);
            cx.notify();
        });
        frames(&mut self.vcx);
        running
    }

    /// One background pass, and only what it asks to redraw.
    fn pass(&mut self) {
        self.app.update(&mut self.vcx, |app, cx| {
            app.poll_background(cx);
        });
        self.vcx.run_until_parked();
    }

    /// The `downloadFile` requests the background client sent.
    fn downloads(&mut self) -> Vec<i64> {
        self.app.update(&mut self.vcx, |app, _| {
            let live: &mut LiveConnect = app.background.live_of(&key(1)).expect("running");
            live.stub_sent()
                .iter()
                .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
                .filter(|ask| ask["@type"] == "downloadFile")
                .filter_map(|ask| ask["file_id"].as_i64())
                .collect()
        })
    }
}

#[gpui_kit::test]
fn a_background_accounts_picture_downloads_for_its_row(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 0);
    let running = menu.run_second();
    menu.pass();
    assert_eq!(menu.downloads(), [] as [i64; 0], "no row shows it yet");
    menu.open();
    assert_eq!(menu.bounds("main-menu-photo-account-1"), None);
    menu.pass();
    menu.pass();
    assert_eq!(menu.downloads(), [i64::from(PICTURE)]);

    std::fs::create_dir_all(&running.files).expect("the files folder");
    let path = running.files.join("ann.jpg");
    std::fs::write(&path, b"picture").expect("written");
    let done = json!({"@type": "updateFile", "file": {"@type": "file", "id": PICTURE,
        "size": 7, "local": {"@type": "localFile", "path": path.to_string_lossy(),
        "can_be_downloaded": true, "is_downloading_completed": true}}});
    running
        .updates
        .send(running.parsed(done))
        .expect("the bridge");
    menu.pass();
    assert!(menu.bounds("main-menu-photo-account-1").is_some());
    assert_eq!(menu.downloads(), [i64::from(PICTURE)], "asked once");
}

#[gpui_kit::test]
fn a_name_changed_in_a_background_account_shows_while_open(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 0);
    let running = menu.run_second();
    menu.open();
    // The picture's request goes out first, so the next pass only renames.
    menu.pass();
    assert!(menu.bounds("main-menu-name-Ann Lee").is_some());
    running
        .updates
        .send(running.parsed(my_user("Annie")))
        .expect("the bridge");
    menu.pass();
    assert!(menu.bounds("main-menu-name-Annie Lee").is_some());
}

#[gpui_kit::test]
fn an_account_that_could_not_start_says_so(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 800.), &["Work"], 0);
    menu.fail(1, "Connection closed");
    menu.open();
    assert!(menu.bounds("main-menu-status-account-1").is_some());
    assert_eq!(menu.heard()[1], "Account: Work, Connection closed");
    // The click switches as before.
    crate::ui::task_rig_tests::record(&menu.app, &mut menu.vcx);
    menu.click(ROWS[1]);
    assert!(menu.asks_about_the_recording());
}

#[gpui_kit::test]
fn enter_on_an_account_that_signed_out_does_nothing(cx: &mut TestAppContext) {
    for names in [&["Work", "Family"][..], &["Work"][..]] {
        let mut menu = Menu::new(cx, (1100., 800.), names, 0);
        crate::ui::task_rig_tests::record(&menu.app, &mut menu.vcx);
        menu.open();
        menu.keys("down down");
        menu.app.update(&mut menu.vcx, |app, cx| {
            app.background
                .client_mut(&key(1))
                .expect("the client")
                .stage = ClientStage::Down(Down::SignedOut);
            cx.notify();
        });
        frames(&mut menu.vcx);
        menu.keys("enter");
        assert!(menu.is_open(), "{names:?}: the menu stays");
        assert!(!menu.asks_about_the_recording(), "{names:?}");
    }
}

#[gpui_kit::test]
fn a_menu_with_more_below_shows_a_scrollbar(cx: &mut TestAppContext) {
    let mut menu = Menu::new(cx, (1100., 480.), &["Work"], 0);
    show_bars(&mut menu.vcx);
    menu.open();
    let view = menu.bounds("main-menu-scroll").expect("the menu scrolls");
    assert!(thumb(&mut menu.vcx, view).is_some(), "more below: a bar");
    menu.keys("escape");
    menu.vcx.simulate_resize(size(px(1100.), px(1400.)));
    frames(&mut menu.vcx);
    menu.open();
    let view = menu.bounds("main-menu-scroll").expect("the menu");
    assert_eq!(thumb(&mut menu.vcx, view), None, "all of it shows: no bar");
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
        // The status is said in the language it failed in.
        menu.fail(1, tr(keys::Q_STARTUP_FAILED_TITLE));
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
        let status = menu
            .bounds("main-menu-status-account-1")
            .expect("the failed account says so");
        assert!(
            status.left() >= view.left() && status.right() <= view.right(),
            "{code}: {status:?} in {view:?}"
        );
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
