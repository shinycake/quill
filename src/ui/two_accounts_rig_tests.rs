//! The real window over two signed-in accounts whose `tdjson` only records:
//! the first in the main window, the second waiting in the background.
#![cfg(feature = "demo-capture")]

use crate::ui::app::QuillApp;
use crate::ui::background_accounts::test_support::background;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use quill::connect::{LiveConnect, prepare_connect};
use quill::credentials::TelegramCredentials;
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::ids::AccountKey;
use quill::platform::MemorySecretStore;
use quill::settings::add_account;
use quill::telegram::client::{OwnedEnvelope, copy_and_parse};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Sender;

pub(super) struct Two {
    pub(super) app: Entity<QuillApp>,
    pub(super) vcx: VisualTestContext,
    pub(super) second: AccountKey,
    /// Each account's updates; kept, so neither bridge reports its client
    /// gone.
    answers: Vec<Sender<OwnedEnvelope>>,
    seq: AtomicU64,
    dir: PathBuf,
}

impl Drop for Two {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
    vcx.run_until_parked();
}

impl Two {
    /// `updates`: what TDLib tells each account (0: the first) at first.
    pub(super) fn new(
        cx: &mut TestAppContext,
        width: f32,
        updates: fn(usize) -> Vec<Value>,
    ) -> Self {
        cx.update(gpui_kit::init);
        cx.update(bind_keys);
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
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let dir = quill::scratch::unique_dir("quill-account-focus");
        let second = add_account(&dir, "Second").expect("an account");
        let mut answers = Vec::new();
        let mut lives = Vec::new();
        for key in [AccountKey::primary(), second.clone()] {
            let (live, sender) = client(&dir, &key);
            lives.push((live, sender.clone()));
            answers.push(sender);
        }
        let seq = AtomicU64::new(0);
        let root = dir.clone();
        app.act(&mut vcx, |app, cx| {
            app.background.test_root = Some(root);
            app.background.secrets = Arc::new(|| Box::new(MemorySecretStore::new()));
            app.credentials = Some(credentials());
            app.clients.take_demo();
            // The second account first: it then waits in the background.
            for (ix, (live, sender)) in lives.into_iter().enumerate().rev() {
                app.fill_main(live);
                for update in updates(ix) {
                    sender.send(parsed(&update, &seq)).expect("the bridge");
                    app.poll_pass(cx);
                }
                if ix == 1 {
                    let live = app.clients.take_main().expect("live");
                    background(app, live);
                }
            }
            cx.notify();
        });
        frames(&mut vcx);
        Self {
            app,
            vcx,
            second,
            answers,
            seq,
            dir,
        }
    }

    pub(super) fn on_screen(&self) -> AccountKey {
        self.app.peek(&self.vcx, |app, _| {
            app.main_session().expect("session").account.clone()
        })
    }

    /// TDLib tells the account in the main window `answer`.
    pub(super) fn tell(&mut self, answer: Value) {
        let account = usize::from(self.on_screen() == self.second);
        self.tell_account(account, answer);
    }

    /// TDLib tells the `account`th account `answer`.
    pub(super) fn tell_account(&mut self, account: usize, answer: Value) {
        self.answers[account]
            .send(parsed(&answer, &self.seq))
            .expect("the bridge");
        self.app.act(&mut self.vcx, |app, cx| app.poll_pass(cx));
        frames(&mut self.vcx);
    }

    /// Another client over the folder of `key`.
    pub(super) fn client(&mut self, key: &AccountKey) -> LiveConnect {
        let (live, sender) = client(&self.dir, key);
        self.answers.push(sender);
        live
    }
}

fn credentials() -> TelegramCredentials {
    TelegramCredentials {
        api_id: 99,
        api_hash: "unit-test-hash-not-for-network".into(),
    }
}

fn client(dir: &Path, key: &AccountKey) -> (LiveConnect, Sender<OwnedEnvelope>) {
    let secrets = MemorySecretStore::new();
    let prepared = prepare_connect(dir, key.clone(), &secrets, &credentials()).expect("prepare");
    let (mut live, sender) =
        LiveConnect::stub(credentials(), prepared, Arc::new(MemorySink::new())).expect("stub");
    // The stub's session is the primary's whoever it was made for.
    live.driver.session.account = key.clone();
    (live, sender)
}

fn parsed(update: &Value, seq: &AtomicU64) -> OwnedEnvelope {
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    copy_and_parse(&update.to_string(), seq, &sink).expect("parses")
}
