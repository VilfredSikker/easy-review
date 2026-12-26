# The review browser claims Safari, and renames its child per generation

_Area: front-ends._
_Amended by ADR 0147: a modal parks the children on macOS instead of closing them._

The review browser's native child webview on macOS sends WKWebView's default user agent, which has no `Version/` or `Safari/` token, so sites such as Google served it their basic pages. The child now sends a Safari-on-macOS user agent. Its `Version/` follows the Mac's own macOS release, read from `SystemVersion.plist` once per run: Safari's version matches macOS from 26 on and is three ahead from 11 to 15. On macOS 10 the child keeps its own agent, since no current Safari claim fits that WebKit. An unreadable answer falls back to a fixed Safari 26. The OS and WebKit tokens stay at `Intel Mac OS X 10_15_7` and `605.1.15`, which Safari itself freezes. Other platforms keep their engine's own agent, since a Safari claim from Chromium or WebKitGTK would make sites send code that engine lacks.

Each child's label also carries its tab's generation from the browser registry, as in `review-browser-<tab>-<generation>`. A modal closes every child (`browser_suspend_for_overlay`), and the pane opens a new child when the modal goes away. A close on macOS finishes after the command returns. With a fixed label, the new child could collide with the closing one, or the pane could find the closing one and show it. So a suspend parks and closes each child and moves its tab to a new generation. Page loads and page messages from a label that is no longer current are dropped. A message from a current child is also dropped unless that child belongs to the active tab, because a background tab's page can now load while another tab is shown, and the pane writes each message to the active tab.

## Considered Options

- **A fixed Safari version.** One constant is simpler. But a Mac on an older macOS has an older WebKit, so a newer claim makes sites send features that its engine lacks.
- **Run `sw_vers` or read Safari's `Info.plist`.** `sw_vers` costs a subprocess, and `Info.plist` can be binary. The system plist is small XML.
- **Hide the children for a modal instead of closing them.** A hidden child on macOS can still take clicks and focus over the modal, which is why the suspend closes them.

## Consequences

- When Safari changes its token layout, `child_user_agent` must follow it by hand.
- A message from a page is still not tagged with the tab that sent it. Dropping a background page's messages keeps it off the active tab. Its own location reports are lost while it is hidden, so when its tab is shown again the host re-announces the page with its current URL. Tagging each message with its sender tab is a separate change.
