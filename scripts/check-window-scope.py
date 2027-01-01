#!/usr/bin/env python3
"""Async work in src/ui must say which screen and which window it belongs to.

While a chat window is drawn or handles input, its state (composer,
history, viewer, pickers, message menu, share box, the session's view) is
swapped into the shared `QuillApp` fields (`src/ui/chat_window/slot.rs`).
A timer, picker, subscription or background job that runs later finds
whichever window's state is in place by then, so a plain `cx.spawn` /
`cx.defer` whose closure reads or writes that state can land in the wrong
window.

This check flags calls in src/ui that run a closure later (`cx.spawn`,
`spawn_in`, `cx.defer`, `defer_in`, `window.spawn`, `window.defer`,
`on_next_frame`, `cx.subscribe*`, `cx.observe*`, `on_focus*`, `on_blur`)
whose closure touches per-window state:

- one of the swapped fields on the app (`this.history`, `app.viewer`, ...;
  the receiver is `self`, `this`, `app` or the first parameter of any
  closure in the call, so `|q, cx| q.composer` counts too);
- the session's view (`open_chat`, `chat_search`, `viewed_chat()`, ...);
- a driver method that reads or changes the session's view
  (`live.driver.commit_debounced_chat_search()`, `send_voice_note()`):
  `ConnectDriver` and `Session` methods in src are followed the same way,
  so a driver call that only takes ids (`download_file(file_id)`) passes;
- a `QuillApp` method that does any of these, directly or through other
  `QuillApp` methods (matched by name, so a false hit is possible).

Two helpers that finish as the main window are checked the same way
(round 10): `run_off_ui_then`, whose `done` closure is written at the call
site, and `spawn_screen` / `spawn_screen_in`. Reached from a chat window's
input, either one lands that window's work in the main window's state (a
GIF file that never played, an Edit Image that opened over the main
window). One that is the main window's by design says so with the marker.

Fix one by starting the work with `spawn_scoped` / `spawn_scoped_in`
(it finishes in the window it started in, and not at all once that window
closed), `QuillApp::spawn_screen` / `spawn_screen_in` / `spawn_app` /
`spawn_app_in` (it belongs to no chat window), or by doing the window work
inside `in_window_scope(window, ...)` in the closure (only what is outside
that call is checked). Work that is really the app's, with no window state
involved, says why in a comment on one of the three lines above the call:

    // window-scope: <why this needs no window>

The screen rule (docs/decisions/account-scoped-ui-state.md): a
continuation (`cx.spawn`, `spawn_in`, `cx.defer`, `defer_in`,
`window.spawn`, `window.defer`, `on_next_frame`) acts for the account that
was on screen when it started. One that reads or writes the account on
screen (`clients`, `window_*`, `main_*`, a field of `OnScreen`, or a `QuillApp` method that does) must start with
`spawn_scoped*` / `spawn_screen*` / `defer_screen*`, or do that work inside
`in_screen_scope(epoch, ...)` in the closure. A `spawn_app*` body (the
app's own work, which runs whichever account is on screen) must not touch
them at all. The exception marker is

    // screen-scope: <why this acts for whichever account is on screen>

Subscriptions and observers are not continuations: they react to events
and act for the account on screen at event time, and one made on a
screen-owned entity dies with it. The `OnScreen` field list is read from
the `on_screen_fields!` declaration in src/ui/on_screen.rs.

The client rule (src/ui/clients.rs): what GPUI runs later, an action
chosen in a menu, a hover and a popover's callback start with no window in
place, and `window_session()` / `window_client()` are empty then. A closure
of that kind that reaches them, directly, through a `QuillApp` method or
through a function it hands the app or its handle to, names its window first (`in_window_scope`, `in_window_of`,
`window_listener`, ...), asks for `main_*` when it means the main window's
account, or says what puts a window in place. So does a closure kept in an
`Rc`, `Box` or `Arc` that gets the app itself (`.update(..)`): whoever holds
it may call it at any time. One that is handed the app runs as its caller.
The marker is

    // window-client: <why>

The upkeep rule: `frame_upkeep` (app_render/frame_upkeep.rs) and
`flush_notifications` (notifications/mod.rs) run in the main window's
frame only. A step there that reads or writes per-window state (by the
same test as above) would serve the main window alone, so it goes in
`per_window_upkeep` (app_render/window_upkeep.rs), which every window's
frame runs with its own state in place, or says why it is the main
window's with

    // main-only: <why>

on one of the three lines above the call.

`frame_upkeep` is held to more (round 16): every step in it is one
`self.step(..)` call with its own `// main-only: <why>` in the comment
block right above it, whatever state the step touches. Steps that served
chat windows from the main window's frame kept coming back (the video chat
and stream boxes, the AI style notices, the Premium limit toasts), because
the per-window test above only sees the swapped fields, and a box flag
that is the screen's (`group_call_boxes`) or the session's passes it.
Inline work (`self.field`, `self.main_session()...` written in the body) fails
too: it goes in a step method that says why it is the main window's. The
lock gate, the profiler tick and the `per_window_upkeep` call itself are
the only unmarked lines.

The dialog host rule (scripts/dialog_hosts.py, round 13): every kit
dialog open names the window it belongs to. A box whose flag is the
window's own is `.per_window()`; every other open calls
`open_box(DialogKind::X)` or `open_box_in(DialogKind::X, window)`, or says
why it names none with `// box-host: <why>`.

The main-frame queue rule (scripts/main_frame_queues.py, round 17): a
request that waits for the main window's frame brings that window
forward with `raise_main_window_later`, or says why with
`// main-frame: <why>`.

Known limits: a method is matched by name, not type; a field reached
through a local binding (`let h = &mut this.history;` in an outer
function, captured by the closure) or a helper on another type is not
seen; the bodies of `spawn_scoped*` / `spawn_screen*` / `defer_screen*` are
not checked (they name their screen and window by construction).

Usage: python3 scripts/check-window-scope.py [src/ui directory]
"""

