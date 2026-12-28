# Goal: Launch 1 · Must fix

The Feature Board milestone `easy-review--launch-must-fix`, landed on `staging` before the 1.0.0 launch through `goal/launch-must-fix` (ADR 0103). Board: https://claude.ai/artifact/JfHRDzatazCcfG8dVrw1jd. Each task's request, spec and log live on its board card; this file records what was verified against `origin/staging` at `4eea3ed03` on 2026-12-10 and how the work is split.

## Rules for this goal

- One task per PR, from `epic/<id>-<slug>` into `goal/launch-must-fix`. No rebase, no force-push.
- Task PRs get no CI: `.github/workflows/ci.yml` runs pull requests into `staging`, `main` and `release/**` only. Local checks are the task gate; the goal PR into `staging` runs CI after every merge. Merge one task at a time and wait for the goal PR to be green before the next merge.
- A fresh independent reviewer per PR, and again after every fix push. Merge only at the reviewed head.
- Every fix carries a regression test that fails before the fix and passes after, proven by planting the break and reverting it in one command.
- No stored-format, serde, `KIND` or `VERSION` change without the owner. No capability changes (ER-213, ER-236).

## Tasks

### ER-45: Claude diagram runs get the read-only tool ceiling

Branch `epic/er-45-diagram-tools`. Spec v2 on the board, re-anchored: the code it names moved from er-engine to `crates/er-service/src/agent_jobs/stage_job.rs` (`IMPORTANCE_READ_ONLY_TOOLS`, `DIAGRAM_READ_ONLY_TOOLS`, `validate_importance_launch`), and the target is the goal branch, not a release branch. Scope, tests and acceptance criteria are otherwise the spec's. Diagrams lose their Bash read commands (owner decision FB-152). ADR 0022's Claude row changes.

### ER-57: arena runs read REVIEW.md from the tab's source

Branch `epic/er-57-arena-review-md`. Board task `er-5--arena-remote-review-md`. Its PR #293 was closed unmerged against `feature/er-5`, which edited the deleted er-engine crate, so it cannot be merged; this is a fresh build of the same spec. The bug is still on staging: `store_review_md` in `crates/er-service/src/review_flow/arena/orchestrator.rs` builds a `ReviewMdSource::Git` from the run's repo root and base branch, so a remote tab with no clone gets no REVIEW.md and a clone reads the unprefixed local base. The arena inputs carry the text collected from the tab's review-md source, as every other review path does (ADR 0046).

### ER-191: staged and unstaged reviews mark nearly every file stale

Branch `epic/er-191-scope-stale-files`. `compute_stale_files` in `crates/er-core/src/tab_refresh.rs` and the loader judge per-file hashes against the branch diff, while a staged or unstaged review was written against that scope's diff. Judge each review against the diff it was written from. If the sidecar does not already record which diff that was, stop and report: adding a field is a stored-format change for the owner.

### ER-209 (ER-205): syntax highlighting stops writing into shared file objects

Branch `epic/er-209-highlight-immutable`. UI only. `desktop-ui/src/lib/highlightPlan.ts` sets `file.hunks` in place on file objects that page rebuilds now share (memoised since #1052). Highlighting returns new objects instead. This is ER-205's last open sub-task; ER-205 itself then waits on the owner's macOS retest.

### ER-247: a lazy hunk parse stops refusing a mode switch

Branch `epic/er-247-set-mode-parse`. On a diff over the lazy-parse threshold, the hidden layer's `ParseFiles` lands between `set_mode`'s snapshot and its load, and `crates/er-service/src/content.rs` refuses the load as `Moved`. PR #1084 resends up to three times; this fixes the source. The implementer reads both options from the card (ignore `Parsed` in a mode switch's since check, or defer the hidden layer's hunk requests until a pending `set_mode` lands), recommends one with evidence, and the lead decides before code. The #1084 resend stays unless the decision removes it. Regression test: a service test where a parse lands between the snapshot and the load.

### ER-145: accept a long review after the head moved (spec only)

No code in this goal. A spec is written on the board and the task goes to `spec_review` for the owner. Anything that changes accepted-run or finding records goes under open owner questions.

## Not built here

- ER-211 (GitHub quota guard rails): no branch left to finish. `agents/gh-guard-2` merged as #1065; no other `agents/gh-*` branch is unmerged. Waits on the owner's retest with a Copy GitHub usage report.
- ER-213 and ER-236 (remote-page capability grants): wait on the owner's decision.
