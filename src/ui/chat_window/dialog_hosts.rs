//! Which window shows each kit dialog. Every window (the main one and
//! each chat window) has its own kit dialog layer, as each tdesktop
//! window has its own layer (`Window::Controller::show(box)`). A box
//! belongs to the window that opened it, from the moment it opens:
//!
//! - **A per-window kind** (`DialogSpec::per_window`) keeps its open flag in
//!   the window's own state, swapped in with the slot (`chat_ui`,
//!   `message_ui`, `composer_ui`, `pickers`, `viewer`, `share`). The key is
//!   the kind and the window: each window shows its own flag, and a box in
//!   one window never hides or holds the same kind in another.
//! - **A session-wide kind** (the default) has one flag for the account, so
//!   it shows in one window: the one that asked for it last. Every open
//!   names its window as it sets the flag ([`QuillApp::open_box`]: the
//!   window that asked, see [`Asker`]; [`ChatWindows::open_box_in`] for an
//!   answer, with the window of the flow that asked, such as a link's
//!   `flow_window`). Asked for again from another window while shown, it
//!   moves there. An ask made before the answer that sets the flag waits
//!   for it.
//!   `scripts/dialog_hosts.py` rejects an open that names no window, and
//!   an `open_box` (or a queued link) that runs where no window asked: the
//!   poll loop, the main window's own upkeep and the toast drain. Those
//!   carry the asking window with the request and open under
//!   [`QuillApp::as_asked_by`].
//! - An open no path named (a reducer's answer nothing asked for) shows in
//!   the window of the last press or key, and stays there once shown.
//!   Pointer moves and scrolls do not count: they only put a window's state
//!   in place.
//! - A closing chat window closes its own boxes, with its state in place,
//!   each with its own close (`QuillApp::close_window_boxes`): its
//!   per-window flags and the session-wide boxes it hosts. A session-wide
//!   one still set when the window went without a close (the platform
//!   destroyed it) is closed by the main window's next sync. A kind with no
//!   close (an incoming call's swap prompt, an agent's request: each must be
//!   answered) is freed and shows in the window of the last press.
#![deny(clippy::indexing_slicing)]

use super::ChatWindows;
use super::window_key::{InPlace, WindowKey};
use crate::ui::app::QuillApp;
use crate::ui::shell::{DialogKind, QuillShell};
use quill::ids::{ChatId, RequestId};
use std::collections::HashMap;

/// The window a session-wide box belongs to,
/// and how far it got there.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Host {
    /// The window asked for it: it waits for the answer that sets its
    /// flag, and shows there then. The ask ends when the requests it was
    /// made with settle ([`AskWaits`]) without the flag set.
    Asked { window: WindowKey, waits: AskWaits },
    /// It showed in the window: free again once its flag is clear.
    Shown(WindowKey),
}

/// What an ask waits for: the requests in flight once the code that made
/// it has run (the answer that sets its flag is one of them). Later
/// requests are no part of it, so unrelated traffic neither ends nor holds
/// the ask.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(in crate::ui) enum AskWaits {
    /// A demo stages its answers by hand: nothing to wait on, never expires.
    Demo,
    /// A live client's ask whose requests are not read yet. A box is asked
    /// for before the request whose answer opens it is sent
    /// ([`QuillApp::open_box`]), so the requests are read by the next
    /// dialog sync, when that request is out
    /// ([`ChatWindows::read_ask_waits`]). Until then it does not settle.
    Unread,
    /// A live client: the ask ends once none of these is in flight and the
    /// flag is still clear.
    Requests(Vec<RequestId>),
}

impl AskWaits {
    /// Every request the ask was made with has settled (`in_flight` says
    /// which are still out). A demo's ask never settles by itself.
    pub(in crate::ui) fn settled(&self, in_flight: impl Fn(RequestId) -> bool) -> bool {
        match self {
            Self::Demo | Self::Unread => false,
            Self::Requests(ids) => !ids.iter().any(|id| in_flight(*id)),
        }
    }
}

impl Host {
    fn window(&self) -> WindowKey {
        match self {
            Self::Asked { window, .. } | Self::Shown(window) => *window,
        }
    }
}

/// The windows of the session-wide kit dialogs.
#[derive(Default)]
pub(in crate::ui) struct DialogHosts {
    hosts: HashMap<DialogKind, Host>,
    /// Session-wide kinds whose window closed with no close run, for the
    /// main window's next sync to close.
    left: Vec<DialogKind>,
}

