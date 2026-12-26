# A closed PR tab is kept in memory for its return, and a hover-warmed diff is used by the click

_Area: service-state._

_Amended by ADR 0123: opening the review popover within 15 seconds of the last read gets the host's held answer instead of a new read._

Opening a PR from the sidebar with "always open here" replaces the active tab, and the replaced tab's content was dropped. Going back and forth between two PRs therefore loaded each one from nothing on every switch: `gh pr view` for its state, `gh pr diff` and a head check on either side of it, the overview and the commits, then a parse, a hash and a fresh layout of every file on the page. The hover prefetch did not help either: it fetched the diff into the open cache, and the click fetched it again, since the load never read that diff.

Now the app registry keeps the content of the last six PR tabs that were closed or replaced, in memory, and a load of the same PR in the same view starts from it the way a Tour switch starts from its source view (ADR 0050): the diff section is kept when the fetch inputs and the local commits still match, and the PR section, the reviewed marks' hashes and the anchored texts carry over. The AI sidecars, the reviewed marks and the freshness are read again, since they are local and another writer may have moved them. A load that finds no kept tab takes the hover prefetch's diff when the prefetch was taken at the head the PR list shows now.

## Choices that would surprise a reader

- **The PR list rejects, the TTL trusts, one head check confirms.** A kept tab is filed under the head the PR list showed when its diff was last fetched, read before the fetch, so the diff is never older than that head; a refresh's head takes effect only once its diff has landed, so a refresh that fails, or a tab closed while one is in flight, keeps the earlier filing; a tab the list did not hold then is filed under the head its diff was built from. A return whose listed head differs loads in full, at no cost. A matching list does not prove the head stands still: the list refreshes on its own schedule, and the head probe follows only the active tab, so a PR pushed while the reader was on another one would show at its old head with no pill. So a kept tab is trusted for 90 seconds after its tab closed, the comment tick's TTL; past that, a return asks GitHub for the head once and loads in full if it moved or cannot be read. A PR the list does not hold, which is every PR in the TUI, follows the same TTL and check. Nothing revalidates in the background: the check runs inside the load, so the load's publish is the only version stamp (ADR 0072) and no loop spends quota between switches.
- **The open's PR state comes from the list too.** The open resolved its target with a `gh pr view` for a state no reader uses; a PR the list holds now takes the list's state.
- **Bounded by count and bytes.** Six tabs, and 64 MiB of raw and parsed diff across them, since the parsed lines outweigh the raw text; a tab over half of that on its own is not kept. A kept tab is taken out when it is used, so it is never held twice.
- **The desktop keeps its own side.** The diff page keeps the laid-out blocks of the last four file lists it showed rather than only the current one, so a return reuses the blocks instead of laying the diff out again. The pending review a PR showed is kept for 90 seconds per PR, so a return does not spend a GraphQL call on it; opening the review popover still reads it.

## Considered Options

- **Keep replaced tabs open but hidden.** Every hidden tab would keep its watcher, its comment tick and its status polling, which spend quota while unseen.
- **Preload the PRs the reader is likely to open.** Ruled out by the GraphQL budget (ADRs 0117, 0118, 0119): a preload spends calls on PRs that are never opened.
- **Revalidate a kept tab in the background after showing it.** Shows a possibly stale diff for the length of a round trip, and spends a call on every return.
