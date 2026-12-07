# Findings may carry their fix as code

_Area: findings._

A finding's `suggestion` is prose, so a person who agrees with it still has to write the change by hand, and a PR comment made from it cannot be committed from GitHub. So a finding may also carry its fix as code: the lines it replaces and the lines that replace them. er offers that fix only while those lines still match the code, applies it only when a person asks, and posts it as a GitHub suggestion only at a head it has checked. The owner approved the scope and the stored-format change on 2026-12-06.

## Decisions

- **Two flat optional strings on a finding, `existing_code` and `improved_code`.** `existing_code` is up to 10 consecutive lines copied verbatim from the new side of the diff, starting at `line_start`. `improved_code` is their full replacement, and an empty one deletes them. Flat fields rather than one nested object, because agents copy the shape they are shown and each field then degrades on its own. Both default to absent and are skipped when absent, so an old sidecar loads unchanged, a finding without a fix writes no new key, and the kind and version stay as they are (ADR 0056: an optional payload field needs no bump). ADR 0106 made the same kind of change the same way.
- **A malformed fix costs only the fix.** A field that is not a string, such as an array of lines, reads as absent. A plain optional string would fail the finding, and the findings array would then drop it with its prose (ADR 0079).
- **Whether a fix matches is worked out at runtime and never stored.** Like staleness, the result belongs to the diff it was checked against, so it is recomputed wherever findings meet the diff, the full load and the sidecar re-read alike, and kept only in memory. A sidecar never gains a stored state for it. The lines are compared at the finding's reattached line, which readers that act on a position use (ADR 0114), not at the stored `line_start`. Every view reattaches its findings, branch views and the views with their own diff included, so every view checks its fixes the same way.
- **A fix that does not match is hidden, and the finding stays.** Code that differs from the file misleads, so a mismatch shows no code and offers no apply; the finding and its prose are kept, as ADR 0079 keeps every finding it can. A fix is offered only when both fields are present, `line_start` is set, `existing_code` is non-empty and within 10 lines and 4 KiB, and `improved_code` is within 40 lines and 4 KiB.
- **Applying a fix is a service command that writes one file in a checkout, on an explicit act.** It runs only after a key or button and a confirm step, never on its own, and the front ends do not write the file themselves (ADR 0073). It re-reads the lines in the working file before it writes and refuses if they moved. It never writes to a PR ref or a tab without a checkout, because a PR review never touches the tree it reviews (ADR 0020). Applying records the finding as Fixed (ADR 0105).
- **A GitHub suggestion is posted only at a verified head.** Promoting a finding with a matching fix may post a suggestion block, and only from a PR view whose head is the one the post pins. If the head moved, the post is refused rather than sent as prose, because a suggestion at the wrong head commits to the wrong lines. The body itself asks for the suggestion: the default text carries the block when the fix may be suggested, and a body that keeps a `suggestion` fence asks for one, so a person who deletes the block posts prose over one line.

## Considered Options

- **One nested `fix` object.** Neater to read, but a model that gets one part wrong loses both, and agents follow the flat shape other review tools use.
- **Store whether the fix matched.** Saves a check per read, but the answer changes with every edit, and writing it would rewrite AI-owned sidecars on refresh.
- **A `suggest` flag on the promote command.** The spec's first shape. GitHub turns any `suggestion` fence into a committable change whatever a flag says, so a flag can only disagree with the body: set with the block deleted, it pins a prose comment to a head; unset with the block kept, it posts a suggestion er never checked. So a body that keeps the block over a finding's fix is refused outside a PR view at a verified head. Reading the body leaves one answer.
- **Search the file for the old lines when they moved.** Would apply more fixes, but a repeated line puts the fix in the wrong place, and a wrong edit is worse than none. The check follows the finding's reattached line instead (ADR 0114), so a fix moves with its finding and is never looked for anywhere else; a detached finding's fix is left unchecked and offers no apply.

## Consequences

- An older build that rewrites a sidecar drops the fix fields. Cleanup and responses rewrite sidecars through a typed update; the finding survives and its fix does not.
- Models may copy line tags or `+`/`-` prefixes into `existing_code`. The check then fails and the fix is not offered, so expect fewer fixes than findings.
- Applying replaces the file by rename. An editor holding the file may warn, or keep a stale buffer and overwrite the fix.
- Arena findings carry no fix, so a Deep-accepted finding has none.
