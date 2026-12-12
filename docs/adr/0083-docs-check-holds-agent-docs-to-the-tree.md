# docs-check holds agent docs to the tree, and guide pages to their links

_Area: tooling._

The docs audit found 39% of the checkable claims in the agent docs wrong, and
the failures sat in citations and inventories, not in the reasoning.
`scripts/docs-check.sh` therefore checks the docs an agent loads to work on the
code against the tree, and checks the user-facing guide only for dead links.

## Choices that would surprise a reader

- **The citation rules cover agent-facing docs only.** Guide pages and the
  landing page are how-to by design, so they cite freely. A dead link is still
  the user-facing form of the same rot, so their local links must resolve;
  anchors and external URLs are skipped.
- **The guide's sidebar is checked on its own.** `docs/guide/assets/docs.js`
  injects the navigation, so the href scan cannot see it, and a NAV entry
  pointing at a deleted page would 404 with nothing else noticing.
- **A path-like citation must resolve exactly; a bare filename only needs a
  file of that name somewhere.** The basename check is deliberately weaker, but
  it still catches a deleted file.
- **Runtime artifacts are not citations to check.** `review.json`,
  `config.toml` and the other sidecar names live in managed storage and are
  created by the app, so they are correctly absent from the tree.
- **A short allowlist of citations is meant not to resolve.** Some docs name a
  citation as an example of one that went wrong; without the allowlist the check
  would fail on the example.
- **Inventory tables and headings fail only in instruction docs.** `CLAUDE.md`,
  the `agent.md` files and `CONTEXT.md` must stay why-shaped, because a file
  table or type listing restates the code and drifts from it, and that shape
  produced the 39%. A reference doc (`docs/config-reference.md`,
  `docs/DEVELOPMENT.md`, `docs/quality-checks.md`) exists to be looked up, so it
  may hold tables, and an ADR table is a decision, not an inventory.
- **A supersession must agree at both ends.** A superseded ADR's
  `_Superseded by ADR NNNN_` header and the replacing ADR's `_Supersedes ADRs …_`
  list must name each other. A reader lands on either end, and a one-sided mark
  sends them to a rule that no longer holds, or away from one that still does.
- **The supersession check tests itself on every run.** It guards a pair of
  lines nobody re-reads together, so each run plants a disagreement in each
  direction and fails if the check misses one.
- **An amendment must agree at both ends, and tests itself the same way.** An
  older ADR's `_Amended by ADR NNNN: …_` line and the later ADR's
  `_Amends ADR …_` line must name each other, for the reason a supersession
  must (ADR 0100), and each run plants a disagreement in each direction first.
- **Every ADR has exactly one Area line, naming a known area.** The index groups
  by area, so an ADR with none, two, or a misspelled one would drop out of it or
  land in a group nobody looks for. The known names live in
  `scripts/adr-index.sh`, so the check and the index cannot disagree.
- **Every `ADR NNNN` in code resolves.** Code carries a bare `// ADR NNNN` in
  place of a comment (ADR 0076), so a wrong number sends the reader to the wrong
  reason. The check covers `crates`, `desktop-ui/src`, `scripts` and `tools`.
- **The ADR index is regenerated on every run and must match.**
  `docs/adr/README.md` is the generated inventory ADR 0100 allows; a stale copy
  lists statuses that no longer hold, so docs-check regenerates it and fails on
  any difference.
