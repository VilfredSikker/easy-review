# Findings inside a part follow the map's rules, folder by folder

_Area: agents-jobs._

_Amends ADR 0214._

## Context

ADR 0214 drew a part's folders from the stored run and left findings inside a
part for later. Without them a reviewer who opens a part that skips a port on
the map cannot see which of its folders makes the call, and the only rules
`architecture.json` declares are layers between parts and ports to outside
systems: nothing names a part's own entry or ranks its folders. The design
draws a door calling a folder past the part's entry as a broken rule, but no
declared rule says so, and the explorer plan's decision 3 keeps red for
declared rules only.

## Decision

**Inside a part flags what the map's own rules flag, at the folder that makes
the call.** A folder that reaches an outside system through a file whose part
is not that system's declared port skips the port, in red, and the finding
names the port. A call between a door and a folder takes the direction of the
map's call between the two parts, so it goes up a layer in red with declared
layers and points up in amber with inferred ones. A call between two of the
part's folders that runs back toward the entry points up in amber: the folder
ranks are a reading order inferred from imports, never declared, so such a
call breaks no rule. A door that calls a folder past the entry is not flagged.

**The findings are computed per fetch and sent as an optional field.** The
inside-a-part resource computes them from the stored run with the working
tree's exceptions merged in, as the map does, so no stored format changes and
an older desktop reads the resource as before.

**"Mark as on purpose" on a folder writes a path exception.** A folder is not
a part `architecture.json` can name, so its exception names the opened part
with the folder's path glob, which an exception's `path` already matches
against the calling file. A call into a folder names the opened part with no path, so it
allows the whole map call between the two parts, as marking it on the map
would.

## Considered Options

- **Flagging a door that skips the part's entry, as the design draws.** It
  would be the one rule with no declaration behind it; it waits for an owner
  decision on whether an entry should be declared or only inferred in amber.
- **Leaving calls between folders unflagged.** Simpler, but a call back toward
  the entry is the loop the standalone viewer reported at every level.
