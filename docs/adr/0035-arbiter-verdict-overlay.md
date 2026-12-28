# Arbiter verdicts are a load-time overlay with content-addressed ids

_Area: findings._

## Context

An Arbiter judges findings produced by other reviewers — merging duplicates,
regrading confidence, dropping claims it cannot substantiate. Its output has to be
stored somewhere and matched back to the findings it judged.

The obvious place is `review.json`, because that is what the Arena did before
1.0: `import_arena_findings_to_review` upserted accepted findings into it.
Acceptance now records them in their own artifact (ADR 0065).

Two facts made that the wrong choice here.

**`review.json` already has three writers.** The general review writes it wholesale.
Finding validation reads, modifies and rewrites it
(the validate prompt in `crates/er-agent/src/prompts.rs`). Scoped runs overwrite
it with findings for a subset of paths, which needed a snapshot-and-merge workaround.
The arena import also overwrites
`review.diff_hash` with its run's hash, so importing into a fresher review silently
re-stamps it as matching a different diff. Adding a fourth writer compounds a problem
that already needed a workaround.

Both of the first two have since moved out of `review.json` into their own
artifacts — `docs/adr/0059-validation-and-scoped-overlays.md`.

**Expert findings use positional ids.** The expert prompt assigns `sec-1`, `sec-2`
and so on (`crates/er-agent/src/prompts.rs`). Re-run the security expert and `sec-1` is a
different finding wearing the same name. Any store of verdicts keyed on those ids
would attach a stale judgement to a new claim — silently, and in the direction of
false confidence.

## Decision

Arbiter verdicts are written to their own `arbiter.json` sidecar in the active view
bucket, and merged into the review at **load** time — the same overlay pattern
`build_findings_projection` (`crates/er-core/src/projection.rs`) applies to expert sidecars.
Nothing but the arbiter writes that file, and the arbiter writes nothing else.

Findings are content-addressed for the purpose of matching. `crates/er-core/src/arena/identity.rs`
already provides `finding_id` as `sha1(file + nearest_function + canonical_finding_text)`,
stable across runs and tested for it; a `Finding` carries no `nearest_function`, so
the variant used here is `finding_key` — `sha1(file + anchor + canonical(title))` over
the existing `canonical_finding_text` normaliser, where the anchor is the line, or the
hunk index for a finding with no line.

The anchor line is in the key because two *different* issues can share a title in one
file, and the key has to be unique per row: with title alone they collide and one is
silently merged into the other. The cost is the mirror image — an edit above a finding
moves its line, changes its key, and orphans its verdict. That is the safer direction:
the finding reads as ungraded until the next arbiter pass, rather than carrying a grade
the arbiter gave to a different claim.

A finding whose claim and anchor are unchanged keeps its key and therefore its verdict.
A finding whose claim changed, or whose anchor moved, gets a new key, and its old
verdict is orphaned rather than misapplied.

## Consequences

**Good.** `review.json` keeps its existing three writers and gains no more. Re-running
the arbiter is idempotent. Each expert's original claim survives intact beside the
arbiter's ruling, which is what makes the disagreement case legible. Verdicts inherit
per-finding staleness for free, because a verdict is attached to a finding and the
finding knows whether its lines moved.

**Costs.** Two sidecars must be read and merged where one file would have sufficed,
and every consumer of findings must go through the overlay rather than reading
`review.json` directly — a consumer that forgets will silently show ungraded
findings. Content-addressing also means an expert rewording an identical issue, or
anchoring it a line away, produces a new key and loses its verdict;
`canonical_finding_text` normalises whitespace and case, but not paraphrase, and the
line component makes the key sensitive to any edit above the finding.

**Rejected: rewriting `experts/<id>.json` in place with verdicts.** It destroys the
original expert claim, which is exactly what you need to keep for the case where the
arbiter and the expert disagree.

## Choices that would surprise a reader

