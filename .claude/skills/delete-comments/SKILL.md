---
name: delete-comments
description: Triage and remove code comments under easy-review's no-comments rule (ADR 0076). Categorises each comment as tautology, stale, excuse or decision record; deletes the first three, files excuses as issues, and moves decisions into ADRs; then prunes comment-budget.json. Use when the owner says /delete-comments, asks to clean up comments in a crate, directory or file, or when `just comment-gate` points at a file to clean.
---

# Delete comments

Code carries no comments (ADR 0076). `just comment-gate` ratchets the remaining
comment lines per file against `comment-budget.json`. This skill is one pass of
the cleanup that drives that budget to `{}`.

## 1. Pick the scope

If the owner named a scope (crate, directory, file), use it. Otherwise run
`just comment-report` and take the top of the list, a few hundred comment
blocks at most per pass. Branch off the current release branch (see CLAUDE.md).

For a large scope, split it into lanes of disjoint files, ~300 blocks each, and
give each lane to a subagent with this file as its brief. Lanes share the
working tree: each touches only its own files, makes no git changes and runs no
cargo builds; the orchestrator verifies once at the end.

## 2. Categorise every comment

Exactly one category each. Decide fast; a pass of 300 should not stall on one.

| | Category | It… | Action |
|---|---|---|---|
| **T** | Tautology | repeats what the name, signature or code already says. Most `///` "Returns the X", banners, narration. | delete |
| **S** | Stale | cites gone code, history, plans, review codes, done TODOs, commented-out code, or a claim the code contradicts. Check the code before calling a claim wrong. | delete |
| **E** | Excuse | justifies a shortcut that should be fixed: "workaround", "for now", "hack", a swallowed error, a known-wrong approximation, a compatibility shim "until X", an open TODO. | delete **and** record an issue |
| **D** | Decision record | documents a non-obvious decision or constraint a competent reader would otherwise "fix" wrongly: an ordering that matters, a platform quirk, a format/protocol rule, a race avoided, a deliberate deviation. | move into an ADR |
| **K** | Functional | is read by a tool. Not a comment for the purposes of this skill. | leave alone |

Tie-breakers:
- T or D? "If this vanished, would a competent reader make a wrong change?"
  Yes → D. A local why the code shows after a moment's reading is T.
- D or E? "Is the reason a property of the world (D) or a shortcut we took (E)?"

**K — never touch** (the gate does not count most of these either):
`// SAFETY:` (clippy `undocumented_unsafe_blocks` is deny); `eslint-disable…`,
`@ts-expect-error`, `/// <reference …>`, `<!-- svelte-ignore … -->`,
`prettier-ignore`, `# shellcheck`, shebangs; JSDoc types in plain `.js`; bare
`// ADR NNNN` pointers. Also Rust `///` docs on items deriving clap
`Parser`/`Args`/`Subcommand`/`ValueEnum` or `schemars::JsonSchema`, their
fields and variants, and rmcp `#[tool]` fns: those become `--help` text and
JSON-schema descriptions an agent reads. They stay until moved into explicit
`about =` / `description =` attributes (a tracked issue, not this skill's job).
Out of scope: `fixtures/`, `generated/`, `.agents/`, `.claude/`, `docs/`,
justfile/TOML/YAML.

Keep a ledger as you go (`path<TAB>line<TAB>T|S|E|D|K<TAB>first 60 chars`) —
the counts per category go in the PR body.

## 3. Act

**Deleting (T, S, E).** Remove every line of the comment; for a trailing
comment remove only the comment and its whitespace. Never change code. Don't
leave a double blank line or a new blank line after `{` / before `}`. If a
deletion leaves something that looks wrong (an empty `_ => {}` arm), the
comment was D or E, not T. Run `rustfmt --edition 2021` on edited `.rs` files;
it may reflow an enum whose variant docs are gone — that is expected.

**Excuses (E) → issues.** One GitHub issue per distinct fix (`gh api
repos/{owner}/{repo}/issues`), searched first for a duplicate. The local
tracker in `docs/agents/issue-tracker.md` is gitignored, so an issue filed only
there is lost with the checkout. Title it as the fix; the body gives the
problem, the fix and the sites (file and symbol), written so it stands without
the deleted comment. Many identical excuses (45 copies of one shim note) are
one issue listing the sites. List the issue numbers in the PR body.

**Decisions (D) → ADRs.** Leave the comment in place until its ADR exists.
Then:
1. If an existing ADR covers the area (`grep -ril <topic> docs/adr`), add the
   decision there as a bullet under a "Choices that would surprise a reader"
   or "Consequences" section.
2. Otherwise group related decisions by area into one new ADR
   (`docs/adr/<next>-<slug>.md`, format in
   `.agents/skills/domain-modeling/ADR-FORMAT.md`): a short context
   paragraph, then one bullet per decision stating the decision and its reason.
   Say the failure, not the history. If the comment gave no reason, record the
   gap rather than inventing one (`docs/agents/writing-docs.md`).
3. Replace the comment with a bare `// ADR NNNN` (`# ADR NNNN` in shell,
   `<!-- ADR NNNN -->` in markup) only where a reader at that site needs the
   pointer; otherwise delete it.

Watch for comment blocks whose first line repeats (`/**`, identical notes in
two places): match on the whole block, not the first line.

## 4. Verify and ratchet

Run, and fix anything red:

```bash
cargo fmt --all
just clippy
just test
just protocol-gen   # only if er-protocol docs changed: they feed the generated TS
just lint-ui        # only if desktop-ui changed
just docs-check
just comment-gate-prune
just comment-gate
```

`comment-gate-prune` shrinks the budget to the new counts; commit
`comment-budget.json` with the deletions. The PR body carries the per-category
counts, the issues filed, the ADRs written, and the budget before → after.
