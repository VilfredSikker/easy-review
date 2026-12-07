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
  Review round, and it begins when the round starts, not when it finishes:
  finders write `review.json` long before the round is done, and the
  projection runs on every load, so a claim must stay hidden from the moment
  the next round's rows can appear. A dismissal or promotion recorded at time
  t hides a returning claim in every round that started after t. A dismissal
  made while a round is running leaves that round's rows alone, even when they
  share the key of the one just answered, and applies from the next round.
  Nothing is hidden until rounds are counted at all.
- **Every time these rules compare comes from `er_core::clock::now_rfc3339`.**
  That covers a Disposition's `recorded_at`, a round's `started_at` and the
  time a promotion is marked. The comparison is textual, so the times must
  share that format: whole seconds in UTC with a `Z`. A dismissal in the same
  second a round started counts as made during that round, so the claim shows
  once more. The agent-written `created_at` is never used, because nothing
  checks its format.
- **It applies to every row source.** The stage runs on the composed review,
  so a returning claim is hidden whether the general review, an expert, the
  professor or an accepted arena row raised it.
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
- **Promoted is final in the ledger.** A promotion overwrites a key's Raised or
  Fixed state, and no later round turns it back: the claim is posted on
  GitHub, so showing it again would ask for a second comment on one defect.
  A key that was recurring stays marked recurring when it is promoted.
- **A round starts when the flow plans it, before any finder writes.** At the
  start of a default Review er writes the round as `pending`, stamped with the
  start time, and a pending round counts as started. A claim answered before
  that time is hidden from the moment the round's first rows can appear. A
  round that does not finish is not counted: a cancel, a failure or a start
  that fails after planning clears `pending` and puts back the step-back item
  the start had cleared, so a refused or broken Review never moves the cap.
  Only a process that dies mid-round leaves `pending` behind, and the next
  start replaces it. Resuming an interrupted flow plans nothing and records
  nothing.
- **`review-rounds.json` moves the AI section's stamp.** A start that plans,
  refuses or records a round changes what the projection hides and what the
  round line and step-back item show, so the record is stamped beside the
  sidecars and both front ends reload when it changes (ADR 0072).
- **A round is recorded when the flow is Done or Skipped.** A round on a new
  diff hash is appended; a round on the latest round's hash replaces it, so
  reviewing one diff twice counts once. A Deep acceptance records the round
  again in place, since the accepted rows are what the round found.
  `rounds_to_pass` is read from the recorded rounds each time, so a round
  that a re-record turns from passing to failing stops counting as the pass.
- **Promotions and ledger states compare times, not round numbers.** Replacing
  a round moves its start forward, so a round count taken when a key was
  promoted no longer names its generation. Each ledger entry keeps the time
  its state was set, and the generation is read from it as for dismissals.
- **A round fails when it leaves an Important finding open.** Blocking means
  active, not Pre-existing, and Important by severity; a Nit, a Pre-existing
  finding, a resolved one and a Dropped one never fail a round, so a diff
  that only exposes old bugs passes.
- **Three failing rounds in a row stop the default Review.** After the cap,
  Review starts nothing and records a step-back item listing the defect
  patterns those rounds left open: another round would cost as much reading
  and find the same mistakes. The owner chose to count rounds per view, not
  across a PR's views. A Review of an unchanged diff starts nothing either.
- **Review everything again ignores the cap and keeps the ledger.** It starts
  at once, as a full round by hand; Deep still asks for its cost. It does not
  clear dismissals or promotions: the person answered those claims, and a new
  round is no reason to ask again. Advanced "Run review" counts no round.

## Consequences

- `review-rounds.json` is written only by er, under the bucket's scope lock,
  and cleaning the review's artifacts leaves it, as it leaves the Disposition
  record.
- `Finding` gains the optional `pattern` and `sites`, empty by default and
  skipped when empty, so old sidecars load and write unchanged. The
  `review_kinds.json` contract golden moves with them.
- Changes-only rounds build on this record and are later work. Until then a
  round whose files moved reviews every file and is recorded as full.
- A refused start, at the cap or on an unchanged diff, answers the start
  command with the reason, since the flow host has no notice channel.
