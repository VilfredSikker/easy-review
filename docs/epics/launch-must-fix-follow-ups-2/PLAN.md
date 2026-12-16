# Launch 1 must-fix follow-ups, round 2

Goal branch `goal/launch-must-fix-follow-ups-2`, cut from `staging` at b02dadfcc after the must-fix goal (#1105) and its first follow-ups (#1128) landed. It merges into `staging` in one PR.

Rules: the must-fix brief, `docs/epics/launch-must-fix/AGENT_BRIEF.md`, applies as written, with these changes:

- Base and PR target: `goal/launch-must-fix-follow-ups-2`, never `staging`, `main` or `release/*`.
- Your plan entry is in this file.
- A test-only task proves its test by planting the bug the test is meant to catch (applied and reverted in one command) and showing the test fails on it and passes without it.
- Run `cargo fmt --all -- --check` yourself before pushing; a reported pass that CI then fails costs a fix PR.

## Tasks

### ER-273: the decline half of `the_flow_rows_cancel_and_decline` races a sidecar reload
Board `er-247--flaky-accepted-flow-test--decline-race`. Model sonnet. Lane T.
In `crates/er-tui/src/service/flows_tests.rs` the decline half waits for the status notice to change and then expects a decline message, but a `triage.json` reload can show "AI data refreshed" in between. Assert on the `told()` history the way ER-267 (#1134) did. The cancel half is safe (triage is still gated then); leave it. Proof: force the reload notice to land between the decline and the assertion; the old assertion fails on it, the new one passes. Repeated green runs are not a proof.

### ER-277: test the TUI triage `[stale]` tag on staged and unstaged views
Board `er-191--loader-own-hash--tui-triage-stale-test`. Model sonnet. Lane T, after ER-273.
ER-265 moved the TUI triage `[stale]` tag (`crates/er-tui/src/ui/panel.rs`, `crates/er-tui/src/service/tui_view.rs`) to `review_diff_hash`, and no test covers it. Add a test, through the real view or render path, that a fresh staged triage shows no `[stale]` tag and an edited one does. Proof: plant each revert in turn (`tui_view.rs` back to the branch hash, then `panel.rs`); say which plants the test catches. If one cannot be caught from a test, say why.

### ER-274: other review scopes that do not match the tab
Board `er-191--branch-scope-from-staged--other-scope-mismatches`. Model opus. Lane S. Explore first.
ER-266 made a Staged or Unstaged tab refuse a review of another diff (`resolve_review_scope_in`, `crates/er-service/src/runs.rs`). The same mismatch exists for a staged or unstaged scope from a Branch tab, a branch scope from a History tab, and `FlowRequest::Rerun` plus the desktop `Control::Rerun`, which use the branch scope and never call `resolve_review_scope_in`.
- Explicit scopes that do not match the tab: refuse them the way ER-266 does, unless the code shows a legitimate caller; then say so and route instead.
- Rerun has no user-chosen scope. Refusing it would break Rerun on every Staged or Unstaged tab. Resolve the tab's own scope for it instead, if the scope is known at that point.
- Justify refuse or route for each path in the PR.
- Stop and report, without building, if: Rerun needs the original run's scope and nothing stored records it (recording it is a stored-format change); or what a History tab's bucket means is not clear from the ADRs and code; or the change grows past one reviewable PR (then report a split).
