# Worklog: launch must-fix follow-ups round 2

> Done when: ER-273, ER-277 and ER-274 merged into the goal and the goal merged into staging
> Repo `VilfredSikker/easy-review`, base `goal/launch-must-fix-follow-ups-2`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-14T10:51Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `goal/launch-must-fix-follow-ups-2`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-273 | decline race in flows_tests | sonnet | ✅ done | 1147 |  |
| ER-277 | TUI triage stale tag test | sonnet | ✅ done | 1148 |  |
| ER-274 | other scope mismatches | opus | ✅ done | 1149 |  |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |

## Decisions and learnings

## Log

### 2026-12-14

- 09:22Z Goal branch cut from staging at b02dadfcc; PLAN written
- 09:23Z Goal PR #1146 opened (draft). ER-273 (sonnet, clone fu2-tui) and ER-274 (opus, clone fu2-274) delegated; ER-277 follows ER-273 in fu2-tui
- 09:35Z ER-273 PR #1147 opened at e64c24165, reviewer started. ER-277 delegated in its own clone fu2-277
- 09:46Z ER-273 #1147 merged at d5640dae after review (verdict merge, reviewed head e64c2416). Reviewer nits: settle already panics so the assert never fails; check could also exclude wrong messages
- 09:48Z ER-277 PR #1148 opened at ce963b95, reviewer started (asked to run the full er-tui suite)
- 10:39Z ER-277 #1148 merged at 0d84624f: review said merge with a P2 (no Branch case), fix round added it, re-review approved a4098f62
- 10:39Z ER-274 PR #1149 opened at 0785b7a3, no stop condition; opus reviewer started
- 10:51Z ER-274 #1149 merged at 7881bf78 after review (verdict merge, reviewed head 0785b7a3). Follow-ups saved: 'ER-278 er-191--branch-scope-from-staged--other-scope-mismatches--arena-scope-routing; ER-279 er-191--branch-scope-from-staged--other-scope-mismatches--rerun-resume-scope-test'
