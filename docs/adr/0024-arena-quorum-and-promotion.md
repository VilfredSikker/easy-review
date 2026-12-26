# Arena findings need a quorum and promotion is explicit

_Area: findings._

_Amended by ADR 0065: acceptance records kept findings in the `accepted-findings` artifact and never writes `review.json`._

The arena is for changes one pass is not trusted enough to act on, so its reviewers each work the same diff independently and the later rounds re-poll only the reviewers that survived the first, letting each vote on the others' findings; an arbiter rules in the final round. A run with fewer than two surviving reviewers aborts rather than reporting agreement it does not have — a finding two reviewers reached independently is the signal worth acting on.

Findings then stay in the arena run's own sidecar, and the review is untouched until the user accepts one explicitly, which stamps `accepted_at` and records the row in the bucket's `accepted-findings` artifact (ADR 0065); acceptance never writes `review.json`. `auto_accept_threshold` can mark a high-confidence pending finding as kept, but that is the arena grading itself and still writes nothing to the review, so a run cannot silently rewrite the artifacts it was meant to inform.

## Consequences

- Runs are safe to inspect cold and to abandon. Results land in the arena store, and `accepted_at` guards each finding, so accepting again only adds what is new.
- Quorum clamps to one for a single-reviewer run, and a one-round run has no cross-check or arbiter; those findings reach the same accept button carrying no agreement signal, so nothing downstream should present them as though they did.

## Choices that would surprise a reader

- `Confidence::score` and `Confidence::from_score` must stay an exact round trip: a grade written by one mapping and read back by a diverging copy would silently change a finding's confidence on its way through the arena.
- Quorum counts `propose`, `keep`, `escalate` and `lower` as backing a claim, and `drop`, `merge`, `flag` and `abstain` as not. A reviewer counts once however many ballots it casts for the same claim: the signal is independent reviewers reaching it.
- Cross-check severity is the majority vote, and a tie breaks toward the higher severity, the safer reading when reviewers split evenly.
- When the arbiter merges one finding into another, the survivor inherits every raiser of the merged-away finding. The merged finding is the one that disappears, so without this the survivor under-reports exactly the case merging is for.
- `raise_severity` is the single helper that records a round's severity, keeping whichever is worse, for round-1 assembly, the seeded dedupe's id merge and its group collapse. A merge that quietly downgraded a severity shows up only as a finding nobody looked at.
- A seeded verification applies its results to the review itself, while a flow's Deep pass waits for an explicit accept; the verification view's status note says which one the user is looking at, so a Deep result is never presented as already in the review.
