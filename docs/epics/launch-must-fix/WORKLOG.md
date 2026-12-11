# Worklog: launch-must-fix

> Done when: Every task in the Feature Board milestone Launch 1 · Must fix is merged into goal/launch-must-fix, skipped with a reason, or blocked on the owner; the goal branch is merged into staging
> Repo `VilfredSikker/easy-review`, base `goal/launch-must-fix`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-11T15:52Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `goal/launch-must-fix`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-45 | Claude diagram runs get the read-only tool ceiling | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1112 | merged at dee48ecb2 after an independent review (merge, no must-fix) |
| ER-57 | Arena runs read REVIEW.md from the tab source | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1116 | merged at 9a9594e21 after an independent review (merge; P2: no test for a remote tab with a clone, saved as a follow-up) |
| ER-191 | Staged and unstaged reviews stop marking every file stale | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1120 | merged at 1cb0298c9 after an independent review (merge); loader fix and branch-scope gap saved as ER-265 and ER-266 |
| ER-209 | Syntax highlighting stops writing into shared file objects | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1114 | merged at 632a1c66 |
| ER-247 | A lazy hunk parse stops refusing a mode switch | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1119 | merged at 193f612b |
| ER-145 | Accept a long review after the head moved (spec only) | opus | ⛔ blocked |  | Spec v1 on the board, status spec_review: 4 sub-tasks, 7 owner questions (OQ1 is a stored-format decision). Follow-ups ER-249..ER-251 |
| ER-211 | GitHub quota guard rails |  | ⛔ blocked |  | Nothing left to build: agents/gh-guard-2 merged as #1065. Waits on the owner's retest |
| ER-213 | Remote pages get core:default |  | ⛔ blocked |  | Capability grant: owner decision |
| ER-236 | Remote pages can create native menus |  | ⛔ blocked |  | Capability grant: owner decision |
| ER-205 | Desktop perf epic |  | ⛔ blocked |  | Last open sub-task ER-209 is PR #1114; the epic then waits on the owner's macOS retest |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |
| W1 | Approve the merges of #1114 (ER-209, head 3522f2cde) then #1119 (ER-247, head d1d30148f), one at a time with goal CI green between | Both have an independent merge verdict at those heads; gh pr merge waited 2h at the permission prompt twice | owner action | Nothing merged until approved |

## Decisions and learnings

- 2026-12-10 **Decision**: The arena REVIEW.md task's PR #293 cannot merge (closed, based on feature/er-5, edits the deleted er-engine crate); rebuilt as ER-57 from the same spec
- 2026-12-10 **Learning**: CI runs pull requests into staging, main and release only, so task PRs into the goal branch have no CI; the goal PR's CI is checked after each merge
- 2026-12-10 **Learning**: Reviewer agents could not post GitHub reviews: gh pr review waited at the permission prompt; the lead posts their review files

## Log

### 2026-12-10

- 09:31Z Goal branch created from origin/staging at 4eea3ed03; plan and brief written
- 09:34Z Goal PR #1105 opened (draft). Six agents started: ER-45, ER-57, ER-209 build; ER-247, ER-191 investigate; ER-145 spec
- 09:54Z ER-145 spec v1 saved to the board; ER-247 decision: build the generation() + kept-section fix, keep the #1084 resend; ER-191 decision: option A (per-file source by bucket), loader fix as a follow-up
- 10:31Z ER-45 #1112 merged at the reviewed head 7205e4dd1 (merge dee48ecb2); waiting for the goal PR CI before the next merge
- 11:51Z ER-57 #1116 merged at the reviewed head e2313b928 (merge 9a9594e21); goal CI was green after ER-45
- 14:01Z ER-191 #1120 merged at the reviewed head b75c409c9 (merge 1cb0298c9)
- 21:18Z Stopped with ER-209 and ER-247 approved by review but unmerged: the merge commands waited at the permission prompt

### 2026-12-11

- 15:33Z Merged origin/staging into the goal (cec670bcd, no conflicts, goal CI green); merged #1114 (ER-209)
- 15:52Z Merged #1119 (ER-247). Every buildable task is in the goal; follow-ups go to goal/launch-must-fix-follow-ups
