# Visual story editor (Telegram Desktop 7.4.5 to 7.4.7)

Telegram Desktop replaced its story form with a full editor between
2026-11-01 and 2026-11-26 (`editor/`, `editor/scene/`,
`media/stories/media_stories_post.cpp`). Quill's story composer was still a
form: pick a file, type a caption, type a link and reaction emoji, post. This
page is the plan for replacing the form with the same editor. The tdesktop
reading notes this plan rests on are in the PR descriptions; numbers below are
tdesktop's.

## What the person sees

Post Story opens a full-window layer over a dimmed, blurred backdrop. The
story is a 9:16 canvas (1080x1920 output) centred in the window, margins
(20, 20, 20, 146). Two modes, as in tdesktop:

- **Transform** (opening mode). The picked photo or video sits on the canvas
  over its dominant-colour background. Drag pans it, Ctrl+wheel or pinch
  zooms it (0.5 to 4), the pan is clamped so its centre stays on the canvas.
  Plain wheel on a photo is **Enhance** (0 to 100 in steps of 5, CLAHE on
  brightness plus a little saturation, a big "Enhance NN" label that fades).
  Bottom pill: Cancel, Flip, Rotate, Paint, Save to File, Next. Above it the
  **caption bar**: emoji, multiline caption ("Add a caption..."), the period
  button (6/12/24/48 h, only 24 h without Premium), the round-video button.
