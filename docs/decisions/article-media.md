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
from the account.
