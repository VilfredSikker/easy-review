# Review-ignore and compaction globs match like gitignore, and every planner reviews the diff with ignored files removed

_Area: agents-jobs._

_Amends ADR 0051._

## Context

A project's review-ignore globs keep files (lockfiles, generated code, secrets) out of what an agent or the PR bot is sent, and compaction patterns decide which files a diff collapses. Both are free text typed in the settings. Two things went wrong with them.

What a glob matched was a small matcher that knew only `*.ext`, `*.x.*`, `dir/**` and exact names, so `**/*.pem`, `secrets/*` or `src/*.rs` matched nothing. For review-ignore that is a leak, not a cosmetic gap: the files the person meant to withhold still reached the agent, with no error.

Where the filter applied was never written down, and the planners drifted. Validate prepared the bucket's diff without it, overwriting the filtered diff a review had just been made from; an Expert run over a diff of only ignored files still spawned a paid agent; a scoped run on an ignored path reviewed it anyway. Two hashes are in play, and nothing said which one a result is keyed by: the hash of the diff the view shows, and the hash of the filtered diff the agent reviewed.

## Decision

- **One matcher, gitignore's split.** Review-ignore and compaction use the er Map path matcher (`*` within a segment, `**` across segments, `?` for one character; ADR 0130). A pattern with no `/` is matched against the file name, so `*.lock` and `package-lock.json` catch the file in any directory, as gitignore does for a bare name. A pattern with a `/` is matched against the whole repo-relative path. The old shorthands are still tried first, so no existing setting matches less than it did.
- **Every planner filters, and refuses when nothing is left.** Each planner that prepares a diff for an agent, the review flow and the Tour included, fetches the view's diff and removes the ignored files before anything is hashed or written. An empty fetch is refused as "Nothing to review" (or to validate, tour, diagram). A diff that is empty only after the filter gets the same words plus "after ignored files are removed", so the person knows the globs are why. A scoped pick whose every path is ignored is refused as "No diff for selected files". No agent is spawned for any of these.
- **The prepared diff is always the filtered one.** No planner writes the unfiltered diff over the bucket's `diff-tmp` and `diff-annotated`, so every stage of a flow reads the same bytes by the same hash (ADR 0044). The Tour's own input under `tour-input/` is filtered the same way, which retires ADR 0051's note that the TUI's Tour skipped the filter.
- **Results carry both hashes.** A review flow keys its run by the filtered diff's hash and also records the view's hash as `view_diff_hash`, stored only when the two differ. A result is current when either matches: the filtered hash is the run's own, and the view's hash is what staleness is checked against. The PR bot follows the same split.

## Consequences

- A pattern the matcher reads literally (`[...]`, `{a,b}`, a leading `!` or a `\`) matches only that literal text. The settings page warns as such a pattern is typed and marks a saved one Literal, but it still accepts it, because a bracket can be part of a real file name, such as `pages/[id].tsx`.
- One matcher serves the map page, review-ignore and compaction, so a change to its syntax changes all three.
- Validate no longer checks GitHub comments or accepted findings that sit on ignored files, because their hunks are not in the prepared diff. If that check is wanted, it has to prepare its own diff in a separate input directory, as the Tour does, never over the bucket's.
- Changing a project's globs changes the filtered hash, so the next run is a new generation even when the view's diff did not move.
- Only the planners apply the globs. A TUI review rerun on a diff of only ignored files still clears the last review before the planner refuses (ADR 0188).
