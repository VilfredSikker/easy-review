# Annotations reattach on every read; findings reattach at runtime only

_Area: findings._

_Amends ADRs 0010, 0041 and 0059._

When the head moves and the diff is refreshed, lines move. Today a finding keeps its written line and is only flagged, a document anchor never moves, and professor and some expert findings are dropped. A comment that cannot be found can render in the wrong place or nowhere. The owner's rule is that a finding still worth reading must never be lost because its line moved.

## Decision

These decisions take effect as the ER-188 PRs land, from PR 2 onward. The code is unchanged until then, and the present tense below describes the target.

**The guarantee.** After any refresh, every annotation a tab holds does one of two things: it renders at its reattached line, or it is listed under "Could not reattach (N)" with its original line and the reason. "Annotation" covers AI findings (general, expert, professor and Deep-accepted), the person's questions and notes, and GitHub and local comments. A resolved or dropped finding and a resolved thread are exempt, because their status is already visible. The section is always reachable, with no AI data and with every hide filter on. "Refresh" means every path that reads the diff or the sidecars: the full load behind `R`, the hub's Refresh, the PR sync, the desktop stale pill and Refresh, the sidecar re-read, and the lazy parse of a file.

**Findings reattach at runtime only.** A finding's place is computed on each read and held in memory. The sidecars, `review.json`, the expert and professor files, the scoped overlays and `accepted-findings.json`, are never rewritten to move a finding (ADR 0009: findings are AI-owned). The stored `line_start`, `hunk_index` and path stay as written because they are keys: arbiter verdicts (ADR 0035), validation outcomes (ADR 0059) and dispositions (ADR 0105) are all matched by `finding_key`, and rewriting an anchor would orphan every one of them. Readers that act on a position use the reattached one; keys use the stored one.

**Comments, questions and notes keep their stored shape**, and their write-back stays, with two changes: `line_end` moves by the same delta as `line_start`, and a renamed file is mapped at runtime, not rewritten. `anchor_status` keeps its three stored values, `original`, `relocated` and `lost`.

**No guessing.** An ambiguous match is not taken. For a line that repeats in the diff, context decides when it singles out one candidate. The stored line stands if it is still one of the exact candidates and there is no context, no context that matches, or a tie at the top that includes it; this keeps a `}` finding where it was until saved context can move it. A tie that leaves the stored line out is evidence against it, so the item is detached as ambiguous, as it is when nothing else places it. The nearest candidate is shown as a hint only. This is ADR 0010's rule that lost is better than wrong, now applied to every kind. A line found in the file's text but outside every hunk is placed there and is never written back, because a stored row with no `hunk_index` and a line is a document anchor.

**The write-back owner is the bucket's own view, on the full load only.** A comment's anchors are written only by the view whose bucket holds them, and never from a branch view. Every other view and path, including the sidecar re-read and the lazy parse, applies the plan in memory. The PR bucket's numbers belong to the PR's diff, and any other diff written into it would flip `anchor_status` back and forth. The sidecar re-read runs every second in the TUI, so a write there would feed the watcher. Validate follows the same rule: in a view whose bucket does not hold the comments it validates only the review, and points the person to PR Diff for the comments.

**Close and remove use existing commands only.** The section's actions are the service commands that already exist (ADR 0073): resolve or dismiss for a finding, resolve or delete for a thread, delete for the person's own GitHub comment. A finding's text is never edited, and no delete is added for findings.

**Stale and detached are different words.** Stale is the diff-moved condition. Detached is an anchor er cannot find, for every kind of annotation. See ADR 0010's amendment.

## Owner answers (2026-12-06)