import functools
import os
import pathlib
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import dialog_hosts  # noqa: E402
import main_frame_queues  # noqa: E402
import note_hosts  # noqa: E402
import ui_statics  # noqa: E402
import view_reads  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent / "src" / "ui"

START = re.compile(
    r"\b(cx\.spawn|\.spawn_in|cx\.defer|\.defer_in|window\.spawn|window\.defer"
    r"|on_next_frame|cx\.subscribe(?:_in)?|cx\.observe\w*"
    r"|\.on_focus_in|\.on_focus_out|\.on_focus|\.on_blur"
    r"|\.run_off_ui_then|\.spawn_screen(?:_in)?)\s*\("
)
# Where a chat window's state is declared and exchanged with the app's.
SLOT_FILE = pathlib.Path("chat_window") / "slot.rs"
SLOT_SWAP = re.compile(
    r"std::mem::swap\(\s*&mut\s+self\.([a-z_][a-z0-9_.]*)\s*,\s*&mut\s+slot\.([a-z_][a-z0-9_]*)\s*,?\s*\)"
)
# Continuations: a closure that runs later and acts for the account that
# was on screen when it was made.
CONTINUATION = re.compile(
    r"\b(cx\.spawn|\.spawn_in|cx\.defer|\.defer_in|window\.spawn|window\.defer"
    r"|on_next_frame)\s*\("
)
# The app's own work, whose body must not touch the screen's state.
APP_WORK = re.compile(r"\bspawn_app(?:_in)?\s*\(")
ON_SCREEN_FIELD = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?([a-z_][a-z0-9_]*)\s*:", re.M)
SCREEN_ACCESS = r"clients\b|(?:window|main)_(?:client|session|demo)(?:_mut)?\s*\("
# The client of the window in place (src/ui/clients.rs): empty with none.
WINDOW_CLIENT = re.compile(
    r"\bwindow_(?:client|session|demo)(?:_mut)?\s*\(|\bof_window(?:_mut)?\s*\("
)
# What GPUI calls later with no window in place.
RUNS_AT_REST = re.compile(
    r"(?:\b(?:cx\.spawn|cx\.defer|window\.spawn|window\.defer|on_next_frame"
    r"|cx\.subscribe(?:_in)?|cx\.observe\w*|cx\.on_\w+)"
    r"|\.(?:spawn_in|defer_in|on_focus_in|on_focus_out|on_focus|on_blur|when_os_answers"
    # A menu's action goes out after its press; a hover also changes when a
    # frame moves what is under the pointer.
    r"|on_action|capture_action|on_hover|on_open_change"
    # The kit builds a right-click menu after the press, and tells of a tab
    # focused or a resize ended after the frame.
    r"|context_menu|on_focus_tab|on_resize|on_window_should_close))\s*\("
)
# A closure kept for later, and how one gets the app when it is called.
KEPT_CLOSURE = re.compile(r"\b(?:Rc|Box|Arc)::new\s*\((?=\s*(?:move\s+)?\|)")
GETS_THE_APP = re.compile(r"\.(?:update|update_in|read_with)\s*\(")
ITEM_CLICK = re.compile(r"\.on_click\s*\(")
FN = re.compile(r"\bfn\s+([a-z_0-9]+)\s*(?:<[^{;]*?>)?\s*\(")
APP_PARAM = re.compile(r"\b(\w+)\s*:\s*&(?:\'\w+\s+)?(?:mut\s+)?(?:\w+::)*QuillApp\b")
SELF_PARAM = re.compile(r"\s*(?:&\s*(?:'\w+\s+)?)?(?:mut\s+)?self\b")
ARG_BREAK = re.compile(r"[,()\[\]{}]")
APP_ENTITY_PARAM = re.compile(r":\s*&?(?:\w+::)*(?:Weak)?Entity<(?:\w+::)*QuillApp>")
APP_HANDLE = re.compile(r"\w*(?:app|owner|weak|view|entity|this)\w*(?:\.clone\(\))?")
CALLED = re.compile(r"\b([a-z_0-9]+)\s*\(")
# Not the `//` of a URL.
COMMENT = re.compile(r"(?<!:)//[^\n]*")
TEST_MOD = re.compile(r"#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*mod \w+ \{")
CLIENT_MARKER = re.compile(r"//\s*window-client:\s*\S")
# What puts a window in place for the closure it takes.
NAMES_A_WINDOW = re.compile(
    r"\b(?:in_window_scope|in_chat_window|in_window_of|in_screen_scope|in_every_window"
    r"|in_helper_window|as_main_window_command|on_app|window_listener|main_listener"
    r"|window_where|spawn_screen(?:_in)?|defer_screen(?:_in)?|spawn_app(?:_in)?)\s*\("
)
SCREEN_MARKER = re.compile(r"//\s*screen-scope:\s*\S")
SCREEN_SCOPE_CALL = re.compile(r"\bin_screen_scope\s*\(")
# The session's view (`Session::swap_view`) and the accessors that read it.
SESSION_VIEW = re.compile(
    r"search_ui\.chat_input|\bopen_chat\b|\bopen_topic\b|threads\.thread\b"
    r"|saved\.(sublist|tag_search)|\bchat_search\b|\bshared_media\b|\bmessages\.instant_view\b"
    r"|\bopen_chat_id\(|\bviewed_chat\(|\bviewed_topic\("
)
# The same view as the session sees it, and as the driver reaches it.
SESSION_SELF_VIEW = re.compile(
    r"\bself\.(?:open_chat|open_topic)\b|\bself\.threads\.(?:thread|saved\.(?:sublist|tag_search))\b"
    r"|\bself\.search\.chat_search\b|\bself\.media\.shared_media\b"
    r"|\bself\.messages\.instant_view\b"
)
DRIVER_SELF_VIEW = re.compile(
    r"\bself\.session\.(?:open_chat|open_topic)\b"
    r"|\bself\.session\.threads\.(?:thread|saved\.(?:sublist|tag_search))\b"
    r"|\bself\.session\.search\.chat_search\b|\bself\.session\.media\.shared_media\b"
    r"|\bself\.session\.messages\.instant_view\b"
)
SELF_CALL = re.compile(r"\bself\.([a-z_0-9]+)\s*\(")
SELF_SESSION_CALL = re.compile(r"\bself\.session\.([a-z_0-9]+)\s*\(")
DRIVER_CALL = re.compile(r"\.driver\.([a-z_0-9]+)\s*\(")
DRIVER_SESSION_CALL = re.compile(r"\.driver\.session\.([a-z_0-9]+)\s*\(")
APP_IMPL = re.compile(r"\bimpl\b[^{;]*?\bQuillApp\s*\{")
SESSION_IMPL = re.compile(r"\bimpl\b[^{;]*?\bSession\s*\{")
DRIVER_IMPL = re.compile(r"\bimpl\b[^{;]*?\bConnectDriver\b[^{;]*\{")
METHOD = re.compile(r"\bfn\s+([a-z_0-9]+)\s*(<[^>]*>)?\s*\(\s*&(mut\s+)?self")
# The first parameter of a closure with two or more: the app, in
# `entity.update(cx, |app, cx| ...)` and the scope helpers.
CLOSURE_APP = re.compile(r"\|\s*(?:mut\s+)?([a-z][a-z0-9_]*)\s*(?::[^,|]*)?,")
CLOSURE_START = re.compile(r"(?:\basync\s+)?(?:\bmove\s+)?\|")
MARKER = re.compile(r"//\s*window-scope:\s*\S")
SCOPE_CALL = re.compile(r"\b(?:in_window_scope|in_chat_window|in_window_of)\s*\(")
# The scope machinery itself and GPUI's entity methods, which every
# closure calls.
NOT_WINDOW_STATE = {
    "update",
    "update_in",
    "read_with",
    "read",
    "in_window_scope",
    "in_chat_window",
    "in_window_of",
    "in_screen_scope",
    "set_window_scope",
    "note_window_input",
    "swap_slot",
}
BASE_RECEIVERS = {"self", "this", "app"}
# Upkeep only the main window's frame runs, by file and function.
MAIN_ONLY_UPKEEP = [
    (pathlib.Path("app_render") / "frame_upkeep.rs", "frame_upkeep"),
    (pathlib.Path("notifications") / "mod.rs", "flush_notifications"),
]
MAIN_ONLY_MARKER = re.compile(r"//\s*main-only:\s*\S")
# `frame_upkeep`: every step says why it is the main window's (round 16).
EVERY_STEP_MARKED = (pathlib.Path("app_render") / "frame_upkeep.rs", "frame_upkeep")
# The calls in `frame_upkeep` that are no step of their own.
NOT_A_STEP = {"frame_profile_tick", "lock_waits", "asked_in_place"}
SELF_FIELD = re.compile(r"\bself\s*\.\s*([a-z_0-9]+)\b(?!\s*\()")