- **Paint**. Everything on the canvas is a scene item. Bottom pill: Cancel,
  Paint, Stickers, Text, Shapes, Done. Top pill: Undo, the colour and brush
  line (or the video timeline when a video item is selected), Redo.
  - Brushes: Pen, Arrow, Marker (x2.5 width, 35% alpha), Blur (x3 width,
    radius 20, baked), Eraser (cuts strokes only). Width 1 + 24 x ratio,
    default ratio 0.9, vertical size slider. Ten swatches plus a colour box.
  - Text: Framed, Semi-transparent, Plain, Opaque; Default, Italic, Serif,
    Condensed, Monospace; centre, left, right. The text button turns into an
    emoji button while typing. Enter is a newline, a click outside commits,
    Esc cancels; the font shrinks by x0.9 steps past a third of the canvas.
  - Stickers panel: Stickers, Emoji, GIFs tabs, with a row of Link, Location,
    Weather, Photo, Audio and Reaction buttons above the stickers.
  - Shapes: circle, rectangle, star, bubble, arrow, filled or outlined.
  - Every item: two round handles at the left and right middle (drag =
    resize + rotate, Shift = rotate in 45 degree steps), Shift-drag snaps to
    five guides per axis, pressing an item brings it to the front, Ctrl+]
    and Ctrl+[ swap one step, Ctrl+D duplicates, Delete removes, a right-click
    menu per kind.
  - Undo and Redo walk one log: an added item, a stroke, an erase, one
    gesture's moves, one z swap. Paint's Cancel throws away everything since
    Paint opened; Done keeps it.
- **Areas**: link pill (Premium), location pill, weather pill (bot
  `izweatherbot`), suggested reaction bubble, channel post. Taps cycle styles,
  double-taps edit. Link and location pills bake into the picture; reaction
  and weather do not (other apps draw them from the area).
- **Video**: a picked video is the background video item, locked at the
  bottom (lock button beside the canvas in Paint). Its trim timeline shows when
  it is selected; the first 60 s are kept by default. GIFs and round videos
  are video items too.
- **Next** shows the send box (privacy, post as, albums, screenshots, keep on
  profile): the rest of today's form. **Save to File** (Cmd/Ctrl+S) writes
  `story.jpg` / `story.mp4` and keeps the editor open. Cancel with changes asks
  Discard / Save Draft.
- **Repost to Story**: a first tile in the share box for channel posts. The
  editor opens with the post drawn as a message bubble on a gradient, and the
  post goes out as a channel-post area.

## How it is built

### One scene, in the core library

`src/story_scene/` (no GPUI, tested on Linux CI) owns the model:

- `StoryScene { media: SceneMedia, edits: MediaEdits, items: Vec<Entry>,
  next_number, next_z }`. `MediaEdits` holds `angle`, `flipped`,
  `canvas_rect` (the pan/zoom placement in 1080x1920), `enhance`, video
  `from/till/volume`.
- `Entry { number, status: EntryStatus, body: EntryBody }`, where
  `EntryStatus` is `Applied | Undone` and `EntryBody` is either an `Item`
  (with `Placement` and an `ItemKind` enum: `Text`, `Sticker`, `Image`,
  `Line`, `Shape`, `Video`, `Link`, `Location`, `Weather`, `Reaction`,
  `Message`) or an `Action` (`Placement(Vec<(number, before, after)>)`,
  `ZSwap`, `Erase`). This is tdesktop's numbered log: undo takes the highest
  applied undoable entry, redo the lowest undone one, a new entry drops every
  undone one. Deleting sets the item `Removed` (tdesktop does not undo a
  delete either).
- `Placement { x, y, rotation, scale, z, width, aspect, flipped }` in canvas
  pixels, the same eight numbers tdesktop's draft writes as `"p"`.
- Pure functions for hit testing, the two handles, snapping, z order,
  duplicate, `collect_areas` (the `inputStoryArea` JSON for `postStory`) and
  `fingerprint` (has anything changed).

What the person is doing right now is one enum on the editor, never flags:
`EditorMode::{Transform, Paint(PaintTool)}` and
`Gesture::{Idle, PanMedia, Stroke, MoveItems, Handle, Shape, Marquee}` with
the data of each gesture inside its variant, and
`TextEditing::{None, New(..), Existing{number, ..}}`. The compose and save
work is `EditorStage::{Editing, Composing{task}, Saving{task}}`; leaving the
stage drops the task.

### The draft format is tdesktop's

`story_scene::draft` writes the scene as tdesktop's `scene` JSON array
(`kind`, `"p"` with eight numbers, `#AARRGGBB` colours, `file` as an index
into `sceneFiles`) plus a `"v": 1` field tdesktop does not have, so Quill
can change the shape later. The story drafts store
(`src/story_drafts.rs`) keeps it as `scene: Option<serde_json::Value>` and
`scene_files: Vec<String>`; the editor reads and writes both through
`StoryScene::to_draft` / `from_draft`. Stickers are stored by document id and
set, as tdesktop does; images, strokes and videos as files.

### Drawing without rotating textures

GPUI cannot rotate a bitmap (`PolychromeSprite` has no transform). Each item
keeps a display raster: its pixels at preview scale, rotated on the CPU with
tiny-skia, cached by the item's look and rotation. Moving an item only moves
its bounds; rotating or resizing re-rasters that one item (a few hundred
pixels square). Items are painted in z order as plain images, strokes are
items too. The live stroke is a path drawn with `paint_path` until release.
Text is laid out with cosmic-text (system sans, serif, monospace families, as
the widget runtime does), background shapes with tiny-skia paths.

### Music and a reposted post's look

The picked track's range and volume are the pick's own
(`StoryMusicPick::trim`, a `VideoTrim`). A click on the disc beside the
canvas opens the music card: the track's loudness as bars with the kept
range between two handles (at least a second, at most a minute), a volume
slider and Remove Audio. The card opens by itself when a track lands in
Paint. The mix cuts the track to the range and scales it by the volume; the
separate `postStory.music` track is cut the same way but keeps its own
loudness. A track shorter than a silent video no longer cuts the video
short: silence follows it. The card does not play the track yet.

A repost draws its bubble by day and by night once, off the UI thread
(`PostCards`), and the Night Mode button beside the canvas picks one, in both modes.
It starts as the app's theme. The choice is `MessageItem::dark`, so it is
in the draft, the fingerprint and the posted picture; like a colour, it has
no undo entry.

### Output

- Photo: the scene renders at 1080x1920 (720x1280 when the source is smaller
  than 1920 on its long side) with tiny-skia, skipping items that do not bake,
  then JPEG. An untouched JPEG of exactly story size is posted as is.
- Video: the background video, GIFs and round videos are inputs of one
  ffmpeg filter graph (trim, scale, rotate, overlay at their placements), the
  baked still items are one PNG overlay on top, 60 s at most, music mixed
  in as `story_music.rs` does. An untouched fitting H.264 MP4 is posted as is.
- `collect_areas` gives the areas, sent with `postStory` / `editStory`.

### Pull requests

1. **Canvas and paint**: the scene model, the editor layer, Transform with
   pan/zoom/rotate/flip/enhance, the caption bar and period, Paint with
   brushes, text, emoji and stickers, shapes, handles, snapping, z order,
   undo, the send box, photo output, Save to File for photos, the keys legend,
   scene save/load for drafts. Replaces `ui/story_composer.rs`'s form.
2. **Video and areas**: background video with lock and trim, GIFs, round
   video, video output and save, the link box and pill, location, weather,
   reaction bubble, and Repost to Story for channel posts.

Linux and Windows get the same editor; the round-video camera and the
system location use the existing capture and location code, which is
experimental there.
