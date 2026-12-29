# Inside a part is one level, and "Mark as on purpose" writes the working-tree model

_Area: agents-jobs._

_Amends ADRs 0158 and 0212._

_Amended by ADR 0215: inside a part flags the map's rules folder by folder, and marking a folder writes a path exception._

## Context

The er Map draws parts and the calls between them. A reviewer looking at a big
part wants to see how it is put together: its folders, which of them is the
way in, and which parts call in and out of it. The stored run already holds
every file's part and every file-to-file import, so this needs no new
extraction.

When the map flags a call that the team allows, the reviewer had only a
sentence telling them to add an exception to `architecture.json` by hand. The
explorer plan's decision 4 asks for a button that writes that exception. The
extractor reads `architecture.json` from the git tree at the commit it
extracts, so an exception written to the working tree is not seen until it is
committed and the map is extracted again.

## Decision

**Inside a part is computed from the stored run, one level deep.** The service
reads the newest stored run and groups the part's files by the first folder
below the folders they share, with a file directly in that folder kept as its
own child. A child's id is the part id, a slash and the segment, so the URL
names it as a part. The children are ranked by breadth-first distance from the
entry: the children a part outside calls and no other child reaches, or, when
there are none, the children nothing inside reaches. The parts around it are
its doors, ranked above when they call in and below when it calls out, and
outside systems keep their own band. Calls inside are the file imports between
children, with call sites capped as on the map. A drill below one level, and
findings inside a part, are left for later.

**`open` in the URL is the part drawn inside.** Escape closes the selection
first, then the part, then full screen (ADR 0211). Clicking a door leaves the
part with that door selected on the whole map; the part's own children select
as parts do.

**"Mark as on purpose" is a service command that edits the working tree's
model.** `mark_arch_exception` names the call by its map ids; the service maps
them to the names `architecture.json` uses (`service:stripe`, `disk`, part
ids), refuses a pair with no call between them, and appends `{from, to, why}` to `rules.exceptions` in `architecture.json`,
or `.architecture.json` if that is the file the repo has, creating
`architecture.json` when there is neither. An exception already there adds
nothing. The edit inserts text at the end of the list rather than rewriting
the file, so its order, comments and formatting stay. A file over 1 MB, or one
whose `rules` or `exceptions` is not the expected shape, is refused rather
than rewritten, and so is an edit whose result does not read as JSON once
comments and trailing commas are dropped. A model file that is a link, or
that sits under a folder leading out of the repository, is refused as the
watched files are (ADR 0097), and the map reads no exceptions from it. Marks run one at a time, so two sent
close together do not each read the old file and lose the other's exception.

**The map reads the working tree's exceptions at read time.** The map and
inside-a-part resources merge the exceptions in the working tree's model into
the stored facts before they build the view, so the call stops being flagged
as soon as the write lands and their versions move. An opened part is held
like the map's root, so its version is pushed when the stored map moves or a
call is marked (ADR 0072). The PR and release overlays, the prompt section
and the compare read the extractor's facts only, so they see the exception
once it is committed and the map is extracted again.

## Considered Options

- **Re-extracting after the write.** The map would agree with every other
  reader at once, but the extractor reads the commit, not the working tree, so
  it would not see the edit until it is committed.
- **Rewriting `architecture.json` with a JSON serializer.** Simpler, but it
  reorders keys and drops the comments the extractor allows.
- **Drawing every level at once.** Large parts would draw hundreds of tiles,
  and one level answers how a part is put together.
