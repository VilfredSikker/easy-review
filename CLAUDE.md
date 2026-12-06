# CLAUDE.md — easy-review (`er`)

## What this is

A terminal TUI for reviewing git diffs, built for the case where an AI writes
code faster than a person can read it. Fast, navigable, live-updating — the
point is following AI-generated changes as they land. A Tauri/Svelte desktop app
shares the same `er-engine` core and reviews the same sidecars.

Binary name is `er`. Run it from any git repo.

## Where the reasoning is written down

- **`CONTEXT.md`** — what this project's words mean. Read it before naming
  anything, and use its vocabulary rather than inventing a synonym.
- **`docs/adr/`** — why the system is shaped the way it is. Read the ADRs that
  touch the area you are about to change. Add one when a decision is hard to
  reverse, would surprise a reader, or came from a real trade-off.
- **`docs/DEVELOPMENT.md`** — build, test, and release mechanics.
- **`docs/agents/writing-docs.md`** — the rules for writing and maintaining any
  of the above. Read it before editing a doc.
- **`AGENTS.md`** — routing for tools other than Claude Code.

The code carries what and how; these files carry why. Code carries no
comments (ADR 0076): a reason the code cannot show goes in an ADR, cited from
the site as a bare `// ADR NNNN` if it needs one. `just comment-gate` ratchets
the remaining comments down; `/delete-comments` is the cleanup.

This is measured, not stylistic. An audit of these docs found **39% of their
checkable claims wrong**, and the failures sat in file tables, module inventories
and type listings — not in the reasoning, which held up. So do not add those
shapes back: the tree shows the files, and a hand-maintained list of them is
wrong within a release.

Run `just docs-check` after editing docs. It checks that backticked source paths,
relative links and ADR numbers still resolve, and fails if an inventory table or
heading reappears in an instruction doc. It does not check symbol names or
`.md`/`.json` citations, so re-read those against the code yourself. Add an ADR
when a decision is hard to reverse, would surprise a reader, or came from a real
trade-off — `docs/adr/` is where the why goes, and
citing one by number beats restating it.

## Build & run

```bash
just install     # cargo install --path crates/er-tui → ~/.cargo/bin/er
just run         # dev build, run from the current git repo
just test        # er-engine, er-tui, er-git, er-github, er-store
```

Prefer `just` — it is a thin front-end over `scripts/`, which own the split
target dirs (`target/tui` vs `target/desktop`, so a Tauri build never bloats the
TUI's incremental cache) and the automatic cargo-gc.

While editing, check with `cargo check -p <crate>` and run tests once it
compiles: a full test build per edit costs minutes and gigabytes. The disk
rules are under "`target/` hygiene" in `docs/DEVELOPMENT.md`.

When one session runs several agents in parallel worktrees, they all build into
one shared `CARGO_TARGET_DIR` with `CARGO_INCREMENTAL=0`, and heavy checks
(clippy, test builds) take one machine-wide lock. Per-agent target dirs with
incremental caches filled a cloud session's disk allowance; the reasons are in
"`target/` hygiene".

`cargo install --path .` does **not** work: the root `Cargo.toml` is a virtual
manifest with no package, so cargo refuses before building anything.

The TUI needs a real terminal; running it without one is not a crash worth
debugging.

## Branching & release

- **Until 1.0.0 ships, everything goes to `staging`**, bug fixes included
  (ADR 0103). `release/v1.0.0` is retired; do not target it.
- **Work that spans many PRs** (a drain wave, a Feature Board project) goes
  through a goal branch, `goal/<name>`: task PRs merge into it, and it
  merges into `staging` in one PR, opened early so CI runs on every push.
- **After 1.0.0**, bug fixes go to `main` and everything else to the current
  release branch (ADR 0027). Resolve that branch rather than hardcoding it:

  ```bash
  git fetch origin --quiet   # remote refs go stale, and a failed fetch is silent
  git for-each-ref --format='%(refname:short)' 'refs/remotes/origin/release/v*' \
    | sort -V | tail -1
  ```

- Release branches ship with release notes.

This is intent, not an enforced gate: CI does not check where a PR points.

## Things that will bite

- **Config is global-only and lives in managed storage** — `<app data>/easy-review/v1/config.toml`
  and `<app data>/easy-review/v1/agents.toml` for agent and provider settings
  (on macOS under `~/Library/Application Support/easy-review/v1/`). There is no
  repo-local `.er-config.toml`; do not reintroduce one, and do not add a reload
  path that overwrites live config. ADR 0005 records what those two cost; the
  agent split is P37's raw-table move, completed by the loader if it was
  interrupted.
- **The agent-slot cap covers review agents, not every subprocess.** A spawn
  path that launches something else takes no slot, so the pool is not a global
  process limit. See ADR 0021.
- **The desktop is push-driven.** The page reads resources, and the backend
  pushes the keys whose version moved; the 30s version check is only a safety
  net. A stale view means a writer that did not stamp a version, or a relay
  that did not hand it on. Fix that before touching a timer (ADR 0072).
- **The TUI reads the service in-process, and a key never waits on an
  actor.** No TUI module writes a sidecar, the working tree or GitHub itself:
  each write is a command the service runs. `crates/er-tui/tests/writes.rs`
  fails on a write it names; ADR 0073 lists its exemptions and its one gap.
- **One `er` instance per worktree.** Multi-worktree tabs work through the
  worktree picker.
- **`main` and `release/v*` can differ** — check the branch you are actually on.
- **Lint is a gate that only tightens** (ADR 0038). `just clippy` and
  `just lint-ui` must exit 0. Never grow a baseline to get green: fix the
  violation, or scope a disable to the one site with its reason
  (`#[expect(lint, reason = …)]`, `// eslint-disable-next-line rule -- why`).
  After fixing a baselined violation, run `just clippy-prune` or
  `just lint-ui-prune`, or the gate fails as stale. When a cohesion rule
  flags a file, split it along the groups the warning names.

The TUI binary is self-contained, but AI actions spawn the configured agent CLI,
clipboard actions shell out to the platform tool, and the desktop embeds an HTTP
client for its browser proxy. "No runtime dependencies beyond git" holds for the
diff-review loop only.

## Design principles

1. Information density over whitespace.
2. Semantic color, not decorative color.
3. Contrast creates hierarchy.
4. Speed is a feature — never trade performance for aesthetics.
5. Every pixel earns its place.

Theme tokens and the semantic color roles are in `crates/er-tui/src/ui/themes.rs`
and `desktop-ui/src/lib/themes.ts`; both front ends share one token set
(ADR 0030).

## Agent skills

The skill pack lives in `.agents/skills/` (from `mattpocock/skills`,
project-scoped for Cursor and cloud). Update with `npx skills update`.

Issues and specs live as markdown under `.scratch/<feature-slug>/`, with triage
labels recorded as a `Status:` line in each file. See `docs/agents/`.
