# A workspace content patch applies only over the content it started from

_Area: service-state._

The workspace actor never blocks: a load, a reload or a write runs on an effect thread and comes back as a patch that the actor applies (ADR 0067). Between the start of an effect and its patch, other patches land, the person switches mode, or the tab closes. ADR 0071 set the rule for a load: it applies only over the content it started from, and a write that landed meanwhile wins. Every other patch needs the same kind of answer to whether what it carries still describes the tab, and these are the answers a new effect has to keep to.

## Decision

- **A load is refused when the tab was written since it started.** The load carries the tab's generation from when it began: the latest of the diff's load, the reviewed marks, an AI write, the mode and the history. A read that changes nothing a person did does not move the generation, so a sidecar reload, a stack lookup or a freshness check never refuses a person's load; a lazy parse that expands nothing does not either (ADR 0129). A refused load answers that the tab moved, and the front end reloads.
- **An AI refresh that lost the race drops without an error.** It was a refresh, and the next tick reads again.
- **The sidecar stamp is read before the sidecars.** A write that lands during the read then leaves the stamp behind the files, so the next reload reads again. A stamp read after the files would record a write the read missed, and the change would never show.
- **A written sidecar takes the mtime the write left; every other file keeps the one it was read at.** So the tab does not read its own write back as a change, and a write from outside still shows.
- **Reviewed marks and browser annotations carry a sequence taken under the bucket lock.** Two writes publish in the order they finish, not the order they took the lock, so a patch older than the last one applied for its bucket is dropped. A refused load still lands the marks its clear saved, because they are already on disk.
- **A closed key is remembered.** Keys are never reused, so a first load that lands after its tab closed is refused rather than bringing the tab back. The set is bounded, since it only has to cover loads still in flight.
- **A failed first load is recorded for its key**, so a reader sees why instead of an empty tab, until a load succeeds or the tab closes.
- **A patch lands and is published before the reply is sent,** so a caller that reads the view after its reply sees the change.
- **Watched-file writes run one after another,** so a snapshot sent just before a delete of the same file cannot land after it.
- **A poisoned view lock is read through.** It still holds the last complete view, and giving up would blank every front end over one writer's panic.
- **An unparsed stub is named by its section of the raw diff, and a parsed file also answers to its stub's name in the same diff,** because a page can ask by the row it read before the parse landed (ADR 0013).

## Consequences

- A new effect that changes a tab must say what it started from and which of these rules it falls under. An effect that patches whatever it finds brings back the lost-write races these rules close.
- A new section that a person writes must be counted in the generation, or a load that started before the write will overwrite it.
