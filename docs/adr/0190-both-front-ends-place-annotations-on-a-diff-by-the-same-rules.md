# Both front ends place annotations on a diff by the same rules

_Area: front-ends._

## Context

The TUI and the desktop draw the same threads and findings over the same diffs. Those diffs may be folded, and may not be the diff the review was made against. A placement rule that differs between them shows the same review's comment in one front end and loses it in the other.

## Decision

- **A comment is matched to a hunk by the line span in the hunk's header, not by the lines visible in it.** Full-file context is fetched and then folded, so the visible lines are far fewer than the span, and a comment after a fold would vanish. The match is one engine rule both front ends read.
- **A finding is matched by hunk index only in the Branch view.** That is the diff the review was generated against, so its hunk numbers mean the same hunks. In every other view the hunks are numbered differently, and a finding is matched by its line.
- **A line present as both a deletion and an addition shows its comment once,** on the added side.
- **Split rows pair a run of deletions with the run of additions after it, by index.** A context or fold line fills both sides. The TUI builds its split rows the same way `desktop-ui/src/lib/splitRows.ts` does, so a comment lands on the same row in both.
- **The TUI's diff pane writes every visible row.** Ratatui keeps the previous frame's cells wherever a widget writes nothing, so the pane pads to the visible height and slices to the visible rows itself, rather than relying on paragraph scrolling, and no row keeps stale text. This one has no desktop twin.

## Consequences

A change to any shared rule here has to be made in both front ends in the same change, and both sites carry a pointer to this ADR.
