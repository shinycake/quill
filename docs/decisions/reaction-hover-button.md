# The reaction button on the hovered message

Owner decision: it works as in Telegram Desktop, on the bubble's lower outer
corner, except that it never covers the timestamp, ticks, views, "edited",
text, caption, reaction chips or other information (2026-12-30). Overlapping
the empty edge of a bubble, a picture or a sticker is wanted: moving it wholly
outside the bubble (#1825) was too far (2026-12-31).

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

- Telegram Desktop's place: its center 7px outside and 9px up from the lower
  outer corner (flush beside the round share button; mirrored right to left),
  held 22px inside what is readable of the history and clear of its scrollbar.
- Only when its rounded shape there would touch something drawn does it move:
  the nearest spot, outwards before inwards, that leaves 2px. A time at the
  very edge (sticker, dice, round video) takes 13px; a time or badge on a
  picture 3 to 9px.
- What counts, as last painted by the history rows (`ui/keep_clear.rs`): the
  time line with views, "edited" and ticks, the pill behind it, each line of
  message text, reaction chips, video and GIF badges, and Reply and "…".
  Large emoji on their own count as a picture. It is what is drawn that
  counts, never the kind of message.
- It moves at most 40px and never past the room the corner buttons stand
  beyond. With nothing clear that near there is no button (right-click and
  "…" still react); this happens in a narrow chat with bubbles off.
- The column, as it opens, steps aside by at most 16px when that is what it
  takes to clear a time or a chip; otherwise it opens where the button is.
- Where the gutter holds it, Reply and "…" keep the room beside the bubble
  they had for the button (quick-action-column.md). With less gutter they
  stand beside the bubble and the button moves off them.
- Not counted: sender names, reply quotes, inline keyboards, the comments bar
  and the inside of file, voice and poll rows. Their edges under the button
  are bubble padding or decoration.

## Differences

- Quill asks TDLib per message, so the button waits for that answer
  (local, milliseconds); tdesktop reads its cache.
- No "Set as quick reaction" on a right-click of an item; the setting is in
  Settings.
- Service messages get no button, though tdesktop gives one to a few that
  allow reactions.
- The button moves off the time and other information (above); Telegram
  Desktop covers them.
- The column does not ease closed when the pointer leaves it for good; it
  fades with the button.
