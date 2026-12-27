# The flat diff is one pixel-windowed list whose geometry is the one scroll truth, and its render model is cached per file

_Area: front-ends._

The desktop diff draws every file of a change in one scrolling column. A change can hold thousands of files and hundreds of thousands of lines; files arrive as lazy stubs and are fetched on demand (ADR 0072); syntax colour comes later from a worker (ADR 0014); and cards, the comment composer and side-by-side documents sit between rows. Each fresh read of the diff hands the page new file objects, so nothing can be cached by identity. The reasons the column stays fast and steady lived in some two hundred lines of comments.

## Decision

### One geometry

- **Every height lives in one geometry, and everything that maps scroll to rows reads only it.** Row offsets, the composer's reserved band and a side-by-side document's extra height are all in it; the virtual window, scroll mapping, ruler marks and jump-to-row read nothing else. Space that is only for looks, such as the empty screen below the last row, goes into the scroll height and never into the geometry, so it cannot shift a computed offset.
- **The window is measured in pixels, not rows,** about one and a half viewports beyond each edge. A row count cannot keep ahead of a momentum flick, which jumps many rows a frame and shows the spacer as a blank gap.
- **A measured height is dropped when the width it was measured at changes.** Word wrap, a resize, the gutter (line numbers on or off) and side by side (ADR 0029) all change row and card widths under the same row identities. The first width applies at once; later ones wait for paint, so collapsing a panel reuses the previous wrap-width cache instead of measuring twice.
- **The comment composer takes real space below its last selected line,** so the lines being commented on stay visible and the rows after them move down. The band stays reserved when the card has to render elsewhere: positioned absolutely while its anchor row is outside the window, or docked to the viewport when the selection has no row, as in a compacted file or a stub.

### Work follows the window

- **Lazy files are fetched ahead of the window in the scroll direction,** with a look-ahead that grows with scroll speed and is clamped. It requests content only and never renders rows ahead. One request carries a bounded number of files, so the backend holds its lock briefly. A file that comes back still lazy (binary, mode-only, a rename without content) is remembered and not asked for again until the view changes, which stops a request loop.
- **Highlighting keys are terminal.** A span key is path, per-file cache key and theme (ADR 0013). Once cached spans are applied and cannot improve, the key is done, so a file with a line that cannot be coloured does not keep the worker busy; a real change of content or theme makes a new key.
- **Line attribution is asked for the window's files only.** Each file costs one `git blame`, and a long diff scrolled past once should not blame every file in it.
- **Reference highlight and search share one pipeline and one jump (ADR 0173).** Matches are collected over the whole diff, collapsed files included, so the usages popover is complete, and capped, so a one-letter query over a huge diff cannot build an unbounded list. Every entry point goes through one jump that centres the row and flashes it, retrying for a few frames until the newly windowed row exists, so the flash is part of the jump and not a race.
- **A new diff context resets what belonged to the old one.** A new tab, branch, PR or mode resets collapse state, scroll position, the dead-stub memo, applied spans and the reference highlight, whose marks would otherwise carry into the next diff.
- **The Tour orders and folds by the tour.** Files follow the pillar sequence so each pillar's files are contiguous under its header. A file collapses once, when it turns reviewed or is already reviewed as the Tour starts, so a reviewer who expands it again is not fought.

### The render model is cached per file

- **Blocks are cached by path, with an inner key of the per-file content hash and every render input** (view mode, wrap width, previews, visibility, expanded lines), so a stale block is never returned. Entries are pruned against the last few file lists, so switching back to a recent one is still a hit.
- **A block's key carries a fingerprint of that file's own threads and findings,** not the global annotation version, so a comment on one file does not rebuild every other.
- **An optimistic comment is inserted where the confirming read will put it,** in the backend's kind order and append order within a kind, so the fingerprint is the same from the optimistic paint to the confirm and the confirm is a cache hit.
- **Reviewed counts are read live by the row and never stored in it,** and a rename's source belongs to the row rather than to reviewed state, so ticking a file stays a cache hit.

### The rulers

- **The file rulers are a strip beside the code, not an overlay on it.** As overlays their ticks covered line numbers and code, and the sticky file header covered ticks and popover. The strip is a sibling of the Tour rail rather than its child, because the rail scrolls and clips, and it is the popover's positioned box, so a short column cannot push the popover past its edges. Narrow windows hide it.
- **The ruler's popover opens on hover or keyboard focus, not on the focus a click leaves behind,** which would pin the list over the diff after the pointer left. Its rows are built only while it can be open, so a large diff keeps no thousands of hidden nodes.
- **Ticks shrink their gap to fit, and past that neighbouring files share a tick.** A shared tick shows the most important state among its files: current, then annotated, then plain, and reviewed only when all are.

## Consequences

- A feature that adds height between rows must put it in the geometry, or scrolling, jumps and the rulers disagree with what is drawn. A feature that changes a row's width must drop measured heights.
- A new input to a block's rows must join the block key, or the cache returns rows built without it.
