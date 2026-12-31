//! A window's name holds its account: the same chat in two accounts is two
//! windows, and one opened again is not the one that closed.

use super::super::super::on_screen::ScreenEpoch;
use super::super::{ChatWindowEntry, ChatWindows};
use super::{InPlace, WindowKey};
use gpui_kit::Task;
use quill::ids::{AccountId, ChatId};

const CHAT: ChatId = ChatId(-1_000_000_000_042);

fn opens(windows: &mut ChatWindows, account: AccountId, chat: ChatId) -> WindowKey {
    let key = WindowKey::opening(account, chat);
    windows.open.push(ChatWindowEntry::Opening {
        key,
        window: None,
        _open: Task::ready(()),
    });
    key
}

fn windows_of(account: AccountId) -> ChatWindows {
    ChatWindows::new(WindowKey::main(account, ScreenEpoch::default()))
}

#[test]
fn the_same_chat_in_two_accounts_is_two_windows() {
    let (a, b) = (AccountId::next(), AccountId::next());
    let mut windows = windows_of(a);
    let in_a = opens(&mut windows, a, CHAT);
    let in_b = opens(&mut windows, b, CHAT);
    assert_ne!(in_a, in_b);
    let found = |account| windows.entry_on(account, CHAT).map(ChatWindowEntry::key);
    assert_eq!(found(a), Some(in_a));
    assert_eq!(found(b), Some(in_b));
    assert_eq!(found(a).map(|key| key.account), Some(a));
    assert_eq!(found(b).map(|key| key.account), Some(b));
}

/// Only one of the accounts has a window for the chat: the other's is not
/// found in its place.
#[test]
fn another_accounts_window_is_never_the_answer() {
    let (a, b) = (AccountId::next(), AccountId::next());
    let mut windows = windows_of(a);
    let in_b = opens(&mut windows, b, CHAT);
    assert!(windows.entry_on(a, CHAT).is_none());
    // Asked from A's main window, then from B's own.
    assert_eq!(windows.opened_or_opening(CHAT), None);
    windows.in_place = in_b.into();
    assert_eq!(windows.opened_or_opening(CHAT), Some(in_b));
}

#[test]
fn a_window_opened_again_is_another_window() {
    let account = AccountId::next();
    let first = WindowKey::opening(account, CHAT);
    let again = WindowKey::opening(account, CHAT);
    assert_ne!(first, again);
    assert_ne!(first.os(), again.os());
    assert_eq!(first.chat(), again.chat());
}

/// The main window signs in with nobody's id and learns its own when a
/// client fills it: it is one window all along. The next account's turn in
/// it is another.
#[test]
fn a_client_filling_the_main_window_keeps_it() {
    let mut windows = windows_of(AccountId::next());
    let before = windows.main();
    let signed_in = AccountId::next();
    windows.filled_by(signed_in);
    assert_eq!(windows.main(), before);
    assert_eq!(windows.main().account, signed_in);
    let next = WindowKey::main(signed_in, ScreenEpoch::default().next());
    assert_ne!(windows.main(), next);
    assert_eq!(windows.main().os(), next.os());
}

#[test]
fn nothing_in_place_is_not_the_main_window() {
    let windows = windows_of(AccountId::next());
    assert_eq!(windows.in_place, InPlace::Rest);
    assert_ne!(windows.in_place, InPlace::Window(windows.main()));
}
