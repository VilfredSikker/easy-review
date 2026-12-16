# Select All is sent to the main webview by label and to each review child

_Area: front-ends._

The custom Edit menu owns the Select All accelerator, so a ⌘A reaches the app as a menu event, not as a key in either webview. Its handler looked the window up with `get_webview_window("main")`. Tauri returns that only while every webview in the window carries the window's own label. The first review browser child (`review-browser-<tab>-<generation>`) breaks that, and a parked child still counts. From then on the lookup returned nothing and the handler did nothing, in the address bar and everywhere else.

Now the handler addresses webviews by label with `get_webview`: the main webview and every child in the browser registry each get a script. Each script acts only if its own document reports focus, which is meant to leave one webview responding; that rests on WKWebView's `document.hasFocus()` and is checked by hand on a Mac. In the main webview, a focused text input or textarea selects its own text, and anything else keeps the old `selectAll` on the document. In a child, the page's text is selected.

## Considered Options

- **Track which webview has focus in Rust.** Tauri offers no focused-webview query, and mirroring focus from the pages adds state that can go stale.
- **Drop the custom item and use the predefined Select All.** The predefined item exists only on macOS and sends a selector to the first responder, which the diff view's own selection handling was written around (see the comment in the menu setup before this change).

## Consequences

- A script that finds `document.hasFocus()` false does nothing, so a ⌘A with no webview holding focus is silent.
- Any new code that needs the main window or webview from the app handle must use `get_window("main")` or `get_webview("main")`, not `get_webview_window("main")`, once a child can exist. The dock Reopen and notification-click paths now use `get_window`.
