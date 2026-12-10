# Worklog: Launch 2 · Quick wins

> Done when: every milestone task merged into goal/launch-quick-wins, stopped with notes, or skipped; goal branch merged into staging
> Repo `VilfredSikker/easy-review`, base `goal/launch-quick-wins`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-10T09:33Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `goal/launch-quick-wins`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-199 | Prompt values with braces render doubled | sonnet | ⬜ planned |  |  |
| ER-194 | A malformed people_needed entry saves back empty | opus | ⬜ planned |  |  |
| ER-195 | Desktop shows a refused round (nothing changed, step back) as an error | opus | ⬜ planned |  |  |
| ER-217 | Pending-review start refuses a moved head | sonnet | ⬜ planned |  |  |
| ER-241 | Card asks on a remote PR tab: tell the agent to judge from the diff | sonnet | ⬜ planned |  |  |
| ER-243 | Fetch the PR head for a card ask when it is not local | sonnet | ⬜ planned |  |  |
| ER-244 | Reword 'against the current code' in the card Ask AI tooltips | sonnet | ⬜ planned |  |  |
| ER-245 | Don't count an unseen pin delete bar as a strike | sonnet | ⬜ planned |  |  |
| ER-246 | Keep a pin card click from being lost to a re-render | opus | ⬜ planned |  |  |
| ER-248 | Don't let a resent older mode switch win over a newer one | opus | ⬜ planned |  |  |
| ER-228 | Overview polish: long label chips truncate; wire the overflow check | sonnet | ⬜ planned |  |  |
| ER-102 | Flaky test: a_pin_landing_during_a_desktop_update_survives | opus | ⬜ planned |  |  |
| ER-169 | Remove the CRAP score tooling for 1.0.0 | - | ✅ done | https://github.com/VilfredSikker/easy-review/pull/958 | merged into staging on 2026-12-05 before this goal |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |

## Decisions and learnings

- 2026-12-10 **Decision**: CI runs on pull requests into staging, not into goal/*, so task PRs get no CI. Local gates plus the review are the task gate; the goal PR into staging runs CI on every push and is checked before the next merge in the same area.
- 2026-12-10 **Decision**: Follow-ups go on the board as explored, not backlog: the easy-review project runs triage on backlog. prUrl is set only at done, since the ci, conflicts and mergeReady automations key on it.
- 2026-12-10 **Decision**: Task clones live at ~/.claude-worktrees/er-v1/review-qw-er-NNN so the wrapper (epic-run.sh) and the clean-up script (rm-scratch.sh) both accept them; each clone keeps its own target dir and is deleted after its PR merges.
- 2026-12-10 **Learning**: ER-169 was already done: PR #958 removed the CRAP tooling and ADR 0104 supersedes ADR 0028.

## Log

### 2026-12-10

- 09:33Z Goal branch goal/launch-quick-wins created from origin/staging 4eea3ed03.
