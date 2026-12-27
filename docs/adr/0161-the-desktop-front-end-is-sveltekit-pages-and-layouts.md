# The desktop front end is SvelteKit pages and layouts, and the URL is the navigation state

_Area: front-ends._

_Amends ADRs 0025, 0038, 0068, 0072, 0116, 0135 and 0154._

## Context

desktop-ui was one `App` component that chose what to draw from `app.mainView`
and a review page held in a store (`MainViewMode`, `ReviewPageSwitch` and
`ReviewPageMemory`, in the review page store). Where the
reader was lived in three places, the front end's view mode, the review page
and the engine's diff mode, and every bug of the #1260 and #1262 kind was two
of them disagreeing for a frame. Every page also read through one composite
store, so the Overview fetched what the Diff needed. The owner asked for each
page to be its own, fetching only its own data, with the URL as the source of
truth, as few `$effect`s as possible and no global stores.

## Decision

**SvelteKit 3 in single-page mode, with the pathname router.** The kit
builds with `adapter-static` into `dist` with an `index.html` fallback and
absolute asset paths. The root `+layout.ts` holds only `export const ssr =
false;`. The hash router was rejected because SvelteKit refuses page options
under it (`router_hash_page_options`), so it cannot carry `ssr = false`. The
main window opens `WebviewUrl::App("")` (`crates/er-desktop/src/main.rs`), and
a reload on a deep path works because Tauri's asset resolver falls back to
`index.html`, whose CSP hashes apply to the fallback. TypeScript moves to 6.0,
which SvelteKit 3 requires. `$lib` stays our own Vite alias plus tsconfig
`paths`, because SvelteKit 3 no longer generates it and deprecates its `alias`
option. The build fails on any SvelteKit or Svelte warning (a message with a
`svelte.dev/e/` code). Storybook, the browser harnesses and the screenshot
scripts load a config without the kit plugin (`desktop-ui/vite.base.ts`).

**The URL owns where this window is**: the area, the tab or project, the page
and the page's params. A Tab is named in a Route by its Tab key (`pr/[tab]`,
for every tab kind), a project by its id, a file by `?file=`, a pillar by
`?pillar=`. Tab keys are session-scoped, so a URL survives a reload and not
a restart, and the app always starts at `/`, which resolves to the active
tab's last page or `/welcome`. The view mode, the review page store and the
settings and Repo Home targets are deleted rather than kept beside the URL.

**History is the Navigator's choice, and Esc is not Back.** Tab switches,
review page switches and entering an area push; file, pillar, range and
settings-section changes, redirects and the follower's corrections replace.
Esc and the Back buttons in Repo Home, Settings, Inbox, Log, Export and Agent
output return to where the reader entered the area, not to the previous
history entry, which keeps today's meaning however many page switches were
pushed inside the area. One Navigator, built in the root layout and handed
down by context, is the only caller of `goto` and `preloadCode`. The last page
is remembered per tab identity (repo, kind and PR or branch), not per Tab key,
so a reopened or replaced PR tab comes back to its page.

**A page param is applied once, then the reader's scroll wins.** `?file=` and
`?pillar=` are written by a tree or rail click and applied by the list that
draws them. A list remembers the last value it acted on for each tab, so Back
to a URL whose value it already applied keeps the scroll the reader left, and a
reload, where nothing is remembered, lands on the value. The Overview's pillar
links are a fresh request, so following one forgets the Tour list's pillar;
a visit to the Overview alone does not, so Back past it keeps the Tour's
scroll. A target the list does not have is dropped, because kept it would fire
on a later diff the reader never asked it of.

