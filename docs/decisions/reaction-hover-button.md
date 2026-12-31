# The reaction button on the hovered message

Owner decision: it works as in Telegram Desktop, except for where it stands:
it never covers the timestamp, ticks, views, "edited", text, caption,
reaction chips or anything else the hovered bubble holds (2026-12-30).

## What tdesktop does

`history/view/reactions/history_view_reactions_button.cpp` and its callers:

- Appears once the pointer rests 300ms on a message (`kButtonShowDelay`,
  restarted by movement). Leaving the message hides it after 300ms, at once
  if it was open; another message replaces it.
- Sits at the bubble's lower corner, its center 7px outside and 9px up:
  right of an incoming message (flush when the share button is there), left
  of a message on the right (`Message::reactionButtonParameters`,
  history_view_message.cpp). So it lies partly over the bubble.
- 36x32 with a 22px image, two thirds size until the pointer is within
  10px. 25ms on it, it grows into a column (`STEP` 28px, at most 100px
  more, scrolled by the wheel, faded at an end that goes on), upwards
  unless only downwards fits.
- A click takes the item under the pointer; on the closed button that is the
  first: the quick reaction, then the chat's others
  (`LookupPossibleReactions`). Tags in Saved Messages keep their own order.
- The column has no way into the full picker: `applyList` leaves
  `AddedButton::Expand` commented out.
- No button for a message that cannot take reactions (`canReact`), an empty
  list, while dragging or selecting, or with "Reaction button on messages"
  off (`HistoryInner::reactionButtonParameters`).

## Decision

- `src/ui/hover_reaction.rs`: one `HoverReaction` stage per window
  (resting, shown, leaving), drawn over the window and clipped to what is
  readable of the history, under every menu and box.
- The list is `getMessageAvailableReactions`, asked when the button is due.
- Reply and "…" stay beside the bubble (quick-action-column.md), stepped out
  past the button. The old "React" button there remains only for screen
  readers, and opens the menu, whose strip the keys reach.
- Reduced motion, "Animated emoji" off and power saving: no growth, no
  motion. A window out of focus shows the end of a motion at once.

## Where it stands

- Wholly beside the bubble, 4px off it, its bottom level with the bubble's:
  right of an incoming message, left of one on the right (mirrored in a
  right-to-left interface). The open column stays in the same strip, so it
  is off the bubble too. The share button makes no difference.
- Only where the gutter, inside what is readable of the history and clear of
  its scrollbar, holds the button and a column of the corner buttons beyond
  it (72px with the gaps). It is never pushed back over the bubble.
- With less room there is no button (`Geometry::new` returns `None`):
  right-click, the message menu and "…" still react. The corner buttons keep
  the gutter down to 36px; below that they are not drawn either
  (quick-action-column.md). This is the case for wide rows without bubbles in
  a narrow chat.
- The open column and corner buttons reaching past a short bubble's height
  can lie over the rows above, as in Telegram Desktop.

## Differences

- Quill asks TDLib per message, so the button waits for that answer
  (local, milliseconds); tdesktop reads its cache.
- No "Set as quick reaction" on a right-click of an item; the setting is in
  Settings.
- Service messages get no button, though tdesktop gives one to a few that
  allow reactions.
- The button stands clear of the bubble, not on its corner, and a narrow
  row has none (above).
- The column does not ease closed when the pointer leaves it for good; it
  fades with the button.