BRACES = re.compile(r"[{}]")
PARENS = re.compile(r"[()]")


def block_after(text: str, at: int) -> str:
    start = text.find("{", at)
    if start < 0:
        return ""
    depth = 0
    for m in BRACES.finditer(text, start):
        depth += 1 if m.group() == "{" else -1
        if depth == 0:
            return text[start : m.end()]
    return text[start:]


def call_args(text: str, at: int) -> str:
    depth = 1
    for m in PARENS.finditer(text, at):
        depth += 1 if m.group() == "(" else -1
        if depth == 0:
            return text[at : m.end()]
    return text[at:]


def without_calls(body: str, call: re.Pattern) -> str:
    """The body with the arguments of every `call` blanked."""
    out = body
    for m in reversed(list(call.finditer(body))):
        args = call_args(body, m.end())
        out = out[: m.end()] + " " * len(args) + out[m.end() + len(args) :]
    return out


def without_comments(text: str) -> str:
    """The text with `//` comments blanked, so none counts as code."""
    return COMMENT.sub(lambda m: " " * len(m.group(0)), text)


def without_tests(text: str) -> str:
    """The text with its inline test modules blanked, line for line."""
    for m in reversed(list(TEST_MOD.finditer(text))):
        block = block_after(text, m.end() - 1)
        at = m.end() - 1
        text = text[:at] + re.sub(r"[^\n]", " ", block) + text[at + len(block) :]
    return text


