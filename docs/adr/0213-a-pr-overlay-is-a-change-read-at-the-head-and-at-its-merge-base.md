# A PR overlay is a change, read at the head and at its merge base

_Area: agents-jobs._

_Amends ADR 0158._

## Context

The PR lens on the er Map showed which parts a PR touches and the calls its
head adds. A reviewer also wants what the PR takes away: the parts and calls
it removes, the rule breaks it fixes, the layer a part moves to, the folders
nothing reaches once it lands, and how many files it changes in each part.
The extractor's change block only lists added calls and bypasses, and only
when code files changed. The owner decided that a PR's rule breaks use the
merge base: extract there too, cache the result, reuse the stored map when the
merge base is its commit, and diff the findings at the base and the head
(decision 2 of the explorer plan). The release compare already diffs two
extractions as an `ArchCompare`, but its gone parts had lost their layer, so
the page could not draw a ghost where the part used to be.

## Decision

**The overlay carries an `ArchCompare` of the head against its merge base.**
It is the same shape and the same diff as the release compare, with the merge
base as the other side, so the two lenses draw one model. The compare gains
the new and gone parts as whole parts, layer included, the upward calls that
are new and gone, the new calls inside one layer, and the folders nothing
reaches at the head alone. A rule break the PR fixes is a bypass or upward call
present at the base and gone at the head.

**The base is read in parallel with the head, and held in memory, never
stored.** When the merge base is the commit of the stored default-branch map,
and that map came from the current extractor, that map is the base. Otherwise
a stored run at that commit is used, but only one the current extractor made
by extracting: an imported run, or one from an older extractor, is never the
base. Failing both, the extractor runs at the merge base with no `--base`. The
head and the base extractions run at once, so an overlay costs one
extraction's time, not two. The last two bases are kept in memory. They are
not written to the `arch-map` cache, because its newest run is what the map,
the prompt section and the file search read (ADR 0158): a stored merge base
would become "the map".

**A failed base does not hide the head.** The overlay still draws the calls
the head adds, and says the base was not read. An extraction with no change
block and no `--base` warning adds no call; only the warning is an error.

**Changed files come from git, not from the map.** The overlay counts the
files the PR changes per part from `diff --numstat` between the merge base and
the head, matched to parts by their path globs, and names up to 20 changed
files that no part covers. The extractor's change block lists code files only,
so a part whose README or config changed is still a changed part, and a PR
that touches only files no part covers says so instead of drawing nothing.

**The map is stale when the PR's base is ahead of it.** The overlay records
the commit of the map it was read against and how many commits the merge base
is past it. The page warns only while the map it shows is that same commit, so
extracting again clears the warning without a new overlay.

## Considered Options

- **Diffing the findings at the head only against the stored map.** It needs
  no second extraction, but a stored map older or newer than the merge base
  credits the PR with changes it did not make.
- **Storing each merge base as a run.** It would survive a restart, at the
  cost of the newest-run rule every reader of the cache relies on.
- **Extracting the base after the head.** Simpler, and twice as slow on the
  first open of a PR.
