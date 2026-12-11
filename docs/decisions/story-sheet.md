# The New Story sheet

The story composer used to be a narrow column, about a third of the window,
with a small drop box, a caption, and long vertical radio lists for "Post
as", "Who can see it" and "Expires after". The stickers and switches sat
below the scroll fold while most of the window stayed empty.

## Layout

`src/ui/story_sheet/` draws the composer as one sheet with two sides:

- **Media pane (leading).** The story at the 9:16 it is posted at, as tall as
  the sheet allows. Under it: **Edit** when the story editor drew it (back to
  the same edit, `story_editor_back`), otherwise **Choose photo or video** or
  **Replace**. A file dropped on the preview replaces the media.
- **Choices (trailing, 340–400 px).** In the order they are made: Post story
  as, Caption (with Music), Who can see it, Expires after, Story stickers
  (only for media that did not come from the editor) and the two switches.
  The title row and the footer with Post stay fixed; only the choices scroll,
  and only when the window is too short.

`SheetShape::of` picks the layout from the window: side by side while a
preview at least 220 px wide and the narrowest choices column fit, stacked
otherwise (a small preview row above the choices). The sheet is at most
820 px tall; a taller one only adds empty space around the media.

## Controls

- **Post story as** is one row (photo, name, "personal account" / Channel /
  Group) that opens a kit `Popover` menu of the identities, like the
  composer's send-as menu. It is shown only when there is a choice, as in
  tdesktop (`SetupPostAs` hides it for a single identity).
- **Who can see it** is a two-by-two choice of kit Buttons with radio roles,
  each with its icon (Globe, Users, Star, UserCheck). Four segments did not
  fit the column with Telegram's longer labels and translations. The chosen
  one is washed in the accent; Selected Users shows the count once people
  are ticked, and the contact picker opens under the grid.
- **Expires after** is a segmented kit `TabBar`. Without Premium the 6, 12
  and 48 hour segments carry a lock and say why when pressed, the same rule
  as the editor's period menu.
- **Switches** follow tdesktop `SetupOptions`: "Post to My Profile" (or
  Channel / Group Page) with its explanation, and "Allow Screenshots", which
  is `protect_content` the other way round.

The panel takes the dialog radius of the window's look
(`popover_shape(..).dialog_radius`), so Floating and Classic need no branch.
The media pane rounds its own leading corners and the photo rounds itself,
since GPUI does not clip children to a rounded parent.

## Demo

`ready-story-sheet` with `QUILL_DEMO_STORY_SHEET=photo|empty|selected|channel|video|editor`.
The demo adds three places to post to, two of them named in Hebrew.
