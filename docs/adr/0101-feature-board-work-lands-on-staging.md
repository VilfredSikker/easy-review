# Feature Board work lands on staging, which is meant to reach main through a release PR

_Area: tooling._

_Amends ADR 0027._

_Amended by ADR 0103: until 1.0.0 ships, everything (bug fixes included) targets staging, and multi-PR work reaches it through a goal branch instead of per-task PRs._

The Feature Board sends its tasks to a `staging` branch (FB-159, PR #575). Commit 80beea788 adds that the board merges them there once CI is green. PR #575's description says `staging` was cut from `main` the day it was written, 2026-11-16, and had no commits of its own yet. `staging` is meant to reach `main` through one release PR, which CI treats as it treats a `release/*` PR into `main` (aec56103b). No PR from `staging` into `main` has been opened so far, so that last step has not happened yet. This adds a third target to ADR 0027, which names only `main` for bug fixes and the current `release/v*` for everything else.

It also departs from the "Branching & release" section of the root `CLAUDE.md`, which still sends everything that is not a bug fix to the current release branch and does not mention `staging`.

No commit, PR or doc records why the Feature Board targets `staging` instead of the current release branch. That reason is a gap.

## What merges into staging

Four PRs have targeted `staging` so far: #636, #864, #883 and #918. None of them is a Feature Board task, so the board's own merges into `staging` are not yet shown by any PR.

- **Goal branches.** `goal/staging-architecture-review` opened its PR against `staging` (#918), which is still open.
- **`main`, after fixes land there.** Bug fixes still go to `main` under ADR 0027, so a sync PR with `main` as its head brings them into `staging`. #636 did this, and its description asks for it to be merged before the next release.
- **`release/v1.0.0`.** The two had drifted, so `staging` was merged into a branch cut from `release/v1.0.0` (90f7ef192) and that branch was merged into `staging` (#883), leaving `staging` with release's tree and its history. #883 asked for a merge commit so that history lands in `staging`; a squash would drop it. Comment removal continues on `release/v1.0.0` under ADR 0076, and the PR that ran it against `staging`'s older code (#864) was closed unmerged; #883's description says merging it first would have left 289 conflicting files.

## What CI runs

- A PR into `staging` runs only the jobs for the areas it changed, as a PR into `release/*` does (`.github/workflows/ci.yml`, `pull_request` branches). Before 80beea788 added `staging` to that list, these PRs had no checks.
- A push to `staging` runs nothing: the `push` branch list leaves it out, while a push to `main` or `release/*` runs every job.
- A PR from `staging` into `main` also ran the CRAP report job, which was limited to a PR into `main` whose head is `release/*` or `staging`. aec56103b calls that PR the release PR. The job was removed for 1.0.0 (ADR 0104), and no such PR has been opened, so it never ran for `staging`.

## Consequences

- The release-branch resolver in the root `CLAUDE.md` matches `release/v*` only, so it never returns `staging`. Work that should land on `staging` has to be pointed there by the Feature Board or the task.
- `staging` takes from both `main` and `release/v1.0.0`, so each needs a sync PR into it when it moves ahead.
- How `staging` is released is not settled in any doc: the release PR is named in a commit and in CI, and no such PR exists yet.
- As in ADR 0027, nothing enforces the target: CI does not check where a PR points.
