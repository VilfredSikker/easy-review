# Launch 1 must-fix follow-ups

Goal branch `goal/launch-must-fix-follow-ups`, cut from `goal/launch-must-fix` at adcc20087 so it carries ER-45, ER-57, ER-191, ER-209 and ER-247. It merges into `staging` in one PR after the must-fix goal PR (#1105) lands; until then its PR also shows the must-fix commits.

Rules: the must-fix brief, `docs/epics/launch-must-fix/AGENT_BRIEF.md`, applies as written, with these changes:

- Base and PR target: `goal/launch-must-fix-follow-ups`, never `staging`, `main` or `release/*`.
- Your plan entry is in this file.
- A test-only task proves its test by planting the bug the test is meant to catch (applied and reverted in one command) and showing the test fails on it and passes without it.

## Not built here

- ER-249 (persist run targets) and ER-250 (per-file earlier-head mark): stored-format additions that depend on the ER-145 spec, which waits on the owner.

## Tasks

### ER-269: the ER-191 test cannot tell the staged and unstaged buckets apart
Board `er-191--bucket-test-check`. Model sonnet. Lane R1.
In `crates/er-service/src/content_tests/review_json.rs` (near the ER-191 test) the check `contains(mode.git_mode())` matches `staged` inside `unstaged`. Match the bucket exactly. Proof: plant a bug that writes the staged review into the unstaged bucket (or the reverse); the old check passes on it, the new one fails.

### ER-266: an explicit branch scope from a staged or unstaged tab writes into that bucket
Board `er-191--branch-scope-from-staged`. Model opus. Lane R1.
`resolve_review_scope_in` in `crates/er-service/src/runs.rs` accepts an explicit branch scope from a Staged or Unstaged tab, so a branch-diff review would land in that view's bucket. Refuse it, or route it to the branch bucket; pick the one that matches how the service treats other scope mismatches and say why in the PR. Regression test through the service command path.

### ER-271: test arena REVIEW.md for a remote tab with a clone
Board `er-5--arena-remote-review-md--remote-clone-test` (renumbered from 264). Model sonnet. Lane R1.
Add a test that an arena run on a remote tab with a local clone reads REVIEW.md from `origin/<base>`, not the local unprefixed base (`FakeGitHub::with_get_repo_info` can script the remote). Area: `crates/er-service/src/review_flow/arena/` and its tests. Proof: plant the old local-base read; the test fails.

### ER-268: test a renamed file under the kept Tour switch carry-over
Board `er-247--renamed-file-carry-test`. Model sonnet. Lane R1.
No test covers a renamed file when `carry_parses` (`crates/er-service/src/content.rs`) carries parsed files into a kept Tour switch and annotations are re-placed at the old and new paths. Add one next to ER-247's reattach tests. Proof: plant a re-placement that matches only the new path; the test fails.

### ER-265: staged and unstaged reviews stay whole-stale
Board `er-191--loader-own-hash`. Model opus. Lane R1, after ER-269 merges (shared test file). Explore first.
In Staged and Unstaged buckets the loader still compares the review against the branch hash, so the review, order, checklist and triage stay stale and a scoped re-review there never advances. Judge it against the tab's own hash: `effect.rs` loader calls (load and reload_ai), `er-store` `kinds/loader.rs` (`load_ai_state_with_arbiter`, `load_composed_general`, `file_hashes_at`), `annotations_resource.rs` stale reason and fresh flags, `annotations.rs` notes stamped with the branch hash. Tours stay on the branch hash (ADR 0025). Read ADR 0004 first. Stop and report, without building, if the fix needs a stored-format, serde or KIND/VERSION change (for example recording the diff source in the review), or if it changes what a branch-scope tab shows as fresh.

### ER-267: er-tui `an_accepted_flow_lands_both_findings_in_the_review` failed once in a full run
Board `er-247--flaky-accepted-flow-test`. Model opus. Lane R2.
`service::flows_tests::an_accepted_flow_lands_both_findings_in_the_review` failed once in a full `cargo test -p er-tui` run: the status line read "AI data refreshed" before "Deep review started". Find the ordering race and fix the test or the code, whichever is wrong. Proof: a test that forces the bad ordering deterministically and fails before the fix; repeated green runs are not a proof.

### ER-251: validation.json shifted outcomes can pull a row back to old text
Board `er-145--validation-json-shifted`. Model opus. Lane R2, after ER-267. Explore first.
The `validation.json` path patches `line_start` on a shifted outcome, which moves the projected key, and its stale `line_content` can pull the row back to the old text. Re-check against ADR 0114 using `anchor_at`. Stop and report, without building, if the fix changes `validation.json`'s shape or decides something the ER-145 spec (validate and re-anchor after a head move) leaves to the owner.

### ER-270: test the FlatDiffView span overlay clear and prune call sites
Board `er-209--flatdiffview-overlay-callsites`. Model sonnet. Lane UI.
Deleting either call site in `desktop-ui/src/lib/components/FlatDiffView.svelte` (clear on a tab, branch or mode change; prune to `snapshot.files`) leaves the suite green. Add a component-level test. Proof: delete each call site in turn; the test fails on each.
