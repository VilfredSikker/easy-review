# Background GitHub refresh follows the window's focus and the GraphQL budget left

_Area: git-github._

_Amends ADR 0122._

The owner asked for fresher PR data once the budget fixes of ADRs 0117 to 0123 had landed. One fixed cadence could not serve that: fast enough to feel live it spends points while nobody looks, and slow enough to be safe it leaves the PR being read stale. So the desktop's background loops (status, head probe, comment tick, PR list) now take their intervals from one policy, `crates/er-desktop/src/cadence.rs`, which reads two signals. One is the main window's state from Tauri's focus and resize events. The other is the GraphQL budget left, as the ledger (ADR 0118) last saw it. A focused window refreshes the active PR every 30 seconds and the active project's PR list every 2 minutes. An unfocused window keeps the cadence these loops had before. A hidden or minimised one slows the PR loops to 5 minutes.

## Choices that would surprise a reader

- **Unfocused is not idle.** A reviewer following an agent often watches er on a second screen while typing elsewhere, so a window that has lost focus but is still shown keeps the earlier cadence rather than slowing. Only a hidden or minimised window slows further. The PR list and inbox sweep stay at 10 minutes even then, because the inbox's native notifications come from that sweep.
- **The budget is read, never asked for.** The tier comes from the newest GraphQL bucket the ledger holds: the per-minute `gh api rate_limit` sample, which GitHub does not count, or the rate-limit headers on any `gh api graphql` answer. An observation past its reset counts as unknown, which is treated as plenty. So the tier can be up to a minute old, and it can move only while er makes calls or the minute sample runs. ADR 0122 turned down a floor because it would need a sample before each call. A sample a minute old is enough to choose a cadence, so this floor is built on it. The burst cap and the rate gate still guard each call.
- **Below 30% the window does not matter; below 10% the loops stop.** Under 30% of the limit left, a focused window gets the earlier cadence. Under 10%, the background loops make no calls until the bucket's reset passes. User calls are never held. Each tier change logs one line.
- **A regain wakes the loops; it does not start a fetch.** When the window gains focus, the sleeping loops wake and check their data against the focused intervals. The PR list is due when it is older than 30 seconds. So a regain refreshes only what is stale, and focusing the window again soon after costs nothing. The first focus at launch is not a regain, so launch stays quiet, as ADR 0117 intends. A loop that is backing off after a failure sleeps out its wait.
- **The fast list refresh needs a PR tab.** It refreshes one remote, the active PR tab's when that is a registered project, else the active project's. With no PR tab open, the only calls are the 10-minute sweep, as before.
- **The cap was not raised.** The focused cadence makes about 13 background calls a minute with one PR tab open. The bucket refills 20 a minute (ADR 0122), so the cap still has room for the hover prefetch and page-driven reads.
