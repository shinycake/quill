//! The accounts' clients, and the only ways to reach one.
//!
//! Chat ids, and the message ids of supergroups, can be equal in two
//! signed-in accounts, so code that reaches the wrong account's client acts
//! on something that looks right. There is no "current client" to reach by
//! habit: each place says which account it means.
//!
//! | Accessor | Account | For |
//! | --- | --- | --- |
//! | [`QuillApp::window_session`], [`QuillApp::window_client`] | the one of the window in place | what a window's input, frame or task does |
//! | [`QuillApp::main_session`], [`QuillApp::main_client`] | the one in the main window | the chat list, the tray, global shortcuts, the poll of its client, calls |
//! | [`QuillApp::account`] and `account_*_mut` | the one named | an answer, a window's own bookkeeping, a notification |
//! | [`QuillApp::every_account`] | each signed-in one | badges, the lock, quit |
//!
//! With no window in place ([`InPlace::Rest`]) the first pair is empty and
//! says so in the diagnostics: a timer, a subscription or an answer that
//! forgot to name its window does nothing, instead of acting for whichever
//! account is on screen (docs/decisions/window-account-keys.md).
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::chat_window::{InPlace, Place};
use quill::connect::LiveConnect;
use quill::ids::AccountId;
use quill::state::Session;

/// The client of the account in the main window, or the session a
/// screenshot demo stands in for it with. Background accounts keep theirs
/// (`background_accounts`).
#[derive(Default)]
pub(super) struct Clients {
    live: Option<LiveConnect>,
    demo: Option<Box<Session>>,
}

/// The methods of `Clients` name the account like `QuillApp`'s, for code
/// that holds another part of the app borrowed: `clients.of_window(..)`
/// takes what is in place (`windows.in_place`).
impl Clients {
    /// A new app's: nobody signed in, or a demo's session.
    pub(super) fn of_demo(demo: Option<Box<Session>>) -> Self {
        Self { live: None, demo }
    }

    /// Whether `in_place` is a window of the account in the main window.
    #[track_caller]
    fn is_mains(&self, in_place: InPlace) -> bool {
        let InPlace::Window(window) = in_place else {
            #[cfg(test)]
            if super::test_act::peeking() {
                return true;
            }
            if let Some(session) = self.main_session() {
                session.note_no_window(std::panic::Location::caller());
            }
            return false;
        };
        match window.place {
            // A key of the main window goes in place only in its own visit.
            Place::Main { .. } => true,
            Place::Chat { .. } => {
                self.main_session().map(|session| session.id) == Some(window.account)
            }
        }
    }

    #[track_caller]
    pub(super) fn of_window(&self, in_place: InPlace) -> Option<&LiveConnect> {
        if self.is_mains(in_place) {
            self.live.as_ref()
        } else {
            None
        }
    }

    #[track_caller]
    pub(super) fn of_window_mut(&mut self, in_place: InPlace) -> Option<&mut LiveConnect> {
        if self.is_mains(in_place) {
            self.live.as_mut()
        } else {
            None
        }
    }

    #[track_caller]
    pub(super) fn window_demo_mut(&mut self, in_place: InPlace) -> Option<&mut Session> {
        if self.is_mains(in_place) {
            self.demo.as_deref_mut()
        } else {
            None
        }
    }

    #[track_caller]
    pub(super) fn window_session(&self, in_place: InPlace) -> Option<&Session> {
        if self.is_mains(in_place) {
            self.main_session()
        } else {
            None
        }
    }

    #[track_caller]
    pub(super) fn window_session_mut(&mut self, in_place: InPlace) -> Option<&mut Session> {
        if self.is_mains(in_place) {
            self.main_session_mut()
        } else {
            None
        }
    }

    pub(super) fn main(&self) -> Option<&LiveConnect> {
        self.live.as_ref()
    }

    pub(super) fn main_mut(&mut self) -> Option<&mut LiveConnect> {
        self.live.as_mut()
    }

    pub(super) fn main_demo(&self) -> Option<&Session> {
        self.demo.as_deref()
    }

    pub(super) fn main_demo_mut(&mut self) -> Option<&mut Session> {
        self.demo.as_deref_mut()
    }

    pub(super) fn main_session(&self) -> Option<&Session> {
        let live = self.live.as_ref().map(|live| &live.driver.session);
        live.or(self.demo.as_deref())
    }

    pub(super) fn main_session_mut(&mut self) -> Option<&mut Session> {
        let live = self.live.as_mut().map(|live| &mut live.driver.session);
        live.or(self.demo.as_deref_mut())
    }

    /// The main window's client leaves it (`QuillApp::take_live`, quit).
    pub(super) fn take_main(&mut self) -> Option<LiveConnect> {
        self.live.take()
    }