def without_scoped_calls(body: str) -> str:
    """The body with the arguments of every `in_window_scope(...)` blanked:
    what runs there has its window's state in place."""
    return without_calls(body, SCOPE_CALL)


def without_screen_calls(body: str) -> str:
    """The body with the arguments of every `in_screen_scope(...)` blanked:
    what runs there runs only on its screen."""
    return without_calls(body, SCREEN_SCOPE_CALL)


def screen_fields(root: pathlib.Path) -> list[str]:
    """The `OnScreen` fields, as `on_screen_fields!` declares them."""
    on_screen = root / "on_screen.rs"
    if not on_screen.exists():
        sys.exit(f"{on_screen} is missing: the OnScreen field list lives there")
    text = on_screen.read_text()
    start = text.find("on_screen_fields! {")
    if start < 0:
        sys.exit(f"{on_screen} has no `on_screen_fields!` declaration")
    body = block_after(text, start)
    return [f for f in ON_SCREEN_FIELD.findall(body) if f not in ("epoch", "client_filled")]


def screen_field_hits(body: str, recv: set[str], fields: list[str]) -> list[str]:
    names = "|".join(re.escape(f) for f in fields)
    pattern = re.compile(
        rf"\b(?:{alternation(recv)})\.(?:(?:{names})\b(?!_)|{SCREEN_ACCESS})"
    )
    return [m.group(0) for m in pattern.finditer(body)]


def closure_part(args: str) -> str:
    """From the first closure on: the arguments before it (the entity
    observed, the window) are evaluated now, not later."""
    m = CLOSURE_START.search(args)
    return args[m.start() :] if m else args


@functools.cache
def receivers(body: str) -> frozenset[str]:
    return frozenset(BASE_RECEIVERS | set(CLOSURE_APP.findall(body)))


def alternation(names: set[str]) -> str:
    return "|".join(sorted(re.escape(n) for n in names))


def slot_fields(root: pathlib.Path) -> str:
    """The app fields `swap_slot` exchanges, as a pattern to put after a
    receiver: every field `WindowSlot` declares (`on_screen_fields!` in
    chat_window/slot.rs) that `swap_slot` swaps, by the path it has on the
    app. A field of `OnScreen` (`self.screen.chat_ui`) is also reached
    through `Deref` (`this.chat_ui`). Fails when a declared view field is
    not swapped, or a swap names a field the slot does not declare."""
    path = root / SLOT_FILE
    if not path.exists():
        sys.exit(f"{path} is missing: the WindowSlot declaration lives there")
    text = path.read_text()
    start = text.find("on_screen_fields! {")
    if start < 0:
        sys.exit(f"{path} has no `on_screen_fields!` declaration of WindowSlot")
    body = block_after(text, start)
    # The bookkeeping fields (no goodbye) end at a line holding only `;`.
    parts = re.split(r"\n\s*;\s*\n", body, maxsplit=1)
    if len(parts) != 2:
        sys.exit(f"{path}: the WindowSlot declaration has no `;` line before its view fields")
    bookkeeping, view = parts
    bookkeeping_fields = ON_SCREEN_FIELD.findall(bookkeeping)
    view_fields = ON_SCREEN_FIELD.findall(view)
    swap_at = text.find("fn swap_slot")
    if swap_at < 0:
        sys.exit(f"{path} has no `swap_slot`")
    swaps = {slot: app for app, slot in SLOT_SWAP.findall(block_after(text, swap_at))}
    declared = set(bookkeeping_fields) | set(view_fields)
    problems = [f"`WindowSlot::{f}` is not exchanged in `swap_slot`" for f in view_fields if f not in swaps]
    problems += [f"`swap_slot` exchanges `slot.{f}`, which `WindowSlot` does not declare" for f in swaps if f not in declared]
    if problems:
        sys.exit(f"{path}: " + "; ".join(problems))
    paths = set(swaps.values())
    paths |= {p.removeprefix("screen.") for p in paths if p.startswith("screen.")}
    names = "|".join(re.escape(p) for p in sorted(paths, key=len, reverse=True))
    return rf"(?:{names})\b(?!_)"


SLOT_FIELDS = ""


def slot_field_hits(body: str, recv: set[str]) -> list[str]:
    pattern = re.compile(rf"\b(?:{alternation(recv)})\.{SLOT_FIELDS}")
    return [m.group(0) for m in pattern.finditer(body)]


CALL = re.compile(r"\b(\w+)\.([a-z_0-9]+)\s*\(")


@functools.cache
def calls_on(body: str, recv: frozenset[str]) -> list[str]:
    return [name for on, name in CALL.findall(body) if on in recv]


def is_test(path: pathlib.Path) -> bool:
    name = path.name
    return (
        "tests" in path.parts
        or name == "tests.rs"
        or name.endswith("_tests.rs")
        or "_tests_" in name
    )


def flat(text: str) -> str:
    """`this\n    .history` reads as `this.history`."""
    return re.sub(r"\s+\.", ".", text)


