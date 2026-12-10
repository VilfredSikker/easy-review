# Agent brief: launch-must-fix

Every implementer and reviewer reads this first, then [PLAN.md](./PLAN.md), then the task's board card as the lead pastes it into the prompt. Read root [CLAUDE.md](../../../CLAUDE.md), [CONTEXT.md](../../../CONTEXT.md) and the ADRs that touch your area before changing anything.

## Ground rules

- **Base and target.** Branch from `origin/goal/launch-must-fix` and open the PR against it. Never `staging`, `main` or `release/*`. No rebase, no force-push; to catch up, merge the goal branch in.
- **Scope.** Do exactly your task. Anything else you find goes under "Follow-ups" in your report; the lead puts it on the board.
- **No code comments** (ADR 0076). A bare `// ADR NNNN` is fine. `just comments-check` and `just comment-gate` must pass.
- **Lint only tightens** (ADR 0038). `just clippy` and `just lint-ui` exit 0; never grow a baseline.
- **Stored formats.** No change to a stored format, serde shape, `KIND` or `VERSION`. If the fix needs one, stop and report.
- **Board.** Do not write to the Feature Board. Do not edit `docs/epics/launch-must-fix/WORKLOG.md`. Only the lead does both.
- **Model names** stay out of code, commits and PR text, apart from the attribution trailer.

## Workspace

- The lead gives you a clone at `/Users/vilfredsikker/.claude-worktrees/er-v1/review-mf-<id>` with your branch checked out. Its `target` is a symlink into `/tmp/claude`, so the build can be deleted after merge; leave it in place. Work only there.
- Sandbox on by default. `git fetch`, `add`, `commit` and `merge` work sandboxed in your clone.
- Sandbox off, each as one command with no `cd &&`, `source` or `export` in front:
  - `gh` commands (repo `VilfredSikker/easy-review`).
  - `git -C <clone> push origin <branch>`.
  - every check, through the wrapper: `~/.claude/scripts/epic-run.sh <clone> ~/.claude/scripts/locked.sh <clone> <command>`. `locked.sh` holds one machine-wide lock, so heavy checks run one at a time across agents. Never run a cargo, bun or just check outside it.
- Commits are signed through 1Password. If a commit fails with "1Password: agent returned an error", stop and report it.
- desktop-ui checks need `bun install --frozen-lockfile` in the clone's `desktop-ui`, once, through the wrapper.
- Never `pkill` a pattern. Never `cargo clean`. Disk is tight: do not run `just test`, `just test-all`, `just build*` or release builds.

## Verification before you push

Task PRs get no CI, so your local run is the gate. Run, through the wrapper:

- Rust: `cargo check --workspace --all-targets`, then `cargo test -p <crate>` for every crate you touched (a filter is fine while iterating; the whole crate once at the end), then `just fmt-check`, `just comments-check`, `just comment-gate`, `just docs-check` when you edit docs, and `just clippy` once at the end.
- desktop-ui: `just check-ui`, `just lint-ui`, `just test-ui`, `just fmt-check`.
- `just check-desktop` when er-desktop or the protocol changes; `just protocol-check` when er-protocol changes.

**Regression test proof.** Your new test must fail before the fix. Prove it after the fix is in: apply a patch that reverts the fix, run the test, and restore, in one command, so no break stays in the tree. Commit first, then for example `git diff HEAD~1 -- <file> | git apply -R && <run test>; git checkout -- <file>`. Report the failing and passing output lines.

Never skip, weaken or delete a test to go green. A failure that also happens on `origin/goal/launch-must-fix` without your change: show that and report it.

## Commit, push, PR

1. Small commits whose messages say why, with the task id (e.g. `ER-45`). End each with the attribution trailer the lead gives you.
2. Push with the sandbox off as above.
3. Open the PR with `gh pr create --base goal/launch-must-fix`, title `ER-<n>: <what>`. Body: **The Problem**, **How we fix**, **Design choices** (when relevant), **How to manually test**, then `Feature Board: <title> (task <id>)`, the acceptance criteria ticked, **Verification** (exact commands and results with counts, and the regression proof), **Follow-ups**.
4. Do not merge. The lead merges after review.

## Report back (250 words or fewer)

PR URL, branch, head SHA; verification per command with counts; regression proof lines; deviations from the spec and why; follow-ups; anything the lead must decide.

## Reviewers

You are independent of the implementer. Review the PR at the head SHA the lead names.

1. Read `~/.claude/review-rules.md`. The repo has no `REVIEW.md`.
2. `git fetch origin`, then `git diff origin/goal/launch-must-fix...<head sha>`. Read the changed files in full where the diff is not enough.
3. Check it against the task's spec or request and the rules above: correctness, the regression test really pins the bug, no comments, no stored-format change, no baseline growth, scope creep.
4. Re-run what you doubt, through the wrapper, in the clone the lead names. Do not edit or commit there.
5. Post one GitHub review with `gh pr review <n> --comment --body-file <file>`: findings by severity, each with `file:line`.
6. Report to the lead in 200 words or fewer: verdict `merge`, `fix-then-merge` (with the must-fix list) or `rework`, the head SHA you reviewed, and the findings.
