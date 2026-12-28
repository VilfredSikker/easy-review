# Worklog: Launch 2 · Quick wins

> Done when: every milestone task merged into goal/launch-quick-wins, stopped with notes, or skipped; goal branch merged into staging
> Repo `VilfredSikker/easy-review`, base `goal/launch-quick-wins`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-10T14:16Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `goal/launch-quick-wins`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-199 | Prompt values with braces render doubled | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1110 | implementer on epic/er-199-prompt-brace-values |
| ER-194 | A malformed people_needed entry saves back empty | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1111 | implementer on epic/er-194-people-needed-roundtrip |
| ER-195 | Desktop shows a refused round (nothing changed, step back) as an error | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1118 | review: step-back needs a notice outside the Findings tab |
| ER-217 | Pending-review start refuses a moved head | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1123 | plus #1124: test moved to a PR tab; working-tab add refused like submit |
| ER-241 | Card asks on a remote PR tab: tell the agent to judge from the diff | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1113 | implementer on epic/er-241-remote-pr-ask-guidance |
| ER-243 | Fetch the PR head for a card ask when it is not local | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1121 | implementer on epic/er-243-ask-fetch-pr-head |
| ER-244 | Reword 'against the current code' in the card Ask AI tooltips | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1107 | implementer on epic/er-244-ask-tooltip-wording |
| ER-245 | Don't count an unseen pin delete bar as a strike | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1108 | review: add ADR 0128 line |
| ER-246 | Keep a pin card click from being lost to a re-render | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1117 | implementer on epic/er-246-pin-card-click-rerender |
| ER-248 | Don't let a resent older mode switch win over a newer one | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1122 | implementer on epic/er-248-resend-latest-mode-only |
| ER-228 | Overview polish: long label chips truncate; wire the overflow check | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1115 | implementer on epic/er-228-label-chip-truncate |
| ER-102 | Flaky test: a_pin_landing_during_a_desktop_update_survives | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/632 | already fixed by 5e0c6a0fd and b508c962b in #632; reproduced and proven, no new PR |
| ER-169 | Remove the CRAP score tooling for 1.0.0 | - | ✅ done | https://github.com/VilfredSikker/easy-review/pull/958 | merged into staging on 2026-12-05 before this goal |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |

## Decisions and learnings

- 2026-12-10 **Decision**: CI runs on pull requests into staging, not into goal/*, so task PRs get no CI. Local gates plus the review are the task gate; the goal PR into staging runs CI on every push and is checked before the next merge in the same area.
- 2026-12-10 **Decision**: Follow-ups go on the board as explored, not backlog: the easy-review project runs triage on backlog. prUrl is set only at done, since the ci, conflicts and mergeReady automations key on it.
- 2026-12-10 **Decision**: Task clones live at ~/.claude-worktrees/er-v1/review-qw-er-NNN so the wrapper (epic-run.sh) and the clean-up script (rm-scratch.sh) both accept them; each clone keeps its own target dir and is deleted after its PR merges.
- 2026-12-10 **Learning**: ER-169 was already done: PR #958 removed the CRAP tooling and ADR 0104 supersedes ADR 0028.
- 2026-12-10 **Decision** (owner, W1): ER-217: add expected_head to Command::AddPendingReviewComment (wire change) so a pending review never starts on a moved head? → Add expected_head: String to AddPendingReviewComment (option 1)

## Log

### 2026-12-10

- 09:33Z Goal branch goal/launch-quick-wins created from origin/staging 4eea3ed03.
- 09:35Z Goal PR #1106 opened. ER-169 marked done on the board (#958). Implementers started: ER-199, ER-217, ER-244, ER-245, ER-194.
- 09:38Z ER-244 merged (#1107).
- 10:08Z ER-245 merged (#1108).
- 10:27Z ER-194 merged (#1111).
- 10:31Z ER-199 merged (#1110).
- 10:31Z Follow-ups added on the board as explored: ER-258, ER-259 (from ER-194), ER-260 (from ER-244).
- 10:34Z ER-241 merged (#1113).
- 10:56Z ER-228 merged (#1115).
- 11:01Z ER-102: the race (mtime-only record cache key) was fixed in #632 on 2026-11-19; reproduced before and proven after, no PR needed.
- 11:54Z ER-246 merged (#1117).
- 12:02Z ER-248 merged (#1122).
- 12:02Z 1Password signing was locked from about 11:05 to 11:51; the owner unlocked it and approved option 1 for ER-217. Commits for ER-195, ER-243 and ER-248 were finished by the lead.
- 12:04Z ER-243 merged (#1121).
- 12:31Z ER-217 merged (#1123).
- 13:12Z ER-195 merged (#1118).
- 13:12Z All milestone tasks merged or closed; ER-264 follow-up added (TUI refused-round wording). Running the end gate (just ci, just docs-check) on the goal tip.
- 13:35Z End gate: just ci failed on er-tui review_hub_tests::the_review_kind_adds_to_the_pending_review (no pending comment posted after ER-217); clears_tests flaked once under load. Fix started on epic/er-217-working-tab-head.
- 14:16Z #1124 merged (ER-217 test moved to a PR tab; working-tab add refused like submit). End gate on 889b49622: just ci exit 0 (fmt, clippy, lint-ui, docs-check, comment gates, protocol-check, tests, headless and desktop checks); just docs-check ok.
