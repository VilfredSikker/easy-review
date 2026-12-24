# The page runtime runs where the page cannot reach it, and only there is it trusted

_Area: front-ends._
_Amends ADRs 0128, 0136 and 0149._

The annotation script ran in the page's own JavaScript world, so a page could switch it off, call its channel to the app with any text, and fake the clicks it reported. On macOS the runtime (`crates/er-desktop/src/page_runtime.js`) now runs in a WebKit content world named `er-annotation`, at document start and in the main frame only, and posts only to an `erAnnotation` message handler that exists in that world. The page shares the DOM with it but not the globals, so it should not be able to see the runtime, call its handler or replace the functions the runtime calls. That isolation is WebKit's documented behaviour and is not yet proven in the review child: it holds once ER-23's Mac run passes. The handler hands Rust the frame's `isMainFrame`, and a subframe's message is dropped. Because that handler is the only trusted way in, macOS pages hold no Tauri capability at all (`browser-remote.json` names only `windows` and `linux`), and `browser_host_message` drops every call on macOS as `page_world`, so a capability added back by mistake still opens nothing.

Windows and Linux have no content world. The same file runs there in the page world, through Tauri's initialization script, and posts through `browser_host_message`. The view reports `annotation_input_isolated: false` for those platforms, and a message from such a page is the page's claim: it can place an outline or report geometry, and nothing that reads it may treat it as the reviewer's own act.

The runtime only reads the page, outlines what the reviewer points at and reports geometry and element descriptions. Every input handler drops an event whose `isTrusted` is false, and it never shows a text field: the note is typed in the host (ER-31). The script and its handler are put on a `WKWebViewConfiguration` built on the main thread before the child webview exists, whichever thread asks for the child, so the first document should not load ahead of them; that too waits on the Mac run. If the configuration cannot be built, the script is added to the running child and a warning is logged, and that path can lose the first document. A configuration that reaches the creating thread but is never handed to Tauri is leaked rather than released there, because WebKit objects must be freed on the main thread and the leak happens at most once per failed child.

## Considered Options

- **Add the script to the running webview, as the ER-23 probe does.** The child is created with its URL, and WebKit may commit the first document before a script added after creation reaches the web process. The probe avoided this by starting at `about:blank` and navigating afterwards, which would put a blank page into every tab's navigation state. Adding it afterwards is kept only as the logged fallback when the configuration cannot be built.
- **Keep the page-world script on macOS and harden it.** A page that runs first or later can still replace the DOM prototypes the script calls, so no hardening makes its reports trustworthy.

## Consequences

- The frame script and its typed `FrameMessage` bridge (ADR 0149) are gone, and so is the page's own pin with its delete ask (ADR 0128). Until ER-31 opens the host editor, a selection draws its outline and "new" marker and is reported, and nothing saves it.
- A shortcut pressed while the page has focus no longer reaches the app. The runtime sees the key, but the envelope has no kind that carries it.
- The page's own capture listeners still see pointer events on the overlay host, retargeted to it. They learn that the reviewer clicked, and where, never what was selected.
- A page-world capture listener can also stop those events before they reach the overlay, and a page can keep removing or hiding the host, which the runtime restores only at a capped rate. So a page can stop annotation on itself, a denial of service, but cannot forge a selection or reach the host.
- A closed shadow root cannot be detected; a custom element with no shadow root and no light DOM of its own that still has a size is taken to be one.