    /// The demo's session, out for a demo that rebuilds it
    /// ([`QuillApp::fill_demo`] puts it back).
    pub(super) fn take_demo(&mut self) -> Option<Box<Session>> {
        self.demo.take()
    }
}

impl QuillApp {
    /// The client of the window in place: its input, its frame, and the
    /// work it started act through this one. `None` with no window in
    /// place, before a sign-in, and in a demo.
    #[track_caller]
    pub(super) fn window_client(&self) -> Option<&LiveConnect> {
        self.clients.of_window(self.windows.in_place)
    }

    /// [`Self::window_client`], to act.
    #[track_caller]
    pub(super) fn window_client_mut(&mut self) -> Option<&mut LiveConnect> {
        self.clients.of_window_mut(self.screen.windows.in_place)
    }

    /// The session of the window in place, a demo's included.
    #[track_caller]
    pub(crate) fn window_session(&self) -> Option<&Session> {
        self.clients.window_session(self.windows.in_place)
    }

    /// [`Self::window_session`], to change.
    #[track_caller]
    pub(crate) fn window_session_mut(&mut self) -> Option<&mut Session> {
        self.clients
            .window_session_mut(self.screen.windows.in_place)
    }

    /// The demo's session, where it stands in for the client of the window
    /// in place: what TDLib would answer is applied to it by hand.
    #[track_caller]
    pub(super) fn window_demo_mut(&mut self) -> Option<&mut Session> {
        self.clients.window_demo_mut(self.screen.windows.in_place)
    }

    /// The client of the account in the main window.
    pub(super) fn main_client(&self) -> Option<&LiveConnect> {
        self.clients.main()
    }

    /// [`Self::main_client`], to act.
    pub(super) fn main_client_mut(&mut self) -> Option<&mut LiveConnect> {
        self.clients.main_mut()
    }

    /// The session of the account in the main window, a demo's included.
    pub(crate) fn main_session(&self) -> Option<&Session> {
        self.clients.main_session()
    }

    /// [`Self::main_session`], to change.
    pub(crate) fn main_session_mut(&mut self) -> Option<&mut Session> {
        self.clients.main_session_mut()
    }

    /// Whether a demo's session stands in for the client, so what TDLib
    /// would answer happens at once. No client alone does not say so: with
    /// no window in place there is none either.
    pub(super) fn in_demo(&self) -> bool {
        self.main_client().is_none() && self.main_demo().is_some()
    }

    /// Whether `ask` went out through the client of the window in place. A
    /// demo has nobody to ask and takes it as sent; with no window in place
    /// nothing was.
    #[track_caller]
    pub(super) fn sent_by_window(&mut self, ask: impl FnOnce(&mut LiveConnect) -> bool) -> bool {
        let demo = self.in_demo();
        self.window_client_mut().map_or(demo, ask)
    }

    /// The demo's session, where it stands in for the main window's client.
    pub(super) fn main_demo(&self) -> Option<&Session> {
        self.clients.main_demo()
    }

    /// [`Self::main_demo`], to change.
    pub(super) fn main_demo_mut(&mut self) -> Option<&mut Session> {
        self.clients.main_demo_mut()
    }

    /// The session of the account `id`, in the main window or in the
    /// background. `None` once its client is gone, whoever uses its folder
    /// since.
    pub(super) fn account(&self, id: AccountId) -> Option<&Session> {
        self.every_account().find(|session| session.id == id)
    }

    /// The client of the account `id`, like [`Self::account`].
    pub(super) fn account_client_mut(&mut self, id: AccountId) -> Option<&mut LiveConnect> {
        let main = self.clients.live.as_mut();
        main.into_iter()
            .chain(self.background.clients_live_mut())
            .find(|live| live.driver.session.id == id)
    }

    /// The session of the account `id` to change, like [`Self::account`].
    pub(super) fn account_session_mut(&mut self, id: AccountId) -> Option<&mut Session> {
        if self.main_session().is_some_and(|session| session.id == id) {
            return self.main_session_mut();
        }
        self.account_client_mut(id)
            .map(|live| &mut live.driver.session)
    }

    /// The session of every account with a client: the main window's
    /// first, then the background ones.
    pub(super) fn every_account(&self) -> impl Iterator<Item = &Session> {
        let background = self.background.clients().iter();
        self.main_session().into_iter().chain(
            background
                .filter_map(|client| client.live())
                .map(|live| &live.driver.session),
        )
    }

    /// `live` is the main window's client from here on, and its windows are
    /// that account's ([`QuillApp::put_on_screen`] is the way in).
    pub(super) fn fill_main(&mut self, live: LiveConnect) {
        self.screen.windows.filled_by(live.driver.session.id);
        self.clients.live = Some(live);
    }

    /// `demo` stands in for the main window's client from here on.
    pub(super) fn fill_demo(&mut self, demo: Box<Session>) {
        self.screen.windows.filled_by(demo.id);
        self.clients.demo = Some(demo);
    }
}
