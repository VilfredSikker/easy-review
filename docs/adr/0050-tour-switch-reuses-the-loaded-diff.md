# A Tour switch reuses the loaded diff

_Area: findings._

The Tour regroups the diff of the view it was entered from, so switching between the two used to re-run `git diff` (or `gh pr diff`, a network round trip), re-parse it and re-hash it, only to show bytes already in memory. A switch between the Tour and its source view now keeps the loaded diff when every input the service compares is unchanged: the fetch scope, whether the PR's parity diff is read, whether the raw diff is the branch diff, the repo, the branch, the base and PR head refs, the PR number, the branch view, the checkout root, and the commits the head and base refs resolved to when the diff was loaded. The service compares the held content's inputs with the switched tab's after the load has resolved the checkout again, and resolves the two commits on every load of a Branch, PR or Tour view of a local repo. The commits are held in memory with the loaded diff and are never written.

What is kept is the diff section itself, at its revision: the files a lazy diff has parsed since, the per-file hashes and the preview stamps carry over, and so does the hunk hash each row names, so the desktop's hunk cache answers the Tour from what the Diff view fetched. The AI state, the reviewed marks, the PR section and the freshness are still read again, because the two views read different buckets. On the desktop a file's laid-out block is keyed without its position in the list, so the Tour's order reuses the blocks the Diff view built; a file with findings is keyed by the view too, since the Branch view places findings by hunk and the others by line.

The alternative was to keep refreshing on every switch so a switch could never show stale content. It was not taken because the switch was never what kept the diff current: the watcher refreshes whichever mode is on screen, and Sync re-fetches refs. Content that moved under unchanged refs — an edit in the working tree — reaches the diff the same way whether the reader switches views or not.

## Consequences

- A mode switch is not a refresh. A commit or a moved ref is caught by the resolved commits; anything else that changes the diff without a watcher event has to refresh itself. Two things stay exposed: a remote PR's diff, which has no local commits to compare and is brought up to date only by Sync, and the unstaged and staged counts, commit list and merge flag, which the kept section holds as they were loaded.
- A refresh that fails leaves the last good section in place, and a later switch keeps that section when its inputs still match. The desktop watcher resends a refresh the service refused because the tab changed while it loaded, as the TUI does, so a watcher event is not lost to a concurrent switch.
- Two modes share a diff only when they would run the same fetch. A checked-out PR's Branch view is the local base...HEAD diff while its Tour is the PR's parity diff, so that pair still fetches. A branch view whose branch is checked out diffs that working tree, which the commits do not cover, so its Branch view and its Tour each fetch.
- A switch drops each file's context count, so a diff holding one is fetched again rather than kept.
