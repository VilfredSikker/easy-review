# er-engine — drained

er-engine is not in the target crate graph: `architecture.json` places it in the Transitional layer. Its code is moving to er-core, the adapters and er-service, and it gains no new file (ADR 0098). er-service is its only normal dependent. The front ends reach it through er-service's re-exports and wrapped effects (ADR 0067), and name it only as a dev-dependency, for test fixtures from its `test-support` half.

Nothing here renders and nothing here runs an event loop; the crate has no async items and no runtime handle (ADR 0002).

## Where new code goes

Not here. `just engine-drain` fails on a `.rs` file under this directory that `er-engine-files.txt` does not list, and a rename or a split counts as a new file. Put the code where ADR 0098 sends it: pure types and rules to er-core, disk behind er-store, agent argv and staging to er-agent, git and `gh` to er-git and er-github. er-service takes only code that needs the Workspace actor, `WorkspaceDeps` or a port, and the change says why it cannot live lower. An OS hand-off goes into the `os_launch.rs` of the crate that calls it (ADR 0021).

A fix to code that is still here stays in its file.

## Moving code out

- Keep an engine re-export, so engine callers do not change in the same step.
- The file's `comment-budget.json` entry moves with it at the same count, a split divides it, and the total may not rise (ADR 0098). A move does no comment cleanup.
- Run `just engine-drain-prune` and commit the list. On a merge conflict in the list, run the prune instead of picking a side.

## Tab content has one meaning per field

Both front ends read the tab content the service publishes as shared sections (ADR 0071), and view state with one front-end owner lives in that front end (ADR 0068). When a front end needs something a section does not express, add an explicit field or translate in that front end. Never widen or repurpose an existing field so it carries a second meaning: it compiles for both front ends, so nothing flags it, and it breaks at runtime in whichever one the change was not written for.

## Feature gating

Always-on modules must not depend on a feature-gated one; a headless build breaks at compile time when one reaches into the other. Which module sits on which side is `#[cfg(feature = ...)]` in `lib.rs`, matched against `[features]` in `Cargo.toml`. Headless consumers build with `default-features = false`.

## Rules that outlive a refactor

- GitHub access shells out to the `gh` CLI. No HTTP client, no token, in config or in code. `docs/adr/0026-gh-cli-not-http-api.md`.
- Agent runs go through er-agent's `JobRunner`, which takes a slot from the process-wide pool for each attempt. A raw `Command::new` outside er-agent and the `os_launch.rs` files fails `er::agent_spawn`. `docs/adr/0021-agent-concurrency.md`.

Submodule detail lives next to the code: `ai/CLAUDE.md`, `git/CLAUDE.md`, `watch/CLAUDE.md`.
