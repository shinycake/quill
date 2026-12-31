//! The name of a window: which account it is on, and which of that
//! account's places it is. A bare chat id cannot name one: two accounts
//! share chat ids (a group both are in), and a window opened again for the
//! same chat is not the window whose work is still under way.
//!
//! [`InPlace`] says whose state sits in the app's fields for the code
//! running now: a window's, or no window's. "No window" is not "the main
//! window": code no window asked for has no account of its own.

use super::super::on_screen::ScreenEpoch;
use super::ChatWindows;
use gpui_kit::Window;
use quill::ids::{AccountId, ChatId};
use std::hash::{Hash, Hasher};

/// One opening of a chat window, new each time one opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(in crate::ui) struct Opening(u64);

impl Opening {
    /// An opening no window had before.
    fn next() -> Self {
        static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

/// Where a window stands among its account's windows, the main one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(in crate::ui) enum Place {
    /// The main window, during one account's turn in it.
    Main { visit: ScreenEpoch },
    /// A chat in a window of its own.
    Chat { chat: ChatId, opening: Opening },
}

/// A window of one account.
///
/// The place alone tells two windows apart, because a visit and an opening
/// each belong to one account and are never used again. So the keys of the
/// main window taken before and after a client fills its empty screen (the
/// same visit, under the account id it just learned) are equal, and what
/// was kept for the window while it signed in stays its own.
#[derive(Clone, Copy, Debug)]
pub(in crate::ui) struct WindowKey {
    /// The account the window shows and acts for.
    pub(in crate::ui) account: AccountId,
    pub(in crate::ui) place: Place,
}

impl PartialEq for WindowKey {
    fn eq(&self, other: &Self) -> bool {
        self.place == other.place
    }
}

impl Eq for WindowKey {}

impl Hash for WindowKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.place.hash(state);
    }
}

impl PartialOrd for WindowKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for WindowKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.place.cmp(&other.place)
    }
}

impl WindowKey {
    /// The main window while `account` has its turn `visit` in it.
    pub(in crate::ui) fn main(account: AccountId, visit: ScreenEpoch) -> Self {
        let place = Place::Main { visit };
        Self { account, place }
    }

    /// A window opening now for `chat` of `account`.
    pub(super) fn opening(account: AccountId, chat: ChatId) -> Self {
        let opening = Opening::next();
        let place = Place::Chat { chat, opening };
        Self { account, place }
    }

    /// The window a test without an app means by `chat` (`None`: the main
    /// window): one opening for each chat, none the app gives out.
    #[cfg(test)]
    pub(in crate::ui) fn for_tests(chat: impl Into<Option<ChatId>>) -> Self {
        let account = AccountId::next();
        match chat.into() {
            None => Self::main(account, ScreenEpoch::default()),
            Some(chat) => {
                let opening = Opening(u64::MAX - chat.0.unsigned_abs());
                let place = Place::Chat { chat, opening };
                Self { account, place }
            }
        }
    }

    /// The chat whose window this is (`None`: the main window).
    pub(in crate::ui) fn chat(self) -> Option<ChatId> {
        match self.place {
            Place::Main { .. } => None,
            Place::Chat { chat, .. } => Some(chat),
        }
    }

    /// This is `chat`'s own window.
    pub(in crate::ui) fn is_of(self, chat: ChatId) -> bool {
        self.chat() == Some(chat)
    }

    pub(in crate::ui) fn is_main(self) -> bool {
        matches!(self.place, Place::Main { .. })
    }

    /// The system's window this one draws in.
    pub(in crate::ui) fn os(self) -> OsWindow {
        match self.place {
            Place::Main { .. } => OsWindow::Main,
            Place::Chat { opening, .. } => OsWindow::Chat(opening),
        }
    }
}

/// The window as the system has it, for what lives as long as it does and
/// not as long as one account's turn: its pictures, its display, its
/// players' passes. The main window is one through every switch; a chat
/// window is one for each opening, so two accounts never share one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(in crate::ui) enum OsWindow {
    #[default]
    Main,
    Chat(Opening),
}

