# Every `gh` call is counted in memory, and its shape is all that is kept

_Area: git-github._

The owner's token ran out of GraphQL budget twice in a day and nothing could say which calls spent it. The one runner in `crates/er-github/src/cli.rs` now records every call in a ledger (`crates/er-github/src/ledger.rs`): its shape, which handle made it, how it ended, how long it took and, for `gh api --include` answers, the rate-limit headers. The ledger is always on, lives in memory only and is bounded: counts per shape and caller for this clock hour and the last, and a ring of the last few hundred calls.

## Choices that would surprise a reader

- **A shape, not the command.** Arguments are reduced to the subcommand, the `--json` field list, the REST endpoint with owner, repo, numbers, shas, paths and branch names as placeholders, and for GraphQL the names of the fields it selects, without their arguments. The ledger can then be copied into an issue or a log file without carrying a title, a body, a token or a private repository's name, and calls that differ only by PR number count as one.
- **Porcelain calls have no headers.** `gh pr view`, `gh pr checks` and `gh pr list` do not show the points they spent. Once a minute, and only when calls were made that minute, the desktop asks `gh api rate_limit`, which GitHub does not count, and records the GraphQL, core and search buckets. Points are attributed to the calls of each interval by difference. The sample bypasses the rate gate (ADR 0117) and the ledger's counts, so it neither resets the gate's growth nor shows up as a call.
- **A held call is recorded too.** A background call the gate refuses spawns nothing, but it shows in the ledger as held, so a loop that the gate is hiding is still visible.
- **Cache hits are not recorded.** The TTL caches answer above the runner, so a served-from-cache read never reaches it.
- **The per-call log is opt-in.** One line per call in the app log file is useful for a session of debugging and noise otherwise, so it is a switch the user turns on; the per-minute summary and the rate-limit notice's top shapes always reach the log.
- **The TUI records but shows nothing.** It shares the runner, so its calls are counted, but it has no summary, sampler or report.
