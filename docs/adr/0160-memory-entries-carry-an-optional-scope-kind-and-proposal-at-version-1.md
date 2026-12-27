# Memory entries carry an optional scope, kind and proposal, and the format stays at version 1

_Area: storage._

_Amends ADR 0131._

Repo Home's Memory tab shows where each entry applies, what it asks of a review, and which review proposed it. A memory entry (ADR 0131) held none of that: an entry applied to every review, and once an agent's proposal was kept nothing said where it came from. The journal (ADR 0156) records the proposal, but its ring evicts, so provenance read from it would vanish from older entries. The fields live on `er_core::memory::MemoryEntry`.

## Decision

- **Three optional fields, no new version.** An entry may carry a `scope` (one route, as knowledge routes are matched), a `kind` (check, skip or fact: the Memory kind) and a `proposal` (the run, PR and flow that proposed it, whether the PR was a contributor's, and the finding keys it came from). Each is left out of the file when absent. `memory` stays at version 1: an older build reads the three into its `extra` map and writes them back unchanged, so a file passed through an old build keeps them. An old build that predates scoping sends a scoped entry to every review, which is broader than intended but loses nothing.
- **A field that cannot be read is dropped, not the entry.** Entries already degrade one at a time (ADR 0079); a bad label taking a whole entry with it would lose text a person kept. So each field is read on its own, and one with the wrong shape reads as absent. A kind this build does not know is kept as written and shown as no kind, so a newer build's kinds survive a round trip.
- **Provenance goes in `proposal`, not in the evidence.** Evidence records the dispositions a person gave to findings; who proposed an entry is a different fact, and keeping the evidence shape unchanged keeps every older reader of it working.
- **A remembered dismissal is scoped to the finding's folder** (`<folder>/**`). A finding in a file at the repo root, or in a folder whose name holds glob characters, gets no scope: a root-level scope would cover the whole repo anyway, and a folder name read as a glob could cover folders it does not name.
- **Usage is read from the journal, never stored on the entry.** "Used in the last 30 days" and "last used" come from the journal's read tallies. Each run already writes its reads to the journal once; a counter in `memory.json` as well would rewrite, on every review, a file a person edits, for a number that is only shown. The tallies are a capped ring, so the counts cover what the ring still holds, and a damaged journal shows usage as unknown rather than zero.

## Considered Options

- **Bump `memory` to version 2.** An older build would then refuse the whole file, for fields it can carry through `extra` unharmed.
- **Keep the fields in `extra` behind accessors.** Nothing would check their shape when read, and every reader would parse them again.
- **Read provenance from the journal's waiting entry.** It disappears when the ring evicts that entry, which for a long-kept entry is the usual case.
