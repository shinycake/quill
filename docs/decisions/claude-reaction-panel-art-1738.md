# Reaction pictures in the opened selector (#1738)

The message menu's strip drew Telegram's `emojiReaction` pictures. The panel
behind its arrow, the grid of a chat without custom emoji and the quick
reaction picker drew the same reactions with the emoji set, so they changed
their look when opened.

## Telegram Desktop (history_view_reactions_selector.cpp, emoji_list_widget.cpp)

- `UnifiedFactoryOwner` puts each reaction's `select_animation` in the opened
  list, as a custom emoji. It loops (lib_ui `CustomEmoji::Cache`) until
  power saving for reactions pauses it. The same for chats that allow only
  some reactions, tags in Saved Messages and stories.
- Quick reaction (reactions_settings_box.cpp): the list is the same
  `select_animation` documents.
- The hover button on a message has no expanded panel (`Button::Expand` is
  commented out); its column is the strip.

## Decisions

- One picture for all three places (`src/ui/reaction_picture.rs`), loaded
  like the strip's and drawn 26 points, `reactStripImage`.
- It loops; reduced motion, "Animated emoji" off and power saving for
  reactions hold the first frame, as in the strip.
- Only visible cells download, ask for stickers or move.
- Windows draws the stand-in emoji with Segoe UI Emoji, so "✍" is in color.
- The story picker already played the pictures; with motion off it now rests
  on them instead of falling back to the font.

## Left out

- The Saved Messages tag filter bar draws font emoji; Telegram Desktop draws
  reaction images there. It filters and is not a selector.
- The grid and the settings picker have no animation layer, so their loops
  redraw the window while open.
