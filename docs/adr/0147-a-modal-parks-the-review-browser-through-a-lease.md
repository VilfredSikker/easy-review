# A modal parks the review browser's pages through a lease

_Area: front-ends._
_Amends ADR 0120._

The review browser's pages are native child webviews drawn above the shell's HTML, so no modal can paint over them. ADR 0120 closed every child when a modal opened and opened new ones after it, which lost typed text, scroll and history, and sometimes left the pane blank. Now one presentation owner in the desktop (`crates/er-desktop/src/browser_presentation.rs`) decides where every child is and whether it takes input. Each modal takes a lease. While any lease is held, every child is parked: hidden, shrunk to one point and made to give up keyboard focus, so it takes no click or key but keeps its document. When the last lease is released, only the selected tab's page comes back, at the bounds the pane last presented. A tab switch or a hidden pane parks a child too; nothing closes it but its tab closing.

## Choices that would surprise a reader

- **A lease resolves only after the owner has parked every child, and a modal renders its content only then.** Before that, a page could still take a click meant for the modal.
- **The owner applies at most once per main-thread turn, and the pane presents at most once per animation frame.** A release followed at once by an acquire, as when the command palette opens the arena launcher, then moves no page in between.
- **Each present carries a sequence number**, and an older one that arrives late is dropped, so a stale "show" cannot bring back a page the pane has since hidden.
- **Showing a page does not give it focus.** Parking moves first responder to the window and then to the shell; showing leaves it there, so a tab switch or a closed modal never sends keys into the page.
- **A newly selected tab takes the pane's last bounds**, and the pane's next present corrects them, so a tab switch shows the page at once rather than waiting a frame.

## Considered Options

- **Parking variant.** The parking proof has three variants: hide only, hide and give up focus, and detach from the window. This takes hide and give up focus, the one the later proofs build on. If the run on a Mac picks another, only the native park changes.
- **Windows and Linux.** Parking is proven only for WebKit on macOS. On the other platforms a lease closes each child as ADR 0120 did, and the release reopens the selected tab's page at its last URL under a new generation; the pane says that pages are not kept across dialogs.
