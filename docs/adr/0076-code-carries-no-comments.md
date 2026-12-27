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

## What comments-check flags, and what the gate reads (2026-12-27)

**`scripts/comments-check.sh` flags only tokens that never resolve, and leaves prose to review.** It predates the ban and fails on a comment that cites the change which produced it: a review-finding code, a plan step, a tracker number, a release merge, or the desktop's removed App and its build flag. A reader has only the code, so none of these resolves, and nothing else notices because the code still compiles.

- **Only tokens that are never meaningful in a comment fail.** Prose shapes such as "used to", "previously" and "no longer" are left out: "the head is no longer a descendant of the previously fetched commit" is a durable statement, and no pattern tells it from the narrative kind. A noisy gate gets switched off, which is worse than none.
- **`PR #N` and a bare `#N` are left out.** `PR #N` doubles as fixture text in test comments, and `#N` is as often a Rust attribute, a CSS colour or a fixture label as a tracker reference; only `issue #N` and `issues #N` fail. "the merge commit" fails and "merge commits" does not, because the plural is ordinary git vocabulary. The plan-id arm matches `P00` to `P29` only, so percentile names such as `P50` and `P99` pass.
- **Only comment lines are scanned,** so a fixture string that holds one of these tokens is not a finding.

The budget is now `{}`, so the comment gate is a plain ban and the only comment left in code is a bare ADR pointer, which none of these tokens can match. `comments-check` is still in `just lint` and `just ci`; it is redundant for code and is kept only until it is retired.

**The comment gate reads config files, and exempts a directive only in its own language.** The gate first read only Rust, TypeScript and JavaScript, Svelte, CSS, shell and Python, so the release and CI decisions that lived as comments in YAML, TOML, the justfile and the er Map page never counted, and every directive was exempt in every language, so a Rust comment that began "global" or "noqa" was never counted.

- **The gate reads YAML, TOML, the justfile and HTML,** and its roots include `.github`, `action.yml`, the root `Cargo.toml` and the justfile. YAML and the justfile are read as shell, because their run blocks are shell; TOML is read the way Python is; HTML is read the way Svelte is.
- **A recipe's help is a `[doc("…")]` attribute, not a comment.** `just --list` reads either, but a comment shows only its last line, and the gate cannot tell it from prose.
- **A version note after a pinned action (`@<sha> # v4`) is not counted in YAML.** Dependabot and Renovate read and update it, and it is the only record of which release the commit is.
- **Each directive is exempt only in the language whose tool reads it.** The ESLint, TypeScript, Vite, coverage and JSDoc directives in scripts, Svelte and HTML; `prettier-ignore` and `biome-ignore` in CSS too; `shellcheck` in shell, YAML and the justfile; `noqa` and `type: ignore` in Python. `SAFETY:` and a bare ADR pointer are exempt everywhere.
- **The gate errs towards counting.** A file that is not valid UTF-8 is read lossily and still counted. In YAML a quote that follows a letter or digit is literal, so an apostrophe in a plain scalar does not open a string that hides every later comment; a quote after a space still opens one, because a shell string can start mid-line. A shell `<<` opens a heredoc only outside arithmetic and only before a delimiter that can start one. A dangling symlink is skipped, since it holds no source to count.

A comment in YAML that a tool reads, other than a version note, needs an exemption added to the gate.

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