**The registry's active tab mirrors the URL, and a route follower keeps the
two in step.** The service still needs `active`: it is saved in `tabs.json`
for restart, the native menu changes it in Rust
(`crates/er-desktop/src/tab_menu.rs`), and the service closes and replaces
tabs itself (`crates/er-desktop/src/tabs/follow.rs`, `ReplaceTab` in
`crates/er-service/src/app_registry.rs`). So there are two writers. After
every navigation the follower validates the route, sends `select_tab` when the
URL's tab is not active, and resolves `/`. When a new `tabs` value is
accepted, it follows the service: a gone tab is replaced, silently, with the
active tab's last page; an active tab that moved is pushed to; a non-tab route
(Settings, Inbox, Repo Home) stays where it is. A tab the reader picks there
from the tab strip, or a sidebar PR or branch from the Inbox or Repo Home
(Settings hides the sidebar), is a navigation to that tab. Repo Home has no
active tab: the strip marks none and the PR's top bar is not drawn, so a click
on the active tab's strip entry or sidebar row leaves for that tab's last page
and sends no command. A PR or branch opened from Repo Home is a navigation to
the tab it opens, so Repo Home stays put only on a `tabs` change it did not
ask for. While its own `select_tab` is in
flight it ignores any other `active`, so a stale push cannot bounce the URL.
A URL the reader asked for that names a closed tab or a removed project is
replaced with `/` and a toast. Opening a tab needs no key from the `Ack`:
every open path ends in a `tabs` push whose `active` is the new tab, and the
follower navigates to it. The follower is two callbacks, `afterNavigate` and
the store's accept hook, not an `$effect`.

**Layouts own what pages share; a page holds only its own resource keys.**
The root layout creates one backend (resource store, client, command router,
toasts, log sink) in its script and stops it on destroy. No `load` function
touches it: a load reruns on invalidation, on HMR and on preload, and page
data is push-driven (ADR 0072), so a load could not keep it fresh. The tab
layout holds the tab's PR and PR status; the review layout under it keeps the
Diff list and the Tour list mounted after their first visit and hides the one
not shown. A hidden list reads through a list gate (`ListGate`; not
CONTEXT's confidence **Gate**) that returns its last values and subscribes to
nothing, so a hidden list holds no keys and a switch back costs no fetch. The
Overview is an ordinary page that unmounts; its scroll comes back from
per-tab scroll memory on re-entry and from a route `snapshot` on Back,
Forward and reload. Leaving the review pages unmounts both lists. Each
list's own state (scroll, collapsed files, selection, search highlight,
finding filters) is kept by name in a diff-list registry the app layout owns,
so it outlives that unmount as the old module stores did; the registry's
active diff, the list shown now, is what keys, the palette and jumps from
other pages act on.

Two of the per-list stores are written from inside the list's own reactive
reads, and each does it under `untrack`. Every collapse mutator in
`desktop-ui/src/lib/stores/diffFileCollapse.svelte.ts` reads the collapsed
set (as a no-op guard, or to clone it) before writing it; called from a
`$derived` or an effect without `untrack`, that read-then-write makes the
caller depend on the state it is mutating, which reschedules it and can wedge
the flush until a remount (chevrons, checkboxes and sticky headers stop
updating). Guarding once in the store makes every mutator safe whatever its
caller, instead of each call site having to remember. The line-commit store
(`desktop-ui/src/lib/stores/lineCommits.svelte.ts`) is asked from the virtual
window, so its bookkeeping is plain, not reactive: reactive, the window would
depend on its own writes. A failed request is not retried for the same
content, because the window asks again on every scroll. A reply counts only
for the newest content key asked for its path: replies finish in any order,
and an older one landing last would replace the current result with nothing
left to ask again, so it is dropped. The newest key is recorded before the
early returns, so a file that changes and changes back moves it back too, and
a superseded request is not marked failed, because the file may come back to
that content.

The tab layout fills the app frame's banner row and right-hand panel through
shell slots (`desktop-ui/src/lib/components/shell/shellSlots.svelte.ts`),
because those sit outside its own markup. What it puts there renders in the
root layout's component tree, so it cannot read the tab layout's context: a
banner or panel that needs the tab's data takes it from the root layout's
context or moves into the tab layout's markup. State that must outlive one
tab layout mount lives in the root layout too. The Tour normaliser's record
of the tabs it has seen is one: the tab layout unmounts on every Settings,
Inbox or Welcome round trip, and a fresh record would take a tab the reader
left in Tour for one first seen there.

