# A card ask or Arena round runs under a read-only Claude tool ceiling, and the summary job's Read is limited to its checkout and staging folder

_Area: agents-jobs._

_Amends ADRs 0143, 0200 and 0201._

ADR 0200 narrowed card asks and Arena rounds through each provider's own controls, and left three gaps open. Claude kept every tool it ships with, because a card ask may tell the agent to read a commit that is not checked out with `git show`. A custom CLI provider ran with whatever its arguments allowed. And the summary job, which can publish what it writes to the pull request (ADR 0201), was pre-approved to `Read` any file on the machine. Each run reads text the pull request's author wrote, so each gap was a place where that text could reach further than the review needs.

## Decision

- **A Claude card ask or Arena round gets `--tools=Read,Glob,Grep,Bash`.** Bash stays because reading a commit that is not checked out needs it. Web, task and notebook tools are gone, and a configured `--tools` that names anything else is refused.
- **Bash is pre-approved for two commands on one revision, and nothing else.** When the prompt names a revision for the agent to read, the run allows `Bash(git show <revision>:*)` and `Bash(git grep * <revision>)`. For a card ask the revision is the commit id that the prompt tells the agent to read. An Arena round instead names the ref it reviews (`refs/er/pr-<number>` or the branch), because that ref is what its prompt names. A revision outside the plain ref-name characters gets no rule, so it cannot widen one.
- **The options of those commands that run a program or write a file are denied.** The `*` in the approved rules also matches options, and git accepts an option bundled behind others (`-iO`) or cut short (`--op` for `--open-files-in-pager`). So on the approved revision the run denies a `git grep` with an `O` anywhere after a `-`, and one with `--op` anywhere, and it denies `git show --output` (ADR 0143). A deny rule beats an allow rule. The `O` rule also refuses a search for an uppercase O after any option on that revision, such as `git grep -n TODO <revision>`; the agent can search case-insensitively instead. The grep deny rules name the revision, so a search of the working tree is left to Claude Code's own checks, which refuse `-O` there.
- **A custom CLI provider (family Other) is refused on card AI and Arena.** er does not know its command line, so it cannot narrow it. The strict stages already refuse it this way. The card shows the reason in place of a reply, and the Arena reviewer fails with it.
- **The summary job pre-approves `Read` only for its working directory and its staging folder.** Other jobs keep the unscoped `Read`, since what they write stays in the review bucket. The summary is the one whose output goes to GitHub. A folder whose path holds glob or rule syntax gets no rule. The agent can still read inside its working directory without a rule. Only `Read` is scoped: the job's shared tool list still pre-approves `Grep` and `Glob` anywhere and `Bash(cp *)`, so the agent can still read a file's contents outside the checkout with `Grep`, or copy one into the staging folder and read it there. The scoped `Read` narrows the summary job's reach; it is not a boundary.

## Consequences

- A card ask on a pull request whose head is not in the local repository has Bash but no approved command, so it falls back to Claude Code's own approval of read-only commands, as before.
- Bash rules in the person's own Claude settings still apply to a card ask and an Arena round. `--tools` limits only Claude's built-in tools: MCP tools from a server the person names with `--mcp-config` in the provider's arguments stay available under their own settings rules. Other MCP configuration is ignored (ADR 0143).
- A configured `--tools` that stays within the ceiling is kept as the person wrote it, and er adds no `--tools` of its own, because Claude merges every `--tools` it is given.
- Claude Code reads a trailing `:*` as ` *`, so the show rule approves `git show <revision> <options>`, not `git show <revision>:<path>`. The `<revision>:<path>` read the prompt asks for runs on Claude Code's own approval of read-only commands.
- A shell redirection after an approved command is left to Claude Code's own checks.
- A person with a custom CLI loses card AI and Arena until they set the provider's family to one er knows.
- The secret scan of ADR 0201 stays as a backstop behind the narrower `Read`.
