# An agent resolves an item with a commit on its branch

_Area: comments._

Handoff is pull-based: an agent lists a branch's open items with `pr_items_get`, replies, and resolves a question or note with `pr_feedback_resolve` and the commit that settled it, which is stored as `resolved_by_commit` beside a `resolved_at` time (ADR 0135). The commit text comes from an agent, so it is checked before it is stored: it must be a sha of 7 to 64 hex digits, never a ref name or an expression, so nothing an agent sends reaches git as an option or a revision range. On a PR bucket it must name exactly one of the PR's commits as GitHub lists them. On the local bucket it must be reachable from the checked-out `HEAD` and not from the detected base branch, so a commit made but not yet pushed still counts. The full sha is stored, never the prefix. A commit that fails the check refuses the resolve, and nothing is written: a wrong link is worse than none, as ADR 0135 holds for commit links (after ADR 0010). Every resolve now stamps `resolved_at`, the desktop's and the TUI's too, so the Log can place it; a reopen clears both fields.

Findings stay unresolvable over MCP (ADR 0135's owner answer), with or without a commit. An agent replies to a finding, and the reviewer settles it.

## Considered Options

- **Accept any ref git can resolve.** Rejected: `HEAD~1` or a branch name moves, so the stored link would name a commit nobody chose, and option-shaped text would reach git.
- **Check the local bucket against the PR's commits too.** Rejected: an agent resolves right after it commits, before the push GitHub needs. The base check is the weaker part: a branch cut from another feature branch can name that branch's commits.
- **Resolve findings with a `fixed` disposition when a commit is given.** Left to the owner: a finding's resolve feeds the review's gate, and an agent would be grading its own fix.
