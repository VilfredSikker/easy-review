# A person's answer to a finding is kept as a Disposition

_Area: findings._

_Amends ADRs 0047 and 0065._

Dismissing a finding removed it and kept nothing, so a finding the person
fixed, one they judged wrong and one they let stand looked the same afterwards:
gone. Resolving kept the finding, but only as long as the finding lasted, and a
new review or a validate pass drops it (ADR 0047). So er now records how the
person answered each finding they dismiss or resolve, as a **Disposition**, in
`finding-dispositions.json` in the view bucket: kind `finding-dispositions`,
version 1, enveloped like every stored kind (ADR 0063). It is a new kind, so
nothing on disk migrates.

A record holds the answer (fixed, wrong, intentional, doesn't matter), an
optional reason the person wrote, the finding's facts (file, line, title, lens,
category, severity, confidence as loaded), the finding key (ADR 0035), a key
over file and title alone, the diff hash and the time. The record has to
outlive the finding, so it copies what it needs rather than pointing at a
finding id that the next review regenerates. The line-free key exists for a
later reader that asks whether a claim keeps coming back after an edit moved
it.

## Decisions

- **"Fixed it" resolves; the other three answers dismiss.** A fixed finding
  stays listed, dimmed, as ADR 0047 has it, and its record says the finding was
  kept. Reopening it retracts every Fixed record that matches the key and the
  ids of its collapsed group, whatever diff it was recorded on, so a record
  never claims a fix the person took back. Wrong, intentional and doesn't
  matter remove the finding as dismiss always has. Resolve and reopen act on
  the same collapsed group dismiss removes, so no sibling row is left open
  behind a fixed one.
- **One record per finding key and diff hash.** Answering again on the same
  diff replaces the record; the same claim answered on a later diff appends
  one. The history of a claim across diffs is the point of the record.
- **The record is written after the removal, and its failure does not undo
  it.** A person who dismissed a finding sees it gone; if the record cannot be
  written they are told, and the removal stands. Rolling the removal back would
  bring back a finding they asked to remove because of a file they never see.
- **Dismiss removes the collapsed siblings.** When the arbiter grades a claim
  several lenses raised, the view draws one row for all of them. Dismissing that
  row removes every same-file row with the same graded key, or the next one
  would take its place.
- **A person writes `accepted-findings.json` too.** This amends ADR 0065,
  where acceptance was the only writer. Dismissing an accepted row removes it,
  and resolving one sets its `resolved` flag, each under the bucket lock with
  `store.update`; otherwise an accepted finding could be neither dismissed nor
  resolved. The run's own `accepted_finding_ids` are left alone: they record
  what the run accepted, not what is still on screen.
- **Both front ends send one command.** The desktop's menu and the TUI's `x`
  prompt both send `DismissFinding` with the answer, and er-service decides
  whether that resolves or removes. The desktop's Resolve and Reopen buttons
  keep their own command, which records and retracts Fixed the same way.
  Neither front end writes the file, which keeps the TUI inside ADR 0073.
  After wrong, intentional or doesn't matter the TUI asks for the optional
  reason on one line; fixed resolves at once, with no reason.

## Consequences

- Nothing reads the records yet beyond the reopen check. A ledger of past
  answers, counts, and feeding them back to the reviewers are later work.
- Deleting the review leaves the records: they are the part meant to outlive
  it.
- Each row is parsed on its own, so one row a later version cannot read drops
  that row, not the file.
