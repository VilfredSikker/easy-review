# PR status reads the way github.com shows it

_Area: git-github._

The PR overview, reviewer list and commit list are read through `gh`, whose JSON is not always the shape GitHub's own pages present: reviews arrive as a raw history, commits in the opposite order, unset times as a sentinel, and some fields are missing from `gh pr view` entirely. A reviewer comparing `er` with the PR page must see the same state, so these reads are folded into what github.com displays rather than passed through (`crates/er-github/src/overview.rs`, `crates/er-github/src/commits.rs`).

## Choices that would surprise a reader

- A reviewer's state is their latest approve, request-changes or dismiss; a later plain comment does not downgrade it, as on GitHub. Someone who only commented shows `COMMENTED`.
- Reviews are sorted by submission time before that rule is applied, so it does not depend on `gh` returning them oldest first. ISO-8601 in UTC sorts as text.
- The reviewer list puts requested reviewers first, in request order, then everyone else in order of first review, and leaves out the PR author's own reviews: those are replies on their PR, not a review of it.
- PR commits are listed newest first, matching GitHub's Commits tab, although GitHub returns them chronologically.
- The remote PR commit listing is a GraphQL query, not `gh pr view --json commits`: that cannot return a commit's diffstat, and a remote tab has no object database to read one from.
- A commit carries `diffstat_known`. `git log --shortstat` always yields a stat, but commits from `gh pr view` never do, and their zeros mean unknown, not an empty commit. A batch diffstat fills them in where the objects exist locally, and maps merges to zeros because `--shortstat` prints nothing for a merge.
- "Opened N ago" and the opening activity event come from `createdAt`, because `gh pr view --json` has no timeline.
- A check time equal to Go's zero time (`0001-01-01…`) is unset: `gh` serializes an unset time that way rather than as null.
- Overview, conversation comments and reviews come from one `gh pr view --json` call instead of three; requesting the fields together returned byte-identical data to requesting them alone. `gh pr checks` stays a separate call because it is a different subcommand.
