# Knowledge docs are an enveloped repo-scoped kind that refuses writes over damage

_Area: storage._

_Amends ADR 0063._

Repo Home's Knowledge tab holds docs a person, a setup run or an agent wrote about the repository, each with the routes it covers and the commit it was last checked at, plus the proposals waiting for a decision. They live in one `knowledge.json` per repository, a registered kind (`knowledge`, version 1) in the repo scope named by the storage slug, beside `memory.json` (ADR 0131). The rules live in `er_core::knowledge`; the reads and writes in `crates/er-store/src/kinds/knowledge.rs`.

## Decision

- **A file that names another repo is refused.** The slug is derived from the lower-cased remote, so a file holds another repo only when it was copied or the slugs collide. A read refuses it as memory's does, and a write refuses it too, so one repo's docs never land in another's.
- **Damage blocks writes, as browser annotations do (ADR 0150).** A malformed file, an entry that does not parse, an entry that breaks the rules (a route that does not compile or holds a hidden character, a body over the cap, text with hidden characters, a time that is not RFC 3339, a duplicate id) or a newer version makes the strict read fail, and every write refuses until someone fixes or moves the file. The bytes stay on disk. ADR 0063 lets a typed write replace an unreadable file because a regenerable sidecar can be rebuilt; a person's docs cannot, and a write over a file with a dropped entry would delete that entry without a word.
- **Reads that only show are lenient.** `load_knowledge` keeps the entries that parse and drops the rest, as ADR 0079 does for agent output, so a page or a prompt still shows what it can. The dropped entries are kept as a list on the value, which is how the strict read knows to refuse.
- **What a newer writer adds survives.** Unknown fields on the file, a doc, a pending item, its `from` and the settings are kept, and an unknown source, pending kind or trigger is kept as written, so a rewrite by this build does not strip them.
- **Text is cleaned on the way in and checked at rest.** Writers pass ids, titles, bodies and reasons through `er_core::agent_text`. Routes are refused, not cleaned, if they hold a character `agent_text` would drop or a control character, since dropping one changes which paths a glob matches; routes reach the Knowledge tab and review prompts, and setup runs and repo file names can supply them. The two times must parse as RFC 3339. The stored file must already be clean, so a hand-edited body with a hidden character reads as damage rather than being cleaned and rewritten quietly. This covers the known text fields only: unknown fields and unknown sources, kinds and triggers are kept as written, so anything that shows one must pass it through `agent_text::shown`.
- **An unknown pending kind skips the shape checks.** That is for a newer writer's items. A host that turns an agent's proposal into a pending item must refuse a kind it does not know rather than store it as unknown, or the proposal would skip every check.
- **A proposal with no contributor flag counts as a contributor's.** A missing `from_contributor` reads as true, the side on which nothing applies itself.
- **The stamp is optional.** A doc written in a repository with no commit yet has no stamp, and its freshness is unknown.
- **An unchanged write is skipped,** so the file's mtime moves only on a real change.

## Freshness

The rule lives in `er_core::knowledge::freshness`; the git reads and the cache in `crates/er-service/src/knowledge/freshness.rs`.

- **A file's change is the larger of its added and removed lines** since the stamp, and the share is the sum over the doc's routed files divided by their lines at the default branch's head. A file added since the stamp, or renamed into the routes, counts whole. A file renamed out of the routes counts whole too, at its line count under its new path, the same as a deletion: the doc's text describes code that has left its routes, and a pure move would otherwise count nothing. A binary file counts nothing.
- **A doc counts every file its own routes match**, not only the files it wins under the most-specific rule. A narrower doc beside it does not make the wider doc's text about those files any truer.
- **Out of date at the threshold, aging from half of it.** The comparison is on exact line counts, so the shown whole percent never disagrees with the state at the boundary.
- **A stamp git no longer knows is unknown, never out of date.** A shallow clone or a rewritten history loses the commit, and calling every doc stale there would offer refreshes that change nothing. No stamp, no routes, or routes that match no file are unknown too.
- **Huge routes are estimated.** Past a cap on the files whose lines are counted, the rest are counted at the average size of those counted, and the result says it is approximate. Changed files are counted first, so the average leans toward the size of the files that changed; an estimate is all the result claims.
- **The result is cached per repository by stamp, head, routes and threshold, and a repository's entries empty when its freshness generation moves** (the default-branch head watch bumps it, per remote). One cache can serve several repositories without one's generation clearing another's. One diff per stamp and head serves every doc.
- **A diff or tree listing too large to read is unknown, not an error,** so one huge change does not blank every doc of the repository.
- **REVIEW.md and the instruction files are whole-repo docs.** They are current while their hash matches the one repo setup stored, out of date when it differs, and unknown when setup has not read them.

### Blob line counts are cached by object id (2026-12-27)

Added with the quality pass (2026-12-27). This goes at the end of the Freshness section.

- **The line counts at the default branch's head are cached process-wide, keyed by blob object id, with no repository in the key.** The same blobs are asked about on every check, and reading them costs `git cat-file` processes that pass the whole blob through. An object id is a content address: the same id names the same bytes in any repository, so one cache serves every repository and never goes stale.
- **A blob too large to count, or binary, is cached with no count.** That verdict depends only on the content too, so it is never read again.
- **At its entry cap the cache is cleared whole, not evicted by recency.** Tracking recency would cost bookkeeping on every hit; a clear costs one re-read of the blobs still in use. A process that cycles through more blobs than the cap re-reads them after each clear.

## Considered Options

- **Drop a bad entry and write on, as memory does.** Memory's entries are short and many are regenerated by setup; a knowledge doc can be a page of a person's prose. Losing it on the next unrelated edit is the failure ADR 0150 was written to stop.
- **One file per doc.** It would let one bad doc leave the others writable, but the pending queue and the caps span docs, and every write would need several files under one lock.

## Consequences

- One damaged doc blocks writes to every doc of that repository until the file is fixed. The error says which entry and why, so the fix is a hand edit.
- The caps (docs, pending items, body bytes, routes per doc) are checked on every write, so a write that would cross one is refused whole rather than trimmed.
