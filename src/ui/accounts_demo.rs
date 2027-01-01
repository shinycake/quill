//! Screenshot demos of the Accounts dialog (the list with three accounts,
//! and a row being renamed) and of the account rows at the top of the main
//! menu, with two accounts and with six.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::background_accounts::{BackgroundClient, ClientStage, Down};
use super::screenshot_demo::{DemoSpec, register_demos};
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::notify_accounts::AccountUnread;
use quill::settings::{add_account, list_accounts, safe_app_root};

/// Three accounts in the demo's throwaway data root, the dialog open.
fn open_with_accounts(app: &mut QuillApp, cx: &mut Context<QuillApp>) {
    if let Some(root) = safe_app_root() {
        for name in ["Work", "Family"] {
            let _ = add_account(&root, name);
        }
    }
    app.open_accounts(cx);
}

/// The main menu open over the on-screen account and `names`, the other
/// accounts holding unread counts. No TDLib client runs in a demo: each one
/// is a stand-in with an empty failure, which shows as a running client.
fn open_menu_with_accounts(
    app: &mut QuillApp,
    names: &[&str],
    window: &mut Window,
    cx: &mut Context<QuillApp>,
) {
    if let Some(root) = safe_app_root() {
        for (n, name) in names.iter().enumerate() {
            let Ok(key) = add_account(&root, name) else {
                continue;
            };
            app.background.clients_mut().push(BackgroundClient {
                key,
                stage: ClientStage::Down(Down::Failed(String::new())),
                unread: AccountUnread {
                    count: [3, 128, 0, 1, 2450].get(n).copied().unwrap_or(0),
                    muted: n == 1,
                },
            });
        }
    }
    app.set_main_menu_open(true, window, cx);
}

register_demos![
    DemoSpec::chat_list("ready-menu-accounts").setup(|app, window, cx| open_menu_with_accounts(
        app,
        &["Work"],
        window,
        cx
    )),
    DemoSpec::chat_list("ready-menu-accounts-six").setup(|app, window, cx| {
        let names = [
            "Work and the whole international partnerships team",
            "Family",
            "Bartholomew Featherstonehaugh-Worthington the Third",
            "Рабочий аккаунт с очень длинным названием",
            "周末徒步和摄影爱好者俱乐部的管理账号",
        ];
        // In a narrow window the list, and with it the menu, shows only
        // with no chat open.
        app.back_to_chat_list(window, cx);
        open_menu_with_accounts(app, &names, window, cx);
        // "Family" shows an account that could not start.
        if let Some(client) = app.background.clients_mut().get_mut(1) {
            client.stage = ClientStage::Down(Down::Failed(tr(keys::Q_STARTUP_FAILED_TITLE).into()));
        }
    }),
    DemoSpec::chat_list("ready-accounts").setup(|app, _, cx| open_with_accounts(app, cx)),
    DemoSpec::chat_list("ready-accounts-rename").setup(|app, window, cx| {
        open_with_accounts(app, cx);
        let work = safe_app_root().and_then(|root| list_accounts(&root).into_iter().nth(1));
        if let Some(record) = work {
            app.start_account_rename(&record, window, cx);
        }
    }),
];
