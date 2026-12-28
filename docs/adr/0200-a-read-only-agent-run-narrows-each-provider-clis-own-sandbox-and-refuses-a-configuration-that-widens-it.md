# A read-only agent run narrows each provider CLI's own sandbox, and refuses a configuration that widens it

_Area: agents-jobs._

_Amends ADR 0143._

_Amended by ADR 0204: card asks and Arena rounds get a Claude tool ceiling, and a custom CLI provider is refused._

A run er calls read-only, such as a card Ask or Validate, an Arena round, a host-written diagram (ADR 0022) or a strict background stage, reads text someone else wrote: the pull request's thread, its diff and its files. ADR 0143 keeps the checkout's settings out of the run. This ADR covers the other half: the arguments er passes, and the ones the person configured, must not let the CLI approve a write. Each provider CLI keeps its write control in a different place, so the narrowing is per family.

## Decision

- **Claude is narrowed by its tool lists.** The run pre-approves only `Read`, `Grep` and `Glob`, denies the editing tools outright, and passes `--permission-mode default` when the configuration names no mode, so a `defaultMode` in the person's settings cannot approve tools; a deny rule beats any allow rule in those settings. Card asks and Arena rounds keep Bash under a `--tools` ceiling, because their prompts may tell the agent to read a commit that is not checked out with `git show` (ADR 0204). The strict stages need no such read, so their ceiling of ADR 0022 leaves Bash out.
- **Codex is narrowed by its sandbox.** It has no tool list, so the run forces `--sandbox read-only` over any configured sandbox and drops the flags that grant writes or bypass the sandbox. A read-only Codex sandbox still reads outside the working directory, so the prepared diff stays reachable.
- **Cursor is narrowed by its mode.** The run forces `--mode plan` over any configured mode and drops `--force` and `--yolo`, since permitting what plan mode forbids is all they do.
- **OpenCode is narrowed by the `OPENCODE_PERMISSION` er generates.** Edits are denied; bash is denied except a few read commands (`grep`, `git grep`, `git show`, `git log`); external directories are denied except the review bucket, where the run must read it.
- **A configuration that widens the run again is refused, not spawned.** For Claude: the permission-skipping flags, `--settings`, `--plugin-dir`, a permission mode other than `default`, `plan` or `dontAsk`, and any approval beyond the three read tools, where every bare argument after `--allowedTools` counts as a value because Claude reads that flag as variadic. For Codex and Cursor: a configured `--add-dir`, and for Cursor anything but one `--mode plan`. For OpenCode: `--permission`, `--config`, `-c` and `--agent`. The card shows the reason in place of a reply.
- **A family er does not know is refused** (ADR 0204). Its command line is not known, and guessing at one would be worse than refusing.
- **er's own flags are written so they cannot swallow the prompt.** The tool lists and `--add-dir` use the joined `=` form, or are placed before the first dashed option, so a variadic flag never takes a bare `{prompt}` that follows it as one of its values.
- **Storage access is the review bucket, never the storage root.** A writable run that needs the bucket gets an `--add-dir` for it alone, because Codex under `workspace-write` makes an added directory writable. A read-only Codex or Cursor run gets no `--add-dir` at all, since both document the flag as adding a writable directory. OpenCode has no such flag and its `--auto` approves external reads, so its permission lists a deny-all rule first and the bucket after it, since the last matching rule wins.

## Consequences

- Rules in the person's Claude settings that allow Bash still apply to a card ask.
- OpenCode's read-only policy lets its allowed git commands run with any option, so it is weaker than Claude's (ADR 0143).
