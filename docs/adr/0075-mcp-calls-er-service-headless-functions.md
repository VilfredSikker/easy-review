# MCP calls er-service's headless functions

_Area: service-state._

## Context

er-mcp served its tools from five engine modules that no other crate used
(PR resolution, the review queue, the sidecar summary, diagram uploads, and
the review feedback reader and writers), and reached `gh` and git through
handles it built itself. Phase 6 moves every front end onto er-service
(ADDENDUM-08 decisions 6 and 8). MCP is a short-lived stdio server with no
tabs, no live view and no event stream, so the workspace actor has nothing
to hold for it.

## Decision

The five modules live in er-service's `headless` module
(`crates/er-service/src/headless.rs`) as plain functions over the store and
a `Ports` value. MCP calls them from its own runtime and starts no actor.
`headless` holds what MCP calls and what those calls need, nothing more; a
scan in `crates/er-service/tests/headless.rs` fails on a function no MCP
path reaches. The server builds one `Ports` and passes it to every call, so
each `gh` and git call goes through it; `crates/er-mcp/tests/ports.rs` fails
on a handle built anywhere else.

The surface has three kinds of effect, and er-mcp's own code has none.
It writes a PR's review sidecars in the store, and only as replies and
resolves (question and note threads through the one writer pair below,
finding replies as finding responses), so an agent's answer lands where a
person's would. It writes the `diff-tmp` inputs and the sidecars of a
review kit or a diagram (`prepare_review_kit`, `upload_pr_artifacts`,
`prepare_diagram_kit`, `upload_diagram`), because MCP is how an outside
agent fetches a PR's diff and hands its review back. And it reads GitHub
and git through `Ports` and writes to neither, since no MCP tool posts,
approves or pushes; one that does is a new decision here. A new effect
belongs in a `headless` function and in this list. Outside the
surface, MCP's one write is a pin, which goes to the projects record's
owner. `crates/er-mcp/tests/ports.rs` fails on a port method, a store
writer or a file write that er-mcp's code calls or renames on import.

Question and note replies and resolves have one writer there,
`write_thread_reply` and `resolve_thread_row`, which MCP and the workspace
effects both call. The reply's place is a parameter: the effect passes the
anchor it re-read from the diff it fetched, and MCP, which fetches nothing,
has the writer copy the parent row. Each caller's rows stay as they were
before the two writers merged; `roots_only` keeps MCP from resolving a reply.

## Considered Options

- **An actor per MCP call.** It would load a workspace view MCP never reads
  and add a thread hop to each tool, for no state worth keeping between
  calls.
- **One reply row for both callers.** The writer would copy the parent row
  for the desktop and the TUI too, which changes where their replies sit
  (side, range, finding link). Ruled out on #774: phase 6 changes nothing a
  user sees.
- **Leave the modules in er-engine.** er-mcp would keep an er-engine
  dependency only for them, outside the manifest rule (decision 6).

## Consequences

- ADDENDUM-07 decision 9 is done: the use cases MCP calls now live in
  er-service, next to the ones the workspace runs.
- MCP's tools can be tested with scripted ports: the queue's PR list joined
  the `GitHub` trait for this.
- The contract goldens in `crates/er-mcp/tests/contract/goldens/` hold what
  the tools return across the move.
- A later headless caller (the post-1.0.0 CLI) reuses these functions; it
  adds only what it calls.

## Choices that would surprise a reader

- er-mcp denies `clippy::print_stdout` and logs to stderr: stdout is the stdio JSON-RPC channel, and one stray print corrupts it for every client.
- er-mcp writes `list_tools` by hand instead of letting rmcp's macro generate it, because the generated list omits `ttlMs` and `cacheScope`, which MCP 2026-07-28 requires; Claude Code rejects such a `tools/list` and shows the server with no tools. Drop the hand-written list once rmcp fills both fields.
- The contract goldens enforce the README's stability policy: a golden may change only by a reply gaining keys or a tool gaining optional arguments. Re-recording them (`ER_UPDATE_GOLDENS=1`) is a reviewed change named in its PR.
- Each contract scenario runs with a fake `gh` first on `PATH` that serves the listed fixtures and logs any other call, and a logged call fails the scenario even when the tool swallowed the error.
- Goldens are compared with object keys sorted, because serde_json keeps insertion order when another crate in the build enables `preserve_order`, and the two builds must agree on one order.
