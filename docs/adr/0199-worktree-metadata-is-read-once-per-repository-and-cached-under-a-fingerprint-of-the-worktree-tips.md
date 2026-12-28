# Worktree metadata is read once per repository and cached under a fingerprint of the worktree tips

_Area: git-github._

## Context

The sidebar lists every worktree of a repository with whether it is a PR, its number, whether it is merged, and the repository's remote. That listing is rebuilt whenever the sidebar is built, so its cost multiplies by the number of worktrees and by the number of tab switches.

## Decision

- **Per-repository answers are asked once.** Every worktree reads the same `.git/config` and refs, so the remote (ADR 0196), the `branch.<name>.merge` values and the merged set are each one call for the whole list. A per-worktree loop spawned two processes per row, and a per-branch `merge-base --is-ancestor` spawned one per local branch.
- **The cache key is the repository, the base branch, and a fingerprint of the worktree list with each worktree's path, branch and tip.** A commit, a rebase or a branch switch changes the key at once, and at no extra cost, since the tips come from the same `git worktree list --porcelain` output. The base branch's own tip is not probed: that would cost a `rev-parse` on every build to save a miss that costs less.
- **A TTL of a few minutes covers only what the key cannot see,** the base advancing from elsewhere. A few minutes of stale merged colouring costs less than a rebuild per tab switch.
- **The cache holds several entries and drops the least recently used,** because reviewing a few PRs alternates between tabs whose base differs, and one slot would rebuild on every switch.
- **Above a worktree count the merged check is skipped** and every branch reads as not merged. `git branch --merged` lists every branch, and on such a repository it costs more than the colouring is worth. A base that does not resolve also reads as nothing merged.

## Consequences

Merged colouring can lag the base by up to the TTL, and is absent on repositories with many worktrees.
