# Setup writes knowledge and the map, records its run, and a run can be undone

_Area: agents-jobs._

_Amends ADR 0132._

_Amended by ADR 0162: the first run, and "Read again", read GitHub feedback from past PRs and write disabled learned entries that the run's undo covers._

Repo setup (ADR 0132) writes a repo profile, risk rules and setup memory in one run, and the Journal (ADR 0156) records that the run wrote them. Repo Home's Setup tab has to say more than that: what each part of the run did, which part used an agent, how long it took, and whether a re-run would change anything. This ADR records how a run describes itself, how it drafts knowledge docs, and how a run is undone. It also records how a run extracts the map.

## Decision

- **A run is still one journal entry, and the entry carries its steps.** Each step is a row: the step's name, the agent it ran (or none), the subjects it wrote, how long it took, and its result (done, unchanged, skipped, failed). The rows live on the setup entry itself, as an optional `steps` field of the journal entry, not as entries of their own. A run that writes nothing still journals nothing.
- **Step rows are labels, not prose.** The step name, the agent and every subject are ids, cleaned as the rest of an entry is. The agent is the provider id the run selected, or the agent command's name. The tab writes the sentence.
- **The desktop and `er setup` share one writer.** Both run through the service's setup run, so the TUI's `er setup` gives the same entry, with the same rows, as a run started from the desktop.
- **The Setup resource shows the newest run from the journal.** `RepoSetup` carries the newest setup-run entry as its last run, and each instruction file at the default branch with its status against the last setup (current, added, changed, removed), from the same staleness check that decides the offer. The journal is the one record of a run; nothing else stores it.
- **The digest agent also drafts knowledge docs, in the same reply.** It stays read-only and staged (ADR 0112): it reads the instruction files at the default branch, the manifest facts the profile found, and, when a map is stored, the parts the map declares, and it returns at most one doc each on architecture, testing and conventions, and one per listed part. The host checks each doc on its own and drops the ones that break the rules, as it does memory entries; a reply with no `docs` list drafts none, so a digest that predates docs still works. No second agent job is spent, and a repo with no instruction file to read gets no docs.
- **The run extracts the map before the digest, with no agent.** It runs er Map at the commit it read (ADR 0158), so the parts the digest drafts docs for are that commit's parts, and a part doc follows its part from the first run. The map run keeps its own journal entry in the map area; the setup entry lists the map among what the run wrote, and undo leaves it, because the map is a cache a re-extract replaces.
- **A missing runtime skips the step and the run goes on.** With neither Node 18+ nor Bun on PATH the step is skipped, and the Setup resource's row for it says what to install and offers Import. The note and the action are derived for the row, not stored on it, for the reason the failed row carries no reason: a step has no field for one. A failed extract fails only its step, and the digest falls back to the newest stored map.
- **A setup doc's id is its topic, or a hash of its part.** `setup-architecture`, `setup-testing`, `setup-conventions`, and `setup-part-` with the start of the part id's hash, so a re-run finds the doc it drafted before. A part id can be longer than an id may be, which is why it is hashed.
- **The host, not the agent, sets what a doc is routed by and stamped at.** A topic doc keeps the routes the agent gave that are valid routes, and is dropped when none is. A part doc takes the part's paths from the map and follows the part, so its routes move when a later map moves the part, and a part doc that names routes, or a part the map does not list, is dropped. Every doc is stamped at the default-branch commit the run read, with source `setup`.
- **A re-run replaces only the setup docs nobody edited.** A setup doc the person edited stays as it is, and the new draft with its id is dropped; an unedited setup doc the new digest no longer gives is removed, with the pending items that named it. Docs from any other source are not touched. This is the rule setup memory follows (ADR 0132).
- **Setup memory stays enabled when written.** Setup entries come from the repo's own committed instruction files, so they do not wait in the pending queue (ADR 0157); a bad run is put right by undoing it.
- **If the final write fails after the risk rules changed, the risk-rule entry carries the rows,** with the write step marked failed, so the run that changed them is still described.
- **A run's entry carries what it replaced.** Its undo snapshot holds, for each item the run changed, what the item was before (or that it was absent) and a hash of what the run wrote: memory per entry, the profile and the risk rules each as a whole, and knowledge docs per doc. The entry's written hash covers them all. The risk rules are hashed together with the repo's project rules in the config, so a rule the person edits after the run, which lands there, counts as a change to that area.
- **Undo puts back only what still equals what the run wrote.** An entry, doc or area that changed since the run is kept. Undo is a new setup entry for the same run, with the result undone and one row per area: done, with the subjects put back; skipped, with the subjects kept because they changed since the run; or failed. Skipped has one reason, changed since the run; a second reason would need a reason field on the row. Once an undo of a run has no failed row, the run can no longer be undone.
- **An area that fails is told, and the run stays undoable.** Memory fails when its file can't be updated, and knowledge when its file is damaged (ADR 0155). The person is told which areas failed and why, as a notice. The failed row carries no reason, because a step has no field for one; the reason goes to the notice and the log. Undo can be run again, and it retries those areas: an item that already equals what it was before the run counts as put back, so the areas the first undo restored come out restored again, not kept.
- **Undo derives the risk-rule key from the repo.** A snapshot that names another repo's risk rules fails that area and leaves both repos' rules as they are.
- **The snapshot's field names are stored.** The snapshot holds `rules_key`, `memory`, `profile`, `risk_rules` and `docs`, and each item `id`, `before` and `written`. Renaming one makes the runs already journaled impossible to undo.
- **The risk rules are put back first, under their own lock,** and then memory, the profile and the docs inside the repo transaction, where the undo is journaled. The risk rules live in another scope (ADR 0156), and no store lock is taken while another is held.
- **A snapshot past the size cap is dropped when it is journaled** (ADR 0156). The run's log says the run can't be undone, and an undo of it is refused with that reason.
- **Undo does not bring back a "Not now".** A run that cleared one leaves it cleared.
- **A knowledge refresh is a read-only task whose draft waits.** "Refresh with an agent" names one doc; "Refresh out-of-date docs" names none and takes every doc out of date at the default branch's head. Each doc is one staged, read-only agent job (ADR 0112), given the doc, the diff of its routed files since its stamp and the routed files at the head, each within a size cap. The draft is queued as pending content (ADR 0157), triggered by the user, and never applied by the run: refreshed text reaches a prompt only once a person keeps it. A draft equal to the doc queues nothing.
- **Keeping a refreshed draft does not restamp the doc.** A kept content change carries no commit, as any kept content change does; Mark as checked restamps it.
- **Suggest-again offers are journaled, never run.** Three things journal a `watcher` entry with the result waiting, and none of them starts anything: instruction files that changed at the default branch (the setup area, naming the paths); a doc a default-branch move left out of date (the knowledge area, naming the doc and its stamp, offering that doc's refresh only); and a review that proposes a content change to a doc (naming the doc and the pending item). Each is journaled once: a doc once per stamp, and the same instruction files once until a setup run is journaled.
- **Three global toggles gate the offers, all on.** They live under `[repo_setup]` in `config.toml` (ADR 0005), which is written only when one is off. With the instruction-file toggle off, a changed instruction file is neither offered nor journaled; the offer for a repository never set up stays. The out-of-date threshold stays per repository, in the knowledge settings.

## Considered Options

- **One journal entry per step.** The Activity tab would show four rows for one run, the run's undo would have to gather them back up, and the ring's cap would count steps rather than changes.
- **Keep step timings in the task log only.** The log is per task and goes when the task row is cleared, so the Setup tab could not show the last run after a restart.
- **A separate setup-run kind.** A second stored record of the same run, which could disagree with the journal.
- **Undo puts back everything the run wrote.** It would throw away an edit the person made after the run.
- **Store each item as the run wrote it instead of a hash.** The snapshot would double in size, and the cap would drop it sooner, for no gain: undo only asks whether the item is still the same.

## Consequences

- The journal entry gains an optional field. Version stays 1; an entry without steps stores no field, and an older build reads the rows as an unknown field it keeps.
- An append refuses a step result or step field this build does not know, as it refuses any unknown shape (ADR 0156).
- A run's rows are lost with its entry when the ring evicts it, so the Setup tab then shows no last run.
- Undoing a first run removes the profile it wrote, so setup is offered again.
- A re-run that finds nothing changed spends no agent and drafts no docs, so a repo set up before setup drafted docs gets them only once its instruction files or manifests change.
- The digest reply grows by the docs, up to 6 KiB each; with one doc per topic and per listed part it stays under the reply's 512 KiB cap.
- A run whose entry the ring evicted, or whose snapshot was dropped for its size, cannot be undone.
