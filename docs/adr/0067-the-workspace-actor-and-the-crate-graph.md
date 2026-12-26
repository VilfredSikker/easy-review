# The Workspace actor and the crate graph

_Area: service-state._

_Amended by ADR 0098: an agent's argv and run staging now belong to er-agent._

_Amends ADR 0015._

## Context

The desktop's open commands resolve a PR, fetch its state through `gh`, and
place a tab while holding `Arc<Mutex<App>>`. That lock is the one every
snapshot and every other command needs, so a slow `gh` call on one PR stalls
the whole UI. The TUI does the same work through its own code path, so the two
front ends drift.

Phase 4 fixes both: the work moves into `er-service`, which both front ends
call, and `er-service` owns the state for one repository. P38 added the crate
skeleton; P40 builds the actor inside it.

## Decision

**One actor per repo/worktree.** `WorkspaceHandle` carries a command sender, a
subscriber list and the published view. The actor thread owns the state and
processes one message at a time.

**Commands carry every parameter the effect needs.** `OpenTarget` names a PR
URL, an owner/repo/number, or a project id, and always includes the repo root.
The desktop resolves app-scoped records — the project list — on its side of the
seam before sending, so the service does not read the store in P40. Those
records move to the service in P45, not now.

**Effects run off-actor through `WorkspaceDeps`.** The actor takes
`WorkspaceDeps`, not `Ports`, so a new dependency (P45's shared app registry)
is added to one struct. Effect code calls `deps.ports()`; a thread-local guard
panics if that call happens on an actor thread. One subprocess call on the
actor thread would serialize every other command behind it, so the failure is
made loud at the call site. A source-scan test holds the loop to it too.

**The read path is a published view, not a query.** The actor builds the next
`WorkspaceView`, bumps its revision, and swaps an `Arc` behind an `RwLock`.
Readers clone the current `Arc` and never wait on the actor. A `Query` command
answered on the actor thread was rejected: it puts every frame of every reader
in the same queue as the subprocess work, and one slow effect then delays the
next paint.

**Replies are bounded.** `send_and_wait` waits `REPLY_TIMEOUT` (30s) and
returns `Timeout`; the actor keeps running. A caller that needs a tighter bound
passes its own deadline.

**This grows ADR 0015's rule.** ADR 0015 moves a blocking command body onto
`tauri::async_runtime::spawn_blocking`. Waiting on an actor is one such block,
and it is explicit: `send` returns a reply `Receiver`, so a body that blocks on
it must bound the wait — `send_and_wait`, which carries `REPLY_TIMEOUT`, or its
own `recv_timeout`. An unbounded `recv()` would hold a worker for as long as the
actor lives and turn a dead actor into a frozen command.

**The crate graph stays headless.** `er-service` has no front end in its
graph. The file watcher sits behind er-service's own `watch` feature, which is
off by default and which only the TUI and the desktop turn on. The TUI, the
desktop and MCP (ADR 0075) all run on it.

**Front ends depend on er-service and er-protocol only.** er-tui,
er-desktop and er-mcp name no other workspace crate in their normal or build
dependencies, nor in their dev-dependencies. er-service re-exports the domain types
they use and wraps the effects they run, so a new effectful call from a front end
has to pass a reviewed er-service function. The domain types still reach the front ends
through those re-exports (`DiffFile`, `AiState` and `PrOverviewData` stay on
`TabContent`); the rule holds the effects, not the types. The lint gate
checks it over cargo's own resolution: `er::front_end_deps` reads the front
ends' manifests, dev-dependencies included: a test reaches the adapters'
fixtures through `er_service::test_support`, which re-exports the crates
behind `cfg(any(test, feature = "test-support"))`, and `er::headless_graph`
fails when the watcher or the highlighter is reachable from er-service's
normal dependencies, which `build-service-headless` cannot see.
An open goes through `er_send` like every other command: its `Ack` names the
resources it moved, and the page refetches `tabs` and the new tab's content
from the published view (ADR 0072).

**er-github depends on er-git on purpose.** A PR open runs local git as well
as `gh`: it fetches and pins the PR's base and diffs against the merge base,
through er-git's `Git` port. It also runs `gh` through er-git's subprocess
runner, so both tools get the same timeout and stdout cap. That runner cannot
move to er-core, which starts no process (`er::core_io`). Plain types the two
crates share, such as `CommitInfo`, live in er-core and er-git re-exports
them, so er-github needs er-git only for the port and the runner.

## Consequences

**Good.** An open takes no lock that a read needs, so a slow `gh` call
cannot stall the page. Both front ends will call one implementation, and the
actor's state has one writer.

The browser annotations joined the actor in P90. `ui-annotations.json` and
its screenshots were the last bucket files the desktop wrote itself, under a
lock of its own. Each write is now a workspace command, and the tab's content
publishes the rows. Effects run side by side, so the actor's queue does not
order them. The workspace therefore holds one write lock per bucket, and each
write's effect takes it. ADR 0150 later moved the notes into a store kind,
`browser-annotations.json`, whose writes also take the store's scope lock;
the workspace lock stays, so a load and a write of one bucket still publish
in order (`crates/er-service/src/browser_annotations.rs`).

**Costs.** One effect thread per command in P40; a pool can come later if the
thread cost shows up. Each repo root keeps one live actor for the process's
lifetime; there is no eviction yet.

## Choices that would surprise a reader

- **er-core is pure.** It reads no file, spawns no process, starts no thread and depends only on an allow-list, because it is the domain and artifact contract the store, the service and the front ends share; I/O belongs in the crates around it. The `er::core_io` gate enforces this.
- **One wall clock.** `crates/er-core/src/clock.rs` is the one place a crate reads `SystemTime::now()` for a stored or compared timestamp, so the integer width and the pre-epoch fallback are decided once. A clock set before 1970 reads as 0: a caller cannot act on that fault, so an error would only add unhandleable paths. The `er::clock_copy` gate fails a second helper.
- **er-agent owns the process lifecycle and nothing about what to run.** Spawning, slots and timing live there; provider resolution, prompts and artifact output were left to the engine, which has since been deleted (ADR 0098 narrows this: an agent's argv and run staging now belong to er-agent, and ADR 0102 says where the rest went). er-agent never depended on the engine, so the engine could re-export its modules without a cycle, and `ProviderSpec` lives in er-agent for the same reason.
- **`er::front_end_deps` reads `cargo metadata --no-deps`, not the manifests' text.** Cargo already folds `[target.*]` tables, renamed keys and `workspace = true` entries into one list, so a renamed dependency is judged by the package it names. Normal and build dependencies count in every target table. The rule has no allow list and no budget.
- **`er::headless_graph` passes when `cargo tree -i` says the package did not match.** It asks whether `notify` (the watcher) or `syntect` (the highlighter) is reachable from er-service's normal dependencies, and "did not match any packages" is the passing answer.