/// Who asks for what the code running now opens: a box
/// ([`QuillApp::open_box`]), a link ([`QuillApp::queue_deep_link`]) or a
/// toast ([`QuillApp::set_note`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::ui) enum Asker {
    /// The window whose state is in place: input runs with the window of
    /// the press or key in place, a window's frame with its own, deferred
    /// work (`scoped`) with the window it started in. The default.
    InPlace,
    /// The window a flow that runs away from it carried, while that part runs ([`QuillApp::as_asked_by`]).
    Window(WindowKey),
    /// No window asked: the poll loop, the main window's own upkeep and
    /// the toast drain ([`QuillApp::unasked`]). The window in place there
    /// is the main one whichever window the user acted in, so an open that
    /// did not carry its window shows in the window of the last press.
    Nobody,
}

impl QuillApp {
    /// The window that asked for what runs now, or `None` when no window did ([`Asker::Nobody`]).
    pub(in crate::ui) fn asking_window(&self) -> Option<WindowKey> {
        self.windows.asking_window()
    }

    /// [`Self::asking_window`], or the main window when no window asked.
    pub(in crate::ui) fn asking_or_main(&self) -> WindowKey {
        self.asking_window().unwrap_or_else(|| self.windows.main())
    }

    /// The window the session names by its chat (`None`: the main window),
    /// for an answer about it. One that closed since is the main window.
    pub(in crate::ui) fn window_named(&self, chat: Option<ChatId>) -> WindowKey {
        chat.map_or_else(|| self.windows.main(), |chat| self.window_showing(chat))
    }

    /// The window showing `chat` (the main window when it has none of its
    /// own), as the window that asked for an answer about it: a request made from a message,
    /// a button or a bar of that chat, which shows in one window only.
    pub(in crate::ui) fn window_showing(&self, chat: ChatId) -> WindowKey {
        self.windows
            .window_of(chat)
            .unwrap_or_else(|| self.windows.main())
    }

    /// The window that asked for what runs now asks for the box `kind`, as
    /// its flag is set (or before the request whose answer sets it): the
    /// box shows there, and moves there from another window that shows it.
    /// Where no window asked ([`Asker::Nobody`]) it shows in the window of
    /// the last press; such a site carries its window instead
    /// (`scripts/dialog_hosts.py`).
    pub(in crate::ui) fn open_box(&mut self, kind: DialogKind) {
        let here = self.asking_window_or_last_press();
        let waits = self.ask_waits();
        self.windows.open_box_in(kind, here, waits);
    }

    /// What an ask made now waits for: a live client's requests, read once
    /// the asking code has sent its own ([`AskWaits::Unread`]).
    pub(in crate::ui) fn ask_waits(&self) -> AskWaits {
        match self.clients.live.as_ref() {
            Some(_) => AskWaits::Unread,
            None => AskWaits::Demo,
        }
    }

    /// The window of the action running now, or the window of the last
    /// press where no window asked ([`Asker::Nobody`]).
    pub(in crate::ui) fn asking_window_or_last_press(&self) -> WindowKey {
        self.windows.asking_window_or_last_press()
    }

    /// Run `f`, the part of a flow that runs away from the window that
    /// started it (a resolved link, an answer drained by the poll loop),
    /// with `window` as the window that asked: its boxes and links name it.
    pub(in crate::ui) fn as_asked_by<R>(
        &mut self,
        window: WindowKey,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.with_asker(Asker::Window(window), f)
    }

    /// [`Self::as_asked_by`] the main window, for what only it shows.
    pub(in crate::ui) fn as_asked_by_main<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.as_asked_by(self.windows.main(), f)
    }

    /// Run `f`, work no window asked for (the poll loop, the main
    /// window's own upkeep, the toast drain), as [`Asker::Nobody`].
    pub(in crate::ui) fn unasked<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.with_asker(Asker::Nobody, f)
    }

    /// Run `f`, a window's own frame upkeep, as the window in place
    /// ([`Asker::InPlace`]), inside work no window asked for.
    pub(in crate::ui) fn asked_in_place<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.with_asker(Asker::InPlace, f)
    }

    pub(super) fn with_asker<R>(&mut self, asker: Asker, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.windows.asker, asker);
        let result = f(self);
        self.windows.asker = outer;
        result
    }

    /// Run `f` with the asking window's state in place ([`Self::as_asked_by`]),
    /// for a per-window box such a flow opens: its flag goes into that
    /// window's own state. With no asking window, or one that closed, `f`
    /// runs with the state in place now.
    pub(in crate::ui) fn in_asking_window(
        &mut self,
        cx: &mut gpui_kit::Context<Self>,
        f: impl FnOnce(&mut Self, &mut gpui_kit::Context<Self>),
    ) {
        let target = self.asking_window().unwrap_or(self.windows.last_press);
        let target = self.windows.or_main(target);
        self.in_window_scope(target, cx, f);
    }
}

