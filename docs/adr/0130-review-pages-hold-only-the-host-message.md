# Review pages hold only the host message

_Area: front-ends._

A review browser child loads any http or https page, and Tauri checks the capability ACL for every remote origin. The `browser-remote` capability granted those pages `core:default` next to `allow-browser-host-message`, so any page could listen to app events (the terminal's output among them), emit `browser://message` itself (the gap ADRs 0125 and 0128 name), and build native menus. The `default` capability was scoped to the `main` window, which also covers every child webview in it. Tauri counts a page on a registered scheme such as `erps:`, or on the dev URL, as local, so a child that navigated there would have held the main UI's commands, `terminal_spawn` among them. A remote page now holds `allow-browser-host-message` and nothing else, `default` is scoped to the `main` webview, and a child refuses to navigate to any scheme but http and https. The frame script calls only `browser_host_message`, so the review flow needs nothing more. A test in `crates/er-desktop/src/tests/capability_tests.rs` reads the capability files, so a grant added back fails it.

## Considered Options

- **Keep `core:default` and deny the event commands one by one.** Each Tauri release can add a command to `core:default`, and a page would gain it unseen.
- **Narrow the remote URL list.** Annotating a deployed preview needs any https host, so the list stays as it is; the owner decides that list.
- **Rely on the navigation refusal alone.** It does not cover a page on the dev URL, which is http, and a missed scheme would hand the page the main UI's grants. Scoping `default` to the webview closes both; the refusal is a second layer.

## Consequences

- wry asks the navigation handler about subframes too, so a review page's `about:`, `data:` and `blob:` iframes are refused with the rest.
- In a debug build a review page can no longer toggle its devtools by key; right-click Inspect still opens them.
- The payload a page sends through `browser_host_message` is still trusted as far as the relay's own checks go; sender and payload checks are separate work.
