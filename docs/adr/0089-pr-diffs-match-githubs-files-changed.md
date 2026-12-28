# A PR diff is GitHub's Files changed view, fetched by commit

_Area: git-github._

A PR diff view has to show the change a reviewer would see on github.com, or comments and findings anchor to lines GitHub never shows. The obvious local reconstruction, diffing `origin/<base>` against the PR head ref, differs from GitHub in edge cases, and branch names are an unreliable handle on a PR: a head branch is deleted after merge, lives in a fork, or is force-pushed. So the diff comes from GitHub where possible, and anything fetched locally is fetched by commit into `er`'s own refs (`crates/er-github/src/diff.rs`, `crates/er-github/src/checkout.rs`). The working tree is never touched (ADR 0020).

## Choices that would surprise a reader

- A local PR diff is rendered by `gh pr diff` rather than reconstructed from local refs, so `er` stays aligned with Files changed even where a local `base...head` range would not.
- Where a diff is computed locally it is three-dot, `git diff base...head`, against the merge base: that is what Files changed shows. A two-dot diff against the base tip would also show the base branch's own newer commits, reversed.
- When the PR is too large for `gh pr diff`, the fallback fetches the base and head commits by SHA, not by branch name. SHAs work for forks and for a head branch that has since been deleted, and no refs are created.
- The remote-PR clone fallback asks GitHub's compare endpoint for the merge base and diffs that commit against the head. Its clone is shallow, so git cannot find the merge base there, and a three-dot range would fail. When GitHub names no merge base the read fails: a diff against the base tip would look right and be wrong.
- The PR head is fetched with a force refspec into `refs/er/pr/<n>/head`. PR heads are force-pushed and rebased, so a plain fetch is rejected as non-fast-forward and leaves the stale ref behind, breaking re-entry into the PR diff. The `+` touches only that `refs/er/` destination: never a local branch, a remote-tracking ref, HEAD or the working tree.
- When a stacked PR's base branch has been deleted from origin, the base is taken from the PR's `baseRefOid`, which GitHub keeps after the branch is gone. The extra `gh` call happens only on that failure.
