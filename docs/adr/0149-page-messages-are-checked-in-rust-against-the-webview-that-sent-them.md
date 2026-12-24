# Page messages are checked in Rust against the webview that sent them

_Area: front-ends._
_Amends ADRs 0072 and 0128._
_Amended by ADR 0151: the frame script, its `FrameMessage` bridge and the `legacy_composer_submit` kind are gone; on macOS only the content world's handler is trusted._

A review page's message used to reach the app as a raw `browser://message` broadcast with no record of which page sent it, and the UI applied it to whichever tab was visible, so a hidden or old page could change the visible one. Every page message now goes through `browser_host_message`, which takes the sender from the invoking webview's label and never from the message. The label must name a tab's current child. The message must carry the current document token, must be a known kind, and must stay within the string, collection and coordinate bounds. The envelope's 256 KiB limit is checked before the envelope parser reads it, and the frame script's payload is measured by serialising it again. Neither bounds what a hostile page can send: Tauri parses the whole IPC body into JSON before the command runs. A valid message is emitted once on `er://browser-runtime`, naming its tab, generation and document. Anything else is dropped and logged with a reason, its tab and its kind, never its body.

The document token is the child's generation and the document counter of its navigation state (`NavState.document` in `crates/er-desktop/src/browser_nav.rs`). A page learns it by saying `Hello`, or `ready` from the frame script, which the backend answers with the token. The backend sends it again when a load finishes.

`er://browser-runtime` is a second event beside ADR 0072's `er://resources`, for the reason `er://notice` is one: a hover, a selection or an anchor update is a moment the page reacts to once, with nothing to refetch. The token is not a secret: the label already says which webview sent the message, and the token only marks a message that was in flight when its document went away.

## Considered Options

- **A token the page makes up, bound at its first message.** An old document's late first message would rebind the tab to the old document.
- **Keep relaying the frame script's raw payloads until ER-30 replaces the script.** That would leave the gap open for one more wave. Instead, the frame script's reports are decoded into a typed `FrameMessage` with the same bounds. It goes when the script goes.

## Consequences

- A page in a background tab can no longer raise the pin-delete bar or move the visible tab's address (the gap ADR 0128 names): the UI handles only messages for its active tab, at the current generation or newer.
- Until the backend sees a commit, a message from the new document still carries the old token. It is accepted as the old document's, within its own tab, and a cross-origin `href` in it is rewritten to the old committed URL. Between the commit and the next answer, messages are dropped. The runtime says `hello` once at document start, and the backend sends the new token again when the load finishes, so the gap closes by then (ADR 0151).
- The token is predictable. A page could send a message carrying the next document's token just before it navigates, and that message would be taken as the next document's. The message still names the page's own tab.
- No page message saves a note. `legacy_composer_submit` is dropped as `retired`: once the in-page composer was gone, only a hostile page could send it, and on Windows and Linux such a page can read the token. A note is saved only from the host (ER-31).
