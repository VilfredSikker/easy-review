# Components

Thin views over the page view (`pageView`) and the resource stores, plus `app.cmd` calls. The tree shows what exists; this file is the traps.

## The diff

[`FlatDiffView.svelte`](FlatDiffView.svelte) owns the diff: windowing, split and unified modes, inline findings and threads, selection and composers. [`DiffView.svelte`](DiffView.svelte) is an 11-line wrapper that forwards `viewModeOverride` to it. Edit `FlatDiffView`.

## Modals

Route every modal through [`ui/ModalShell.svelte`](ui/ModalShell.svelte). It owns escape/backdrop close, focus restore, and `overlay.acquire()`. Acquiring takes a browser lease, which parks the native review-browser pages (no z-index can cover them), and the shell renders the modal's content only once the lease resolves (ADR 0147). A hand-rolled modal leaves a panel the page can sit over and steal clicks from.

The browser pane never creates, hides or destroys a page for a modal. [`BrowserView.svelte`](BrowserView.svelte) attaches its tab's page once and presents the pane's bounds, at most once per frame; the desktop decides what is shown.

## No new `$effect`

`er/no-effect` makes `$effect` a lint error, and its scope in `desktop-ui/eslint.config.js` widens one PR at a time (ADR 0161, ADR 0038). Do not write a new one in a component it does not cover yet. Use what matches the job:

- A value computed from other values is `$derived`.
- A reaction to something the reader or the service did is the event handler or callback: `onAccept` on the resource store, `afterNavigate` on the Navigator.
- Work that needs a DOM node is an attachment (`{@attach}`), which returns its own cleanup.
- An external source that should be live only while read is `createSubscriber`.
- One-time setup and teardown is `onMount`/`onDestroy`.

A site with no other way carries `// eslint-disable-next-line er/no-effect -- <why>` and is listed in the effect ledger in ADR 0161.

The reactive trap the old effects had applies to attachments and `$derived` too: a run that reads the state it writes depends on its own side effect and reschedules itself. Wrap external writes and overlay acquires in **`untrack()`**. For [`diffFileCollapse.svelte.ts`](../stores/diffFileCollapse.svelte.ts) a missed one wedges Svelte's flush, so chevrons, checkboxes and sticky headers stop updating until remount; its mutators untrack internally, and `ModalShell` untracks acquire and register for the same reason. Keep non-reactive stacks and maps for modal ids and dismiss callbacks; `$state` only what renders.

## State traps

- `agent_commands` and `agent_log` are the **active tab's**; `background_tasks` is **session-wide, across all tabs**. `AgentOutputCard` reads the first pair, the top bar's `RunningPill` the second.
- **Effort-gated activation**: picking a model that advertises `effort_levels` opens an effort submenu rather than activating it. `set_ai_selection` fires with the chosen `effort`, or immediately when the model has none (`effortChoicesForModel`).
- **Reviewed state is read live from the page view** (`files[].reviewed`, `reviewed_count`), never copied into local state: a click's checkmark is a pending paint the reviewed store drops once the write's `Ack` is held or the write fails (ADR 0072).

## Test seam

Components default to the page view or a resource store and let an explicit prop win, which is how stories and tests inject state — `viewModeOverride` (`FlatDiffView`, else `app.diffViewMode`), `filesOverride` (`FileTree` picker), `pinnedOverride` (`LeftSidebar`), `tabs`/`active` (`TabStrip`). Follow the pattern for a state the resources cannot supply.

## Writes

Mutations go through `app.cmd`, which hands each to the store that routes it to `er_send`, and failures reach the toast, banner and log; what a write changed comes back through the resources (ADR 0072). Raw `invoke` is for the direct commands only. Do not build command names dynamically from user input.
