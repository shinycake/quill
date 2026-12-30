# The chat list collapses just past its smallest width (issue 1743)

## Problem

The list stopped at 240 px and the pictures' column only came below 120 px,
so 120 px of leftward drag did nothing. A user on Windows dragged about
40 px past the edge, saw no change and let go.

## Decision

The form changes 24 px past the width of the form the drag started on:

- from the list, below 216 px (240 − 24);
- from the pictures, at 24 px wider than their column (about 112 px).

The drag payload carries the starting form (`ColumnEdge::ChatList { from }`),
so one drag has one limit and the column cannot flip back and forth under a
still pointer. A double click still resets to the default width.

## Deviation from Telegram Desktop

tdesktop collapses below half of `columnMinimalWidthLeft`, so it has the same
dead stretch. A rubber band that gives under the pointer was considered and
not built: it needs a drag-end stage of its own, and the 24 px limit with the
existing 200 ms glide already answers the drag.
