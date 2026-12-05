# Feature Board work lands on staging, which reaches main through a release PR

_Area: tooling._

_Amends ADR 0027._

The Feature Board sends its tasks to a `staging` branch and merges them there once CI is green (FB-159; commit 80beea788, PR #575). `staging` was cut from `main` on 2026-11-16, at the merge of #575, and reaches `main` through one release PR from `staging`, which CI treats as it treats a `release/*` PR into `main`. This adds a third target to ADR 0027, which names only `main` for bug fixes and the current `release/v*` for everything else.

No commit, PR or doc records why the Feature Board targets `staging` instead of the current release branch. That reason is a gap.

## What merges into staging

- **Feature Board tasks and goal branches.** A goal branch opens its PR against `staging` (#918 from `goal/staging-architecture-review`).
- **`main`, after fixes land there.** Bug fixes still go to `main` under ADR 0027, so a sync PR with `main` as its head brings them into `staging`, to be merged before the next release (#636).
- **`release/v1.0.0`.** The two had drifted, so `staging` was merged into a branch cut from `release/v1.0.0` (90f7ef192) and that branch was merged into `staging` (#883), leaving `staging` with release's tree and its history. #883 asked for a merge commit so that history lands in `staging`; a squash would drop it. Comment removal continues on `release/v1.0.0` under ADR 0076, and the PR that ran it against `staging`'s older code (#864) was closed unmerged because it would have left 289 conflicting files.

## What CI runs

- A PR into `staging` runs only the jobs for the areas it changed, as a PR into `release/*` does (`.github/workflows/ci.yml`, `pull_request` branches). Before #575 these PRs had no checks.
- A push to `staging` runs nothing: the `push` branch list leaves it out, while a push to `main` or `release/*` runs every job.
- The PR from `staging` into `main` is the release PR, so it also runs the CRAP report job, which is limited to a PR into `main` whose head is `release/*` or `staging`.

## Consequences

- The release-branch resolver in the root `CLAUDE.md` matches `release/v*` only, so it never returns `staging`. Work that should land on `staging` has to be pointed there by the Feature Board or the task.
- `staging` takes from both `main` and `release/v1.0.0`, so each needs a sync PR into it when it moves ahead.
- As in ADR 0027, nothing enforces the target: CI does not check where a PR points.
