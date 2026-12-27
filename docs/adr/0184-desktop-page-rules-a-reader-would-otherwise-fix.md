# Desktop page rules a reader would otherwise fix

_Area: front-ends._

The desktop page carried a set of small rules as comments (ADR 0076). Each looks like something a competent reader would simplify, and each brings a bug back when simplified. They are recorded here, grouped by the reason they share. The page is push-driven (ADR 0072): a resource that moves replaces whole objects, and the diff renders only a window of rows, so a component can mount many times and a store written during render loops.

## State that must survive a push, a remount or a render

- **Transient state is keyed on values, not on objects.** A push replaces the GitHub status and an open request with new objects although nothing in them changed. A pending merge confirm is keyed on the PR, its head and its state, and the open-tab dialog on its request key, so a push that changes nothing does not cancel what the reader was doing. Reading the object directly cancelled the confirm on every refresh.
- **A task with no finish time of its own,** such as an agent command, stays in the running pill's done window from the time the page first saw it finished.
- **A request to focus the comment composer is a flag the composer consumes once.** Held in the component, a remount after scrolling would focus again, and focusing scrolls the diff back to the comment. The search bar takes a counter for the reverse reason: it must refocus while already mounted.
- **Asking whether a tab has unseen changes never writes, and marking it seen does nothing when the token is unchanged,** so an effect that marks settles after one pass. A tab never activated shows no unseen mark, since there is no baseline to compare.
- **A show or release of a browser resource runs after the read that asked for it,** because a read can happen while the page renders and a release drops a held value.
- **The diff's scroll position is stored only after scrolling stops,** so scrolling itself writes nothing.

## The command palette

- **A heavy action closes the palette and waits for paint before it runs.** An action that crosses IPC or rebuilds what the page reads held the palette on screen when it ran inside the keypress, and the palette felt stuck. A purely local action closes and runs at once.
- **A letter that runs a row flashes the row first.** The flash confirms which row it hit; closing the palette in the meantime cancels the run, so a pending action never fires into whatever opened next.
- **Submenus are a stack that remembers where the reader was.** Each level keeps its selected row and filter, so ← and Escape return to the same place at any depth.
- **The item list is built only while the palette is open.** Rebuilding the full file list on every push while closed was free work that made actions stutter.

## Window dragging

- **The tab strip's drag handle is an outer wrapper that never scrolls.** WebKit ignores the app-region drag property inside an overflow container, so the inner scroll container and its contents are marked no-drag, and the scroll container shrinks rather than grows so a spacer keeps draggable room when the strip is full. The left padding clears the macOS traffic lights.
- **A tab drag sets transfer data,** because some engines refuse to start a drag without it.

## Toasts

- **A message is written as "Title · detail",** and the card shows the title in bold over a muted detail.
- **An error or warning is not split.** Its text is often a raw command error that must stay copyable as one string.
- **The countdown bar is hidden under reduced motion rather than drawn full,** because a frozen full bar misreports the time left.

## Consequences

- A palette action has to say whether it is heavy; a heavy one marked light brings the stuck palette back.
- A new piece of transient UI state that depends on pushed data is keyed on the fields that matter, or a push resets it.
