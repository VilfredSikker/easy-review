# Components

Thin views over the page view (`pageView`) and the resource stores, plus `app.cmd` calls. The tree shows what exists; this file is the traps.

## The diff

[`FlatDiffView.svelte`](FlatDiffView.svelte) owns the diff: windowing, split and unified modes, inline findings and threads, selection and composers. [`DiffView.svelte`](DiffView.svelte) is an 11-line wrapper that forwards `viewModeOverride` to it. Edit `FlatDiffView`.

## Modals

Route every modal through [`ui/ModalShell.svelte`](ui/ModalShell.svelte). It owns escape/backdrop close, focus restore, and `overlay.acquire()`. Acquiring takes a browser lease, which parks the native review-browser pages (no z-index can cover them), and the shell renders the modal's content only once the lease resolves (ADR 0147). A hand-rolled modal leaves a panel the page can sit over and steal clicks from.

The browser pane never creates, hides or destroys a page for a modal. [`BrowserView.svelte`](BrowserView.svelte) attaches its tab's page once and presents the pane's bounds, at most once per frame; the desktop decides what is shown.

## `$effect`

- Track **one dependency** per effect (`open`, `visible`). Read unstable prop callbacks outside the body: `onClose={close}` is fine, `onClose={() => …}` read in the body is not.
- Wrap writes to external stores and overlay acquires in **`untrack()`**. An effect that reads the state it writes depends on its own side effect and reschedules itself: for [`diffFileCollapse.svelte.ts`](../stores/diffFileCollapse.svelte.ts) it wedges Svelte's reactive flush, so chevrons, checkboxes and sticky headers stop updating until remount. The collapse mutators untrack internally so callers need not; `ModalShell` untracks acquire/register for the same reason.
- `onMount`/`onDestroy` for one-time global listeners, `$effect` when dependencies change. Always clean up: `removeEventListener`, `clearInterval`, `clearTimeout`, abort flags, `ResizeObserver.disconnect`.
- Keep non-reactive stacks/maps for modal ids and dismiss callbacks; `$state` only what renders.

## State traps

- `agent_commands` and `agent_log` are the **active tab's**; `background_tasks` is **session-wide, across all tabs**. `AgentOutputCard` reads the first pair, the top bar's `RunningPill` the second.
- **Effort-gated activation**: picking a model that advertises `effort_levels` opens an effort submenu rather than activating it. `set_ai_selection` fires with the chosen `effort`, or immediately when the model has none (`effortChoicesForModel`).
- **Reviewed state is read live from the page view** (`files[].reviewed`, `reviewed_count`), never copied into local state: a click's checkmark is a pending paint the reviewed store drops once the write's `Ack` is held or the write fails (ADR 0072).

## Test seam

Components default to the page view or a resource store and let an explicit prop win, which is how stories and tests inject state — `viewModeOverride` (`FlatDiffView`, else `app.diffViewMode`), `filesOverride` (`FileTree` picker), `pinnedOverride` (`LeftSidebar`), `tabs`/`active` (`TabStrip`). Follow the pattern for a state the resources cannot supply.

## Writes

Mutations go through `app.cmd`, which hands each to the store that routes it to `er_send`, and failures reach the toast, banner and log; what a write changed comes back through the resources (ADR 0072). Raw `invoke` is for the direct commands only. Do not build command names dynamically from user input.
