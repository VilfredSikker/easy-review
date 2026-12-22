# An agent resolves an item with a commit on its branch

_Area: comments._

Handoff is pull-based: an agent lists a branch's open items with `pr_items_get`, replies, and resolves a question or note with `pr_feedback_resolve` and the commit that settled it, which is stored as `resolved_by_commit` beside a `resolved_at` time (ADR 0135). The commit text comes from an agent, so it is checked before it is stored: it must be a sha of 7 to 64 hex digits, never a ref name or an expression, so nothing an agent sends reaches git as an option or a revision range. On a PR bucket it must name exactly one of the PR's commits as GitHub lists them. On the local bucket it is accepted when it is one of the PR's commits; otherwise, so that a commit made but not yet pushed still counts, it must resolve to a commit whose sha starts with the given digits (so a branch named like hex cannot stand in), be reachable from the checked-out `HEAD`, and not be reachable from `origin/<the PR's base branch>`, the base GitHub names for the PR. A base that is not in the checkout, or a comparison git cannot make, refuses the resolve; the check is never skipped. The full sha is stored, never the prefix. A commit that fails the check refuses the resolve, and nothing is written: a wrong link is worse than none, as ADR 0135 holds for commit links (after ADR 0010). Every resolve now stamps `resolved_at`, the desktop's and the TUI's too, so the Log can place it; a reopen clears both fields.

Findings stay unresolvable over MCP (ADR 0135's owner answer), with or without a commit. An agent replies to a finding, and the reviewer settles it.

## Considered Options

- **Accept any ref git can resolve.** Rejected: `HEAD~1` or a branch name moves, so the stored link would name a commit nobody chose, and option-shaped text would reach git.
- **Take the local base from git's own guess (the upstream, else `main`).** Rejected: a branch cut from an integration branch and pushed with `-u` tracks its own name, so the guess fell to `main` and passed every commit of the integration branch; a branch tracking a remote of another name took that remote as its base and refused its own pushed commits; and with no `main` the comparison failed and was read as a pass. The PR's base costs one gh call, which the local bucket already needs to find the PR.
- **Accept only the PR's commits on the local bucket.** Rejected: an agent resolves right after it commits, before the push GitHub needs.
- **Resolve findings with a `fixed` disposition when a commit is given.** Left to the owner: a finding's resolve feeds the review's gate, and an agent would be grading its own fix.
