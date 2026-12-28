# The native menu owns the tab keys and runs them in Rust

_Area: front-ends._

⌘W closed the window, not the review tab, whenever the page did not consume the key first. Tauri's predefined Close Window item carries ⌘W on macOS, and WKWebView hands a key equivalent to the menu when the page leaves it unhandled. The page's ⌘W handler skipped text fields and the terminal. A review browser child never sees the key at all: wry answers NO from a child's `performKeyEquivalent`. So ⌘W in those places closed the window, and with it the app. Next Tab (Ctrl+Tab), Previous Tab (Ctrl+Shift+Tab), Close Tab (⌘W) and Close Window (⇧⌘W) are now custom items in the Window menu, and the predefined Close Window items are gone. A menu accelerator is the only key path that reaches the app from every webview. A pick is queued to one desktop thread. That thread reads the active tab from the app registry and sends `select_tab` or `close_tab` through the same command path as `er_send`. The tab list then reaches the page through the resource push. The page and the terminal leave these keys unhandled, so the menu acts once.

## Considered Options

- **Keep the page's handlers and add the menu items.** On macOS a key the page consumes never reaches the menu, but a key from a field, the terminal or a child does. Each key would then have two owners, and which one acted would depend on focus. Any slip would close two tabs.
- **Send the pick to the page over an ipc Channel, as the browser menu does.** The page would have to arm a channel before every press. The active tab is already known in Rust, so no page state is needed to act.
- **Emit an app event the page listens to.** Every page webview holds `core:default`, which includes event emit, so a page could forge the pick.

## Consequences

- Ctrl+Tab switches review tabs from the terminal too. The terminal hands the key back instead of sending a Tab to the shell, as Terminal.app and iTerm do. Ctrl+W still reaches the shell, because the menu uses ⌘W on macOS.
- Closing the last tab does what `close_tab` does: the registry refuses it, and the window stays open. ⇧⌘W closes the window, which quits the app, as ⌘W did before.
- On platforms where `CmdOrCtrl` is Ctrl, the menu's Ctrl+W would take the key from the terminal. Only macOS ships today.
