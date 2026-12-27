# The desktop shell works around the window-state plugin and macOS

_Area: front-ends._

The desktop shell does a handful of things in an unusual way because Tauri's window-state plugin, Tauri's own handlers or macOS did something a reader would not expect. Each fix looks like a removable oddity, and removing any of them brings its bug back.

## Decision

### Drags and banners

- **The main window has no OS drag-drop handler.** Tauri's handler reports every drag as handled, so wry never forwards it to WKWebView's own drag destination. That swallowed every in-page HTML5 drag, such as the tab strip and sidebar reordering: `dragstart` fired, the session was refused and `dragend` landed in the same tick. Nothing in the app consumes file drops, so the handler is off.
- **Inbox banners on macOS are posted through `UNUserNotificationCenter`.** The notification plugin's banners do not appear while Easy Review is focused, and an inbox item should show while the person works in the app. Other platforms use the plugin.
- **The macOS path checks for a bundle identifier first.** `UNUserNotificationCenter` aborts the process when the main bundle has no identifier, as in `tauri dev` and test binaries, so those report that they cannot deliver instead.

### Window placement

`tauri-plugin-window-state` saves and restores the main window's geometry. Left to its defaults it brought the window back zoomed to fill the screen, mostly off a monitor that had been unplugged, or where it was at the last clean exit rather than the last place it was seen.

- **Maximised is saved but not restored.** Saving it tells the plugin the window was zoomed, so it keeps the last windowed size and position instead of overwriting them with the zoomed ones. Restoring without it means the window always reopens as a normal resizable window.
- **The window is restored hidden, placed, then shown.** The plugin restores size and position, never visibility, and a visible restore would flash the window at a stale, possibly off-screen position.
- **Placement runs before and after the window is shown.** A hidden window on macOS can report a stale position, so the check before showing may do nothing; the one after reads the real position.
- **Placement goes by overlap, not by corners.** The plugin accepts a position if any corner lies on a monitor, which can leave most of the window off screen after a display change. er clamps the window onto the monitor it overlaps most, and below a minimum visible fraction recentres it instead, so a window saved on a disconnected monitor comes back whole.
- **Geometry is saved as the window moves, throttled, and only once it is placed.** The plugin writes only on a graceful exit, so a `tauri dev` rebuild or a crash would lose every move since the last clean quit. Saves wait for the startup reveal, because the plugin's own restore fires move and resize events at the position before the clamp, and saving those would persist the bad geometry. Once placed, the clamped position is saved at once, so the next launch does not clamp a poisoned value again.

## Consequences

- Dropping a file onto the window does nothing. Adding a file drop means handling it in the page, not turning the OS handler back on.
- Someone who quits while maximised gets a normal window next time.
- A placement bug shows on every launch, so the clamp and recentre rules carry their own tests.
