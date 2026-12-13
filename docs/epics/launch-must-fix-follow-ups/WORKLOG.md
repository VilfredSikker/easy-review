# Worklog: Launch 1 must-fix follow-ups

> Done when: every buildable follow-up merged into staging through one goal PR, or stopped with findings on the board
> Repo `VilfredSikker/easy-review`, base `goal/launch-must-fix-follow-ups`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-13T16:39Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `goal/launch-must-fix-follow-ups`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-269 | ER-191 test bucket check | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1132 |  |
| ER-266 | Branch scope from staged tab | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1138 |  |
| ER-271 | Arena REVIEW.md remote clone test | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1142 |  |
| ER-268 | Renamed file carry test | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1143 |  |
| ER-265 | Staged/unstaged whole-stale (explore first) | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1144 |  |
| ER-267 | Flaky accepted-flow test | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1134 |  |
| ER-251 | validation.json shifted rows (explore first) | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1139 |  |
| ER-270 | FlatDiffView overlay call-site test | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1137 |  |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |

## Decisions and learnings

- 2026-12-11 **Decision** (owner): Owner asked to work the must-fix follow-ups. They go on their own goal branch so #1105 is not held. ER-249 and ER-250 not built: stored-format, wait on ER-145 owner answers. ER-265 and ER-251 explore first. Disk at 95%: one warm Rust clone (R1) works tasks one after another, one more for R2, the UI clone for ER-270.
- 2026-12-12 **Decision** (lead): ER-251 ships as an interim in-memory fix (a moved line drops the stamped text so ADR 0114 places the row by line); the anchor_at re-anchor needs a validation.json field and stays with ER-145 OQ2.
- 2026-12-13 **Learning** (lead): An implementer's reported fmt-check passed while CI's cargo fmt --check failed (#1142). Reviewers now run cargo fmt --all -- --check themselves.

## Log

### 2026-12-11

- 15:58Z Goal PR #1128 opened (draft). Wave one: ER-269 (R1), ER-267 (R2), ER-270 (UI). ER-271 renumbered from 264 (duplicate of er-195--tui-refused-round-outcomes).

### 2026-12-12

- 11:34Z 1Password unlocked by the owner; ER-270, ER-266 and ER-251 committed. Merged #1132 (ER-269) at 99a8ef1a and #1134 (ER-267) at 150ba5a3 with the owner's approval, goal CI green between them. Reviews running on #1137, #1138, #1139.

### 2026-12-13

- 16:39Z Merged #1138 (ER-266), #1139 (ER-251), #1137 (ER-270, after one fix round), #1142 (ER-271), #1145 (rustfmt for ER-271's test; #1142 turned Format red), #1143 (ER-268), #1144 (ER-265). Every buildable follow-up is merged; ER-249 and ER-250 wait on the owner's ER-145 answers.
