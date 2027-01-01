//! How a test acts: as the main window's own input would, with that window
//! in place while the closure runs and none after it. `Entity::update` puts
//! nothing in place, as in the app: code reached that way has no account to
//! act for unless it names its window.

use super::app::QuillApp;
use super::chat_window::InPlace;
use gpui_kit::{App, AppContext, Context, Entity, VisualContext, Window};
use std::cell::Cell;

pub(in crate::ui) trait ActAsMain {
    /// `Entity::update`, as the main window.
    fn act<C: AppContext, R>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut QuillApp, &mut Context<QuillApp>) -> R,
    ) -> R;

    /// `Entity::update_in`, as the main window.
    fn act_in<C: VisualContext, R>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut QuillApp, &mut Window, &mut Context<QuillApp>) -> R,
    ) -> C::Result<R>;

    /// `Entity::read_with`, asking as the main window would.
    fn peek<C: AppContext, R>(&self, cx: &C, f: impl FnOnce(&QuillApp, &App) -> R) -> R;
}

thread_local! {
    static PEEKING: Cell<bool> = const { Cell::new(false) };
}

/// A test is asking the app something as the main window
/// ([`ActAsMain::peek`]): a read cannot put a window in place.
pub(super) fn peeking() -> bool {
    PEEKING.get()
}

impl ActAsMain for Entity<QuillApp> {
    #[track_caller]
    fn act<C: AppContext, R>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut QuillApp, &mut Context<QuillApp>) -> R,
    ) -> R {
        self.update(cx, |app, cx| as_main(app, |app| f(app, cx)))
    }

    #[track_caller]
    fn act_in<C: VisualContext, R>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut QuillApp, &mut Window, &mut Context<QuillApp>) -> R,
    ) -> C::Result<R> {
        self.update_in(cx, |app, window, cx| as_main(app, |app| f(app, window, cx)))
    }

    #[track_caller]
    fn peek<C: AppContext, R>(&self, cx: &C, f: impl FnOnce(&QuillApp, &App) -> R) -> R {
        let outer = PEEKING.replace(true);
        let result = self.read_with(cx, f);
        PEEKING.set(outer);
        result
    }
}

/// A test that put a chat window in place keeps it there: only what this
/// put in place, or an account switch took out, ends here.
fn as_main<R>(app: &mut QuillApp, f: impl FnOnce(&mut QuillApp) -> R) -> R {
    if app.windows.in_place == InPlace::Rest {
        app.set_window_scope(app.windows.main());
    }
    let result = f(app);
    if !app.windows.in_window() {
        app.set_window_scope(InPlace::Rest);
    }
    result
}

/// [`ActAsMain`] for a test whose window holds the app itself.
pub(in crate::ui) trait ActInWindow {
    /// `WindowHandle::update`, as the main window.
    fn act_here<C: AppContext, R>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut QuillApp, &mut Window, &mut Context<QuillApp>) -> R,
    ) -> gpui_kit::Result<R>;
}

impl ActInWindow for gpui_kit::WindowHandle<QuillApp> {
    #[track_caller]
    fn act_here<C: AppContext, R>(
        &self,
        cx: &mut C,
        f: impl FnOnce(&mut QuillApp, &mut Window, &mut Context<QuillApp>) -> R,
    ) -> gpui_kit::Result<R> {
        self.update(cx, |app, window, cx| as_main(app, |app| f(app, window, cx)))
    }
}
