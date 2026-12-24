# The backend watches the review browser and owns its navigation

_Area: front-ends._

The address bar and spinner used to follow what the app asked to load and what the page script reported, so a redirect, a failed load or a port change could leave them wrong, and there was no Back, Forward or Stop that knew whether it could act. Each tab's view now carries a navigation state that the backend keeps from what the browser itself reports: the requested and committed URL, title, loading, Back and Forward availability and the last failure. The toolbar only shows it and sends `browser_*` commands that name their tab.

On macOS the state is fed by key-value observation of the `WKWebView` (`URL`, `title`, `loading`, `canGoBack`, `canGoForward`) next to Tauri's page-load and title hooks. Wry owns the navigation delegate, so replacing it to hear `didFailProvisionalNavigation` would break Wry's own hooks. Without that callback, a load that ends without a commit is the failure signal: `loading` turning false, or a page-load finish, before the requested page committed. A Stop the user asked for is not a failure. A result for a URL other than the one last requested is from an older navigation and is ignored, and events from a child of an older generation never apply.

Three of these rest on the ER-25 proofs, which are still pending their Mac run: that KVO runs beside Wry's delegates, that `loading` turning false before a commit is the failure signal, and the popup behaviour below.

Popups never open a window in the app. A `window.open` or `target=_blank` the engine lets through opens the default browser, and the toolbar says so. The hook cannot see user activation. WebKit on macOS lets script open windows without a gesture by default, and neither Wry nor Tauri changes that, so each child turns `javaScriptCanOpenWindowsAutomatically` off when it is created. A timer popup is then stopped by WebKit before it reaches the hook. The app also opens at most one URL per tab a second.

## Considered Options

- **Replace Wry's navigation delegate.** It would give the real failure callback, but Tauri's page-load and navigation hooks, and the frame script's injection, run through that delegate.
- **Keep the page script's location reports as the source.** A page that never loads the script, fails, or redirects says nothing, and a hidden page's reports were already dropped.
- **Deny every popup.** Links with `target=_blank` are common in the apps under review, and dropping them silently looks like a broken click.

## Consequences

- The tab's saved URL follows the committed page, so a tab reopens where its page went, not where it was first pointed.
- Windows and Linux have no observer. There a load is seen at commit and finish only, Back is enabled once a page has committed, Forward once Back was used and off again after a new address is entered, and both step the page's own history, and Stop asks the page to stop. A failure there shows only when the engine reports a finish without a commit.
- Windows and Linux keep their engine's own popup setting, and the app cannot tell a gesture from a timer there. A timer popup that the engine lets through opens the default browser, once a second at most.
- The observer belongs to the page, not the tab. A page that a modal's lease closes (ADR 0147) is unwatched with it, and the page recreated afterwards is a new generation, watched from creation, whose navigation state starts empty. On macOS the lease parks the page, so its observer and state carry on.
