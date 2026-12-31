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