def top_args(args: str) -> list[str]:
    """`args` (up to the closing parenthesis) cut at its own commas."""
    parts, depth, start = [], 0, 0
    for m in ARG_BREAK.finditer(args):
        c = m.group(0)
        if c == "," and depth == 0:
            parts.append(args[start : m.start()])
            start = m.end()
        elif c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
    last = args[start:].removesuffix(")")
    return parts + [last] if last.strip() else parts


def app_fns(text: str) -> list[tuple[str, str]]:
    """(name, body) of every function that is given the app, a free one or
    another type's method, as `name(app@N)` for its Nth argument. The body
    starts with a closure head naming that parameter, so `receivers` knows
    it. One given a handle to the app, `name(handle@N)`, updates it itself."""
    found = []
    for m in FN.finditer(text):
        args = call_args(text, m.end())
        params = [p for p in top_args(args) if not SELF_PARAM.match(p)]
        for at, param in enumerate(params):
            if APP_ENTITY_PARAM.search(param):
                body = without_calls(block_after(text, m.end() + len(args)), ITEM_CLICK)
                found.append((f"{m.group(1)}(handle@{at})", flat(body)))
            app = APP_PARAM.search(param)
            if app:
                body = block_after(text, m.end() + len(args))
                found.append((f"{m.group(1)}(app@{at})", f"|{app.group(1)}, _|" + flat(body)))
    return found


def window_reach(texts: dict[pathlib.Path, str]):
    """`hits(body)`: the window accessors a body asks for with no window
    named, itself or through what it calls: a `QuillApp` method, or a
    function it hands the app to (`name(app)`)."""
    named = lambda body: without_calls(body, NAMES_A_WINDOW)
    bodies: dict[str, list[str]] = {}
    for text in texts.values():
        for name, body in methods(text, APP_IMPL):
            bodies.setdefault(name, []).append(named(body))
        for name, body in app_fns(text):
            bodies.setdefault(name, []).append(named(body))
    takes_app = {name.split("(")[0] for name in bodies if "(" in name}

    def calls(body: str) -> list[str]:
        recv = receivers(body)
        handed = []
        for m in CALLED.finditer(body):
            if m.group(1) not in takes_app:
                continue
            for at, arg in enumerate(top_args(call_args(body, m.end()))):
                arg = arg.strip().removeprefix("&mut ").removeprefix("&").strip()
                if arg in recv:
                    handed.append(f"{m.group(1)}(app@{at})")
                if arg != "this" and APP_HANDLE.fullmatch(arg):
                    handed.append(f"{m.group(1)}(handle@{at})")
        return calls_on(body, recv) + [name for name in handed if name in bodies]

    reaches = closure_of(bodies, lambda b: bool(WINDOW_CLIENT.search(b)), calls)

    def hits(body: str) -> list[str]:
        body = flat(named(body))
        direct = sorted({m.group(0).rstrip("(") for m in WINDOW_CLIENT.finditer(body)})
        return direct + sorted({c for c in calls(body) if c in reaches})

    return hits


def clients_at_rest(root: pathlib.Path, texts: dict[pathlib.Path, str]) -> list[str]:
    """What runs later with no window in place, where the window accessors
    are empty: a closure GPUI or the kit calls later, and one kept in an
    `Rc`, `Box` or `Arc` that gets the app itself, since whoever holds it
    may call it at any time. One that reaches the accessors names its window
    first."""
    texts = {path: without_tests(without_comments(text)) for path, text in texts.items()}
    hits = window_reach(texts)
    failures = []
    for path, text in texts.items():
        found = []
        for m in RUNS_AT_REST.finditer(text):
            args = without_calls(call_args(text, m.end()), NAMES_A_WINDOW)
            if "context_menu" in m.group(0):
                # Only a builder written here runs later, and the clicks on
                # its items are input again.
                args = without_calls(args, ITEM_CLICK) if CLOSURE_START.search(args) else ""
            found.append((m.start(), hits(closure_part(args))))
        for m in KEPT_CLOSURE.finditer(text):
            closure = without_calls(call_args(text, m.end()), NAMES_A_WINDOW)
            closure = without_calls(closure, ITEM_CLICK)
            gets = [closure_part(call_args(closure, g.end())) for g in GETS_THE_APP.finditer(closure)]
            found.append((m.start(), [hit for part in gets for hit in hits(part)]))
        lines = (root / path.relative_to(root)).read_text().split("\n") if found else []
        for at, what in found:
            line = text.count("\n", 0, at) + 1
            if what and not any(CLIENT_MARKER.search(l) for l in lines[max(0, line - 4) : line]):
                failures.append((path, line, ", ".join(dict.fromkeys(what[:4]))))
    return [f"{p.relative_to(root.parent.parent)}:{line}: {what}" for p, line, what in sorted(set(failures))]


@functools.cache
def methods(text: str, impl_re: re.Pattern) -> list[tuple[str, str]]:
    """(name, body) of every `&self` method in an impl block `impl_re` finds."""
    found = []
    for impl in impl_re.finditer(text):
        block = block_after(text, impl.end() - 1)
        for m in METHOD.finditer(block):
            found.append((m.group(1), flat(block_after(block, m.end()))))
    return found


