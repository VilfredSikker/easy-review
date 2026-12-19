# Code carries no comments

_Area: tooling._

Inline comments had the same failure as the docs, without a check to catch it:
they restated the code, cited history a reader cannot resolve, or explained a
shortcut instead of fixing it, and an agent copying nearby code copied the
excuse along with it. So code carries no comments. A reason that only lives in
a comment goes into an ADR, and the site keeps at most a bare `// ADR NNNN`,
which `just docs-check` resolves.

`er-comment-gate` (in `er-lint-gate`) counts comment lines per file against
`comment-budget.json`, with ADR 0038's ratchet: a count may not rise, and a
fall fails until `just comment-gate-prune` shrinks the budget. The cleanup runs
in passes through the `/delete-comments` skill, and the budget is the progress
meter: when it reaches `{}` the gate is a plain ban.

## What the gate does not count

Text a tool reads is not a comment: `SAFETY:` (clippy denies an undocumented
`unsafe`), lint and type-checker directives, `svelte-ignore`, triple-slash
references, JSDoc types in plain `.js`, and shebangs. A bare ADR pointer is
allowed so a decision can still be found from the code that depends on it.

## Considered Options

- **Keep "why" comments, ban the rest.** This was the old rule in
  `docs/agents/writing-docs.md`. No mechanical check separates a why from a
  what, so the gate could only be pattern-based (`scripts/comments-check.sh`),
  and the triage found most surviving comments were tautologies anyway.
- **One global count.** Rejected for the reason ADR 0038 gives: one file's
  cleanup would pay for another file's new comment.

## Consequences

- Rust `///` docs on clap and schemars types are user-facing text (`--help`,
  JSON-schema descriptions an agent reads). They stay budgeted until they move
  to explicit `about =` / `description =` attributes.
- er-protocol's docs no longer reach the generated TypeScript; the wire types
  speak through their names and types.
- `scripts/comments-check.sh` still guards the budgeted comments against
  unresolvable citations, and can go once the budget is empty.