impl ChatWindows {
    /// [`QuillApp::asking_window`], for code that holds other parts of
    /// the app borrowed (a note set with the client in hand).
    ///
    /// A carried window that has closed since the flow started asks for
    /// nothing: the main window takes what it asks for, as a box does
    /// (`open_box_in`). Without this a toast was queued for a window that
    /// never draws again, and held up every toast behind it.
    pub(in crate::ui) fn asking_window(&self) -> Option<WindowKey> {
        match self.asker {
            Asker::InPlace => match self.in_place {
                InPlace::Rest => None,
                InPlace::Window(window) => Some(window),
            },
            Asker::Window(window) => Some(self.or_main(window)),
            Asker::Nobody => None,
        }
    }

    /// [`QuillApp::asking_window_or_last_press`].
    pub(in crate::ui) fn asking_window_or_last_press(&self) -> WindowKey {
        self.asking_window().unwrap_or(self.last_press)
    }

    /// `window` while it is there, else the main window.
    pub(in crate::ui) fn or_main(&self, window: WindowKey) -> WindowKey {
        if self.has(window) {
            window
        } else {
            self.main()
        }
    }

    /// The last press or key was in the window whose state is in place.
    pub(in crate::ui) fn pressed_here(&self) -> bool {
        self.last_press == self.here()
    }

    /// The window `window` asks for the box
    /// `kind`: [`QuillApp::open_box`] for an answer whose flow knows the
    /// window that asked. A per-window kind needs no ask: its flag is in
    /// the window's own state.
    pub(in crate::ui) fn open_box_in(
        &mut self,
        kind: DialogKind,
        window: WindowKey,
        waits: AskWaits,
    ) {
        if QuillShell::is_per_window(kind) {
            return;
        }
        // A window that closed asks for nothing.
        let window = self.or_main(window);
        self.dialogs.left.retain(|left| *left != kind);
        self.dialogs
            .hosts
            .insert(kind, Host::Asked { window, waits });
    }

    /// The window that shows, or asked for, the session-wide box `kind`
    ///; with neither, the window of the last
    /// press. An answer that follows up on a box (its request failed on a
    /// limit) opens its own box where that one is.
    pub(in crate::ui) fn window_of_box(&self, kind: DialogKind) -> WindowKey {
        match self.dialogs.hosts.get(&kind) {
            Some(owner) => owner.window(),
            None => self.last_press,
        }
    }

    /// The window that asked for `kind`, else the one that asked for
    /// `fallback` (the box `kind` follows from), else the window of the last
    /// press. A result of the follow-up box goes to the window of the box
    /// that started it, not to whichever window was pressed last.
    pub(in crate::ui) fn window_of_box_or(
        &self,
        kind: DialogKind,
        fallback: DialogKind,
    ) -> WindowKey {
        match self
            .dialogs
            .hosts
            .get(&kind)
            .or_else(|| self.dialogs.hosts.get(&fallback))
        {
            Some(owner) => owner.window(),
            None => self.last_press,
        }
    }

    /// Whether the window `host` may show the
    /// kit dialog `kind` when its flag is set with that window's state in
    /// place: any window for a per-window kind, else the window that asked
    /// for it, or with no ask the window of the last press or key.
    pub(in crate::ui) fn dialog_may_show_in(&self, kind: DialogKind, host: WindowKey) -> bool {
        if QuillShell::is_per_window(kind) {
            return true;
        }
        if self.dialogs.left.contains(&kind) {
            return false;
        }
        match self.dialogs.hosts.get(&kind) {
            Some(owner) => owner.window() == host,
            None => self.last_press == host,
        }
    }

    /// `host` shows the session-wide box `kind` now: it stays there until
    /// its flag is clear or another window asks for it.
    pub(in crate::ui) fn dialog_opened_in(&mut self, kind: DialogKind, host: WindowKey) {
        if QuillShell::is_per_window(kind) {
            return;
        }
        self.dialogs.hosts.insert(kind, Host::Shown(host));
    }

