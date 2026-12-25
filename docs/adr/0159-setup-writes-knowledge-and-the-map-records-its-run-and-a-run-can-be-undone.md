# Setup writes knowledge and the map, records its run, and a run can be undone

_Area: agents-jobs._

_Amends ADR 0132._

Repo setup (ADR 0132) writes a repo profile, risk rules and setup memory in one run, and the Journal (ADR 0156) records that the run wrote them. Repo Home's Setup tab has to say more than that: what each part of the run did, which part used an agent, how long it took, and whether a re-run would change anything. This ADR records how a run describes itself. Writing knowledge docs, extracting the map and undoing a run land in later changes and extend it.

## Decision

- **A run is still one journal entry, and the entry carries its steps.** Each step is a row: the step's name, the agent it ran (or none), the subjects it wrote, how long it took, and its result (done, unchanged, skipped, failed). The rows live on the setup entry itself, as an optional `steps` field of the journal entry, not as entries of their own. A run that writes nothing still journals nothing.
- **Step rows are labels, not prose.** The step name, the agent and every subject are ids, cleaned as the rest of an entry is. The agent is the provider id the run selected, or the agent command's name. The tab writes the sentence.
- **The desktop and `er setup` share one writer.** Both run through the service's setup run, so the TUI's `er setup` gives the same entry, with the same rows, as a run started from the desktop.
- **The Setup resource shows the newest run from the journal.** `RepoSetup` carries the newest setup-run entry as its last run, and each instruction file at the default branch with its status against the last setup (current, added, changed, removed), from the same staleness check that decides the offer. The journal is the one record of a run; nothing else stores it.
- **If the final write fails after the risk rules changed, the risk-rule entry carries the rows,** with the write step marked failed, so the run that changed them is still described.

## Considered Options

- **One journal entry per step.** The Activity tab would show four rows for one run, the run's undo would have to gather them back up, and the ring's cap would count steps rather than changes.
- **Keep step timings in the task log only.** The log is per task and goes when the task row is cleared, so the Setup tab could not show the last run after a restart.
- **A separate setup-run kind.** A second stored record of the same run, which could disagree with the journal.

## Consequences

- The journal entry gains an optional field. Version stays 1; an entry without steps stores no field, and an older build reads the rows as an unknown field it keeps.
- An append refuses a step result or step field this build does not know, as it refuses any unknown shape (ADR 0156).
- A run's rows are lost with its entry when the ring evicts it, so the Setup tab then shows no last run.
