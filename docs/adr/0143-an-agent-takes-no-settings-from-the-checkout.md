# An agent takes no settings from the checkout, and er pre-approves no command that can run another

_Area: agents-jobs._

_Amends ADR 0112._

_Amended by ADR 0144: an ask's context goes with its question, and no longer into the appended system prompt._

_Amended by ADR 0200: a read-only run narrows each provider CLI's own sandbox and refuses a configuration that widens it._

_Amended by ADR 0204: a card ask or Arena round may run `git show` and `git grep` on the one revision its prompt names._

The checkout an agent runs in is often a pull request someone else wrote. A provider CLI that loads project settings from it runs that author's hooks on the reviewer's machine before the model reads a word, and a pre-approved command that can start another program hands the same reach to text in the diff.

## Settings

- **Every Claude launch passes `--setting-sources user`.** With Claude 2.1.355, a `SessionStart` hook in the checkout's `.claude/settings.json` ran under `--print`, and with this flag it did not. A run er calls read-only was exposed too, since `--tools` limits tools and leaves hooks alone.
- **er tells Claude to read `CLAUDE.md`, since the flag stops the CLI from loading it.** With Claude 2.1.355 the project's `CLAUDE.md` loads without the flag and stays out with it; only the user's own files load. So every Claude launch also appends one system prompt (`crates/er-agent/src/argv.rs`) that asks for the repository root's `CLAUDE.md` and the ones in the changed files' folders before the change is judged.
- **That text comes from the checkout, exactly as before.** A pull request can edit the `CLAUDE.md` it is reviewed under, and the agent reads the edit. It reaches the agent as text only: it starts no program and grants no permission, and the prompt says it cannot change the task or the output. Rules that must hold against the author belong in `REVIEW.md`, which er reads from the base branch (ADR 0046).
- **What the prompt does not bring back.** `CLAUDE.local.md`, `.claude/rules` and the expansion of `@` imports no longer reach a run by themselves.
- **Who does not get it.** The strict read-only runs named below, which judge no change, and a run whose configured arguments already name `--append-system-prompt` or `--append-system-prompt-file`, where the user has made the choice.
- **The user's own choice wins.** When the configured provider arguments already name `--setting-sources`, er adds nothing, except on the runs with a strict read-only policy (diagrams, importance, memory condense, setup digest): those refuse a configured value and accept only er's own.
- **What it drops.** Hooks, permissions, `env` and helpers from the project's `.claude/settings.json` and `.claude/settings.local.json` no longer apply to a run er starts. A team that needs one of them moves it to the user settings or names the source in the provider arguments.
- **Codex needs `--ignore-user-config` for the same effect.** Codex loads the project's `.codex` config, hooks and rules only for a project the user config marks as trusted. With the flag, codex-cli 0.179.0 reports the project as untrusted even when the user saved trust for it, so every Codex launch carries it.
- **Cursor and OpenCode have no guard.** `agent --help` (2026.09.10) lists no flag that skips the project's hooks or config, and what Cursor runs from a checkout was not confirmed. OpenCode loads the project's config, and its documentation names no switch for that. Treat an untrusted checkout as unprotected with either.

## MCP servers and slash commands

- **Every Claude launch passes `--strict-mcp-config` and `--disable-slash-commands`,** unless the configured arguments already name them (`crates/er-agent/src/argv.rs`). So the MCP servers and skills a user has set up are not available to er's agents, which use built-in tools and self-contained prompts (ADR 0023).
- **The reason is startup cost.** Each fresh process paid 2 to 4 seconds connecting MCP servers and about 20k tokens of cache write for the skill and command listings.
- **A server can still be given to a run.** User settings still load, so sign-in and `env` work, and an `--mcp-config` in the provider arguments is honoured.

## Pre-approved commands

- **Claude gets `Read`, `Grep` and `Glob`, and no rule for `awk`, `rg`, `grep`, `gh`, or `git` with a wildcard.** Under such rules `git grep -O<command>` and `rg --pre <command>` started a program, and `git show --output` and `git diff --output` wrote outside the working directories. `gh pr` could comment or approve through the stored login, and no prompt asked for it.
- **The plain forms still run.** Claude Code itself approves the read-only forms of `git show`, `git grep`, `git log`, `git diff`, `grep` and `rg`, and asks for approval, which a headless run cannot get, once an option can write or execute. A prompt may therefore still name `git show <commit>:<path>`.
- **A review job, or a re-check of accepted findings, may fetch its own pull request, into `refs/er/pr-<number>`, and nothing else.** The prompt asks for that exact command and the rule carries no wildcard, because `git fetch origin pull/* --upload-pack=<command>` runs a command when `origin` is a local path or missing. The target is never a branch, whose name the pull request's author chooses.
- **er prepares the diff for Questions, Notes and Summary on a local tab** and stages it, so the agent needs no `git diff` or `awk`. The bucket's own prepared diff stays as the last review left it, since Validate compares against it.

## Consequences

- OpenCode's read-only policy still allows `git grep`, `git show` and `git log`, because an ask about a commit that is not checked out reads it through them. Their options can write or execute, so that policy is weaker than Claude's.
- An older Claude that approves fewer read-only commands by itself falls back to `Grep`, `Glob` and `Read`, which cannot read a commit that is not checked out.
