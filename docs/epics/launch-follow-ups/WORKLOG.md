# Worklog: Launch follow-ups: the seven follow-ups (ER-258 to ER-264) saved during the Launch 2 · Quick wins goal

> Done when: every follow-up merged into staging through one goal PR, or stopped with findings on the board
> Repo `VilfredSikker/easy-review`, base `staging`. Kept: commit (epic default). Mirror: none.
> Written by the lead only. Last update: 2026-12-12T11:33Z.

## How to resume

1. Read this file: Status, Waiting on the owner, and the last Log entries.
2. `git fetch origin`, and list the open PRs into `staging`.
3. A task in progress or fixing with no live agent gets a new one, given its branch and the last Log line about it.

## Status

| Task | Title | Model | State | PR | Notes |
| --- | --- | --- | --- | --- | --- |
| ER-259 | Other leniently parsed config sections may lose values on save | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1129 |  |
| ER-264 | TUI shows a refused round with error wording | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1127 |  |
| ER-261 | Desktop project list can go stale on a same-instant write | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1130 | review: gate the inode test with cfg(unix) |
| ER-260 | Reword 'current code' in agent prompts and export text | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1133 |  |
| ER-262 | Keep a pin bubble click from being lost to a re-render | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1135 |  |
| ER-263 | Browser tests need a newer Playwright headless shell | sonnet | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1131 |  |
| ER-258 | Tell the user when a people_needed entry cannot be read | opus | ✅ done | https://github.com/VilfredSikker/easy-review/pull/1136 | toast repeats on AI pick; user_risk fix staged |

## Waiting on the owner

| # | Question or action | Context | Options | Default used for now |
| --- | --- | --- | --- | --- |
| W1 | Should CI run the desktop-ui browser tests (pin UI, 14 tests)? | ER-263: about 100 MiB headless-shell download and about 110 s on a cold runner (a few seconds with a cache keyed on the Playwright version); tests take 8 s. Linux runners also need --with-deps. | no, local only (default); yes, a job on the ui path filter with a Playwright cache | Not in CI for now; just test-ui-browser runs them locally |

## Decisions and learnings

- 2026-12-11 **Decision** (owner): Owner asked to work the seven follow-ups from the Launch 2 goal. Same rules as that goal; base and target is goal/launch-follow-ups, merged into staging in one PR. The project goal branches named in older notes (goal/review-flow, goal/browser-refactor) no longer exist, so ER-262/263/264 go here too.
- 2026-12-11 **Decision**: Waves of at most three clones (disk at 94%): ER-259, ER-264, ER-261 first; then ER-260, ER-262, ER-263; ER-258 after ER-259 merges, since both edit config. ER-258 and ER-263 are explore-first: a wire or serde change, a CI change or a shared Playwright cache install goes to the owner.
- 2026-12-11 **Decision**: After every task merge, check the goal PR check-runs before merging the next one (Launch 2 lesson: a failed goal CI run after #1123 went unseen until the end gate).

## Log

### 2026-12-11

- 15:22Z Goal branch goal/launch-follow-ups created from staging 5620ad820.
- 15:24Z Wave one started: ER-259, ER-264, ER-261.
- 16:08Z Follow-up ER-272: added from ER-259: unknown keys inside typed config sections are dropped on save.
- 16:13Z Wave two started: ER-260, ER-263. ER-262 waits for a free clone slot.
- 16:14Z ER-259 merged (#1129).
- 16:30Z ER-263 merged (#1131).
- 16:38Z ER-261 merged (#1130).
- 20:28Z ER-260 merged (#1133).
- 20:28Z ER-262 merged (#1135).
- 20:36Z ER-264 merged (#1127).
- 21:22Z Reviews posted on #1127, #1133, #1135 (verdict merge each). Merged #1133 (ER-260), #1135 (ER-262), #1127 (ER-264) at reviewed heads; goal CI green after each.
- 21:22Z Goal tip 4aa758b04: just ci exit 0 under temp HOME (unsandboxed); docs-check ok; test-ui-browser 15/15.
- 21:22Z Local gate under the real HOME fails 5 card_asks context tests: global diff.external=difft; tests call git diff without --no-ext-diff. Board ER-275.
- 21:22Z er-tui an_accepted_flow_lands_both_findings_in_the_review flaked once under load; already tracked by ER-267 (PR #1134) in another session.
- 21:22Z ER-258: toast fix done (SettingsPage refresh() for AiSettings), gates green, but commit blocked: 1Password failed to fill whole buffer. user_risk fix staged, toast fix unstaged.

### 2026-12-12

- 11:13Z ER-258 merged (#1136).
- 11:15Z ER-258 merged (#1136) after review at ac641c7cb (verdict merge; user_risk mutation confirmed). All seven follow-ups merged. Follow-ups added: ER-272, ER-275.
- 11:32Z Goal PR #1126 merged into staging at a303552cb. Clones and temp dirs removed.
