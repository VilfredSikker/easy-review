# Worklog: Launch follow-ups: the seven follow-ups (ER-258 to ER-264) saved during the Launch 2 · Quick wins goal

> Done when: every follow-up merged into staging through one goal PR, or stopped with findings on the board
> Repo `VilfredSikker/easy-review`, base `staging`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-11T15:24Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `staging`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-259 | Other leniently parsed config sections may lose values on save | sonnet | ⬜ planned |  |  |
| ER-264 | TUI shows a refused round with error wording | sonnet | ⬜ planned |  |  |
| ER-261 | Desktop project list can go stale on a same-instant write | opus | ⬜ planned |  |  |
| ER-260 | Reword 'current code' in agent prompts and export text | sonnet | ⬜ planned |  |  |
| ER-262 | Keep a pin bubble click from being lost to a re-render | sonnet | ⬜ planned |  |  |
| ER-263 | Browser tests need a newer Playwright headless shell | sonnet | ⬜ planned |  |  |
| ER-258 | Tell the user when a people_needed entry cannot be read | opus | ⬜ planned |  |  |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |

## Decisions and learnings

- 2026-12-11 **Decision** (owner): Owner asked to work the seven follow-ups from the Launch 2 goal. Same rules as that goal; base and target is goal/launch-follow-ups, merged into staging in one PR. The project goal branches named in older notes (goal/review-flow, goal/browser-refactor) no longer exist, so ER-262/263/264 go here too.
- 2026-12-11 **Decision**: Waves of at most three clones (disk at 94%): ER-259, ER-264, ER-261 first; then ER-260, ER-262, ER-263; ER-258 after ER-259 merges, since both edit config. ER-258 and ER-263 are explore-first: a wire or serde change, a CI change or a shared Playwright cache install goes to the owner.
- 2026-12-11 **Decision**: After every task merge, check the goal PR check-runs before merging the next one (Launch 2 lesson: a failed goal CI run after #1123 went unseen until the end gate).

## Log

### 2026-12-11

- 15:22Z Goal branch goal/launch-follow-ups created from staging 5620ad820.
- 15:24Z Wave one started: ER-259, ER-264, ER-261.
