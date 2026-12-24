# A browser note is drafted in the host, and its text reaches Rust only on save

_Area: front-ends._

_Supersedes ADR 0128._

_Amends ADR 0151._

A selection in the review page opens a draft, and the reviewer types the note in the annotation strip under the page, in the main webview. The page never sees the text (ADR 0151). The shell keeps the text per tab, outside any component, so a draft survives a page switch. Rust holds only the draft's target in the tab's view state (`crates/er-desktop/src/browser_drafts.rs`). It refuses a draft whose generation and document are not the page's current ones, and drops it when the page moves to another document. The text is sent once, with `save_browser_draft`, so nothing about the note crosses IPC per keystroke. Rust refuses a note that is empty or over 8 KiB. It also refuses one saved after the painted view changed (ADR 0081), and then keeps the draft so the reviewer can return to that view and save. Each draft carries a `client_id` minted in Rust, and it becomes the stored note's id. A v1 add whose id is already stored returns that row instead of writing a second one, so a retried save stores one note.

A page can open a draft by sending a selection, and on Windows and Linux a page-world page can forge one. It cannot save one: Save, Retry and ⌘⏎ live in the main webview, which the page cannot reach. A new selection never replaces an open draft without the reviewer pressing Replace.

A saved note is deleted only from the Comments list, in the main webview. ADR 0128's confirm bar defended a delete that the page could ask for and time. The page draws no pin and cannot ask any more (ADR 0151), so the bar and its timing rules are gone.

The runtime reports the draft's target in `anchor_update` under the reserved id `selection`, with no rect, so the strip can say that the target left the page. The UI writes anchor state only for ids in the markers it sent, so this id is never stored. The host adds one typed message, `scroll_to_marker`, which names the document and a marker id and nothing else.

## Considered Options

- **Keep the text in Rust as it is typed.** A save after a crash could then recover it, but every keystroke would cross IPC, and the reviewer's unsaved words would sit in the backend.
- **Keep the in-page composer.** The page could read and forge the note (ADR 0151).
- **Keep the page's delete ask with a host confirm (ADR 0128).** Nothing in the page draws a pin to ask from.

## Consequences

- Keep, on the Replace prompt, clears the page's outline: the runtime has no message that selects the old target again. The draft keeps its target, and the strip still names it.
- Leaving a page drops its draft but keeps its text, and the strip asks the reviewer to select the target again.
- The note carries no screenshot or evidence yet.
