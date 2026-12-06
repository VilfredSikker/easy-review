# Review rounds converge

_Area: findings._

_Amends ADR 0058._

Asking for another review of the same view brought back the claims the person
had already answered. A finding they dismissed came back at a new line after
the next edit, and a finding they promoted to a GitHub comment came back as a
fresh row, so each **Review round** cost as much reading as the first and the
reviews never got smaller. er now keeps a per-view record of review rounds,
`review-rounds.json` in the view bucket: kind `review-rounds`, version 1,
enveloped like every stored kind (ADR 0063). It holds the rounds er counted and
a ledger of what became of each finding across them. It is a new kind, so
nothing on disk migrates. The owner approved the rule with the three
conditions recorded below.

## Decisions

- **A claim is matched by file and title, not line.** A returning finding is
  found by the line-free key ADR 0105 already records with each Disposition,
  so an edit that moves the code does not let the claim back in. Two findings
  with the same title in one file share the key; that is accepted.
- **The rule applies to later generations only.** A generation is a counted
  Review round. A dismissal or a promotion hides a returning claim only once a
  round has finished after it, which is judged by comparing two times er
  itself wrote: the Disposition's `recorded_at` and the round's
  `finished_at`. Agent-written `created_at` is not used, because nothing checks
  its format. So the other rows of the review the person is reading stay, even
  when they share the key of the one they just answered, and nothing is hidden
  until rounds are counted at all.
- **Hidden findings are counted and listable.** A hidden row is not removed:
  the projection marks it Dropped, the count is reported beside the arbiter's
  as "found and not posted", and the row is listed with the dropped rows.
- **A Fixed finding that returns counts as recurring.** It stays visible, and
  is counted as recurring rather than hidden: the person said the problem was
  gone, and it is back.
- **The ledger holds no dismissals.** Dismissals are read from the Disposition
  record (ADR 0105), which already outlives the finding. The ledger holds what
  the Disposition record cannot: promotions, which remove the finding with no
  Disposition, and, once rounds are recorded, which keys a round raised and
  which it fixed.
- **No-repeat runs after the arbiter.** This amends ADR 0058, where the arbiter
  was last. The arbiter grades every row, including one that is about to be
  hidden, so its verdicts and graded keys stay whole; the no-repeat stage then
  skips rows that are already inactive, so a row the arbiter dropped is not
  counted twice, and a hidden row never adds to the arbiter's own counts.
- **Promote marks the key after the removal, best effort.** The comment is
  already on GitHub when the mark is written, so a failed mark is logged and
  the promote stands, as with the Disposition write in ADR 0105.

## Consequences

- `review-rounds.json` is written only by er, under the bucket's scope lock,
  and cleaning the review's artifacts leaves it, as it leaves the Disposition
  record.
- `Finding` gains the optional `pattern` and `sites`, empty by default and
  skipped when empty, so old sidecars load and write unchanged. The
  `review_kinds.json` contract golden moves with them.
- Counting rounds, the cap on failing rounds and changes-only rounds build on
  this record and are later work. Until rounds are counted, the rule hides
  nothing.
