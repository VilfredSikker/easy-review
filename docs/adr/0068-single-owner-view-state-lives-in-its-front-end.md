# Single-owner view state lives in its front end

_Area: service-state._

_Supersedes ADR 0006._

_Amended by ADR 0161: the URL owns where the desktop window is, and the registry's active tab mirrors it._

## Context

ADR 0006 made the engine state model the contract between the TUI and the
desktop, and kept fields only one front end reads on purpose. Phase 4 moves
domain state behind the Workspace actor (ADR 0067). Fields that only the
desktop reads would ride along into the service, which has no use for them.

## Decision

View state with one front-end owner lives in that front end. The desktop's
per-tab review browser (URL, layout, split ratio, annotate mode, tooltips) and
its panel visibility left `TabState` and `App` for
`crates/er-desktop/src/view_state.rs`. desktop-ui's store accessors, command
names and snapshot payload did not change. D20 kept the TUI layout widths,
selection, cursor and scroll in the engine until phase 5b; they now live in
er-tui's `TuiView` (ADR 0073), and er-core keeps only the `navigation`
functions. The App left in P77, so the engine has no front-end state model:
state both front ends read is the service's published sections (ADR 0071).

**Browser state is keyed on a tab key.** Each tab carries a `TabKey`, a
process-local number given when the tab is built and never saved. The app
registry issues the key, so the registry, the loaded content and the view
state name a tab by one key. The type
lives in er-service, so the desktop and the service name the same key.

**`tabs.json` is unchanged.** Save copies each tab's URL and layout from the view
state into its descriptor; restore copies them onto the rebuilt tab's new key.
Split ratio, annotate mode, tooltips and panels stay in memory, as before.

## Considered Options

- **Key on the tab's descriptor** (repo root, kind, branch or PR). Two open tabs
  can share one: a new tab (Cmd-T, the tab strip "+") opens a Working tab on the
  active repo, and nothing dedupes it. Both would show and save one URL.
- **Descriptor plus an occurrence number.** Close and reorder would have to
  shift the map, which spreads view-state code into the tab-list commands.
- **Let duplicate tabs share.** A visible change: a new tab would open showing
  its neighbour's page.

## Consequences

- The view lock (`ViewStateHandle`) is a leaf: nothing else is locked while
  it is held, and it is released before a snapshot build takes it again.
- Source-scan tests keep the six fields out of every other crate, and
  keep the view-state module from writing to disk.
- Selection and navigation live in desktop-ui (P57,
  ADDENDUM-06's A10). The selected file and hunk are page state, and
  `select_file`, `next_file`, `prev_file`, `next_hunk`, `prev_hunk` and
  `jump_to_unreviewed` run as functions over `diff(tab)` and `reviewed(tab)`
  (`desktop-ui/src/lib/navigation.ts`), so a key press makes no IPC call. This
  moved the desktop's copy ahead of D20's phase 5b, because the App left
  er-desktop in phase 5. er-core's `navigation` functions stay for the TUI,
  and one fixture (`crates/er-core/tests/fixtures/navigation_cases.json`)
  holds both to the same answers, so the two cannot drift.
- The TUI's view state lives in er-tui (ADR 0073).
  Per tab key, `TuiView` holds what the App's `TabState` held for the TUI:
  selection, cursor, scroll, panel, layers, filter, layout widths and the
  comment draft. `session.json` stays the TUI's file in the tab's bucket.
  The TUI saves it from the `TuiView` and restores it on the same branch diff
  hash, with the draft's client id, so a session the old TUI saved restores.
  The service never reads it.

## Choices that would surprise a reader

- **The `panels` resource is only the backend's mirror of the page's toggles.** The page paints its panels from its own state; the backend copy must not drive them.

## A restored session keeps every target its draft was written against (2026-12-27)

Added with the quality pass (2026-12-27).

`session.json` holds a TUI tab's view state and its comment draft, and is restored only onto the branch diff hash it was saved on; a session from another diff is ignored rather than selecting a moved file. It can be restored into a different view from the one it was saved in. A draft is only worth restoring if it posts where it would have posted before the restart, so the session keeps each target the draft was aimed at.

- **A review draft stays a review draft.** It is saved as its own draft type, so a restore never posts a pending-review comment as a single comment.
- **A finding reply keeps its finding.** Without it a restored reply to a finding would post as a public line comment.
- **A reply keeps the comment it answers, and an edit the comment it edits.** Without them a reply would post as a new thread and an edit as a new comment.
- **A range keeps its side and end line,** so a restored comment covers the lines it was written on.
- **A GitHub post keeps its client id,** so a retry after the restart reuses the first post instead of making a second copy.
- **The draft comes back at once; the position waits for its view.** A session saved in another view asks for that view and applies the position once the switch lands; a view the tab can no longer switch to gets the filters alone. A History position comes back by its saved place, since the content does not hold History's diff to check it against.
- **Filters restore in one order:** a saved filter replaces `--filter`, then the filter history, and the unreviewed-only toggle comes last.

Each new kind of draft target is a new optional field on the session, defaulted, so an older session still restores.
