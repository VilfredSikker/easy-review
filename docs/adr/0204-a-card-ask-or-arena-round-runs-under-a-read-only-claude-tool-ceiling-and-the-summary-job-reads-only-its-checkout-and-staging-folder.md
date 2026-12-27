# A card ask or Arena round runs under a read-only Claude tool ceiling, and the summary job reads only its checkout and staging folder

_Area: agents-jobs._

_Amends ADRs 0143, 0200 and 0201._

ADR 0200 narrowed card asks and Arena rounds through each provider's own controls, and left three gaps open. Claude kept every tool it ships with, because a card ask may tell the agent to read a commit that is not checked out with `git show`. A custom CLI provider ran with whatever its arguments allowed. And the summary job, which can publish what it writes to the pull request (ADR 0201), was pre-approved to `Read` any file on the machine. Each run reads text the pull request's author wrote, so each gap was a place where that text could reach further than the review needs.

## Decision

- **A Claude card ask or Arena round gets `--tools=Read,Glob,Grep,Bash`.** Bash stays because reading a commit that is not checked out needs it. Web, task and notebook tools are gone, and a configured `--tools` that names anything else is refused.
- **Bash is pre-approved for two commands on one revision, and nothing else.** When the prompt names a revision for the agent to read, the run allows `Bash(git show <revision>:*)` and `Bash(git grep * <revision>)`. For a card ask the revision is the commit id that the prompt tells the agent to read. An Arena round instead names the ref it reviews (`refs/er/pr-<number>` or the branch), because that ref is what its prompt names. A revision outside the plain ref-name characters gets no rule, so it cannot widen one.
- **The options of those commands that run a program or write a file are denied.** The `*` in the approved rules also matches options. So the run denies `git grep -O`, `git grep --open-files-in-pager` and `git show --output` (ADR 0143), and a deny rule beats an allow rule.
- **A custom CLI provider (family Other) is refused on card AI and Arena.** er does not know its command line, so it cannot narrow it. The strict stages already refuse it this way. The card shows the reason in place of a reply, and the Arena reviewer fails with it.
- **The summary job pre-approves `Read` only for its working directory and its staging folder.** Other jobs keep the unscoped `Read`, since what they write stays in the review bucket. The summary is the one whose output goes to GitHub. A folder whose path holds glob or rule syntax gets no rule. The agent can still read inside its working directory without a rule.

## Consequences

- A card ask on a pull request whose head is not in the local repository has Bash but no approved command, so it falls back to Claude Code's own approval of read-only commands, as before.
- Bash rules in the person's own Claude settings still apply to a card ask and an Arena round.
- A shell redirection after an approved command is left to Claude Code's own checks.
- A person with a custom CLI loses card AI and Arena until they set the provider's family to one er knows.
- The secret scan of ADR 0201 stays as a backstop behind the narrower `Read`.
