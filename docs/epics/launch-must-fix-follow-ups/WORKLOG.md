# Worklog: Launch 1 must-fix follow-ups

> Done when: every buildable follow-up merged into staging through one goal PR, or stopped with findings on the board
> Repo `VilfredSikker/easy-review`, base `goal/launch-must-fix-follow-ups`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-11T15:58Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `goal/launch-must-fix-follow-ups`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-269 | ER-191 test bucket check | sonnet | 🟡 in progress |  |  |
| ER-266 | Branch scope from staged tab | opus | ⬜ planned |  |  |
| ER-271 | Arena REVIEW.md remote clone test | sonnet | ⬜ planned |  |  |
| ER-268 | Renamed file carry test | sonnet | ⬜ planned |  |  |
| ER-265 | Staged/unstaged whole-stale (explore first) | opus | ⬜ planned |  |  |
| ER-267 | Flaky accepted-flow test | opus | 🟡 in progress |  |  |
| ER-251 | validation.json shifted rows (explore first) | opus | ⬜ planned |  |  |
| ER-270 | FlatDiffView overlay call-site test | sonnet | 🟡 in progress |  |  |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |

## Decisions and learnings

- 2026-12-11 **Decision** (owner): Owner asked to work the must-fix follow-ups. They go on their own goal branch so #1105 is not held. ER-249 and ER-250 not built: stored-format, wait on ER-145 owner answers. ER-265 and ER-251 explore first. Disk at 95%: one warm Rust clone (R1) works tasks one after another, one more for R2, the UI clone for ER-270.

## Log

### 2026-12-11

- 15:58Z Goal PR #1128 opened (draft). Wave one: ER-269 (R1), ER-267 (R2), ER-270 (UI). ER-271 renumbered from 264 (duplicate of er-195--tui-refused-round-outcomes).
