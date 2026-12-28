# App-scoped records have one service-level owner

_Area: service-state._

## Context

ADR 0067 gives each repo or worktree its own Workspace actor. `tabs.json` and
`pr-open-cache.json` cover the whole app, so an actor per workspace that saved
them would make every open workspace a writer of the same file.

## Decision

The service creates one `AppRegistry` per process
(`crates/er-service/src/app_registry.rs`) and keeps it in a fixed slot, never
picked from a tab. It owns the tab list, `tabs.json`, the PR open cache and its
file, and the in-memory remote open cache. Every save of either file goes
through it; workspace actors reach it through `WorkspaceDeps` and only read or
send it commands. Per-repo state stays with the Workspace actor. Phase 6's
inbox and project records are app-scoped too and follow the same home.

Its locks cover in-memory changes only: a save snapshots the state under the
lock and writes after releasing it, and port calls run on effect threads.

## The app owner (2026-12-27)

Added with the quality pass (2026-12-27).

The app owner is the one writer of the sidebar's resources and of the metadata, PR and GitHub status caches, and the desktop is push-driven from the versions it stamps (ADR 0072). Its fetches run on their own threads and overlap with user actions, so it settles some races and staleness questions a reader would otherwise have to rediscover.

- **Every key draws its version from one counter.** A project removed and added again under the same id never repeats a version a reader already holds.
- **A publish holds a lock while it builds,** so two publishes cannot stamp out of order, and a key's version moves only when the value built for it differs from the last one published.
- **A status fetch takes a ticket when it starts, and a stored status is replaced only by a fetch that started later.** Without it, a background fetch that began before a PR action and ended after it put the pre-action state back on the card. Tickets number fetches within the process and are never saved. A new cache the owner writes should take the same shape, or it brings back the old state flashing onto a card.
- **A failed remote keeps its cached PRs.** Stale is better than gone.
- **Freshness fails open.** An unparseable `last_updated`, or a clock that reads zero, counts as stale and fetches.
- **A status file the store cannot read, an older version included, loads as empty.** Showing an old record with empty fields ("0 commits") or failing startup would both be worse than one cold fetch.
- **The launch prune runs only against known projects.** The PR open cache and the status cache are saved and read back at the next launch, and would otherwise grow with every PR ever opened, so the desktop prunes each at launch to every project's saved PRs plus its most recent ones. With no known project the prune is skipped: an empty keep-set would wipe valid caches whenever the projects record is missing or damaged, so a damaged record costs a larger file for one launch rather than a cold sidebar. Each cache is pruned against its own keep-set, in its own key space; the status cache keeps the casing of the URL a PR was opened with, so its keep-set is built lowercase and its prune folds case before comparing.

## The app registry (2026-12-27)

Added with the quality pass (2026-12-27).

- **A tab change that applied is published even when its save fails.** The list in memory already holds it and the next save writes it; the failure goes out as `CommandFailed`. Holding the change back until a later save let a retry close nothing or open a duplicate tab. `tabs.json` can therefore lag memory after a failed save, until the next one succeeds.
- **Saves take a turn lock and read the state inside their turn,** so saves land in order and the last one always writes the newest list.
- **A remote PR's diff is cached with the head it was fetched at, and only when the head did not move during the fetch.** A head read before and after the fetch that disagree leave the entry without a head, so it cannot pass as current.

## Consequences

- The tab record lives in the shared crates, which must not name the desktop's
  browser fields (ADR 0068). `TabDescriptor` keeps keys it does not own in a
  flattened map, and the desktop reads and writes its browser URL and layout
  there. A key the shared record does not know now survives its load and
  save, and so a save from the registry; the desktop's flag-off save, gone
  since phase 5, rebuilt each descriptor from its tab and dropped such a key. The saved file's
  key order can differ from older builds.
- Tab commands name a tab by its `TabKey`; a position travels only where the
  command needs one, as the reorder target.
- A workspace actor's key is `workspace_key` of the tab's identity: its local
  root, or `remote:<owner/repo>` for a remote PR. It never reads the project
  list, so a tab cannot drift to another actor.
- The inbox, the projects record, the PR cache and the GitHub status cache
  followed this home. They live in er-service's `app_records` module with
  the owner that publishes the sidebar's resources from them
  (`crates/er-service/src/app_records/app_owner.rs`). The desktop builds that
  owner, a second app-scoped owner beside `AppRegistry`. In its process it
  is the one writer of the projects record and the one saver of the inbox:
  the record's writers are private to the crate, and the desktop calls the
  owner's methods. Across processes, MCP's pin tools write the record
  through er-service's `pin_pr_for_mcp`, and the store's scope lock orders
  the writers. The desktop's three store kinds (the inbox, the PR cache and
  the GitHub status cache) register through `register_desktop_kinds`, which
  only the desktop's composition calls, so the TUI and MCP registries leave
  them out.
- **The remote PR open cache is memory only.** `crates/er-service/src/app_records/remote_pr_open_cache.rs` holds the inputs of a remote-only PR open (diff, metadata, commits) for the hover prefetch and re-fetches on every start, because freshness matters more than persistence there. It keeps 12 entries, evicts by a strictly increasing tick (wall-clock milliseconds would tie), skips a diff over 20 MB, and a prefetch claim is a plain set that an open polls every 50 ms rather than a condvar. An entry's `RemotePrOpenEntry.head_oid` is the staleness baseline of the tab it opens: without it, a head that advanced after the open never lights the stale pill.
