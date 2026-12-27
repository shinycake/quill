# Style files

Issue #1749. A style file sets the shape of Quill: sizes, spacing, corners.
Colors stay in theme files, and any theme works with any style. This record
grows with the work; each section names the step that landed it.

## One style object (step 1)

Quill had two tables of sizes: `layout_style::ChromeMetrics` (Classic and
Floating) and `density::DensityMetrics` (Standard, Compact, and Standard with
Floating's rows). Drawing code took some numbers from one and some from the
other. Both are gone. `src/style/` holds one:

- `Shape` is what drawing code reads: a plain field for each value, finished
  for one look and one density. `QuillApp::shape()` gives the one of the
  window being drawn. It is a shared pointer: reading costs one counter step
  and no lookup by name.
- `Style` is a whole style: its base and a `Shape` for each look and density.
  It never changes once made. Classic and Floating are the two built-in ones.
- `src/style/tokens.rs` is the one table. An entry gives a value's name,
  help, and Classic and Floating values, each for Standard and Compact.
- The frame is not in it: lines or cards, the drawer, the widest chat column
  (`layout_style::Look::frame`). It comes only with the base.

A Floating window at 600 px or under draws lines, and with them Classic's
values, as before. That is why each style has shapes for both looks.

Where the old tables differ from what is drawn, or gave one number two
meanings, the new one follows what a person sees:

- **Pinned bar.** The old table said 48. That was only the guess for the frame
  before the bar was laid out; it is drawn 55 high (42 of text, 6 above and
  below, 1 of line). The value is now that height, 55 (Compact 37), and the
  padding follows from it. The guess is kept as it was.
- **Message field.** The value is the bar's height with one line of text, 56
  (Compact 40), not the padding around it.
- **Archive, community and topic rows** kept a 46 picture in Floating while
  chat rows had 54, because they read the other table. They have values of
  their own now, so nothing moves.
- Icon button size and tab padding belong to the kit's control size and are
  derived from it.

## The file and its loader (step 2)

**Why typed values and not a style language.** Rules with selectors ("every
button in a menu") would tie styles to how our elements are nested, and any
change inside Quill could break them. Here a file only gives values to names. It
can still go far: more freedom is another value in the table.

**One table.** An entry in `src/style/tokens.rs` has the field, its name in a
file, kind, limits, help, the version it came in, and its built-in values. The
loader, the checks, the notes, the written-out file and the list in
`docs/style-files.md` are made from it, and a test keeps that list current.
Adding a value is one entry and the place that draws it. The compiler then asks
for one more line, in `built_in_tests.rs`: what the value was before.

**How a file becomes a style.** `name_value.rs` reads `name: value;` pairs, for
color themes too. `style/file.rs` checks the head and splits the values;
`style/resolve.rs` turns them into finished shapes. All kinds the later steps
need are there (length, line height, ratio, time, weight, four paddings, text
style, font, choice). Those nothing draws yet are tested with a table made for
the tests, not offered to people.

- *References.* A value can be another value's name. It follows that value in
  every case, Compact too. At most 8 steps; a circle gives each its base value.
- *`@compact`.* What follows `@` is a `resolve::Qualifier`. Another case, such as
  narrow windows, is one variant with its rule; the syntax stays.
- *Without `@compact`* the smaller of the file's value and the base's Compact value
  counts. A choice follows the base where the base itself changes in Compact.
- *A value equal to the base's is the base's.* So a written-out Classic or
  Floating loads as the same object, with its own Compact and narrow values.
- *Rules between values* (`style/rules.rs`) only make containers grow. The rule
  that header, bars and a few messages fit into 380 x 480 needs no code: the
  limits already guarantee it, and a test holds that.

**The rows of the chat list have their own side padding.** With one value for
the whole side bar, rows from edge to edge would also put the tabs and the
menu button on the window's edge.

**Topic rows.** The list of a forum's topics squeezes its rows once they do not
all fit, down to their picture and text. Classic and Floating keep that; a
height from a file is held (`Shape::topic_row_holds`).

**Whole device pixels.** GPUI already rounds each written length to device pixels
when it lays out, and so does the virtual list. What it cannot round is arithmetic
of ours: the list's scroll and drag add up row heights from the unrounded number.
So `Style::shape_at_scale` rounds once, and everything reads the rounded number.
The result is kept per window, because two monitors can differ and the interface
scale counts.

- *The rule is GPUI's:* halves go down. At 125 % a row of 62 is 77.5 device pixels
  and drawn 77 high, wherever it is rounded. Unlike GPUI's, ours never makes
  something nothing.
- *Only values that differ from the base's are rounded.* Classic and Floating stay
  as they are at every scale.
- *Values that are added up are rounded together* (`sum` in the table). A row with
  three lines and folder tags is three values; if a file changes one, all three are
  whole.
- *What the rules raise is whole too*, to the next pixel up, so the content fits.

The title bar's height is one kit value for all windows, so GPUI alone rounds it.

**Loading.** `QUILL_STYLE_FILE` names the file. It is read off the interface
thread: once early, so the first frame usually has it, and again whenever a main
or chat window comes to the front (`wake::STYLE_FILE`). Nothing waits for it.
The reader is the task in `StyleFileWatch::Watching`; unchanged bytes are not
read twice into a style. A new style takes the same step as `set_appearance`,
which lays the lists out again where they are, but it saves nothing: a style
file is no setting, and a damaged settings file must not be replaced with
defaults. A refused file changes nothing: the last good style stays, or the
layout chosen in Settings when there was none.

**Strangers' files.** At most 256 KB, 4,000 entries with the head, 64 characters for a name, 8
reference steps. No expressions, imports, addresses or paths. Only a regular file
is opened. Names are cleaned like theme names before they are shown.

**Notes** carry the line. They go to stderr and to `logs/style.log` in Quill's
data folder. A Windows release build has no console of its own, but attaches to
the one it is started from. The always-on `platform.log` was no place for them:
it keeps one line per source line and minute, so a second save would be silent.

## The chat list (step 3)

**Names.** `part.element.property`, with one word for each property wherever it
comes back: `corner`, `fill`, and `text.` before `size`, `weight` and
`line_height`. `open` is a state of the row (`chat_row.open.fill`). Messages, menus
and the message field take the same words.

**Size and weight are two values, not one text style.** A row already had
`chat_row.text.line_height` for all of its lines. With a line height in each text
style there would be two answers.

**`corner` is a kind of its own:** pixels, `auto` or `round`. Classic's rows take the
theme's corner and Floating's one that fits the card, so no number can stand for
"as before". `card.corner` stays a factor of the theme's.

**One source of truth.** `SelectedRow` and `Look::selected_row` are gone; the open
row's fill is `chat_row.open.fill`, also for the keyboard selection, the video
userpics and the layout picker. The search field's pill is `search.corner`, for all
the fields one function decided it for: the chat list's, the in-chat search's,
Settings', and those over forwards, emoji and stickers.

**Fixed lines.** The place is the top of the line's box, not of its letters. Each line
is placed absolutely in a box one line high, and what is taller (a counter, a label)
is centred on it, so nothing beside the text can move it. A third line stands
`chat_row.extra_line` lower. When a line needs more room, `rules.rs` moves the next
one down and then grows the row, with a note.

**What needs room.** The old constants for a title of 14, a line of 12 and a counter of
20 are now worked out from the values (`src/style/rows.rs`). The same numbers come
out for the built-in styles. A written line height is at least 8/7 of the text in
it, which is what 16 for 14 was already allowed to be.

**Compact** keeps a file's weights, corners and choices. They have no "smaller".

**Rows of other sizes.** Contacts and the chats inside Saved Messages are drawn in
sizes of their own, and results have lighter names. They keep those until a file
changes the chat rows' value from its base's, and then take it
(`Shape::contact_sizes`, `saved_sizes`, `result_sizes`). A line height too low for
their larger text grows for them alone. Values of their own would have been about
twenty more names for what should look alike.

**Marks on the solid row.** Checks, the clock, the failed mark, the verified,
Premium and scam marks, the lock, the draft's lead, the heart, the folder tags,
the selection circle and the ring of unread stories had their own colours on the
accent; a blue check on blue could not be seen. They take the row's one text
colour there (`BadgeInk::on_fill`). This also changes built-in Floating, where the
same row was drawn; a style file on Floating cannot be told from it. On glass the
open row is glass, whatever `chat_row.open.fill` says, and marks keep their
colours.

**A filled search field** has the foreground at 6 % and no line until it has the
focus. High contrast keeps the line: a fill that faint is no edge there.

## Left out

- A setting, import and a picker (step 6). Until then names may change.
- Values for messages, menus and dialogs, and named choices for their
  shapes (steps 4 to 8).
- Icons and fonts inside style files. A font will be named, not shipped; the note
  "font not installed" is ready for it.
- A file watcher on Windows and macOS.
