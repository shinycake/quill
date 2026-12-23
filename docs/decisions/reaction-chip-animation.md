# Reaction chips: Telegram Desktop's art, sizes and photos

## What tdesktop does

- `history/view/reactions/history_view_reactions.cpp` (`InlineList`): a chip
  is `reactionInlinePadding` (5 2 7 2) around an 18px glyph
  (`reactionInlineSize`). A standard reaction is the first frame of its
  `center_animation` at `reactionInlineImage` (32px) over that box
  (`data/data_message_reactions.cpp` `resolveImageFor`); without one,
  `select_animation` at half size. A custom emoji is drawn at
  `AdjustCustomEmojiSize(18)` = 20px and keeps animating unless paused or
  "Animated emoji" is saved (`paintCustomFrame`).
- `history/view/history_view_element.cpp` (`refreshReactions`,
  `animateUnreadReactions`), `history/history_inner_widget.cpp`
  (`reactionChosen`), `data/data_session.cpp`
  (`requestUnreadReactionsAnimation`): the center animation runs once when
  the account adds the reaction, or when someone else's arrives unread.
  Nothing plays on hover, and a reaction already there stays still when
  scrolled into view.
- Photos: `reactionInlineUserpics` is 20px with 7px overlap, the first on
  top. `GenerateUserpicsInRow` cuts a 1px transparent ring, so it shows only
  between photos, in the chip's color.

## Decision

- `getEmojiReaction` is asked once per emoji shown (`quill::reaction_art`).
  The same store records which chips are due to play.
- Chips draw through the sticker player and the history's animation layer,
  so a clip is rasterized at the drawn size, ticks only while painted, and a
  tick redraws the layer, not the history.
- Reduced motion, and "Animated emoji" in chats off, keep chips still.
- The chip keeps Quill's colors and 1px border (deliberate, see the app-theme
  work); the border is inside the 22px height.
- Photos are drawn without the kit `Avatar`, whose own border made a second
  ring.

## Not done here

The around animation, the flight from the picker, the Star reaction's
animation, custom emoji mini copies, and which chips show photos instead of
a count.
