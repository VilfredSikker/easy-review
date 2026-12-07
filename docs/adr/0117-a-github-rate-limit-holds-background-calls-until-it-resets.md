# A GitHub rate limit holds background calls until it resets

_Area: git-github._

_Amends ADR 0026._

The desktop kept calling `gh` through a GitHub rate limit, and the user's token ran out of budget for the hour. Its timers retried every 30 to 45 seconds after a failure, and a `pr_status` read with no stored status started a fetch whose end moved the PR's version, so the page read again and the read started the next fetch, back to back. Now the one runner in `crates/er-github/src/cli.rs` records a block when any call answers `RateLimited`: until the reset time GitHub sent, or one minute from now when it sent none. Until then a background call fails at once with a `RateLimited` error and spawns no `gh`. A call the user asked for still runs.

## Choices that would surprise a reader

- **The caller says which it is by the handle it holds.** `GitHub::background()` returns a view over the same runner, caches and block. The handle a front end starts with is user-initiated. Every desktop timer and sweep holds the background view: the head probe, the status loop, the comment tick, the PR list and inbox sweeps, the hover prefetch, and the status fetch a `pr_status` read starts. Everything a command runs is user-initiated, so a click may spend one request, and its answer tells the user the truth. A per-call option was the alternative. It would have changed every method on the port, and the timers would still have had to pass it everywhere. With the handle, a loop picks its handle once.
- **The block is not a cache entry.** ADR 0087 still holds: a failure is never stored as an answer. A cached answer still serves while the block lasts, and a key with no cached answer fails like any other background call.
- **The block lives in one process.** The TUI, the desktop and `er-mcp` each keep their own, so one of them can still spend budget the others have run out of. A shared block file is not built yet.
- **An unknown reset is not shown as a time.** Porcelain commands (`gh pr view`, `gh pr checks`) report a rate limit with no headers. The block lasts a minute, and the message says "try again in about a minute" instead of a clock time made up from that guess.
- **A `pr_status` read retries a failed fetch on a growing delay.** A read starts a fetch only when this PR has had no attempt within its wait. The wait is 30 seconds after a fetch, then grows with each failure, with jitter, up to five minutes. The head probe, the status loop and the comment tick back off the same way, and a success resets them.
- **The user hears once per block.** When a block begins, the desktop shows one notice with the reset time. Background calls that fail inside the block show nothing more. A command still reports its own failure.
