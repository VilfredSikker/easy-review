# Repo setup reads instruction files at the default branch and replaces only its own entries

_Area: agents-jobs._

_Amended by ADR 0159: a setup run's journal entry lists its steps, and the Setup resource shows the newest run and each instruction file's status._

A repository's conventions are written in its instruction files, but a review
reads only REVIEW.md (ADR 0046) and er asks the importance job for risk rules
(ADR 0064). Nothing reads AGENTS.md, CONTEXT.md or the ADRs into a profile, and
the setup memory has no writer. Repo setup is one run that reads the
instruction files, writes a repo profile, writes risk rules through the existing
importance job, and writes the setup memory entries. The owner approved the
risk-rules key split and that setup is offered, never started unasked, on
2026-12-19.

## What it reads

- **Instruction files at HEAD of the default branch, never the working tree.**
  A branch under review must not be able to edit the rules it is judged by, as
  ADR 0046 held for REVIEW.md. The instruction files are REVIEW.md, CLAUDE.md,
  AGENTS.md, CONTEXT.md, the ADRs under `docs/adr/`, and the Cursor rules
  (`.cursor/rules/**` and `.cursorrules`). The profile records each with its
  hash, so a changed instruction file changes its hash and nothing else; its
  setup entries are recognised by their origin `{file, rule_key}`.
- **The tracked file list and manifests, through git.** The profile scan lists
  files through the git port (ADRs 0054 and 0092), so an untracked file is not
  listed, and reads no file outside the repository (ADR 0115). A manifest is
  read up to 256 KB. Languages, frameworks and build and test commands come
  from those files.

## What it writes

- **A repo profile.** A `repo-profile` artifact, version 1, in managed storage
  at the repository's storage slug, beside memory. It holds the languages,
  frameworks, build and test commands, and the instruction files with their
  hashes.
- **Risk rules, through the importance job.** Setup does not rebuild importance;
  it chains the existing job, which writes `risk-rules.json` (ADR 0064).
- **Setup memory entries.** The digest agent prints entries of `file`,
  `rule_key` and `text`; the host validates them and commits them through
  `replace_source(Setup)` (ADR 0112). An accepted entry names a file the profile
  has, has text of at most 300 characters, and there are at most 60. It is
  written with source `setup`, enabled, and origin `{file, hash, rule_key}`
  (ADR 0131).
- **Nothing else.** Setup does not write `config.toml`; the risk rules stay in
  their artifact, as ADR 0064 has it.

The digest agent writes nothing on disk. Its launch has the read-only policy of
ADR 0064, and the host does the validating and committing.

## What a re-run replaces

A re-run calls `replace_source(Setup)`. It replaces the setup entries the
previous run made. User and learned entries, and any entry with `edited` set,
are never touched. A setup entry the person disabled stays disabled when a
re-run produces the same origin `{file, rule_key}`, so the run does not turn it
back on. An entry the new run no longer produces is gone.

A run with nothing changed writes nothing: the profile, the risk rules and the
memory keep their mtimes. A changed instruction file changes the hash in its
setup entries' origin; the id stays the hash of the source, the file and the
rule key, so it is the same entry, not a second one.

## How a run is ordered

A run is one `setup` task on the task host (ADR 0074), held rather than queued:
each of its two agent steps waits for an agent slot like any other review agent
(ADR 0021), so a run never holds a slot while the host scans or writes. The
default branch is resolved to one commit first, and the scan and the digest
both read that commit, so a push between them cannot pair one file's hash with
another version's text. Importance is the existing job and reads the working
tree, as it does when run on its own; only the instruction files, which a
branch under review could edit (ADR 0046), are read at the default branch.

The order is scan, digest, importance, memory, profile. Every check that can
refuse a run comes before the first agent: the stored profile and memory are
read, and both jobs' launches are prepared and checked, before either starts.
The digest writes nothing. The importance step commits the risk rules itself
when it succeeds, as it does on its own; the memory and the profile are written
after it. So a refused digest or a failed importance leaves all three as they
were, and a write that fails after importance leaves new risk rules beside the
old memory and profile, which the next run repairs. The profile is written
last, so a stored profile means the run that wrote it finished.

That is what makes "a run with nothing changed writes nothing" hold: when the
scan equals the stored profile and the memory and the risk rules are both on
disk, the run stops there and starts no agent. Re-running the agents would not
do, since an agent does not repeat its words, and every reworded entry would be
a write. A missing risk-rules or memory file means a run is due, so deleting
either brings it back. A stored profile that cannot be read or belongs to
another repository fails the run at this check, under the same rules as the
re-run suggestion below; a malformed one reads as never set up, since the run
overwrites it. Memory is stricter: a memory file that cannot be read for any
reason, malformed included, or that belongs to another repository fails the
run, because the memory write would otherwise drop entries the run never saw.

The digest agent works in a staging directory that holds the instruction files
copied from that commit, never in the working tree, and its launch takes the
same read-only checks as importance. It is given the bytes the scan read, up to
2 MiB in all. The cap is filled greedily in the scan's order, not cut at a
prefix: a file that does not fit is skipped and a smaller one after it can
still be staged. A skipped file is named in the run's log, and an entry naming
it is dropped. Its reply is untrusted. The block is the last one in the
reply, and a reply over 512 KiB is refused. An entry is dropped on its own when
it has a field other than `file`, `rule_key` and `text`, names a file the agent
was not given, has a `rule_key` that is not lowercase kebab-case of at most 64
characters, or has text with a control, invisible, bidi or other format
character; whitespace in the text is collapsed before the 300-character check;
a second entry with one `{file, rule_key}` is dropped; the 60-entry cap keeps
the first. A reply whose every entry is dropped fails the run instead of
clearing the setup entries, since that reads as an agent that misread the
files, not as files with no rules. A run that ends with nothing changed does
not reload the risk rules or refresh the open tabs.