    /// `host` showed `kind` and its flag is clear: it is free again. An
    /// ask from another window, or one still waiting for its answer, stays.
    pub(in crate::ui) fn dialog_closed_in(&mut self, kind: DialogKind, host: WindowKey) {
        if self.dialogs.hosts.get(&kind) == Some(&Host::Shown(host)) {
            self.dialogs.hosts.remove(&kind);
        }
    }

    /// The session-wide boxes a window asked for whose flag no answer set
    /// yet.
    pub(in crate::ui) fn asked_dialogs(&self) -> Vec<(DialogKind, AskWaits)> {
        self.dialogs
            .hosts
            .iter()
            .filter_map(|(kind, owner)| match owner {
                Host::Asked { waits, .. } => Some((*kind, waits.clone())),
                Host::Shown(_) => None,
            })
            .collect()
    }

    /// Whether an ask still waits for its requests to be read.
    pub(in crate::ui) fn has_unread_asks(&self) -> bool {
        self.dialogs.hosts.values().any(|owner| {
            matches!(
                owner,
                Host::Asked {
                    waits: AskWaits::Unread,
                    ..
                }
            )
        })
    }

    /// The asks made since the last dialog sync wait for `pending`, the
    /// requests in flight now: the code that asked has run, so the request
    /// whose answer opens the box is among them.
    pub(in crate::ui) fn read_ask_waits(&mut self, pending: &[RequestId]) {
        for owner in self.dialogs.hosts.values_mut() {
            if let Host::Asked { waits, .. } = owner
                && *waits == AskWaits::Unread
            {
                *waits = AskWaits::Requests(pending.to_vec());
            }
        }
    }

    /// The ask for `kind` ended with no box: its request settled (answered
    /// without opening it, failed, or was cancelled), so the next open of
    /// that kind goes to the window of its own ask, not to this one.
    pub(in crate::ui) fn dialog_ask_expired(&mut self, kind: DialogKind) {
        if matches!(self.dialogs.hosts.get(&kind), Some(Host::Asked { .. })) {
            self.dialogs.hosts.remove(&kind);
        }
    }

    /// The session-wide boxes `host` showed.
    pub(in crate::ui) fn dialogs_shown_by(&self, host: WindowKey) -> Vec<DialogKind> {
        self.dialogs
            .hosts
            .iter()
            .filter(|(_, owner)| **owner == Host::Shown(host))
            .map(|(kind, _)| *kind)
            .collect()
    }

    /// The session-wide boxes that belong to the chat window `key`, shown or
    /// asked for, that close with it. The account
    /// notices are a queue about the account, not about the window: closing
    /// the window must not dismiss them unseen (a force-logout notice among
    /// them), so they stay open and the next window shows them.
    pub(in crate::ui) fn dialogs_of_window(&self, key: WindowKey) -> Vec<DialogKind> {
        self.dialogs
            .hosts
            .iter()
            .filter(|(kind, owner)| owner.window() == key && **kind != DialogKind::AccountNotice)
            .map(|(kind, _)| *kind)
            .collect()
    }

    /// The chat window `key` closed: an ask it made goes, and a box it
    /// showed that is still open waits for the main window's sync to close
    /// it (its own close already ran when the window could run it).
    pub(super) fn dialogs_window_closed(&mut self, key: WindowKey) {
        let mine: Vec<(DialogKind, Host)> = self
            .dialogs
            .hosts
            .iter()
            .filter(|(_, owner)| owner.window() == key)
            .map(|(kind, owner)| (*kind, owner.clone()))
            .collect();
        for (kind, owner) in mine {
            self.dialogs.hosts.remove(&kind);
            // The account notices are a queue about the account, not about
            // the window: they are freed like a box with no close of its own
            // (the next window to show one takes it) and never closed
            // unseen by the main window's sync.
            if kind == DialogKind::AccountNotice {
                continue;
            }
            if matches!(owner, Host::Shown(_)) && !self.dialogs.left.contains(&kind) {
                self.dialogs.left.push(kind);
            }
        }
    }

    /// The boxes of closed windows, for the main window's sync to close.
    pub(in crate::ui) fn take_left_dialogs(&mut self) -> Vec<DialogKind> {
        std::mem::take(&mut self.dialogs.left)
    }
}