**Reading a key holds it, and a released key lingers 30 s.** A read in a
template or `$derived` shows the key through `createSubscriber`. When the last
reader goes, the key is unshown and its value kept for 30 s. A re-show inside
that window paints the held value and in the same moment checks its version,
refetching only if it moved. Code outside a reactive context reads a key a
layout already holds, or awaits a load.

**Tour is a page of the front end.** It is drawn over the tab's diff and the
tour in its annotations, and the desktop never sends `set_mode "tour"`. A tab
found in the engine's Tour mode gets one normalising `set_mode` on first
sight: a PR tour to the PR diff, otherwise to the branch. The Tour page works
on Branch or PR diff; from Unstaged, Staged or History it offers one button
that switches the source and stays on the Tour. With Tour switched off in
Settings there is no Tour link, palette item or key, and a Tour URL shows a
"Tour is off" state rather than redirecting, because the URL is honest. The
engine's Tour mode and `tour_is_pr` are unchanged for the TUI.

**Navigation in the URL, preference in localStorage, session choice in a
layout-owned object.** No filter goes in the URL. The right panel's kind
filter is a reading preference. The severity filter is session-only on
purpose, because a remembered filter would hide findings in a review it was
never set for (`desktop-ui/src/lib/components/rpanel/panelFilters.svelte.ts`).
The AI-finding and comment-author filters are session choices. None of them
is where the reader is. The diff source (Branch, PR diff, Unstaged, Staged,
History) also stays out of the URL: it is the shape of the tab's data, kept as
the engine's per-tab mode.

**Loads and links are fenced.** Preloading data and code is off on `<body>`
in `desktop-ui/src/app.html`, and `invalidate`, `invalidateAll`,
`refreshAll`, `preloadData` and `goto` with `invalidateAll` are lint errors,
so no load or hover runs code nobody asked for. `src/lib` imports nothing
from `$app/*`: `$app/navigation` is imported only by the root layout, which
builds the Navigator, and `$app/state` only by route files. That keeps
`src/lib` runnable under bun, the Vite harnesses and Storybook without the
kit's runtime.

**`$effect` is a lint error, and module state in `src/lib` is a lint
error.** `er/no-effect` and `er/no-module-state` (module `$state`,
`$effect.root`, exported instances) start on the new route, navigation,
backend and Repo Home code and widen one PR at a time (ADR 0038). Each kept
`$effect` carries a scoped disable with its reason and is listed in the
ledger below.

## The boot log is the one module-state exemption

The console and window error wrappers must catch what is thrown before any
layout exists, so the in-app dev log cannot wait for the backend's context.
The client hook (`desktop-ui/src/hooks.client.ts`) installs a bounded buffer
of 200 entries that writes to the plugin log at once; the root layout attaches
the backend's log to it, which drains the buffer and forwards from then on.
The buffer is held in one plain module variable in
`desktop-ui/src/lib/devlog/bootLog.ts`, which `er/no-module-state` covers and
does not flag, because it is not reactive state. The alternative was losing
errors thrown before the first mount.

## The effect ledger

When this was decided, desktop-ui's `src` held 174 `$effect` and
`$effect.pre` sites outside tests, 35 of them in `FlatDiffView.svelte`, and 15
`$effect.root`s in 14 files. The target is 34 or fewer, and a count test holds
the ledger exactly. A site stays only when nothing else can do its job:

- **FlatDiffView, geometry (12):** height pruning and reset when wrap, gutter
  or the side path change, holding the top row, and the preview caches. Each
  needs the last run's measurements and runs after DOM measurement; a
  `$derived` cannot write measurements, and an attachment would rerun on
  unrelated reads of the whole list.
- **FlatDiffView, after layout (2):** scroll restore, which also takes a
  pending `?file=` and the tab-switch restore, and composer auto-scroll. Both
  react to the row model having laid out, not to an element mounting.
- **FlatDiffView, the virtual window (4):** blame, lazy stubs, the highlight
  queue and search loads, driven by the scroll window, with cancellation.
- **FlatDiffView, worker sync (2):** the span overlay and highlight-cache
  eviction on a snapshot or theme change, an imperative sync with the
  highlighter worker.
