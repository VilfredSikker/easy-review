# Diagram agents emit JSON on stdout and the host writes the file

_Area: agents-jobs._

A diagram agent runs read-only and emits the diagram JSON on stdout. When
host-write is set, the host alone parses that output and atomically writes
`diagrams/<id>.json` (`persist_diagram_from_agent_stdout` in `crates/er-service/src/agent_jobs/diagrams.rs`).
The prompt carries untrusted diff content, so an agent with `Write`/`Edit` is a
prompt-injection write primitive holding the process's own permissions.
Confining the write to the host makes that structural rather than a matter of
prompt discipline.

Read-only has to be enforced per CLI family, because the providers disagree about
where write control lives:

| Family | How the write is denied |
|---|---|
| Claude | `--tools Read,Glob,Grep` tool ceiling plus `--disallowedTools mcp__*`; `--allowedTools` only pre-approves inside it |
| OpenCode | `OPENCODE_PERMISSION` env — denies `edit` and `bash` |
| Codex | `--sandbox read-only` |
| Cursor | `--mode plan`, its read-only mode, with `--force` dropped |

`--allowedTools` only pre-approves tools, and it adds to the user's inherited
Claude settings, so a global `Write` or `Bash` allow would reopen writes.
`--tools` sets the tool list itself, which those settings cannot widen. The
provider args are checked before the ceiling is added, and the argv is checked
again once the ceiling and the worker's own `--allowedTools` rules are in, with
the same checks Importance runs. The ceiling carries no `Bash`: with `Bash` in the tool
set, an inherited `Bash` allow would reopen arbitrary shell writes, so the
diagram agent searches with `Glob` and `Grep` instead.

`apply_readonly_spawn` in er-agent's `argv.rs` does the last two, for diagrams and also for card asks and arena rounds, which only print a reply. Claude and OpenCode
are deliberately untouched: each already carries its own mechanism, and a second
one here would be a divergent source of truth.

The trap is `--add-dir`. It is documented as adding a directory that is
**writable**, so under a workspace sandbox it reopens exactly what the setting
above closes. A read-only run therefore withholds it. Claude and OpenCode still
receive it, since their own mechanisms deny writes and they need the directory to
reach the prepared diff; Codex and Cursor do not, and both were confirmed to read
outside their working directory with no `--add-dir` at all.

## Diagrams uploaded over MCP (2026-12-27)

An MCP client prepares, lists and uploads PR diagrams itself. The client is the reviewing agent, so it writes the diagram JSON and no subprocess is spawned; the host still parses and checks that JSON before it writes the file, as above. The other sidecar uploads (triage, review, tour) have one fixed file name per kind, and a reader would fold diagrams into that shape.

- **A preset diagram uploads as exactly `diagrams/<kind>.json` and replaces the last one.** A custom diagram uploads under the `custom-<timestamp>` id its prepare call handed out, so custom diagrams accumulate and never overwrite a preset or each other. The upload refuses a file name that breaks its kind's rule.
- **A diagram is stale when its `diff_hash` differs from the last prepared diff,** and every diagram is stale when no diff has been prepared.

A bucket can hold any number of diagram files, so listing reads the directory rather than a fixed set of names.

## Considered Options

**Granting the agent `Write`, scoped to the target path by prompt wording.**
Rejected: the scope would live in the same prompt an injected diff can override,
and the tool allowlist is the one part an agent cannot argue with.

**Leaning on the sandbox alone for every family.** Rejected as the only
mechanism: Claude's tool set is finer-grained than a sandbox, and names exactly
the read tools the diagram agent gets.

## Consequences

- The destination stays host-owned: the prompt names the output path so the agent
  knows what it is producing, but the agent cannot write to it, so moving where
  diagrams live stays a host-only change.
- Anything an agent must persist durably goes through the same
  parse-validate-write stdout path. The prompt's `---DIAGRAM_JSON---` delimiter
  instructions are convenience only — a malformed payload writes nothing.
- **A new provider family does not inherit this.** `apply_readonly_spawn` names
  Claude, Codex, Cursor and OpenCode explicitly and leaves anything else alone,
  because its command-line contract is not known here. A family added to the
  catalog needs its own read-only enforcement before a diagram run is safe on it. Until
  then a diagram run on a custom family is refused before it spawns, as an
  Importance run is.