def closure_of(bodies: dict[str, list[str]], seeded, calls) -> set[str]:
    """Methods for which `seeded(body)` holds, plus those calling one."""
    touching = {
        n
        for n, blocks in bodies.items()
        if n not in NOT_WINDOW_STATE and any(seeded(b) for b in blocks)
    }
    callers: dict[str, set[str]] = {}
    for name, blocks in bodies.items():
        if name in NOT_WINDOW_STATE:
            continue
        for block in blocks:
            for called in calls(block):
                callers.setdefault(called, set()).add(name)
    found = list(touching)
    while found:
        for name in callers.get(found.pop(), ()):
            if name not in touching:
                touching.add(name)
                found.append(name)
    return touching


def view_methods(src: pathlib.Path) -> tuple[set[str], set[str]]:
    """The `Session` and `ConnectDriver` methods that read or change the
    session's view, directly or through each other."""
    session: dict[str, list[str]] = {}
    driver: dict[str, list[str]] = {}
    for path in sorted(src.rglob("*.rs")):
        if "ui" in path.relative_to(src).parts or is_test(path):
            continue
        text = path.read_text()
        for name, body in methods(text, SESSION_IMPL):
            session.setdefault(name, []).append(body)
        for name, body in methods(text, DRIVER_IMPL):
            driver.setdefault(name, []).append(body)
    session_view = closure_of(
        session, SESSION_SELF_VIEW.search, lambda b: SELF_CALL.findall(b)
    )
    driver_view = closure_of(
        driver,
        lambda b: DRIVER_SELF_VIEW.search(b)
        or any(c in session_view for c in SELF_SESSION_CALL.findall(b)),
        lambda b: SELF_CALL.findall(b),
    )
    return session_view, driver_view


def driver_hits(body: str, session_view: set[str], driver_view: set[str]) -> list[str]:
    hits = [f".driver.{c}()" for c in DRIVER_CALL.findall(body) if c in driver_view]
    hits += [
        f".driver.session.{c}()"
        for c in DRIVER_SESSION_CALL.findall(body)
        if c in session_view
    ]
    return hits


def main_only_failures(
    root: pathlib.Path, texts: dict[pathlib.Path, str], touching: set[str]
) -> list[str]:
    """Upkeep that only the main window's frame runs must not read or
    write per-window state unless it says why: a chat window's frame never
    runs it, so it would serve the main window alone. Per-window steps go
    in `per_window_upkeep` (app_render/window_upkeep.rs), which every
    window's frame runs with its own state in place."""
    failures = []
    for rel, fn in MAIN_ONLY_UPKEEP:
        path = root / rel
        text = texts.get(path)
        if text is None:
            sys.exit(f"{path} is missing: `{fn}` is checked for main-only upkeep")
        at = re.search(rf"\bfn\s+{fn}\s*\(", text)
        if at is None:
            sys.exit(f"{path} has no `fn {fn}`")
        start = text.find("{", at.end())
        body = block_after(text, at.end())
        lines = text.split("\n")
        for m in re.finditer(r"\bself\s*\.\s*([a-z_0-9]+)\s*\(", body):
            name = m.group(1)
            if name not in touching or name in NOT_WINDOW_STATE or name == "per_window_upkeep":
                continue
            line = text.count("\n", 0, start + m.start()) + 1
            above = lines[max(0, line - 4) : line]
            if any(MAIN_ONLY_MARKER.search(l) for l in above):
                continue
            rel_path = path.relative_to(root.parent.parent)
            failures.append(
                f"{rel_path}:{line}: `{fn}` runs `{name}()`, which touches per-window state, "
                "for the main window only"
            )
    return failures


def comment_block_above(lines: list[str], line: int) -> list[str]:
    """The `//` comment lines directly above 1-based `line` (attributes
    between them and the call are skipped)."""
    block = []
    i = line - 2
    while i >= 0:
        stripped = lines[i].strip()
        if stripped.startswith("//"):
            block.append(stripped)
        elif not stripped.startswith("#["):
            break
        i -= 1
    return block


def unmarked_steps(root: pathlib.Path, texts: dict[pathlib.Path, str]) -> list[str]:
    """Every step of `frame_upkeep` is a `self.step(..)` call that says
    why it is the main window's (`// main-only: <why>` in the comment block
    right above it); inline work in the body fails."""
    rel, fn = EVERY_STEP_MARKED
    path = root / rel
    text = texts.get(path)
    if text is None:
        sys.exit(f"{path} is missing: `{fn}` is checked for main-only upkeep")
    at = re.search(rf"\bfn\s+{fn}\s*\(", text)
    if at is None:
        sys.exit(f"{path} has no `fn {fn}`")
    start = text.find("{", at.end())
    body = block_after(text, at.end())
    lines = text.split("\n")
    rel_path = path.relative_to(root.parent.parent)
    failures = []
    code = re.sub(r"//[^\n]*", lambda m: " " * len(m.group(0)), body)
    for m in re.finditer(r"\bself\s*\.\s*([a-z_0-9]+)\s*\(", code):
        name = m.group(1)
        if name in NOT_A_STEP:
            continue
        line = text.count("\n", 0, start + m.start()) + 1
        if any(MAIN_ONLY_MARKER.search(l) for l in comment_block_above(lines, line)):
            continue
        failures.append(
            f"{rel_path}:{line}: `{fn}` runs `{name}()` with no `// main-only: <why>` right above it"
        )
    for m in SELF_FIELD.finditer(code):
        line = text.count("\n", 0, start + m.start()) + 1
        failures.append(
            f"{rel_path}:{line}: `{fn}` does inline work (`self.{m.group(1)}`): "
            "put it in a step method with its `// main-only: <why>`, or in `per_window_upkeep`"
        )
    return failures


