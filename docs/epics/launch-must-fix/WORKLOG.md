# Worklog: launch-must-fix

> Done when: Every task in the Feature Board milestone Launch 1 · Must fix is merged into goal/launch-must-fix, skipped with a reason, or blocked on the owner; the goal branch is merged into staging
> Repo `VilfredSikker/easy-review`, base `goal/launch-must-fix`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-10T09:34Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `goal/launch-must-fix`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-45 | Claude diagram runs get the read-only tool ceiling | opus | 🟡 in progress |  | implementer started |
| ER-57 | Arena runs read REVIEW.md from the tab source | opus | 🟡 in progress |  | implementer started; PR #293 not mergeable, fresh build |
| ER-191 | Staged and unstaged reviews stop marking every file stale | opus | 🟡 in progress |  | investigating; stops on a stored-format change |
| ER-209 | Syntax highlighting stops writing into shared file objects | sonnet | 🟡 in progress |  | implementer started |
| ER-247 | A lazy hunk parse stops refusing a mode switch | opus | 🟡 in progress |  | investigating the two options first |
| ER-145 | Accept a long review after the head moved (spec only) | opus | 🟡 in progress |  | spec writer started |
| ER-211 | GitHub quota guard rails |  | ⛔ blocked |  | Nothing left to build: agents/gh-guard-2 merged as #1065. Waits on the owner's retest |
| ER-213 | Remote pages get core:default |  | ⛔ blocked |  | Capability grant: owner decision |
| ER-236 | Remote pages can create native menus |  | ⛔ blocked |  | Capability grant: owner decision |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |

## Decisions and learnings

- 2026-12-10 **Decision**: The arena REVIEW.md task's PR #293 cannot merge (closed, based on feature/er-5, edits the deleted er-engine crate); rebuilt as ER-57 from the same spec
- 2026-12-10 **Learning**: CI runs pull requests into staging, main and release only, so task PRs into the goal branch have no CI; the goal PR's CI is checked after each merge

## Log

### 2026-12-10

- 09:31Z Goal branch created from origin/staging at 4eea3ed03; plan and brief written
- 09:34Z Goal PR #1105 opened (draft). Six agents started: ER-45, ER-57, ER-209 build; ER-247, ER-191 investigate; ER-145 spec
