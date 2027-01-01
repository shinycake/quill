#!/usr/bin/env python3
"""The client rule of check-window-scope.py on small copies of the code it is
about: what runs with no window in place may not ask for that window's
client."""

import importlib.util
import pathlib
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("check-window-scope.py")
SPEC = importlib.util.spec_from_file_location("check_window_scope", SCRIPT)
check = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check)

# What the app offers, each reaching the window's client.
APP = """
impl QuillApp {
    fn send_denial(&self) -> bool {
        self.window_session().is_some()
    }
    fn touch_bar_model(&self, cx: &App) -> bool {
        self.send_denial()
    }
    fn check_video_pip(&mut self, cx: &mut Context<Self>) {
        self.cancel_pip_stream();
    }
    fn cancel_pip_stream(&mut self) {
        if let Some(live) = self.window_client_mut() {
            live.driver.cancel_download(1);
        }
    }
    fn about_menu_plan(&self) -> bool {
        self.window_session().is_some()
    }
    fn redraw(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }
}
"""


def problems(code: str) -> list[str]:
    with tempfile.TemporaryDirectory() as folder:
        root = pathlib.Path(folder) / "src" / "ui"
        root.mkdir(parents=True)
        (root / "app.rs").write_text(APP)
        (root / "feature.rs").write_text(code)
        texts = {path: path.read_text() for path in sorted(root.glob("*.rs"))}
        return check.clients_at_rest(root, texts)


class AFunctionGivenTheApp(unittest.TestCase):
    """The Touch Bar's sync, which a timer calls."""

    SYNC = """
fn sync(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>, state: &SyncState) {
    let bar = app.touch_bar_model(cx);
}
"""
    TIMER = """
fn install(cx: &mut Context<QuillApp>) {
    let task = cx.spawn(async move |this, cx| {
        cx.background_executor().timer(SYNC_THROTTLE).await;
        let _ = handle.update(cx, |_, window, cx| {
            let _ = this.update(cx, |app, cx| %s);
        });
    });
}
"""

    def test_called_from_a_timer_it_is_found(self):
        found = problems(self.SYNC + self.TIMER % "sync(app, window, cx, &task_state)")
        self.assertEqual(len(found), 1, found)
        self.assertIn("sync(app@0)", found[0])

    def test_as_the_main_window_it_is_fine(self):
        named = (
            "{ app.in_window_scope(app.windows.main(), cx, "
            "|app, cx| sync(app, window, cx, &task_state)); }"
        )
        self.assertEqual(problems(self.SYNC + self.TIMER % named), [])

    def test_through_another_function_it_is_found(self):
        again = "fn resync(cx: &mut Context<QuillApp>, app: &mut QuillApp) { sync(app, w, cx, s); }"
        found = problems(self.SYNC + again + self.TIMER % "resync(cx, app)")
        self.assertIn("resync(app@1)", found[0])

    def test_a_function_of_the_same_name_given_something_else_is_not(self):
        other = "fn start(x: &Other) { cx.defer(move |cx| sync(other, window, cx, s)); }"
        self.assertEqual(problems(self.SYNC + other), [])


class AClosureKeptInAStruct(unittest.TestCase):
    """The Picture-in-Picture window's hooks."""

    HOOKS = """
fn pip_hooks(app: WeakEntity<QuillApp>, scope: WindowKey) -> PipHooks {
    let closed = app.clone();
    PipHooks {
        closed: Rc::new(move |cx| {
            let _ = closed.update(cx, |app, cx| {
                // A link whose view is gone; a newer window keeps its own.
                %s
            });
        }),
    }
}
"""

    def test_it_is_found(self):
        found = problems(self.HOOKS % "app.check_video_pip(cx);")
        self.assertEqual(len(found), 1, found)
        self.assertIn("check_video_pip", found[0])

    def test_naming_its_window_it_is_fine(self):
        named = "app.in_window_scope(app.windows.main(), cx, |app, cx| app.check_video_pip(cx))"
        self.assertEqual(problems(self.HOOKS % named), [])

    def test_one_that_asks_for_no_client_is_fine(self):
        self.assertEqual(problems(self.HOOKS % "app.redraw(cx);"), [])

    def test_a_marker_says_what_puts_a_window_in_place(self):
        marked = self.HOOKS.replace("        closed:", "        // window-client: why\n        closed:")
        self.assertEqual(problems(marked % "app.check_video_pip(cx);"), [])

    def test_one_handed_the_app_by_its_caller_is_the_callers(self):
        self.assertEqual(problems("fn f() { Box::new(|this, cx| this.check_video_pip(cx)); }"), [])


class AMenuBuiltAfterThePress(unittest.TestCase):
    MENU = """
fn about_text_menu(menu: PopupMenu, owner: &WeakEntity<QuillApp>, cx: &mut App) -> PopupMenu {
    let plan = owner.update(cx, |this, _| %s);
    menu
}
fn about(el: Div, owner: WeakEntity<QuillApp>) {
    el.context_menu(move |menu, window, cx| about_text_menu(menu, &owner, cx));
}
"""

    def test_a_builder_that_asks_through_the_apps_handle_is_found(self):
        found = problems(self.MENU % "this.about_menu_plan()")
        self.assertIn("about_text_menu(handle@1)", found[0])

    def test_asked_as_the_window_it_is_fine(self):
        named = "this.in_window_of(window, cx, |this, _, _| this.about_menu_plan())"
        self.assertEqual(problems(self.MENU % named), [])

    def test_the_clicks_on_its_items_are_input(self):
        menu = """
fn rows(el: Div) {
    el.context_menu(move |menu, _, _| {
        menu.item(row.on_click(move |_, _, cx| {
            owner.update(cx, |this, cx| this.check_video_pip(cx));
        }))
    });
}
"""
        self.assertEqual(problems(menu), [])


if __name__ == "__main__":
    unittest.main()