- **Context is saved with each finding.** The host stamps three lines above and below each finding onto it at commit, from the diff the review was written against, so a repeated line such as `}` can follow the code. It also fills the finding's own line text when the agent left it empty, and Deep acceptance stamps the same fields into `accepted-findings.json`. Both fields are optional and skipped when empty, so there is no version bump (ADR 0056). An older build that rewrites a sidecar drops them, and the finding then relocates on unique content again. The fill is a host stamp on an empty field, not an edit of anything the agent wrote. Only the host writes the context: any the agent wrote is cleared at commit. A stamped finding still moves only to a line whose text equals its own, so context picks between copies of the line and never places a finding whose line was edited. The context is the hunk's neighbouring lines, blank and deleted lines included, and all of them count when candidates are scored.
- **Document anchors made in Preview follow edits.** Against the earlier recommendation. See the ADR 0041 amendment below.
- **Earlier professor and expert findings stay.** After the head moves they are kept, marked "from an earlier review", until that lens runs again. See the ADR 0059 amendment.
- **A reattached comment is shown even when GitHub marks it outdated.** "Hide outdated" stays on by default, but it will hide only comments er cannot place, and those are listed under "Could not reattach". GitHub's `outdated` stays stored as GitHub sent it; it will no longer decide what the wire calls stale.
- **Preview-made questions and notes carry an optional blob id** (`blob_id` in `questions.json` and `notes.json`), the id git gives the file's text when er last placed the row. See the blob id section below.

## The blob id

Without it, er cannot tell that a document anchor's file is unchanged without reading the file. On text that is only on GitHub it cannot read at all, so every such row was tagged "may have moved" in each new session until its Preview was opened, and every local tab read each such file once per session.

- **What is saved.** The full id of the text a row was placed against, written only from that text's bytes and only when they hash to the id the diff names for the file. A text that does not match the diff, such as an edited working file in a branch view, saves no id. An anchor update always writes the field, so a row moved against such a text loses an id that no longer describes its line. The desktop's new question or note stores the id of the text the person highlighted, checked the same way.
- **When it is trusted.** When the diff names the text the view would show, without a read: a local blob, a diff section, the PR or remote blob, and the Unstaged working file, which `git diff` hashes. If the saved id and the diff's id agree, the row is placed at its stored line with no read and no "may have moved" tag, and a `lost` row stays detached. The diff's id is abbreviated, so a match is a prefix of at least seven hex digits; an id that is not hex, is all zeros or is shorter than that counts as absent.
- **The branch view of a local tab keeps the read.** Its diff names the committed blob, but Preview shows the working file, which the diff does not name and which can hold edits. Trusting the id there would place the row against text the person is not looking at.
- **Stored format.** One optional field, skipped when absent, with no version bump (ADR 0056). Older builds ignore it and drop it when they rewrite the file; the row then reads its text once more, as before.

## Amendments

- **ADR 0010.** Its bullet that `Finding::refresh_stale` never re-anchors a finding will be replaced: findings will be re-anchored at runtime, and `refresh_stale` with the per-finding `stale` flag will give way to a runtime place. A GitHub comment will count as one er cannot place whatever GitHub's `outdated` says. The anchor meaning of "stale" will move to **Detached**. The stored value `lost` and the wire field `stale` keep their names.
- **ADR 0041.** A document anchor will be matched against the file's new-side text, never against the hunks alone, because a line unique among the hunks can repeat elsewhere in the file. It can then be `relocated` or `lost`, and a lost one will be listed under "Could not reattach". Its `hunk_index` stays absent on every path, so it never becomes a hunk anchor, and the rest of ADR 0041 stands: only questions and notes, no promotion to a GitHub comment. The reason ADR 0041 gave for refusing, a network fetch per file per refresh, stays as the rule for text that is only on GitHub: er will make no read of its own there. Such a row will be drawn at its stored line tagged "may have moved" until the desktop hands the text over from a Preview the person opened, and a row stored as `lost` will stay detached. No relocation will use `relocated_at_hash` as proof for these rows, since older builds stamped it without checking. The reads er makes by itself to place an annotation are local only: a blob is read with `GIT_NO_LAZY_FETCH=1`, so a partial clone does not fetch a missing object, and a missing object counts as no text. The read Preview makes when the person opens a file is unchanged.
- **ADR 0059.** Old-generation expert findings and professor findings will no longer drop when the review's hash moves. They will stay in the projection marked as from an earlier review, be counted and reattached like any other finding, and go only when that lens runs again. The overlay and validation rules are unchanged.

## Considered Options

- **Rewrite the finding's stored anchor when it moves.** Rejected: it orphans verdicts, validation outcomes and dispositions, and makes the host write into AI-owned files on every refresh.
- **Take the nearest of several matches.** Rejected: ADR 0010's reason holds. A finding on the wrong line reads as true.
- **Leave document anchors where they were.** The earlier recommendation. The owner chose to follow edits, and the cost is a larger "Could not reattach" list when a note sits on a line that repeats.
