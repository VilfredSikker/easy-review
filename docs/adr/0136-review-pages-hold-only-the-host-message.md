# Review pages hold only the host message

_Area: front-ends._
_Amended by ADR 0151: macOS pages hold no capability; their runtime posts from a content world._

A review browser child loads any http or https page, and Tauri checks the capability ACL for every remote origin. The `browser-remote` capability granted those pages `core:default` next to `allow-browser-host-message`, so any page could listen to app events (the terminal's output among them), emit `browser://message` itself (the gap ADRs 0125 and 0128 name), and build native menus. The `default` capability was scoped to the `main` window, which also covers every child webview in it. Tauri counts a page on a registered scheme, or on the dev URL, as local, so a child that navigated there would have held the main UI's commands, `terminal_spawn` among them. A remote page now holds `allow-browser-host-message` and nothing else, `default` is scoped to the `main` webview, and a child refuses to navigate to any scheme but http and https. The frame script calls only `browser_host_message`, so the review flow needs nothing more. A test in `crates/er-desktop/src/tests/capability_tests.rs` reads the capability files, so a grant added back fails it.

## Considered Options

- **Keep `core:default` and deny the event commands one by one.** Each Tauri release can add a command to `core:default`, and a page would gain it unseen.
- **Narrow the remote URL list.** Annotating a deployed preview needs any https host, so the list stays as it is; the owner decides that list.
- **Rely on the navigation refusal alone.** It does not cover a page on the dev URL, which is http, and a missed scheme would hand the page the main UI's grants. Scoping `default` to the webview closes both; the refusal is a second layer.

## Consequences

- wry asks the navigation handler about subframes too, so a review page's `about:`, `data:` and `blob:` iframes are refused with the rest.
- In a debug build a review page can no longer toggle its devtools by key; right-click Inspect still opens them.
- The app registers no URI scheme of its own. Tauri installs a registered scheme on every webview and runs a synchronous handler on the main thread, so the `erp:` proxy that once served the browser iframe let any review page read localhost past CORS and freeze the window. The desktop still reads `erp:` addresses on annotations saved in that time.
- The page's address comes from the host. The relay replaces an `href` whose origin differs from the last committed navigation, and a payload that carries annotations is dropped unless that origin is the one of the page they were matched to. An old annotation saved with a path and no origin still matches that path on any site. The webview's current URL is no substitute, since it can name a navigation that has not committed. A page can still claim any path on its own origin.
- The other payloads a page sends, such as a composer submit, are still trusted as far as the relay's own checks go.