# A driver call that makes a chat the session's open one (round 11).
DRIVER_OPEN = re.compile(
    r"\bdriver\s*\.\s*(select_search_chat_open|select_chat_open|select_search_message"
    r"|select_chat|switch_to_thread_chat)\s*\("
)
ROUTE_CALL = re.compile(r"\broute_chat_open\s*\(")
ROUTED_MARKER = re.compile(r"//\s*routed:\s*\S")


def unrouted_opens(root: pathlib.Path, texts: dict) -> list[str]:
    """A `QuillApp` method that opens a chat through the driver asks
    `route_chat_open` first: a chat with a window of its own shows there,
    and what the open carries reaches that window. `// routed: <why>` in
    the method says why it needs no routing."""
    failures = []
    for path, text in texts.items():
        for impl in APP_IMPL.finditer(text):
            block = block_after(text, impl.end() - 1)
            base = impl.end() - 1
            for m in METHOD.finditer(block):
                body = block_after(block, m.end())
                opens = DRIVER_OPEN.search(body)
                if not opens or ROUTE_CALL.search(body) or ROUTED_MARKER.search(body):
                    continue
                line = text.count("\n", 0, base + m.start()) + 1
                rel = path.relative_to(root.parent.parent)
                failures.append(
                    f"{rel}:{line}: {m.group(1)}() opens a chat ({opens.group(1)}) without route_chat_open"
                )
    return failures


