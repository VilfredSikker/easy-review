# Diff staleness and anchor staleness are separate conditions

_Area: storage._

_Amended by ADR 0114: findings will be re-anchored at runtime; Detached will replace stale for an anchor that cannot be found._

A finding is stale when the diff it was generated against no longer hashes to the same value — the sidecar carries the SHA-256 of that diff, so a mismatch means the finding may describe code that has since changed. A comment is stale when its anchor line can no longer be found in the current diff. A line that moved is *not* stale: the anchor is relocated to its new position and marked `relocated`, while an anchor whose line is gone is marked `lost` and flagged stale. `er` tracks and reports the two independently, because they answer different questions and have different remedies — a stale finding is regenerated, whereas a comment whose line disappeared needs a decision from the reviewer, since there is nothing left to re-anchor to. Collapsing them into one flag left the UI unable to say which had happened.

## Consequences

- Comment staleness is runtime-only and recomputed on load by relocating each anchor against the current diff; its persisted counterpart is `anchor_status` (`original` / `relocated` / `lost`), not a boolean. Finding staleness derives from the diff hash stored in the sidecar. The two live in different storage paths, so anything that unifies them has to change both.
- Tour staleness is a third instance of the same pattern and is likewise kept out of `is_stale`: a tour is generated against one view's diff and drifts on its own, so it carries `tour_stale` per context.

## Choices that would surprise a reader

- `Finding::refresh_stale` recomputes the flag against the current diff and never re-anchors the finding: a moved line is not stale, a lost one is. A `None` diff file means the file left the diff and an anchored finding there is stale, so a caller that has not parsed the file yet must not pass `None`. File- and hunk-level findings never go stale on their own; the file-level staleness already covers them.
- Comment relocation's exact-content pass returns `Relocated` only when the anchor's content occurs exactly once; a duplicate falls through to context scoring. Content such as a lone closing brace repeats, and taking the first match would attach the comment to the wrong line.
- A fuzzy match more than 50 lines from the original anchor that only meets the minimum context threshold is `Lost`. In repetitive files (JSON, YAML, protobuf) such a match is likely a false positive, and lost is better than silently attached to the wrong place.
- A hunk-level anchor with no hunk header is `Lost`, never matched by hunk index: nothing would verify that the hunk at the same index is the same hunk.
- Relocation writes its anchors back best effort: a failed write is ignored, because the next refresh relocates again. Each write applies its updates to the file as it is at write time, not to the copy the pass read, so a comment added between the pass and the write survives.
- After any anchor moves, the comment index is rebuilt. Without it, file counts still look right while inline lookups go stale and show each comment at its old hunk.
- A GitHub reply is never relocated: it follows its parent, so it carries no anchor of its own to move.
- Finding staleness finds each review file's diff file through a map by path. A linear scan per review file would be quadratic on a large diff.
- The host stamps a review's `file_hashes` when it commits the review, from the same `diff-tmp` bytes whose hash it checked, and replaces whatever the agent wrote there. The agent cannot compute those hashes, and per-file staleness hashes the current diff the same way, so the two sides compare like with like. The stamp covers every file in `diff-tmp`, not only files with findings: a reviewed file with no findings still goes stale when its diff moves.
