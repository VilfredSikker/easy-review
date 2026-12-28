# A global key acts only on what is on screen, and Escape closes one layer at a time

_Area: front-ends._

One window keydown handler serves every page of the desktop, and pages, overlays, popovers and menus each listen on the window too, often for the same letters. Several of them can be open at once. Without an order, one keypress acts in two places, or acts on a page the reader cannot see. The tab keys are not in this handler at all: the native menu owns them (ADR 0125).

## Decision

- **The review keys act only on a review page on screen.** The arena overlay, Repo Home, the Inbox and the Log bind their own keys or none, and the review keys do nothing there, since they would act on a hidden diff.
- **`j` and `k` follow the order drawn.** On the Tour that is the pillar column; elsewhere the file tree's order with its collapsed folders, not the diff's path order. On the Diff page with Hide reviewed on, they also skip the reviewed files the diff no longer draws, though the tree still draws them, and a selected file that was just hidden steps to its nearest drawn neighbour. A reader who presses `j` expects the next row they can see.
- **`r` marks the file under the reading line on the Tour and Diff pages only.** The Overview lists files but reads none, so it has no file under the reading line.
- **Escape closes one layer at a time, in a fixed order:** an open command palette takes it first, then the top modal, the usages popover, the search bar, the diff selection, then the identifier highlight, and only then the page-level layers after them. The global handler owns this order, so the usages popover closes before the highlight it belongs to clears.
- **A popover or menu that needs Escape for itself takes it before the global handler.** The display menu listens in the capture phase and stops the event, so no global Escape binding acts on the same keypress.
- **The usages popover takes only the arrows and Enter,** and ignores them when they are typed into a field, since the search bar can be open beside it, or when the diff is hidden, since they then belong to the page on screen. A jump from the popover closes it first, so the unmount and the scroll flush in one render and the jump lands as a ruler-mark click does. Moving its selection scrolls with `inline: "nearest"`, which keeps the reader's horizontal scroll.

## Consequences

- A new page with a file list must be added to the handler before the review keys reach it.
- A new overlay that wants Escape either takes its place in the global order or listens in the capture phase; one that listens beside it in the bubble phase risks closing two layers with one press.
