# Hidden sidebar tab bar: prevent search field squeeze at narrow widths

## Problem

As noted in the `v2026.1231.7616` release notes, when a style file sets
`sidebar_tabs.mode: hidden`, `menu_in_search_row()` always placed the main
menu button, optional lock button, and optional proxy shield on the same row
as the search field (which can also hold the compact story stack, add-story
button, or search close button). Near `MIN_SIDEBAR_WIDTH` (`240 px`), that
squeezed the search field down to ~30–40 px.

## Decision

Add a pure fit check (`menu_fits_in_search_row` in
`src/ui/chat_list/header_fit.rs`) mirroring `tabs_icon_only`:

- Keep the buttons beside the search field only while the remaining width for
  the search field is at least `MIN_SEARCH_WITH_MENU_WIDTH` (`120 px`),
  accounting for side padding, visible side buttons (`main-menu`, optional
  `lock`, optional `proxy`), and the trailing search slot (close button while
  searching, compact story stack, or add-story button).
- When the narrow column would squeeze the search field below `120 px`,
  `menu_in_search_row()` returns `false`, so `sidebar_header` naturally holds
  the buttons in a compact top row (still with `sidebar-tabs` hidden) and the
  search field gets the full column width below it.
- Widening the column seamlessly returns the buttons to the single search row.
