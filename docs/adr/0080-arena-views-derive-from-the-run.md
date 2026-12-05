# The desktop's arena views derive their display from the run record

_Area: desktop-protocol._

The arena engine records findings, ballots and verdicts; it does not record the labels, brackets, funnel counts or progress the desktop shows. Rather than widen the wire for each view, `desktop-ui/src/lib/arena/arenaView.ts`, `desktop-ui/src/lib/arena/verificationView.ts` and `desktop-ui/src/lib/arena/projections.ts` derive them from the run snapshot, so every view of one run agrees and older runs keep rendering. Several of those derivations read as bugs or arbitrary choices without the reason.

## Choices that would surprise a reader

- **A flow-managed run never offers "Keep anyway".** The override command, `arena_override`, resolves the run by id against the tab's current buckets, not the bucket the flow captured, so an override on a flow run could land in the wrong bucket.
- **Findings are labelled `F` plus their 1-based position in the run's finding order.** Engine ids are slugs too long for a matrix cell, and every view of a run has to show the same label, so the label is derived once from that order rather than per view.
- **Whether the arbiter has ruled is read from its ballots, falling back to settled verdicts.** Runs saved before arbiter ballots were recorded carry the ruling only as non-pending verdicts on a multi-round run.
- **A finding's "voted out" round is derived from votes, and only for findings that ended dropped or unruled.** The engine keeps every finding on the ballot until the arbiter rules, so "out" is the first round a majority of non-abstaining reviewers voted drop. A finding the arbiter kept stays in every column, so the bracket never shows a finding leaving and coming back.
- **The funnel's Proposed stage counts findings, not producers,** so the strip reads as a funnel from proposals to survivors.
- **"Import into review" sends kept and escalated survivors not yet accepted, minus the ones the user left out.** Merged findings stay out because their claim already lives on the survivor they were folded into, which inherits their producers. A "Keep anyway" override turns a finding kept, so it joins through its verdict rather than a side list.
- **The importable set depends on where the result came from.** The default flow exposes only kept or escalated survivors; a manual arena run keeps its broader set, merged findings included; a seeded verification exposes every verdict because it is a read-only result log. No reason is recorded for the manual run keeping merged findings beyond preserving its earlier behaviour.
- **Runs are numbered `#N` by creation order,** so the numbers stay put as newer runs land.
- **Launcher picks of plain models and of lenses land in one run, each reviewer carrying its own `agent_kind`.** A plain model reviews with the general prompt and a lens runs as that agent on the shared agent model; putting both in one run lets lenses vote on each other.
- **Matching a triage recommendation against a lens strips the `expert:` prefix,** because triage names experts without it.
- **A reviewer's progress bar moves a round's share at a time and sits half-way through that share while the reviewer thinks.** Progress reports only who is thinking and who has finished in the current round, so nothing finer exists. Once the arbiter is ruling, every reviewer is shown finished.
- **The run digest (rounds, survivors) is computed in the UI from the snapshot.** The engine summary carries only reviewer and finding counts, and the digest is read from the run rather than added to the wire.
- **The launcher's `selected` scope is not a git scope.** At start time it becomes a git scope plus a `files` list, since the engine knows only branch, unstaged and staged.
- **In the verification view, j/k stop at the ends of the list instead of wrapping,** so holding a key never loops past the last finding.
- **The comparison card shows the opening of the arbiter's ruling, and "Read full reasoning" continues from there instead of repeating it.** The engine records one ruling per finding; the arbiter's ballot note is a separate record that often repeats it, so the note joins the remainder only when it says something the ruling does not.
- **Source excerpts come only from the diff already loaded for the tab.** The arena records line numbers, not their contents; evidence ranges win over the finding's own line, and a line outside every loaded hunk is left out rather than fetched.
- **The severity dot has three tiers, and `info` takes low's colour.** No reason is recorded for refusing a fourth colour.