def main() -> int:
    root = pathlib.Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT
    global SLOT_FIELDS
    SLOT_FIELDS = slot_fields(root)
    files = [p for p in sorted(root.rglob("*.rs")) if not is_test(p)]
    texts = {p: p.read_text() for p in files}
    session_view, driver_view = view_methods(root.parent)
    bodies: dict[str, list[str]] = {}
    for text in texts.values():
        for name, body in methods(text, APP_IMPL):
            bodies.setdefault(name, []).append(without_scoped_calls(body))
    touching = closure_of(
        bodies,
        lambda b: bool(
            slot_field_hits(b, receivers(b))
            or SESSION_VIEW.search(b)
            or driver_hits(b, session_view, driver_view)
        ),
        lambda b: calls_on(b, receivers(b)),
    )
    fields = screen_fields(root)
    screen_bodies: dict[str, list[str]] = {}
    for text in texts.values():
        for name, body in methods(text, APP_IMPL):
            screen_bodies.setdefault(name, []).append(without_screen_calls(body))
    touching_screen = closure_of(
        screen_bodies,
        lambda b: bool(screen_field_hits(b, receivers(b), fields)),
        lambda b: calls_on(b, receivers(b)),
    )
    main_only = main_only_failures(root, texts, touching) + unmarked_steps(root, texts)
    failures = []
    screen_failures = []
    for path, text in texts.items():
        lines = text.split("\n")
        for m in START.finditer(text):
            body = flat(without_scoped_calls(closure_part(call_args(text, m.end()))))
            recv = receivers(body)
            direct = sorted(
                set(slot_field_hits(body, recv))
                | {x.group(0) for x in SESSION_VIEW.finditer(body)}
                | set(driver_hits(body, session_view, driver_view))
            )
            via = sorted({c for c in calls_on(body, recv) if c in touching})
            if not direct and not via:
                continue
            line = text.count("\n", 0, m.start()) + 1
            above = lines[max(0, line - 4) : line]
            if any(MARKER.search(l) for l in above):
                continue
            rel = path.relative_to(root.parent.parent)
            what = ", ".join((direct + [f"{c}()" for c in via])[:4])
            failures.append(f"{rel}:{line}: async work touches window state ({what})")
        for kind, starts in (("continuation", CONTINUATION), ("app work", APP_WORK)):
            for m in starts.finditer(text):
                body = flat(without_screen_calls(closure_part(call_args(text, m.end()))))
                recv = receivers(body)
                direct = sorted(set(screen_field_hits(body, recv, fields)))
                via = sorted({c for c in calls_on(body, recv) if c in touching_screen})
                if not direct and not via:
                    continue
                line = text.count("\n", 0, m.start()) + 1
                above = lines[max(0, line - 4) : line]
                if any(SCREEN_MARKER.search(l) for l in above):
                    continue
                rel = path.relative_to(root.parent.parent)
                what = ", ".join((direct + [f"{c}()" for c in via])[:4])
                screen_failures.append(f"{rel}:{line}: {kind} touches the screen's state ({what})")
    at_rest = clients_at_rest(root, texts)
    if at_rest:
        print("\n".join(at_rest))
        print(
            f"\n{len(at_rest)} closure(s) in src/ui run with no window in place and ask for its\n"
            "client, which is not there (src/ui/clients.rs): they would do nothing.\n"
            "Name the window: in_window_of(window, ..) for a subscription or an observer of\n"
            "one window, in_window_scope(window, ..), spawn_scoped / defer_screen, or the\n"
            "main_* accessors when the main window's account is meant; or say what puts it in\n"
            "place with `// window-client: <why>` on one of the three lines above the call.\n"
        )
    view_failures = view_reads.problems(root.parent.parent)
    if view_failures:
        print("\n".join(view_failures))
        print(
            f"\n{len(view_failures)} core update path(s) read the view in place as what is on screen.\n"
            "During ingest that is the main window's view alone. Ask Session::views_shown,\n"
            "chat_is_shown or chat_drawn, or edit through Session::in_every_view\n"
            "(src/state/session_views.rs); or, when the view in place is the right one,\n"
            "add `// view-in-place: <why>` on the line or one of the three above.\n"
        )
    shared_statics = ui_statics.problems(root.parent.parent)
    if shared_statics:
        print("\n".join(shared_statics))
        print(
            f"\n{len(shared_statics)} static(s) in src/ui are shared by every window unchecked.\n"
            "State that paint or a frame writes for its window goes in a map keyed by\n"
            "WindowId (src/ui/selectable_text.rs, src/ui/spoiler_fx.rs); state that is\n"
            "safe to share is listed in scripts/ui-statics.txt with the reason.\n"
        )
    unhosted = dialog_hosts.problems(str(root.parent.parent))
    if unhosted:
        print("\n".join(unhosted))
        print(
            f"\n{len(unhosted)} kit dialog open(s) do not say which window they belong to.\n"
            "A box whose flag is the window's own is `.per_window()`; every other open\n"
            "names its window with open_box(DialogKind::X) or open_box_in(DialogKind::X,\n"
            "window) (src/ui/chat_window/dialog_hosts.rs). A write that only refreshes a\n"
            "box where it shows says why with `// box-host: <why>`.\n"
        )
    unhosted_notes = note_hosts.problems(str(root.parent.parent))
    if unhosted_notes:
        print("\n".join(unhosted_notes))
        print(
            f"\n{len(unhosted_notes)} toast(s) take their window past the Asker.\n"
            "Set a note with QuillApp::set_note: it toasts in the window that asked\n"
            "(src/ui/chat_window/dialog_hosts.rs), as open_box does. A flow that runs\n"
            "away from its window carries it and sets the note under as_asked_by(window, ..).\n"
            "A toast that names its window for another reason says why with\n"
            "`// note-host: <why>`.\n"
        )
    unraised = main_frame_queues.problems(str(root.parent.parent))
    if unraised:
        print("\n".join(unraised))
        print(
            f"\n{len(unraised)} main-frame queue write(s) leave a minimized or hidden main window\n"
            "behind: its frame never runs them. Bring it forward with\n"
            "QuillApp::raise_main_window_later (src/ui/deep_links.rs) or hold_resolved_link.\n"
        )
    unrouted = unrouted_opens(root, texts)
    if unrouted:
        print("\n".join(unrouted))
        print(
            f"\n{len(unrouted)} chat open(s) in src/ui skip the router.\n"
            "Open the chat with select_chat_request(ChatOpen, ...), or call\n"
            "route_chat_open first and go on only when it gives the request back\n"
            "(src/ui/chat_window/routing.rs). A switch that must stay in place (a\n"
            "chat replaced by its upgrade) says why with `// routed: <why>`.\n"
        )
    if main_only:
        print("\n".join(main_only))
        print(
            f"\n{len(main_only)} main-window upkeep step(s) touch per-window state or do not say why\n"
            "they are the main window's. Move each to `per_window_upkeep`\n"
            "(src/ui/app_render/window_upkeep.rs), which every window's frame runs with its\n"
            "own state in place (gate a box's step with `dialog_may_show_in`), or say why it\n"
            "serves the main window alone with `// main-only: <why>` right above the call.\n"
        )
    if screen_failures:
        print("\n".join(screen_failures))
        print(
            f"\n{len(screen_failures)} async call(s) in src/ui touch the account on screen without a scope.\n"
            "Start them with spawn_scoped / spawn_screen / defer_screen (and their _in forms:\n"
            "the screen that started the work), do the screen work inside\n"
            "in_screen_scope(epoch, ...) in the closure, keep it out of spawn_app bodies,\n"
            "or, when the work acts for whichever account is on screen, add\n"
            "`// screen-scope: <why>` on one of the three lines above the call. See\n"
            "src/ui/chat_window/scoped.rs and docs/decisions/account-scoped-ui-state.md."
        )
    if failures:
        print("\n".join(failures))
        print(
            f"\n{len(failures)} async call(s) in src/ui touch per-window state without a scope.\n"
            "Start them with spawn_scoped / spawn_scoped_in (the window that started the\n"
            "work), QuillApp::spawn_screen / spawn_app (and _in; no chat window), do the\n"
            "window work inside in_window_scope(window, ...) in the closure, or, when no\n"
            "window state is involved, add `// window-scope: <why>` on one of the three\n"
            "lines above the call. See src/ui/chat_window/scoped.rs and\n"
            "docs/contributing/structure.md (Window scope)."
        )
        return 1
    if (
        at_rest
        or screen_failures
        or main_only
        or view_failures
        or unrouted
        or shared_statics
        or unhosted
        or unhosted_notes
        or unraised
    ):
        return 1
    print("window scope: OK")
    print("screen scope: OK")
    print("core view reads: OK")
    print("ui statics: OK")
    print("dialog hosts: OK")
    print("main-frame queues: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