The code-graph index step planned for Epic C is left out: ADR 0133 measured
the code index as a no-go for 1.0.0.

## `er setup` runs outside the task host

The `er setup` command (ER-132) calls the setup run directly, with no task
host, row or held slot. Its steps still wait for an agent slot (ADR 0021), but
the cap is per process, so a command and a running `er` do not share it. The
default branch is the one `origin/HEAD` names, else local `main`, then `master`;
never the diff base, which follows an upstream. A local branch of that name is
preferred over `origin/<name>`, so setup reads what the person has, unpulled or
not. It exits 2 when it failed, the code `er review` uses for an error, and 1
when it was not run. The command reads the commit
it showed the person, so a push after the prompt changes nothing. Two runs on
one repository are last-writer-wins: each store write holds its lock scope, so
neither corrupts the other's artifact.

## The risk-rules key split

Risk rules stay keyed by `er_git::slug::rules_key`, the bare repository name, at
`repos/<rules_key>/risk-rules.json`, while the repo profile and memory use
`er_core::slug::repo_storage_slug(owner, repo)`. Moving risk rules is a
store-format change that would need a migration for the rules already on disk,
and 1.0 does not need it; the owner chose to keep the key for 1.0. The split is
recorded here so the two keys are not taken for one. Two owners' repositories
with the same name still share risk rules until a later change moves them.

## Offered, never started unasked

A run spends agent jobs and writes the repository's profile, risk rules and
memory, so er only offers it: on first open, and as a suggestion when an
instruction file has changed. Neither starts a run; a person starts it.

A re-run is suggested when the instruction files at the default branch differ
from the stored profile's by path or hash: a file added, removed or changed. A
manifest change, a working-tree edit and a profile that was never stored do not
suggest it; with no profile the offer is the first-open one. Anything but an absent or malformed
stored profile (a newer version, another repository's, an I/O error) is an
error, not a first run; a malformed one reads as never set up, since a run
overwrites it. Instruction files over
256 KB or past the 1000-file cap are outside the check. A newer build that
classifies new paths under a known kind can make an older build report files as
removed, the same version flap as an unknown kind.

## In the app

The TUI and the desktop ask the service for a repository's setup state (never
set up, stale, current, running, done or failed) and show it as a "Repo setup"
row in the AI hub. The service checks a repository once, on a thread, when a
front end first opens it: the plan, the re-run check and, for a stored profile,
the summary of what setup wrote. A repository with no GitHub repository is
unavailable and is not offered. The offer appears by itself once, only for a
repository never set up or with changed instruction files, and names the commit
and the agent-call count before anything runs. Because it arrives unasked, no
default key starts it. The desktop focuses "Not now". The TUI ignores every key
for 700 ms after the offer opens, so a key already on its way is not taken as a
yes, and then starts it only on `Y`, which no normal-mode key uses; Enter starts
a run only from a panel the person opened from the hub, which checks the
repository again. Closing the offer dismisses it; so does starting a run. A
desktop "Not now" also hides that repository's later offers in that window
until er restarts.

*2026-12-22:* "Not now" outlives a restart. The owner chose a small marker file
per repository, so no existing file changes: a `setup-dismissal` artifact,
version 1, in `setup-dismissal.json` beside the repo profile, under the same
storage slug. It holds the repository and the time. While it is there er makes
no offer for that repository, neither the first-open one nor the changed-file
one; the "Repo setup" row in the hub still shows the state and still starts a
run. A setup run that finishes, in the app or from `er setup`, removes the
marker, so an instruction file changed after that is offered again. A run that
fails leaves it. A marker er cannot read counts as absent: the cost is one
repeated offer, not a lost one.

A run started in the app is the `setup` task (ADR 0074), started by the service
from the plan it showed, so the front ends write nothing themselves (ADR 0073).
Like `er setup`, it pins the commit the person saw: the start names that commit,
the service refuses it and checks again when the held plan has moved on, and
the task reads that commit even if the branch moves before it runs.
Its progress is the task's status lines. When the task ends, the service checks
the repository again and shows the summary: the profile, the setup memory
entries and the risk rules. Accepting it only clears the result. Risk rules are
edited in the desktop's existing Settings editor; the memory and the profile
have no editor yet, so both show read-only, as the TUI shows all three.

## Consequences

- **A huge repository fails the scan.** The tree listing at the default branch
  is capped at 32 MiB. Above that the scan fails rather than writing a profile
  that is missing files, because a later run would then drop the setup entries
  of every file it could not see. An instruction file or manifest that is
  listed but cannot be read fails the scan for the same reason. The other caps
  (path depth, the skipped directories, at most 1000 instruction files and 200
  manifests, 256 KB a file) cut the list on purpose, so they leave a file out
  without failing; only an unexpected miss fails the scan.
- **An instruction kind a newer build knows flaps between versions.** The scan
  rebuilds the instruction-file list, so an older build drops a kind it does
  not know and a newer build adds it back. Unknown fields on files both builds
  find are kept.

## Considered Options

- **Read the working tree.** Rejected: a change under review could edit the
  rules it is judged by (ADR 0046).
- **Start setup on first open.** Rejected by the owner: it spends agent jobs and
  writes repository data without asking.
- **Let the digest agent write the profile and memory.** Rejected: ADRs 0064 and
  0112 keep an agent's launch read-only and the host validates and commits its
  output.
- **Rebuild importance inside setup.** Rejected: the importance job already
  exists, and a second writer would give risk rules two paths.
- **Move risk rules to the storage slug now.** Rejected for 1.0: a store-format
  change with a migration, not needed for this feature.
