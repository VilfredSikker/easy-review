# GitHub reads on the status loop are TTL-cached behind a generation guard

_Area: git-github._

The desktop's status loop asks about the open PR every 30 seconds, and every answer costs a `gh` process and, for API calls, rate-limit budget (ADR 0026). Most of what it asks changes rarely, so `CliGitHub` keeps per-key TTL caches (`crates/er-github/src/cache.rs`) for repository facts, PR comment bundles and branch state. A cache that can be invalidated while a fetch is in flight needs a rule for which answer wins, and `er`'s own writes have to show at once rather than after the TTL.

## Choices that would surprise a reader

- A fetched value is stored only if the cache's generation did not move while the fetch ran. An invalidation or a write made during the lookup would otherwise be overwritten by the older answer.
- Repository merge settings, merge-queue state and the admin-bypass answer are cached for minutes per repository or base branch: they rarely change, and one query per key per TTL keeps the 30s loop off the rate limit.
- A closed PR's branch existence is cached for minutes too, and delete and restore write the entry directly, so the merge box reflects its own action at once.
- When the repository deletes merged branches itself, a "present" answer is kept only briefly: right after the merge the branch is about to vanish, and a full-TTL entry would show Delete for minutes. It is still cached rather than asked on every poll, because GitHub skips that delete for a protected branch or the base of another PR, which can stay present indefinitely.
- Branch cache keys keep the branch name's case while owner and repo are lowercased: branch names are case-sensitive on GitHub, owner and repository names are not.
- Origin `owner/repo` per repository root is cached with a short TTL. `git remote get-url` runs on every agent spawn for a remote PR, and the remote is effectively static. The repository a numbered pull request belongs to is kept for the same time, since every comment write and pull asks for it (ADR 0053).
- Pushing a comment drops every cached PR comment bundle. A comment pushed while the bundle's TTL is warm would be missing from it, and the next pull would drop it from `github-comments.json`.
