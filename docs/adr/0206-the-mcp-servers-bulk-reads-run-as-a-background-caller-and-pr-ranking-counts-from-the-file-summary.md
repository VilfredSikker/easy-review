# The MCP server's bulk reads run as a background caller, and PR ranking counts from the file summary

_Area: git-github._

_Amends ADR 0122._

`er-mcp` read GitHub on the user handle for everything. `prs_query` lists up to 100 open PRs, then enriches up to 25 of them. Each enrichment for `sort=smallest`, `production_lines` or `filter=blocked` fetched the whole diff, a `gh pr view` size check and a `gh pr diff`, only to count production lines. An agent that loops on `prs_query` could spend GitHub's budget as fast as `gh` answered, and nothing in the process capped it, because ADR 0122's burst cap applies only to the background handle.

## Decision

- **`prs_query` and the batch form of `pr_stats` read GitHub on the background handle.** The queue list, the CI, thread and production-line enrichment, and the cross-repo lists are all one agent request fanned out over many PRs. They are bulk reads, and the burst cap and the rate gate are there for bulk reads. A request over the cap fails at once with a rate-limit error. A skipped enrichment leaves that PR ranked on GitHub's totals. A skipped queue list in a single-repo query fails the tool call, which the agent can retry. A skipped list in a cross-repo query leaves that project out of the answer, and the answer names it under `skipped` with the error, so the agent can tell a quiet project from one it could not read. A batch `pr_stats` row whose read was skipped carries that error rather than a generic one, so the agent can tell "retry later" from "broken".
- **Single-PR reads and every write stay on the user handle.** Resolving a ref, preparing a review kit, `pr_stats` for one PR, uploads and feedback replies are each one deliberate step. A skip there would lose the step, so they keep GitHub's real answer, as a click does under ADR 0122.
- **PR ranking counts production lines from `gh pr view --json files`.** That is one GraphQL call per PR, and it returns each file's path with its additions and deletions. er classifies each path with the same rules a full diff uses and sums the production files. When the list is shorter than the PR's changed-file count, because `gh` returns a capped page of files, er takes no count and ranks that PR on its additions plus deletions, as it does when the read fails. That overstates a large PR rather than hiding it.
- **`pr_stats` keeps the full diff.** Its per-kind counts, per-file rows and hotspots are a report on one PR, so they must cover every file, and the diff has no file cap; past `gh pr diff`'s own limit er falls back to a clone. It is asked for a known PR or a dozen at most, not for a ranking window, so the cost is bounded.

## Consequences

A ranked PR's `production_lines` can differ from what `pr_stats` reports for it. A PR with more files than `gh` lists, or whose read was skipped, is ranked on its totals, and its reasons line says `total` rather than `production`. A skipped CI read reads as unknown, so under a burst refusal `filter=blocked` and `filter=failing_ci` can miss a PR whose CI is failing; the answer does not flag that. An MCP agent and a desktop's background loops share one cap only when they run in one process. A separate `er-mcp` process has its own bucket, so the cap limits each process, not the account.
