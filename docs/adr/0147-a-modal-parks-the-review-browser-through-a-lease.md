# A modal parks the review browser's pages through a lease

_Area: front-ends._
_Amends ADR 0120._

The review browser's pages are native child webviews drawn above the shell's HTML, so no modal can paint over them. ADR 0120 closed every child when a modal opened and opened new ones after it, which lost typed text, scroll and history, and sometimes left the pane blank. Now one presentation owner in the desktop (`crates/er-desktop/src/browser_presentation.rs`) decides where every child is and whether it takes input. Each modal takes a lease. While any lease is held, every child is parked: hidden, shrunk to one point and made to give up keyboard focus, so it takes no click or key but keeps its document. When the last lease is released, only the selected tab's page comes back, at the bounds the pane last presented. A tab switch or a hidden pane parks a child too. On macOS nothing closes a child but its tab closing; Windows and Linux also close it under a lease (below).

## Choices that would surprise a reader

- **A lease resolves only after the owner has parked every child, and a modal renders its content only then.** Before that, a page could still take a click meant for the modal.
- **The owner applies at most once per main-thread turn, and the pane presents at most once per animation frame.** A release followed at once by an acquire, as when the command palette opens the arena launcher, then moves no page in between.
- **Each present carries a sequence number**, and an older one that arrives late is dropped, so a stale "show" cannot bring back a page the pane has since hidden.
- **Showing a page does not give it focus.** Parking moves first responder to the window and then to the shell; showing leaves it there, so a tab switch or a closed modal never sends keys into the page.
- **A newly selected tab takes the pane's last bounds**, and the pane's next present corrects them, so a tab switch shows the page at once rather than waiting a frame.
- **A reload of the shell drops every lease and restarts the present sequence.** The leases and sequence numbers belong to the shell page that sent them; one held at a reload would otherwise park every page until the app restarts.
- **The park is pending the parking proof's run on a Mac.** It takes the hide-and-give-up-focus variant, the one the later proofs build on. If the run picks hide-only or detach, only the native park changes; if every variant fails, this decision goes back to the owner.
- **Windows and Linux keep the teardown.** Parking is proven only for WebKit on macOS, so there a lease closes each child as ADR 0120 did, and the release reopens the selected tab's page at its last URL under a new generation. The pane says that pages are not kept across dialogs.

## Considered Options

- **Keep the teardown everywhere.** It needs no native code, but it loses typed text, scroll and history on every modal, and the rebuild sometimes left the pane blank.
- **Open the browser in its own window (option C).** The shell's modals could no longer overlap the page. It was held in reserve: on one screen the reviewer loses the side-by-side split, the window needs its own shell document and event routing, and parking does not go away, since that window still hides all but one tab's page and its own modals overlap it. It comes back to the owner if the parking proof fails.
