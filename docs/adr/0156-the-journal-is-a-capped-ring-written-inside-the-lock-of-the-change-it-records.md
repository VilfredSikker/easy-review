# The journal is a capped ring written inside the lock of the change it records

_Area: storage._

_Amends ADR 0063._

Repo Home's Activity tab shows the Journal: every write to a repository's knowledge, memory, map and setup, with what triggered it and its result. It lives in one `activity.json` per repository, a registered kind (`activity`, version 1) in the repo scope beside `memory.json` (ADR 0131) and `knowledge.json` (ADR 0155). The rules live in `er_core::activity`; the reads and writes in `crates/er-store/src/kinds/activity.rs` and `repo_txn.rs`.

## Decision

- **One lock for the change and its entry.** Memory, knowledge and the journal share the repo scope, and `lock_scope` refuses re-entry, so a writer cannot take the scope lock for its change and again for its entry. `with_repo_lock` takes the lock once and hands the writer a transaction that reads and writes all three. `update_memory` and `try_update_memory` are wrappers over it.
- **The change is written first, the entry second.** A crash between the two loses only the entry. The change is the thing the person asked for; the entry is a record of it.
- **Risk rules are the exception.** They live under the bare rules key (ADR 0064, split by ADR 0132), a different scope folder, so their entry is written after the risk-rule lock is released and is not atomic with it.
- **A capped ring.** The journal keeps the newest 1,000 entries and rewrites the file on each append. An evicted entry takes its undo snapshot with it. A snapshot over 256 KiB is dropped when it is journaled, and once the snapshots held pass 4 MiB the oldest are dropped first; either way the entry is kept and marked `undo_dropped`, so the tab can say the change can't be undone. This keeps the file well under the store's size limit.
- **Entries are structured, not prose.** A change is a kind and the ids it touched, and every trigger field is an id, a flow or tool name, or a commit. The tab writes the sentence, so nothing an agent or a PR wrote reaches the journal as text.
- **Damage blocks appends, as ADR 0150 does.** A malformed file, an entry that does not parse or breaks the rules, a file naming another repo, or a newer version makes the strict read fail, and every append refuses with `JournalDamaged`. The change it records still goes through, and the caller reports the missed entry as a Notice. The bytes stay on disk.
- **Starting a new journal is the only way past damage.** The Activity tab shows "The journal can't be read" with **Start a new journal**, an explicit typed replace with an empty ring, which ADR 0063 allows. Nothing moves the file aside or replaces it on its own, because its undo snapshots cannot be regenerated.
- **What a newer writer adds survives.** Unknown fields, areas, triggers and results are kept as written.

## Considered Options

- **A separate lock for the journal.** A writer would take the change's lock, release it, and take the journal's. Another writer could land between the two, so the entries would not follow the order of the changes, and two locks in one scope folder would need a lock order everywhere.
- **Fail the change when the journal is damaged.** That would stop a person editing memory because of a file they never see. The change matters more than its record.
- **Append-only lines instead of a rewritten ring.** An append is cheaper, but the cap and the undo budget would need a compaction pass, and one bad line would be harder to report than one bad file.

## Consequences

- Every repo-scoped writer that journals must run inside `with_repo_lock`, and must not take a bucket lock under it.
- An append reads, checks and rewrites the whole ring, so it costs a few milliseconds at the cap.
