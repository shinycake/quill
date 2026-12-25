# Notification windows on Windows are placed in device pixels

Issue #1734: with the interface scale at 110% on a 200% monitor, every
corner but the top left ran off the screen.

GPUI reports the usable area in the monitor's logical pixels (device pixels
divided by the monitor's scale). A window's own scale is the monitor's
scale times the interface scale (`ui::interface_zoom`), because the content
is zoomed. The old code measured the stack in the first unit and turned it
into device pixels with the second, so every distance from the screen's
origin grew by the interface scale. Top left sits next to the origin and
looked right.

- `notify::custom::device_rect` lays the stack out in the window's own
  points from the monitor's device edges. The monitor's scale comes from
  `GetDpiForMonitor`, not from the window, which may still be on another
  monitor or not yet know a new scale.
- `notify::custom::frame_rect` adds the invisible borders Windows keeps
  around the window and keeps the result inside the usable area. A stack
  taller than the screen piles up at its far end instead of leaving it
  (tdesktop lets it run off).
- The move runs after the current update, so GPUI hears the resize and
  scale changes it causes, and is made twice, because `WM_DPICHANGED`
  moves a window that arrives on a monitor with another scale.

macOS and X11 are unchanged. Both have a related fault when the interface
scale is not 100% (macOS does not count the zoomed window size, X11 has the
same multiplication); neither is part of this change.
