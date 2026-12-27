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
