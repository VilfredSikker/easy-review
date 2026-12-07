# A Tour switch reuses the loaded diff

_Area: findings._

The Tour regroups the diff of the view it was entered from, so switching between the two used to re-run `git diff` (or `gh pr diff`, a network round trip), re-parse it and re-hash it, only to show bytes already in memory. A switch between the Tour and its source view now keeps the loaded diff when nothing that decides the fetch has moved: the route the load would take, the base and head refs, the PR, the checkout, the branch, and whether the PR head is paired with the diff. The service compares what the held content was loaded with against what the switched tab would fetch, after the load has resolved the checkout again.

What is kept is the diff section itself, at its revision: the files a lazy diff has parsed since, the per-file hashes and the preview stamps carry over, and so does the hunk hash each row names, so the desktop's hunk cache answers the Tour from what the Diff view fetched. The AI state, the reviewed marks, the PR section and the freshness are still read again, because the two views read different buckets. On the desktop a file's laid-out block is keyed without its position in the list, so the Tour's order reuses the blocks the Diff view built; a file with findings is keyed by the view too, since the Branch view places findings by hunk and the others by line.

The alternative was to keep refreshing on every switch so a switch could never show stale content. It was not taken because the switch was never what kept the diff current: the watcher refreshes whichever mode is on screen, and Sync re-fetches refs. Content that moved under unchanged refs — an edit in the working tree — reaches the diff the same way whether the reader switches views or not.

## Consequences

- A mode switch is not a refresh. Something that changes the diff without moving one of the recorded inputs and without a watcher event has to refresh itself; a switch will not cover for it. The kept section also keeps the unstaged and staged counts, the commit list and the merge flag it was loaded with.
- Two modes share a diff only when they would run the same fetch. A checked-out PR's Branch view is the working tree while its Tour is the PR's parity diff, so that pair still refreshes.
- A switch drops each file's context count, so a diff holding one is fetched again rather than kept.
