# A commit links an item only when nothing else could be meant

_Area: front-ends._

_Amends ADR 0135._

ADR 0135 names the two ways a commit names an item, a `resolved_by_commit` written by `pr_feedback_resolve` and an `Er-Item:` trailer, and holds that a wrong link is worse than none (after ADR 0010). Both links are worked out when the Log is read, in `crates/er-service/src/log_resource.rs`, and none is stored: the owner approved no stored field for a trailer link, and the live refresh already re-reads the commits, so a new commit or an MCP resolve reaches the Log through the diff, PR or AI version it moves (ADR 0072). Where the rule left room for a guess, er drops the link:

- **A stored `resolved_by_commit` links only as a whole 40- or 64-digit sha, and only while the item is resolved.** ADR 0139 stores the full sha, so a prefix or a ref name there was not written by that check. A reopen clears the field, but an older build may not have.
- **A trailer id links only when exactly one item in the tab has it.** Replies are not items, and an id two items share names neither.
- **A trailer names a finding only from a commit made at or after the review that wrote the finding, with both times readable.** Finding ids repeat across reviews, so an old commit's `Er-Item: f-1` would otherwise land on a new review's `f-1`. The commit time is the author date git and GitHub list, so a commit amended to add the trailer later can lose its link; that is the lost side of lost-over-wrong.
- **The git field is read with `unfold` and the unit separator, not a comma.** ADR 0135's `separator=%x2C` would split an id holding a comma into ids that might name other items, and a folded value would put its second line where `parse_git_log` reads the shortstat. On a PR tab the trailer block is the last paragraph of the gh commit body, and only when every line in it is a `Key: value` trailer, which is stricter than git.

When a resolve and a trailer name the same commit, the item shows it once.

## Considered Options

- **Store each trailer link on the item when the refresh first sees the commit.** Rejected: it needs a stored field the owner did not approve, and a write on a read path that ADR 0114 keeps clean.
- **Link a finding's trailer whatever its time.** Rejected for the id reuse above.
