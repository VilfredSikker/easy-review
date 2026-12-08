# A closed PR tab is kept in memory for its return, and a hover-warmed diff is used by the click

_Area: service-state._

Opening a PR from the sidebar with "always open here" replaces the active tab, and the replaced tab's content was dropped. Going back and forth between two PRs therefore loaded each one from nothing on every switch: `gh pr view` for its state, `gh pr diff` and a head check on either side of it, the overview and the commits, then a parse, a hash and a fresh layout of every file on the page. The hover prefetch did not help either: it fetched the diff into the open cache, and the click fetched it again, since the load never read that diff.

Now the app registry keeps the content of the last six PR tabs that were closed or replaced, in memory, and a load of the same PR in the same view starts from it the way a Tour switch starts from its source view (ADR 0050): the diff section is kept when the fetch inputs and the local commits still match, and the PR section, the reviewed marks' hashes and the anchored texts carry over. The AI sidecars, the reviewed marks and the freshness are read again, since they are local and another writer may have moved them. A load that finds no kept tab takes the hover prefetch's diff when the prefetch was taken at the head the PR list shows now.

## Choices that would surprise a reader

- **The PR list decides, not GitHub.** A kept tab is used only when the PR list's head for that PR equals the head the PR list showed when the tab was loaded, read before its diff was fetched, so the diff is never older than the head it is filed under; a tab the list did not hold then is filed under the head its diff was built from. That is the comparison the stale pill already makes, so a return shows exactly what the tab would show had it never closed. The list is refreshed on its own schedule, so the check costs no call; a head moved since the list's last refresh is not caught here, as it is not caught by the pill.
- **With no list, a TTL, then one head check.** A PR the list does not hold, which is every PR in the TUI, is trusted for 90 seconds after its tab closed, the comment tick's TTL. Past that, a return asks GitHub for the head once and loads in full if it moved or cannot be read. Nothing revalidates in the background: the check runs inside the load, so the load's publish is the only version stamp (ADR 0072) and no loop spends quota between switches.
- **The open's PR state comes from the list too.** The open resolved its target with a `gh pr view` for a state no reader uses; a PR the list holds now takes the list's state.
- **Bounded by count and bytes.** Six tabs, and 64 MiB of raw diff across them; a tab whose raw diff alone is over half of that is not kept. A kept tab is taken out when it is used, so it is never held twice.
- **The desktop keeps its own side.** The diff page keeps the laid-out blocks of the last four file lists it showed rather than only the current one, so a return reuses the blocks instead of laying the diff out again. The pending review a PR showed is kept for 90 seconds per PR, so a return does not spend a GraphQL call on it; opening the review popover still reads it.

## Considered Options

- **Keep replaced tabs open but hidden.** Every hidden tab would keep its watcher, its comment tick and its status polling, which spend quota while unseen.
- **Preload the PRs the reader is likely to open.** Ruled out by the GraphQL budget (ADRs 0117, 0118, 0119): a preload spends calls on PRs that are never opened.
- **Revalidate a kept tab in the background after showing it.** Shows a possibly stale diff for the length of a round trip, and spends a call on every return.
