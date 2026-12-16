# Findings are a load-time projection, not a mutation

_Area: findings._

_Amended by ADR 0066: providers come from the accepted-findings artifact alone, no longer from a read of `arena/<run>/run.json`._

_Amended by ADR 0107: a no-repeat stage now runs after the arbiter, so the arbiter is no longer last._

## Context

`load_ai_state` built the findings a user sees by mutating the parsed
`review.json` in four places: expert rows, professor rows, accepted-run
provenance and the arbiter overlay. Their order carried meaning — provenance
clears every row's `providers`, so it must run before the arbiter, which writes
providers back from a verdict — and each stage lived in the module that owned
its sidecar. P21 needs one seam to add validation and scoped re-review
overlays; four in-place merges do not give it one.

## Decision

`ai::projection::build_findings_projection` is the one place the visible
findings are composed. It takes the parsed general review, the loaded expert
files, the professor file, the captured arbiter overlay and a provenance
lookup, and returns `FindingsProjection`: the review, the arbiter effect, the
graded keys, the matched verdicts and provenance diagnostics. `AiState.review`
keeps its `ErReview` type, so no reader or front end changes.

The stages run in the order the loader used: backfill lenses; append the
accepted-findings artifact's rows (ADR 0065); append accepted experts in
ascending `expert_id`; merge the professor; clear agent-written providers and
restore accepted rows' provenance; overlay the arbiter last. The provenance
step reads the accepted-findings input directly (ADR 0066), so the projection
still imports no `std::fs`.

Scoped re-review overlays replace their paths in `ProjectionInputs` before the
first stage, and validation sits between provenance and the arbiter. A row
added after provenance would keep agent-written providers and miss the arena
restore; the arbiter stays last so it grades the final rows.

## Consequences

- Expert order is ascending `expert_id` instead of `read_dir` order, which had
  no defined value; the arena already sorted experts this way.
- One function to extend for scoped overlays and validation, and the golden
  test pins the per-file order and ids against the pre-refactor behaviour.
- The projection is composed on every load. It was composed then too; the
  difference is that the composition is now in one place and testable.

## Choices that would surprise a reader

- The projection takes the arbiter overlay already captured from `arbiter.json` rather than reading the file again; a second read could see a different file from the one the rest of the load used.
- Diff-hash acceptance differs per source. An expert sidecar is accepted when it matches the current diff or the general review it merges into, because a selected-files run hashes the filtered diff, which the tab's full diff never matches; the card is already flagged stale, and dropping the experts as well silently hid their findings. Without a general review only the current hash counts, since the synthesized review is new output. The professor and the arbiter require the current hash.
- `backfill_finding_lenses` runs once, right after `review.json` is parsed and before the sidecar merges, recognising expert and professor rows by their id prefix. The merges set `lens` themselves and skip anything already attributed, so running it later would misattribute rows or be skipped.
