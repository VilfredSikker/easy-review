# A prompt stays out of the process list

_Area: agents-jobs._

_Amends ADR 0078 and ADR 0143._

_Amended by ADR 0164: a card ask's thread no longer rides in the context; it is sent as fenced data in the user turn._

Any user of a machine can list another user's processes with their arguments. A prompt holds diff excerpts, findings, memory and private notes, so a prompt passed as an argument shows a private repository to everyone with an account on a shared machine. The person's own processes may read it; another user's may not.

## Decision

- **er writes the prompt to the CLI's stdin when the CLI is known to read it there: Claude, Codex and OpenCode.** `ProviderSpec::with_prompt` is the one place that decides, and every agent job goes through it. The argument that holds `{prompt}` is removed from the list, with any words around it moved to stdin too. The configured `args` keep their meaning, so no saved config has to change.
- **The provider's family decides, and a wrapper that names a family must pass stdin on.** `exec claude "$@"` does.
- **An ask's context goes in front of its question for every CLI.** Claude used to get it through `--append-system-prompt`, which is an argument. A file would have kept the system role, at the cost of a second private file whose life has to outlast a CLI that er stops reading early. The other CLIs already took the context this way.

## What is still visible

- **Cursor keeps its prompt as an argument.** Its documentation shows only that form, and er could not confirm that `agent --print` reads a prompt from stdin alone. If it does not, every Cursor review would fail. Once `echo "Reply with ok" | agent --print --trust` is seen to answer, adding Cursor to `CliFamily::reads_prompt_from_stdin` closes the gap.
- **A custom command keeps its prompt as an argument**, because er cannot know what it reads. Setting `family` on the provider opts it in, along with the rest of that family's flags.
- **A `{prompt}` that is part of a flag's value, or that appears in two arguments, stays as written**, as in `-c note={prompt}`: removing it would break the flag. An argument that is only `{prompt}` always moves.
- The other arguments (model, tools, folders) stay visible.

## Evidence

- Claude Code 2.1.357, against a local stand-in for the API: `--print` and `--print -p` both sent the text from stdin.
- Codex: `codex exec --help` says instructions are read from stdin when no prompt argument is given.
- OpenCode 1.19.6: its `run` command reads stdin whenever that is not a terminal, and uses it as the message when no words are given.
