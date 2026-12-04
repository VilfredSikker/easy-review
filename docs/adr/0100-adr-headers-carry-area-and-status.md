# ADR headers carry an area and a status, and a generated index lists them

_Area: tooling._

Ninety-nine ADRs sat in one flat list with no way to find the ones for an area and no status except supersession, which only ten ADRs carry. A partial reversal was marked on neither end or on one, so a reader landed on a rule that no longer fully held. Each ADR now has a header block under its title, and an index generated from those blocks lists them by area.

## Choices that would surprise a reader

- **The header grammar.** Directly under the title, one line `_Area: <name>._`, where the name is one of `storage`, `git-github`, `comments`, `findings`, `agents-jobs`, `service-state`, `desktop-protocol`, `front-ends`, `tooling`. Each ADR has exactly one area, even when it spans two; the one it changes most wins. After it come status lines, and only where the ADR is no longer fully in force: `_Superseded by ADR NNNN._` and `_Supersedes ADRs …_` (as before), and a new pair, `_Amended by ADR NNNN: <what changed>._` on the older ADR and `_Amends ADR NNNN._` on the later one. No status line means in force. The amendment pair exists because most reversals are partial: the later ADR changes one rule and the earlier decision otherwise stands, which full supersession would misstate.
- **The index is generated.** `docs/adr/README.md` groups the ADRs by area with number, title and status, and a script reads the header blocks to write it. A hand-kept list of this shape is the inventory the audit found 39% wrong, so it must be regenerated and checked, never edited. ADR 0083 already scopes the inventory rule to instruction docs and lets a reference doc hold tables; this ADR relies on that and does not widen it. A later change builds the script and adds the checks to `docs-check`: the two ends of an amendment agree, every ADR has one known area, and the index matches the headers.
- **The folder stays flat and numbers never change.** Fifty-seven full-path citations of `docs/adr/NNNN-slug.md` sit outside the folder, and about 250 bare `// ADR NNNN` citations sit in code (ADR 0076). A rename, a renumber or a move into subfolders would break them, and the checks would not all notice: the docs-check loops over ADRs use flat globs, so an ADR in a subfolder would silently leave the reference and supersession checks.

## Considered Options

- **Area subfolders.** Breaks the path citations, drops moved ADRs out of two docs-check loops, and forces one home on an ADR that spans areas.
- **Area prefixes or renumbering.** Breaks every bare `// ADR NNNN`.
- **A hand-written index** in a README or CLAUDE.md. It rots; see the 39% above.
- **An archive folder for superseded ADRs, or merging near-duplicates.** Same citation breakage (code cites ADR 0006 twelve times and ADR 0011 eleven), and it rewrites history.
- **YAML front matter for status.** A second grammar beside the italic lines the supersession check already parses; every existing header and the check would need rewriting.
- **Normalising section headings.** Touches every body and gives a reader nothing, since the sections are optional.
