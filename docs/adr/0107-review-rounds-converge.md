# Review rounds converge

_Area: findings._

_Amends ADRs 0058 and 0059._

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

## Changes-only rounds

After the first round, a default Review whose files moved re-checks only those
files. This amends ADR 0059, where a scoped run never spoke for the rest of the
diff. The owner approved it with the freshness computed by the host.

- **A changes-only round writes overlays, never the full files.** Its finders
  run over the moved files' diff and write the ADR 0059 scoped overlays, so
  `review.json` and `experts/<id>.json` keep the earlier round's rows for every
  other file. Each overlay carries its scope paths' hashes, which the host stamps
  at commit (ADR 0010); the unchanged files' hashes stay in the review.
- **The host decides that the review is up to date, not the agent.** At the
  start of the round er compares the composed review's per-file hashes with the
  current diff's. Only when every file outside the scope still matches does it
  stamp each overlay with the current diff hash in place of the moved files'
  own hash, and the loader advances the lens's hash to it while that overlay
  applies. The overlay's hash matches only the diff it was checked against, so
  a later edit anywhere makes the review stale again, as a full run would. The
  triage, order and checklist files of the generation the overlay advanced from
  do not mark the view stale.
- **The loader checks the advance again, file by file.** It advances a lens
  only when every file the composed review holds outside the overlay's scope
  is still in the current diff, unchanged. A file that left the diff, or
  changed, keeps the review stale, even when the overlay's hash equals the
  current one, as it does after a selected-files run over every file now in
  the diff. The current per-file hashes come from the review round recorded
  for that hash, or else from the bucket's prepared diff.
- **Narrowed inputs go to the job's staging, never to the bucket.** The
  bucket's prepared diff stays the whole diff, so Validate, the PR feedback and
  the uploads read the diff the review speaks for. This holds for an Advanced
  selected-files run too. An Advanced run whose earlier overlay already moved
  the review to the current diff moves its own overlay there as well, or the
  run would make a fresh view stale.
- **The arbiter speaks for the whole diff after a changes-only round.** It grades
  only the moved files' rows, and `arbiter.json` is stamped with the advanced
  hash and keeps the earlier verdicts for every file outside the scope, but
  only when they belong to the round this one follows. Without that, the
  advanced review would lose every earlier verdict.
- **It reuses the last plan and never re-triages.** The lenses come from the
  last triage, the depth from the last round, at most Standard: Deep is never
  changes-only. Every lens must have reviewed the last round's diff, and the
  general review's hashes for the files outside the scope must still match the
  current diff. A lens set without the general review rests on the rounds'
  `file_hashes`, which chose the moved files. The planner applies the
  loader's file-by-file check below, so a round runs changes-only only when
  the loader will advance it; a planner looser than the loader would leave the
  view stale with nothing left to review. Otherwise, or when the moved files
  have no diff left, the round runs in full. A resumed flow is never
  changes-only: its stamped diff no longer matches, so it starts a new round.
- **The finders are told what is still open and what was answered.** The prompt
  lists the earlier round's open findings in the moved files, asking for the
  same title word for word when the problem is still there, and the titles the
  person dismissed there. Keeping the titles keeps the line-free key of ADR
  0105, so the ledger sees one claim, not a new one. The Pre-existing cap is
  unchanged.

## Consequences

- `review-rounds.json` is written only by er, under the bucket's scope lock,
  and cleaning the review's artifacts leaves it, as it leaves the Disposition
  record.
- `Finding` gains the optional `pattern` and `sites`, empty by default and
  skipped when empty, so old sidecars load and write unchanged. The
  `review_kinds.json` contract golden moves with them.
- A refused start, at the cap or on an unchanged diff, answers the start
  command with the reason, since the flow host has no notice channel. The
  reason keeps its kind as far as the front end, so the desktop and the TUI
  show an unchanged diff as an up-to-date note and a start at the cap as a
  step-back note beside the step-back item.