- `InlineLayers.min_trust` is resolved from whether an arbiter has graded the current diff, not stored as a remembered preference. A persisted gate would keep showing the old threshold after the grading state changed.
- `Confidence::trust_rank` orders lower as more trustworthy, and is named `trust_rank` rather than `rank` so the direction cannot be misread. Every gate and sort compares it with `<=` or ascending order; a reader assuming higher-is-better would invert all of them.
- `Finding::passes` checks `is_active()` before comparing confidence with `min_trust`, so a `min_trust` of `Dropped` cannot bring a removed finding back.
- `ArbiterEffect.kept` counts findings the arbiter let stand although nothing about them changed. It is the only evidence a pass ran when the arbiter agreed with every producer, and the gate tightens on whether the diff was graded, not on how many findings moved.
- `ArbiterEffect.unmatched` counts verdicts that matched no finding, over the verdicts as written in the file rather than distinct ids. Non-zero means the file and the review disagree (stale hash or moved keys) and the pass did nothing; without the count that no-op reads as a clean result, and a duplicated id must not flatter it.
- A verdict whose key matches several rows applies to all of them but counts once in `ArbiterEffect`. The expert merge does not dedupe, so a claim two experts raised is two rows: the display must agree, but it is one ruling.
- Verdicts apply only when `arbiter.json`'s `diff_hash` equals the review's. Grading a diff that has since moved is as meaningless as gating on an unverified self-report.
- `Dropped` and `Merged` rulings both set `Confidence::Dropped` and skip the regrade note. `is_active()` reads `Confidence::Dropped`, so either hiding ruling has to land there, and a "regraded" note on a hidden finding would describe a grade nothing reads.
- The `arbiter-` id prefix that `regrade_response` assigns is a cross-crate contract: the desktop reads it to recognise the arbiter's own reply in a finding's response trail, and `is_arbiter_ruling` tests the prefix rather than the reply text so no reader depends on what the arbiter happened to write. A test pins the format.
- `finding_key` lives in `crates/er-core/src/identity.rs`, outside the arena module, and is separate from `arena::finding_id` (which keys the arena's own debate findings on a nearest function, not a line). It keys a `Finding`, and any reader of `arbiter.json` must compute keys without running an arena.
- The arbiter is sent the hunks its findings anchor to, not the whole diff (`hunks_for_findings`). An arbiter that sees only the claims judges code it cannot read, and a drop is exactly that judgement; the anchored hunks keep the cost in proportion to the number of findings, whatever the size of the diff. A finding with no line takes the hunk it names, since a deleted line has no new-side number and the first hunk would show the arbiter unrelated code; an index the file does not have sends nothing, and a finding that names neither takes the first hunk, two findings in one hunk send it once, and a path or line the diff no longer has sends nothing. A stale finding therefore cannot pull in an unrelated hunk: the arbiter's `diff.patch` is the stored `diff-tmp` the findings were stamped against, in the review flow and in standalone validate alike, and validate refuses when `diff-tmp` or its marker is missing, when its hash differs from the marker, or when it no longer matches the review's hash.
- When round-1 claims merge into one finding, it keeps the first raiser's hunk as it keeps that raiser's line, so the two always come from the same claim; a later raiser never fills in a hunk the first left out.
- A seeded run writes `arbiter.json` before `RunComplete` is announced. Anything that hears Complete may load the verdicts at once; written after, a reader that acts on Complete loads the review ungraded and nothing tells it to look again.
- A seeded run whose `arbiter.json` write fails still completes, since its verdicts are paid for and saved in its own `run.json`. The run keeps the error as `unsaved_verdicts`, with the scope a changes-only round carries verdicts over, and the flow says the verdicts were not saved. Saving them again writes from the run and starts no agent. It refuses when a later verification has written the file, or when findings were accepted on the same diff, because acceptance rewrites the overlay and clears its run id, so the older verdicts would undo it.
