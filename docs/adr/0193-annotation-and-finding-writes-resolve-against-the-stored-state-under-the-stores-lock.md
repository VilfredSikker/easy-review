# Annotation and finding writes resolve against the stored state under the store's lock

_Area: findings._

## Context

The page sends a write based on what it last read, and two writes for the same bucket can arrive close together. The sidecars are the state: the actor applies nothing of its own, and the reply only says which row landed. er-mcp writes the same files through the headless functions (ADR 0075). A write that trusts the page's copy, or that touches the store outside its lock, loses or duplicates data.

## Decision

- **A write reads what it changes from the store, inside the store's update.** It never stores a value the request carried as the new state.
- **Reviewed marks take their sequence inside the bucket's lock.** The sequence then follows the order the writes were saved in, so a reader can order mark updates by it.
- **A checklist toggle flips the stored flag, not the page's.** The store's lock orders two toggles sent close together. An item the checklist no longer holds writes nothing and is not an error, because the generator rewrote the checklist after the page read it.
- **A finding reply finds its thread root where GitHub comments live.** On a local PR tab in Branch view that is not the private bucket, so reading the private bucket alone would miss the root and write a new one on every reply.
- **A retried finding reply keeps its root and takes a fresh reply id.** A retry after the root landed and its reply did not carries the root's id as its client id. Reusing that id for the reply would collide with the root.
- **An AI-assisted finding reply writes only the thread.** The answer belongs to the ask. It lands later, signed by the AI, in the buckets the ask captured when it started, so a tab switch in between cannot move it.
- **A question or note is stored against the tab's branch diff hash.** A tab that never loaded branch scope has none, so the write uses the hash of the diff the effect already fetched instead of making a second git call.
- **Deleting review artifacts or clearing drafts holds the bucket's admission.** It is refused while a review flow holds the bucket, and no flow can take the bucket until the delete is done.
- **Deleting a diagram that is not there checks first.** Taking the store's lock creates the bucket it is taken in, so deleting nothing would leave an empty bucket behind.

## Thread rows written from MCP

- **Resolving sets `resolved` on a thread's root only.** A reply under a resolved root is hidden because of its parent, not because of a flag of its own. er-mcp resolves roots only and treats a missing thread as an error; the workspace's own resolve may mark any row. Resolving deletes nothing.
- **A reply from er-mcp copies its place from its parent row,** because er-mcp fetches no diff. A reply from the workspace takes the place it resolved against the diff it fetched. Both go through one writer, so the two paths cannot store a reply differently.
- **A finding's exported source comes from its lens** (`review`, `professor`, `expert:<id>`), never from its category (ADR 0085).

## Consequences

- A new write that stores a value from the request as is, rather than updating under the store's lock, reopens the lost-toggle race.
- A new finding-thread write has to read roots from the comments bucket, or duplicate roots return.
- A delete that takes the store's lock on a bucket it has not checked exists can create that bucket.
