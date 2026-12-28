# Background GitHub calls are capped per process, and a rate limit is read from the bucket that ran out

_Area: git-github._

_Amends ADR 0117._

_Amended by ADR 0123: the desktop's pending-review read, a page read rather than a click, goes on the background handle._

_Amended by ADR 0127: the desktop's background loops pause below 10% of the GraphQL budget left, read from the ledger's last sample rather than a sample before each call._

_Amended by ADR 0206: the MCP server's bulk reads, `prs_query` and a batch `pr_stats`, go on the background handle._

The owner's GraphQL budget ran out a second time, at about 500 points a minute for ten minutes, while the desktop's own ledger (ADR 0118) showed little. The desktop's notice then named the core reset, an hour early, because a reset header can belong to another bucket and a porcelain `gh pr` error carries none. Two long-running TUIs from an older install were open at the time. Those builds predate the rate gate, and their calls never reach the desktop's ledger. In those builds, and in this one before this change, a watched refresh of a tab whose diff comes from GitHub (the PR diff, a PR tour, a PR branch view or `er --pr` without a checkout) spawned `gh pr diff` and two head checks on the user handle. The TUI sends the next watched refresh as soon as the last one lands, whether it succeeded or failed. A busy working tree, with an agent editing or a build writing, therefore drove three GraphQL reads and a REST diff per refresh, as fast as `gh` answered, through any block.

Now the one runner in `crates/er-github/src/cli.rs` does three more things. It asks `gh api rate_limit`, which GitHub does not count, which bucket ran out, and holds background calls until that bucket resets. It tells a secondary limit apart from a spent budget. It caps background calls per process with a token bucket (`crates/er-github/src/burst.rs`). Watched refreshes, in the TUI and the desktop, read GitHub through the background handle, so the gate and the cap apply to them.

## Choices that would surprise a reader

- **The bucket's reset wins over the error's.** On a spent-budget answer the runner reads `rate_limit` and takes the latest reset among the GraphQL and core buckets that are at zero. It skips the read while a spent-budget block already holds, so a run of refused user calls does not spawn a read each. If no bucket is at zero, an answer that carried its own reset keeps it, and one with no reset is held as a slow-down, because a guessed hourly hold would be wrong. If the read fails, the error's own reset or the guess stands.
- **A secondary limit is its own kind.** GitHub's "secondary rate limit" and "abuse detection" answers, and a 403 or 429 with `retry-after` and budget left, are held for `retry-after`, or for the growing guess when it is absent. They never take an hourly reset, even when the answer carries one. The notice says GitHub asked er to slow down, and a slow-down's error names the time the hold ends, guessed or not, since that is when er tries again. The user hears once per episode of each kind, so a slow-down that turns into a spent budget is told twice.
- **The cap counts calls, not points.** A call's price is known only after it runs, and most background calls cost one point and none more than a few (ADR 0119). The bucket holds 60 calls and refills one every 3 seconds: 1,200 an hour, about a quarter of the hourly budget, and far under the roughly 2,000 points a minute at which GitHub's secondary limit starts. It covers the bursts seen in normal use, about 36 points in 15 seconds.
- **A call over the cap is skipped, not delayed.** The loops on the background handle treat a rate-limit error as "not now" and come back on their own timer, with back-off (ADR 0117). A status fetch that meets one partway through publishes nothing, so a skip never overwrites a good stored status with empty details. A delay would park the caller's thread, let the queue grow with reads that are stale by the time they run, and hide a runaway loop as slowness. A skipped call fails at once with a rate-limit error of its own kind, which never starts a block or a notice.
- **User calls are never capped and do not spend the bucket.** A click spends one request and gets GitHub's real answer. Local `gh` commands such as `gh auth token` are not counted either.
- **The ledger records a skip as held.** It spawned nothing, as with a gate hold, so the usage report's shape does not change. The first skip in a run logs a warning with the hour's top shapes, so the loop that hit the cap can be named.
- **A watched refresh is background even though a person's edit caused it.** A file change cannot change a diff that GitHub renders. A refresh is still needed for a push, and the cap leaves room for that. The next change asks again, so a skipped one is not lost.
- **A one-shot reload stays on the user handle.** The desktop's reload when a tab's checkout moves, and the refresh after a risk-rules commit, are each asked for once, and nothing asks again. Held or skipped, they would leave the tab stale.

## Considered Options

A block stored on disk and shared by every `er` process would have stopped the old TUIs' calls only if they had read it, and they predate it. It is a stored-format decision and is not built. Reading the remaining budget and pausing background calls below a floor was the other option. It needs a sample before calls, which the porcelain commands do not give. It is not built either.