impl OsWindow {
    /// The window a test without an app means by `chat` (`None`: the main
    /// window).
    #[cfg(test)]
    pub(in crate::ui) fn for_tests(chat: impl Into<Option<ChatId>>) -> Self {
        WindowKey::for_tests(chat).os()
    }

    pub(in crate::ui) fn is_main(self) -> bool {
        self == Self::Main
    }
}

/// Whose state is in place in the app's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::ui) enum InPlace {
    /// No window's: code no window's input, frame or task runs. The view
    /// fields then hold the main window's state, where a swap leaves it.
    Rest,
    /// This window's, for its input, its frame, or work it started.
    Window(WindowKey),
}

impl From<WindowKey> for InPlace {
    fn from(window: WindowKey) -> Self {
        Self::Window(window)
    }
}

impl InPlace {
    /// The chat whose window's state is in place (`None`: the main
    /// window's, or no window's).
    pub(in crate::ui) fn chat(self) -> Option<ChatId> {
        match self {
            Self::Rest => None,
            Self::Window(window) => window.chat(),
        }
    }
}

impl ChatWindows {
    /// The main window, in this account's turn on it.
    pub(in crate::ui) fn main(&self) -> WindowKey {
        self.main
    }

    /// The client `account` fills the empty screen these windows belong to.
    pub(in crate::ui) fn filled_by(&mut self, account: AccountId) {
        self.main.account = account;
    }

    /// Whose state the view fields hold: the window in place, and the main
    /// window at rest. For state kept by window; what acts for an account
    /// asks [`Self::in_place`].
    pub(in crate::ui) fn here(&self) -> WindowKey {
        match self.in_place {
            InPlace::Rest => self.main,
            InPlace::Window(window) => window,
        }
    }

    /// A chat window's state is in place.
    pub(in crate::ui) fn in_window(&self) -> bool {
        self.in_place.chat().is_some()
    }

    /// `chat`'s own window on the account of the window in place.
    pub(in crate::ui) fn window_of(&self, chat: ChatId) -> Option<WindowKey> {
        self.window_on(self.here().account, chat)
    }

    /// `chat`'s own window on `account`, once it has a view. The same chat
    /// id on another account is another window.
    pub(in crate::ui) fn window_on(&self, account: AccountId, chat: ChatId) -> Option<WindowKey> {
        self.iter_open()
            .map(|open| open.key)
            .find(|key| key.account == account && key.is_of(chat))
    }

    /// [`Self::window_of`], also while the window has no view yet.
    pub(in crate::ui) fn opened_or_opening(&self, chat: ChatId) -> Option<WindowKey> {
        self.entry_on(self.here().account, chat)
            .map(super::ChatWindowEntry::key)
    }

    /// The window that draws in `os` now: the main one in the account's
    /// turn in it, or a chat window that did not close.
    pub(in crate::ui) fn drawing_in(&self, os: OsWindow) -> Option<WindowKey> {
        match os {
            OsWindow::Main => Some(self.main),
            OsWindow::Chat(_) => self
                .iter_open()
                .map(|open| open.key)
                .find(|key| key.os() == os),
        }
    }

    /// The window `window` is: a chat window, else the main one (also for
    /// the app's other windows).
    pub(in crate::ui) fn key_of(&self, window: &Window) -> WindowKey {
        self.key_of_id(window.window_handle().window_id())
    }

    pub(super) fn key_of_id(&self, id: gpui_kit::WindowId) -> WindowKey {
        self.iter_open()
            .find(|open| open.handle.window_id() == id)
            .map_or(self.main, |open| open.key)
    }
}

#[cfg(test)]
impl super::super::app::QuillApp {
    /// The window a test means by its chat (`None`: the main window). For
    /// a chat with no window, a key no open window has.
    pub(in crate::ui) fn window_at(&self, chat: impl Into<Option<ChatId>>) -> WindowKey {
        let Some(chat) = chat.into() else {
            return self.windows.main();
        };
        self.windows
            .window_of(chat)
            .unwrap_or_else(|| WindowKey::for_tests(chat))
    }
}

#[cfg(test)]
#[path = "window_key_tests.rs"]
mod tests;
