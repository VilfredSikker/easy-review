# A fetched PR status patches the PR list's row

_Area: git-github._

The sidebar's mine and to-review lists are built from the PR list cache, which is refreshed on a slow sweep to save GitHub budget (ADRs 0117, 0119, 0122). The status card's fetch is separate and runs whenever a PR is shown, after the app submits a review and after a merge or other PR action from the app. So a PR approved or merged a minute ago showed as merged on its own card and stayed in "To review" until the next sweep.

Now each fetched status that is stored also patches that PR's row in the list cache: its state, whether it is a draft, its review decision, and the viewer's latest review where the status has one. The owner then publishes, so `prs` moves with the status (ADR 0072). The patch costs no GitHub call. The status already carries these facts, from the same query that fills the card.

## Choices that would surprise a reader

- **The list's own refresh wins.** A status records when its fetch began. If the list for that remote was refreshed after that moment, the status patches nothing, so a status that started before a merge or an approval cannot put `OPEN` back over a list that already shows it. Tickets only order one status fetch against another, so they cannot catch this case.
- **A merge with no merge time gets the time of the patch.** The status carries no merge time, and "Recently merged" sorts by it and keeps 25 rows. Without a time, the PR just merged would sort last and could fall off the list. The next list refresh brings GitHub's own time.
- **Only a stored status patches.** A fetch that an older ticket loses to a newer one patches nothing, so it cannot put back the state that a later write changed. A status restored from disk at launch patches nothing either. It may be older than the list.
- **A status with no review from the viewer leaves the row's review alone.** The status reads the last hundred reviews (ADR 0119), so an old approval can fall outside them. The next list sweep corrects either way.
- **A status for a PR the list does not hold adds no row.** The list's windows decide which PRs it holds. A status fetched for a PR outside them does not change that.
- **The viewer's review is not saved to disk.** The row's per-reviewer states are not part of the saved cache, so after a restart the approval is gone until the list or the status is fetched again. A row the patch changed is saved, the way `cache_pr` saves.

## Considered Options

- **Refresh the remote's list after a review or a merge.** It costs one list query for each action, and it would still miss a review or a merge made outside the app, which the card's own fetch picks up.
- **Build the lists from the status cache as well.** That cache holds only the PRs that were shown, so the lists would have two sources with different freshness for each row.