- **FlatDiffView, wrap columns after paint (1).**
- **BrowserView, native webview sync (6):** open, annotate mode, markers,
  reveal, present (which also applies the conceal prop) and bounds. The child
  webview is not a DOM element, so an attachment does not apply.
- **BrowserView, timeouts (2):** the popup notice and the 30 s loading
  timeout, kept only while the start has more than one source.
- **Terminal (1):** the xterm theme, an imperative third-party sync.
- **ArenaLauncher (1):** the debounced estimate.
- **ArenaRunningPanel (1):** the child's completion callback when the status
  turns complete.
- **Spare (2 at most):** a site the effect sweep cannot remove is added here
  with its reason, in the PR that keeps it.

The route follower, `select_tab`, the repo setup check, the Tour normaliser,
the browser conceal and the reference-popover close are not effects: they are
navigation and accept callbacks, a prop and an `{#if}`.

## What the spike measured

The spike (#1267) hosted today's `App` under SvelteKit and drew Tour and Diff
as two routes over two gated lists, on a 200-file, 10,000-line fixture in
headless Chromium, against a staging `dist` built on the same machine:

- Tour↔Diff after the first visit, over 20 keypresses: 0 fetches of diff,
  hunks or annotations, 0 `set_diff_mode`, each list mounted once, the hidden
  list holding 0 keys; p95 keypress to first visible row 24.9 ms, at most 2
  frames, no long task over 50 ms. Without the gate p95 was 14 ms: the gate
  costs one re-derive on reveal, the price of a hidden list holding nothing.
- First Tour paint about 225 ms against staging's first Diff paint of about
  390 ms. Navigation start to TabStrip within +0.4% of staging. Tab switch p95
  median 78.7 ms against 78.8 ms, one round of four +13.3%.
- Startup JS +27.9 KB gzip against a +25 KB cap: about 23 KB is SvelteKit's
  router and the rest is per-file overhead across 21 preloaded chunks. The
  owner accepted the miss; in Tauri the assets come from the binary, not over
  a network, so gzip is a proxy.
- The owner tried the spike on a Mac, saw Overview, Tour and Diff work, and
  accepted it.

It also found an ordering assumption: route modules load after the hook's
imports start fetching, so the Overview default could see data before `App`
registered it. Anything that relied on "the app mounts in the same task as the
store imports" has to be found and fixed the same way.

**The perf gate.** The deterministic counters (no refetch, no `set_mode`,
mount counts, keys held per page) are a required check. The timings are
printed in CI and enforced locally against fixed constants, because shared
runners make absolute timings flaky; loosening a constant amends this ADR.

## Considered Options

- **Our own router over the same `src/routes/` tree.** Built from
  `import.meta.glob`, a `popstate` subscriber and `history.pushState`, with
  the same file names, URL rules, Navigator and follower. It would save the
  router's ~23 KB but not the real cost, turning the diff view's singletons
  into per-list state, which any router needs. It stays the fallback if
  SvelteKit fails later; only what reads the URL would change.
- **The hash router.** Works without the Rust change, but cannot carry
  `ssr = false`.
- **Keep the last tab's lists mounted app-wide.** Instant return from Log or
  Settings, at the cost of holding every list's keys while the reader is
  elsewhere. A 30 s linger with a version check gives most of the speed and
  none of the fetching.
- **Let the URL own the tab and drop `active`.** The native menu, restart and
  the service's own closes all need a service-side active tab, so the URL
  cannot be the only writer.

## Consequences

- A stale view now also points at a writer the follower did not see. A tab
  change the service makes reaches the URL only through an accepted `tabs`
  value.
- On the desktop, a Tour now computes local-branch divergence, uses the PR
  head for promote suggestions on a PR tour, follows the source toggle, and
  blames lines in the source mode, because it no longer runs in the engine's
  Tour mode.
- The backend part of #1260 (`still_asked` while a mode switch is in flight)
  stays, because the source toggle still sends `set_mode`. The front-end
  waits that #1260 and #1262 added are deleted with the review page store.
- Each singleton that becomes per-list or context state takes its stories,
  harnesses and module mocks with it in the same PR.
