# The connection state floats over the window (#1746)

**Source:** tdesktop `window/window_connecting_widget.cpp`.

The strip under the title bar pushed the whole window down for every short
reconnect. It is replaced by a pill over the lower left corner
(`src/ui/connection_pill.rs`).

- It is not part of the layout. Nothing else moves when it comes or goes.
- It shows after 1 s without a connection (`kConnectingStateDelay`), and not
  in the first 3 s after start (`kIgnoreStartConnectingFor`).
- Over the chat list it leaves room at the right for a row's unread badge.
  Where the conversation is at the lower left (one column, hidden list) it
  sits above the composer.
- Unlike tdesktop: the text is read without hovering, the "Proxy settings"
  link is part of the pill, it goes once connected even with a proxy on, and
  one column shows it over the conversation too.
- Behind another app no animation tick comes, so it snaps into place there.
