# Real media in articles

Issue #1848. A rich message (`messageRichMessage`) and an Instant View page
showed an emoji and the caption where a photo or video is, and nothing for
the other media blocks. Both now show the media.

Schema: `pageBlockPhoto`, `pageBlockVideo`, `pageBlockAnimation`,
`pageBlockAudio`, `pageBlockVoiceNote`, `pageBlockDocument`, `pageBlockMap`,
`pageBlockCollage`, `pageBlockSlideshow`, `pageBlockCover`, and
`pageBlockCaption`.

## The model

- `RichBlock::WithMedia` (`src/rich/article.rs`) is a block as it was before
  (`text`) and the media in it (`placed`), each with the text and the byte it
  follows. Copying, quoting, drafts, translation, previews and the character
  count read `text` and give what they gave before.
- An item holds an ordinary `MessageContent`, made by the message parser from
  the block. There is no second parser, and every row and player takes it.
- `ArticleOwner::item_id` gives each item an id of its own, above every TDLib
  message id. Players, spoilers shown and downloads work per message id, so
  they work on an item. `Session::content_of_id` and `message_around` lead
  back. An Instant View page has no message, so its ids are made from its URL.
- `with_article_items` is what anything that lists a message's files goes
  through: automatic downloads, thumbnails, map tiles, the message a user's
  download belongs to, file names, and the row a finished file redraws.
- An id names a place, and an edit of the article may put another file
  there. State that outlives a draw goes by the file, or ends with it: a
  revealed spoiler (`spoiler_fx::media_key`), a slideshow's picture
  (`ArticleSlides`), a track's position (`Heard`). A track, a GIF file and a
  press waiting for its download follow the file to its new place, or stop
  (`follow_article_item`). A file missing from an article that is not loaded
  whole may be in the rest, so what plays goes on; an article edited into
  another kind of message ends it. A clip's player stops (`InlineVideos::stand_for`).
- The viewer names an item by its message and its file (`ViewerItemKey`):
  the items of an article, and of a bought paid album, share their message.
- The clips of a page are keyed to `Panel::Page`. The history's sweep pauses
  clips that its own passes do not draw, and the reader is not in them.

## What it looks like

- A picture takes the article's width at its own proportions, cropped only
  when it would be lower than 100 px or taller than two widths.
- A collage uses the album layout. Past 10 pictures it is split, as in
  Telegram Desktop (`kCollageMaxItems`).
- A slideshow is as tall as its tallest picture, at most square and at least
  200 px. Previous and Next wrap around.
- A block TDLib sends without its media shows its caption.
- A page draws all its items, on screen or not, so a clip of it holds a
  player only while its tile is in view (`inline_players/page.rs`). It starts
  over when it is scrolled back to.
- A map fills its card at 4:3, at most 360 points tall. A location message of
  its own keeps its 320 points.
- A clip is decoded for the width it is drawn at, up to a page's 720 points
  at 2x. Where the decoded-picture budget has no room for that, it is decoded
  at the 800 px of a bubble's clip.
- The words of a collapsible block are the bubble's own text color, a step
  quieter; links in them keep theirs. The theme's grey could not be read on a colored bubble.

## Long articles

A draw of the article builds every item, on screen or not. With 300 pictures
in a 1100 x 900 window (optimized build, Linux, GPUI's test platform, median
of 30 frames) a frame that redraws the article takes 20 ms in a bubble and
19 ms in the reader; with 30 pictures, 5 ms. Building the items is 1.3 ms of
it; the rest is the whole frame's layout and paint, not measured apart. The copy of
all the blocks the reader used to make was 0.2 ms; it makes none now, and a
picture's content is copied only when its clip plays. A frame that replays
the cached conversation does none of this work.

## Saving

A file of a message's article follows its message and chat (protected
content, self-destruction). A file of an Instant View page may be saved
whatever chat it was opened over: in Telegram Desktop its origin is the web
page (`Data::FileOriginWebPage`) and it has no message. The viewer is
stricter than that: over a protected chat it does not save or copy a page's
picture.

## Compared with Telegram Desktop

Checked in its source at `cde7daa989b4`: `iv_rich_page.cpp`,
`iv_cached_media.cpp`, `iv_markdown_history_view_media.cpp`,
`iv_markdown_slideshow_chrome.cpp`, `media_player_instance.cpp`.

The same: a photo's `url` opens only in Instant View; a cover is the block it
wraps; the credit is a line under the caption; the tracks of an article are
part of the chat's playlist; the collage and slideshow numbers above.

Different:

| | Telegram Desktop | Quill |
| --- | --- | --- |
| Autoplay and loop flags | Parsed, and not used when drawing: the autoplay settings decide | A clip starts by itself only if its block says so and the settings allow it. A looped video repeats when a click opens it |
| The viewer | Opens on the one photo or file, with its message (whether its arrows then lead anywhere was not traced) | Steps through the article's pictures, as #1848 asks |
| A small picture | Widened only to the caption in a bubble | Always the article's width, as #1848 asks |
| A GIF in a collage | `canBeGrouped` is false for it, so the collage is not drawn as one | Drawn as a tile |
| Other media in a collage or slideshow | Dropped | Shown after it |
| A slideshow | Slides with an animation, drag and swipe; blurred picture behind | Steps at once with the buttons; black behind |
| A map | The block's own zoom and size | The card and tile of a location message (zoom and size are not used) |

`is_looped` is kept for the item the viewer opens on. Stepping to another
looped video in the viewer does not repeat it.

An `image/gif` file in a page plays when pressed, and by itself only in a
message, one at a time, as `image/gif` messages do.

A voice note offers no transcription: `recognizeSpeech` takes a message.

## Not part of this

Still not shown: `pageBlockEmbedded`, `pageBlockEmbeddedPost`,
`pageBlockChatLink`, `pageBlockRelatedArticles`,
`pageBlockMathematicalExpression`, `pageBlockAuthorDate`, `pageBlockThinking`.
The translation box shows the words of an article without its media.

## Demos

`ready-article-media` and `ready-iv-article-media`. `QUILL_DEMO_ARTICLE` is
`local`, `remote` or `loading`; `QUILL_DEMO_ARTICLE_OWN=1` sends the message
from the account. `QUILL_DEMO_ARTICLE_AT=start` scrolls the message, which
rests at its end, to its start, and `groups` to its collage and slideshow.
