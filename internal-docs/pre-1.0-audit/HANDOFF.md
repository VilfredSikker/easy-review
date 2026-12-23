# Handoff: pre-1.0.0 audit (PR #1223)

Written 2026-12-23. Branch `staging-performance-reviews`, base `staging`. Delete this file before the PR merges.

## The goal

The owner asked for an audit of staging before the 1.0.0 launch (performance, security, data leaks, freezes), and for architecture improvements guided by `tools/er-arch-map/er-arch-extract.mjs`, including inside the crates. They asked for a PR to `staging` when done. The PR description holds the summary and the manual test steps.

## Where it stands

- All fixes and architecture moves are committed and pushed. Each commit is one topic.
- The branch includes staging up to #1221. Its Rust, desktop and UI suites passed on macOS, except one TUI test that failed on time ("30m ago" drew as "31m ago" on a slow machine) and then passed 8 of 8 reruns.
- **CI has not been green yet.** On `28c46c1a4`, 15 of 17 jobs passed. Clippy failed on a stale comment budget. Test failed on `a_job_ends_when_the_leftover_child_left_its_group`, because dash has no job control without a terminal. Both are fixed in `48124c6ed`. The Test job stopped at er-agent, so later crates may show their first Linux failures now.
- **The branch conflicts with staging since #1222.** This is the next job.

## Next: merge staging (#1222)

I tried the merge and aborted it. Six files conflict.

| File | What to do |
| --- | --- |
| `crates/er-core/src/attach.rs` | Keep both imports. |
| `crates/er-service/src/lib.rs` | Take `acceptance_target, read_flow_run` from `flows`. Do not bring back the `freshness` line: those types moved to er-core, and this branch already exports them. |
| `crates/er-service/src/flow_driver_tests/mod.rs` | Take staging's `SharedFlows`, with `WorkspaceDeps` from `crate::deps`. |
| `crates/er-service/src/agent_jobs/job_commit.rs` | Needs thought. Both sides changed how Validate commits its summary. Keep both contracts in `update_inputs`. |
| `crates/er-service/src/runs.rs` | Needs thought. Combine staging's accepted-findings validation with this branch's `owns_comments` rule. |
| `docs/adr/README.md` | Generated. Run `scripts/adr-index.sh`. |

Rules the two hard files must keep:

- GitHub comments are validated only where `er_dir == comments_dir` (ADR 0114). Elsewhere, a run with nothing else to check is refused with a pointer to PR Diff, and a run with something to check says the comments are validated in PR Diff.
- Validate stages `review.json`, `scoped/general.json`, `validation.json` and `summary.md`. Without them it never finds its review.
- Two validations started together must both keep their line in `summary.md`, and a rewrite must not replace a newer summary. Staging has its own `write_validated_summary`; compare it with this branch's merge against `.base/summary.md` and keep one mechanism.
- The tests that hold this are in `crates/er-service/src/run_tests.rs` (`a_branch_view_*`, `a_validation_reads_*`, `a_comment_validation_*`) and in `job_commit.rs` (`two_validations_*`, `a_validation_that_rewrote_*`).

**ADR number clash.** Staging took 0141 and 0142. Renumber this branch's `docs/adr/0141-an-agent-takes-no-settings-from-the-checkout.md` to the next free number and update its citations: ADRs 0046 and 0112, `crates/er-agent/src/argv.rs`, `crates/er-agent/src/agent_runtime.rs`, `crates/er-service/src/agent_jobs/agent_prompt.rs` and `stage_job.rs`. Leave staging's own 0141 citations alone.

**Moved names.** New code from staging may use old paths:

| Old | New |
| --- | --- |
| `crate::actor::WorkspaceDeps` | `crate::deps::WorkspaceDeps` |
| `crate::handle::WorkspaceError` | `crate::error::WorkspaceError` |
| `crate::runs::bucket_dir` | `er_store::scratch::bucket_dir` |
| `runs::fix::FIX_FINDINGS_COMMAND` | `runs::tree::FIX_FINDINGS_COMMAND` |
| `tasks::reload_risk_rules` | `risk_reload::reload_risk_rules` |
| `er_core::attach::{Place, Placement, ...}` | `er_core::place` |

Then run the gates below, push, and follow CI until it is green.

## Checks

`cargo fmt --all -- --check`, `just clippy`, `just comment-gate` (`just comment-gate-prune` when it reports stale entries), `just docs-check`, `just protocol-check`, `just test`, `just test-desktop`, `just lint-ui`, `just check-ui`, `just test-ui`, `just test-ui-browser`, `just test-release`. Run them one at a time. After the merge, re-run the extractor and confirm that the largest er-service import cycle is still about 6 files (it was 56).

Never grow a budget or an allow list to get green, and never weaken a test.

## Questions for the owner

1. Should images in PR descriptions wait for a click? They load from the author's server today, which shows it the reviewer's IP address.
2. Should quitting er stop its running agents? They keep going today.
3. Is it acceptable that agent prompts are process arguments, readable by other users of the same machine?
4. Should there be a patch release for v0.6.5? It appears to have the project-hooks problem that this PR fixes.

## Known gaps

- Claude is told to read `CLAUDE.md` through an appended system prompt, since user-only settings leave it out. Only the arguments are tested; no real run has confirmed that it does.
- Working and branch tabs look up a PR card across every listed repository, so the wrong card can be shown. A mismatched action is refused for branch tabs.
- An Ack for `pr_status` can name an older version than the page holds, so a card waits for the push. Found by reading.
- Cancel, override and accept still write an arena's `run.json` without a lock.
- er-github keeps its 15-file import cycle. The planned first step, reading PR diffs through the GitHub port in `app_records/auto_triage.rs`, changes code and was skipped.
- Good later splits: the read-only rules in `stage_job.rs`, arbiter choice in `arena/orchestrator.rs`, `content.rs`, `FlatDiffView.svelte`, and the command match in `actor.rs`.

## Not verified by a person

The desktop app, a real fork clone, live Cursor or Codex runs, Windows beyond the CI build, and the signed release. Do one signed dry run before tagging: the re-sign and notarize step runs for the first time.

## House rules that a cloud session may not have

- Commit messages are short and say why. Stage named files only.
- In prose, avoid the words listed in the owner's ban list: "load-bearing", "mint" for creating things, "rung" for a step, and "not X, but Y" phrasing.
- Poll CI with the REST API (`gh api repos/{owner}/{repo}/commits/<sha>/check-runs`), at most once a minute.
- Merge `staging` into this branch; do not rebase or force-push. The owner merges the PR.
- List every test that is added, changed or removed.
