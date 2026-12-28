# The journal is a capped ring written inside the lock of the change it records

_Area: storage._

_Amends ADR 0063._

Repo Home's Activity tab shows the Journal: every write to a repository's knowledge, memory, map and setup, with what triggered it and its result. It lives in one `activity.json` per repository, a registered kind (`activity`, version 1) in the repo scope beside `memory.json` (ADR 0131) and `knowledge.json` (ADR 0155). The rules live in `er_core::activity`; the reads and writes in `crates/er-store/src/kinds/activity.rs` and `repo_txn.rs`.

## Decision

- **One lock for the change and its entry.** Memory, knowledge and the journal share the repo scope, and `lock_scope` refuses re-entry, so a writer cannot take the scope lock for its change and again for its entry. `with_repo_lock` takes the lock once and hands the writer a transaction that reads and writes all three. `update_memory` and `try_update_memory` are wrappers over it.
- **The change is written first, the entry second.** A crash between the two loses only the entry. The change is the thing the person asked for; the entry is a record of it.
- **A setup run is one entry.** Its memory, profile and cleared "Not now" are written under one repo lock with the entry, which names what changed. Its risk rules are written by the importance job before that lock, so the entry names them but is not atomic with them. If that transaction fails after the rules changed, the run journals the rules on their own, so the change is still recorded. An importance run outside setup journals its own entry once the risk-rule lock is released.
- **Risk rules are the exception.** They live under the bare rules key (ADR 0064, split by ADR 0132), a different scope folder, so their entry is written after the risk-rule lock is released and is not atomic with it.
- **A capped ring.** The journal keeps the newest 1,000 entries and rewrites the file on each append. An evicted entry takes its undo snapshot with it. A snapshot over 256 KiB is dropped when it is journaled, and once the snapshots held pass 4 MiB the oldest are dropped first; either way the entry is kept and marked `undo_dropped`, so the tab can say the change can't be undone. The ring is also bounded in bytes: when the file as stored would pass 8 MB, the oldest entries are dropped until it fits. A thousand entries of fifty long subjects each would otherwise pass the store's 10 MB limit, and every later append would fail with nothing to shrink the ring. So the file stays under the limit whatever its entries hold.
- **Entries are structured, not prose.** A change is a kind and the ids it touched, and every trigger field is an id, a flow or tool name, or a commit. The tab writes the sentence, so nothing an agent or a PR wrote reaches the journal as text.
- **Damage blocks appends, as ADR 0150 does.** A malformed file, an entry that does not parse or breaks the rules, a file naming another repo, or a newer version makes the strict read fail, and every append refuses with `JournalDamaged`. The change it records still goes through, and the caller reports the missed entry where the person who caused it will see it: a Notice for an edit or a dismissal, the run's log for setup and agent jobs, and the tool result for er-mcp. That report gives a reason without the managed-storage path; the full error goes to the log. The bytes stay on disk.
- **Starting a new journal is the only way past damage.** The Activity tab shows "The journal can't be read" with **Start a new journal**, an explicit typed replace with an empty ring, which ADR 0063 allows. Nothing moves the file aside or replaces it on its own, because its undo snapshots cannot be regenerated.
- **What a newer writer adds survives, but this build appends only what it knows.** Unknown fields, areas, triggers and results are kept as written and still read. An append refuses an unknown area, trigger or result, and any field the entry does not define, because the cleaning of labels only covers the shapes this build knows. A known trigger with a field missing reads as unknown, so it is refused too.
- **Read tallies sit beside the entries, not among them.** A `reads` list holds one tally per review run: the doc and memory ids its prompt carried (ADR 0131). A tally is not a write, so it is not an entry and the Activity tab does not list it. The newest 500 are kept. A tally this build cannot read is kept as written and skipped, so it never marks the journal damaged; a tally that is not clean is refused on write.
- **A writer that holds a lock cannot start a repo transaction.** `with_repo_lock` refuses when the thread already holds a write lock, so no journal entry is written under a bucket lock and the lock order is always the repo first.

## Considered Options

- **A separate lock for the journal.** A writer would take the change's lock, release it, and take the journal's. Another writer could land between the two, so the entries would not follow the order of the changes, and two locks in one scope folder would need a lock order everywhere.
- **Fail the change when the journal is damaged.** That would stop a person editing memory because of a file they never see. The change matters more than its record.
- **Append-only lines instead of a rewritten ring.** An append is cheaper, but the cap and the undo budget would need a compaction pass, and one bad line would be harder to report than one bad file.

## Consequences

- Every repo-scoped writer that journals must run inside `with_repo_lock`, and must not hold a bucket lock when it starts one.
- Starting a new journal is refused over a journal that can be read, or over none.
- An append reads, checks and rewrites the whole ring, so it costs a few milliseconds at the cap.
