# Windows are named by account and place

Steps 1 and 2 of the plan for issue #1838 (every chat window keeps its own
account). Nothing people see changes here: switching accounts still closes
and saves the chat windows. The steps make the account part of the types,
so the later ones can let two accounts have windows at once.

## Window keys

A window used to be named by `Option<ChatId>` (`None`: the main window).
Two accounts share chat ids, so the name could not say whose window it was,
and `None` meant both "the main window" and "no window at all".

- `AccountId` (`src/ids.rs`) names one opened client and its session
  (`Session::id`). It is new for every client and never used again. An
  `AccountKey` is only the account's folder, which the next account takes
  over after a log-out or a removal.
- `WindowKey { account, place }` (`src/ui/chat_window/window_key.rs`). The
  place is `Main { visit }` or `Chat { chat, opening }`. A visit is one
  account's turn in the main window (`ScreenEpoch`, until step 4 replaces
  it); an opening is one opening of a chat window.
- `InPlace { Rest, Window(WindowKey) }` says whose state sits in the app's
  fields. `ScopedApp` carries it, so a task runs as the window it started
  in, and one started with no window in place gets none.

Keys are compared by place alone. A visit and an opening each belong to one
account and are never reused, so the place decides, and the main window's
key stays equal when a client fills the empty screen it signed in on.

Lookups by chat take the account too: `window_on(account, chat)`, and
`window_of(chat)` for the account of the window in place.

`OsWindow { Main, Chat(opening) }` (`WindowKey::os`) is for what lives as
long as the system's window and not as long as an account's turn in it: the
image budgets, the display each window is on, the inline, sticker and
userpic players' passes, the slices, the toast fades. Under `WindowKey` the
main window's entries of an ended visit would stay behind, and the image
budget would keep counting their pictures as visible. A chat window's
`OsWindow` is still one per opening, so two accounts never share one.

The session keeps naming its windows by chat (`Session::window_chats`,
`PendingRequest`): inside one session that is enough. The UI turns such a
name into a key with `window_named`.

A basic group that became a supergroup replaces its chat window. The new
window is another opening, so a recording under way moves to it when it
opens (`RecordingUi::move_window`).

## Named clients

`QuillApp::live`, `session()` and `session_mut()` are gone. They meant "the
client on screen", whoever asked. Now each place says which account it means
(`src/ui/clients.rs`): `window_*`, `main_*`, `account(id)` or
`every_account()`. The fields behind them are private to that file.

- **No window in place means no client.** `window_*` is empty at
  `InPlace::Rest` and records `no-window-in-place` in the diagnostics.
- **Rest is reached.** Input used to leave the window's state in place until
  the main window's next draw or poll, so whatever ran next found it by
  luck. `rest_after_input` ends the scope with the update that handled the
  input. Deferred closures, subscriptions and observers name their window.
- **Key releases and a late `Confirm` count as input.** GPUI completes a
  keyboard click when the key comes up, and the keystroke interceptor sees
  only the press. A box takes an Enter its focused control left alone as a
  `Confirm` that the kit sends after the press. The root `WindowScope`
  (`Part::Surface`) hears both first. It also scopes
  the kit's layers (boxes, menus), which are drawn beside the window's view.
- **Paging looks again as the window it drew.** `scroll_load::after_layout`
  takes the app and defers under the window in place.
- **Right-click menus are built late.** The kit builds one after the press,
  so a builder that reads the app asks as the window the menu is in
  (`in_window_of`).
- **A closure kept in a struct names its window**, since whoever holds it may
  call it at any time: the Picture-in-Picture hooks, the viewer's controls.
- **"No client" is not "the demo".** At rest there is neither, so what a demo
  does at once asks `in_demo()`, and `sent_by_window` says whether a request
  went out. Otherwise a send with no window would have counted as sent.
- **The main window's own key goes in place.** `set_window_scope` stores
  `windows.main()` for it: a copy made before the client came still names the
  placeholder account.
- **The agent driver fails closed.** With no window in place every box would
  look closed to it, so `driver_surface` answers "blocked".
- **A recording** tells the account of the window it was made in that it
  ended, also once that window has closed.
- **Helper windows** (the call windows, the screen chooser) act for the main
  window's account: `in_helper_window`, `helper_probe`.

What follows the main window's account even when a chat window asks: calls
and group calls with their windows and Picture-in-Picture, the player bar and
playlists, notifications and the settings for all chats, the agent, the proxy, sign-in,
the passcode, storage, the settings page, and the one gate for GIF downloads.
There is one of each in the app, or they belong to the main window. What a
menu does to one chat (mute, pin, archive, mark as read, export) goes through
the window the menu is in.

These places have no clear answer yet and keep today's behavior, the main
window's account:

- a call or a group call started from another account's chat window;
- `compute_media_display_roots`, the folders pictures may be shown from;
- the draft save timer (`schedule_draft_commit`), which commits whatever
  draft waits on the client;
- the similar channels strip, whose timer names an `AccountKey`;
- `send_prep`'s client lookup, which also goes by `AccountKey`;
- a dialog's "still asked" check (`ask_waits`);
- the sound of a live story;
- the mini app widgets' storage.

A story in a chat window's viewer that moves to the Picture-in-Picture goes
on as the main window's.
