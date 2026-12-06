# Findings carry a Pre-existing flag

_Area: findings._

A reviewer reading a change often finds a real bug the change did not write: it sits on a context line inside a hunk. Dropping it loses a true finding, and filing it beside the change's own findings blames the author for it. So a finding may say the change did not introduce it. This is a fact about authorship, not about how sure the reviewer is, so it is a separate **Pre-existing** flag and never a Confidence level.

## Decisions

- **A new optional `pre_existing` flag on a finding.** It defaults to false and the key is skipped when false, so an old sidecar loads as false and a false flag writes no key: existing files stay byte-identical, and the kind and version do not change. The same flag rides on every finding type on the wire and in the arena, and their front-end mirrors.
- **Capped per producer, per run.** At most 3 from the general review, 1 per expert lens, none from mentorship, professor or triage. A Panel reviewer takes the cap of its kind. Without a cap, a reviewer with nothing to say about the change fills the list with old debt.
- **A merged arena claim is Pre-existing only when every raiser says so.** If any reviewer tied the bug to the change, it is filed as the change's own, so a regression is never labelled old.
- **The arbiter is told never to lower a grade because a bug is old.** Pre-existing says whose bug it is, not how much it matters.
- **Display order.** Security stays first. A finding that is both security and Pre-existing stays in the Security group and keeps its marker; the rest of the Pre-existing findings are drawn after the change's own.

## Considered Options

- **Reuse `outside_diff`.** No format change, but the name says the line is outside the diff, and these anchor inside a hunk; it also reads wrongly when there is no diff at all.
- **A severity level or a tag.** Severity and Confidence answer a different question, and a tag has no schema or cap to hang on.
- **Infer it from where the finding is anchored.** Stores nothing, but it fails for arena rows and for code with no diff, and it flips when the line is later edited.

## Consequences

- When the field lands, the contract golden `crates/er-mcp/tests/contract/goldens/review_kinds.json` gains one property and two reworded descriptions, generated from `crates/er-core/src/review.rs`. The `outside_diff` description told downstream agents to treat such findings as informational, and the `Confidence::Informational` description read "pre-existing or low-impact". After this change the informational guidance no longer applies to pre-existing findings, and the flag never changes a grade.
- `outside_diff` stays because it describes the anchor, not the age of the bug. `Informational` stays for low-impact findings.
- No other stored file changes while no finding is flagged.
- Later-run suppression, the Gate and Overview counts do not read the flag yet.
